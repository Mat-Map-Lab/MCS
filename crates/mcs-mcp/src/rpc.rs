//! The Model Context Protocol on stdin and stdout: one JSON-RPC message a line. Only tools.
//!
//! Since version 2026-07-28 it has no handshake: each request says its version in `_meta`, and
//! `server/discover` says what there is. Earlier clients start with `initialize`. Both are served.
//! <https://modelcontextprotocol.io/specification/versioning>

use std::io::{self, BufRead, Read, Write};
use std::panic::{AssertUnwindSafe, catch_unwind};

use serde_json::{Value, json};

use crate::tools;

const MODERN: &str = "2026-07-28";
/// Those with a handshake, newest first.
const LEGACY: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];
/// A longer message is refused.
const MAX_LINE: u64 = 8 << 20;
/// The tools never change while the program runs.
const TTL_MS: u64 = 3_600_000;

const PARSE: i64 = -32700;
const INVALID_REQUEST: i64 = -32600;
const NO_METHOD: i64 = -32601;
const INVALID_PARAMS: i64 = -32602;
const VERSION: i64 = -32022;

const INSTRUCTIONS: &str = "Plan missions for ArduPilot and PX4 vehicles with MCS (Mission Control System). \
Every tool names its mission: the path of a .mission file, or \"live\" for the one open in MCS. Nothing is ever sent to a vehicle: \
the user reviews the mission in MCS and writes it to the vehicle. Rows count from 1, as in MCS and in DO_JUMP. \
All values are SI: meters, m/s, seconds, degrees. Read the mission with get_mission before changing it, call list_commands for \
the fields a command takes, and run check_mission after changing it. Ask the user for anything that matters for safety and isn't known: \
the vehicle type, home, altitudes and what they are measured from.";

/// Answer until the input ends.
pub fn serve(mut input: impl BufRead, mut output: impl Write) -> io::Result<()> {
    let mut line = Vec::new();
    loop {
        line.clear();
        if (&mut input).take(MAX_LINE).read_until(b'\n', &mut line)? == 0 {
            return Ok(());
        }
        if line.last() != Some(&b'\n') && line.len() as u64 >= MAX_LINE {
            skip_line(&mut input)?;
            say(&mut output, &failure(Value::Null, INVALID_REQUEST, "The message is too long"))?;
            continue;
        }
        if line.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        let answer = match serde_json::from_slice::<Value>(&line) {
            Err(e) => Some(failure(Value::Null, PARSE, &format!("Not JSON: {e}"))),
            // Version 2025-03-26 allowed several in one message.
            Ok(Value::Array(all)) if !all.is_empty() => {
                let answers: Vec<Value> = all.iter().filter_map(answer).collect();
                (!answers.is_empty()).then_some(Value::Array(answers))
            }
            Ok(message) => answer(&message),
        };
        if let Some(a) = answer {
            say(&mut output, &a)?;
        }
    }
}

fn skip_line(input: &mut impl BufRead) -> io::Result<()> {
    loop {
        let buffer = input.fill_buf()?;
        if buffer.is_empty() {
            return Ok(());
        }
        let end = buffer.iter().position(|b| *b == b'\n');
        let n = end.map_or(buffer.len(), |i| i + 1);
        input.consume(n);
        if end.is_some() {
            return Ok(());
        }
    }
}

fn say(output: &mut impl Write, message: &Value) -> io::Result<()> {
    // serde_json writes no line breaks of its own, and escapes those in texts.
    writeln!(output, "{message}")?;
    output.flush()
}

fn failure(id: Value, code: i64, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

fn server_info() -> Value {
    json!({ "name": "mcs-mcp", "title": "MCS mission planning", "version": env!("CARGO_PKG_VERSION") })
}

/// None: a notification, which gets no answer.
fn answer(message: &Value) -> Option<Value> {
    let method = message.get("method").and_then(Value::as_str);
    let id = message.get("id").cloned();
    let Some(method) = method else {
        // An answer to something never asked.
        if message.get("result").is_some() || message.get("error").is_some() {
            return None;
        }
        return Some(failure(id.unwrap_or(Value::Null), INVALID_REQUEST, "No method"));
    };
    let id = id?;
    let empty = json!({});
    let params = message.get("params").unwrap_or(&empty);
    let meta = params.get("_meta");
    let version = meta.and_then(|m| m.get("io.modelcontextprotocol/protocolVersion"));
    if method == "server/discover" && version.is_none() {
        return Some(failure(id, INVALID_PARAMS, "_meta needs io.modelcontextprotocol/protocolVersion"));
    }
    if let Some(version) = version {
        if version.as_str() != Some(MODERN) {
            let mut e = failure(id, VERSION, "Unsupported protocol version");
            if let Some(error) = e.get_mut("error") {
                crate::put(error, "data", json!({ "supported": [MODERN], "requested": version }));
            }
            return Some(e);
        }
        if !meta
            .and_then(|m| m.get("io.modelcontextprotocol/clientCapabilities"))
            .is_some_and(Value::is_object)
        {
            return Some(failure(id, INVALID_PARAMS, "_meta needs io.modelcontextprotocol/clientCapabilities"));
        }
    }
    let modern = version.is_some();
    Some(match respond(method, params, modern) {
        Ok(mut result) => {
            if modern {
                crate::put(&mut result, "resultType", json!("complete"));
                crate::put(&mut result, "_meta", json!({ "io.modelcontextprotocol/serverInfo": server_info() }));
                if method != "tools/call" {
                    crate::put(&mut result, "ttlMs", json!(TTL_MS));
                    crate::put(&mut result, "cacheScope", json!("public"));
                }
            }
            json!({ "jsonrpc": "2.0", "id": id, "result": result })
        }
        Err((code, why)) => failure(id, code, &why),
    })
}

fn respond(method: &str, params: &Value, modern: bool) -> Result<Value, (i64, String)> {
    match method {
        "server/discover" => Ok(json!({
            "supportedVersions": [MODERN],
            "capabilities": { "tools": {} },
            "instructions": INSTRUCTIONS,
        })),
        "initialize" if !modern => {
            let asked = params.get("protocolVersion").and_then(Value::as_str);
            let version = LEGACY.into_iter().find(|v| Some(*v) == asked).unwrap_or(LEGACY[0]);
            Ok(json!({
                "protocolVersion": version,
                "capabilities": { "tools": {} },
                "serverInfo": server_info(),
                "instructions": INSTRUCTIONS,
            }))
        }
        "ping" if !modern => Ok(json!({})),
        "tools/list" => Ok(json!({ "tools": tools::definitions() })),
        "tools/call" => {
            let name = params.get("name").and_then(Value::as_str).unwrap_or_default();
            if !tools::exists(name) {
                return Err((INVALID_PARAMS, format!("Unknown tool: {name}")));
            }
            let args = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
            let done = catch_unwind(AssertUnwindSafe(|| tools::call(name, &args)));
            let done = done.unwrap_or_else(|_| Err("mcs-mcp failed on this call: nothing was saved. Please report it.".into()));
            let (text, failed) = match done {
                Ok(v) => (v.to_string(), false),
                Err(why) => (why, true),
            };
            Ok(json!({ "content": [{ "type": "text", "text": text }], "isError": failed }))
        }
        _ => Err((NO_METHOD, format!("Unknown method: {method}"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn talk(lines: &[Value]) -> Vec<Value> {
        let input: String = lines.iter().map(|l| format!("{l}\n")).collect();
        let mut out = Vec::new();
        serve(input.as_bytes(), &mut out).unwrap();
        String::from_utf8(out).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect()
    }

    fn meta(version: &str) -> Value {
        json!({ "io.modelcontextprotocol/protocolVersion": version, "io.modelcontextprotocol/clientCapabilities": {} })
    }

    #[test]
    fn a_client_with_a_handshake() {
        let a = talk(&[
            json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "protocolVersion": "2025-06-18", "capabilities": {} } }),
            json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }),
            json!({ "jsonrpc": "2.0", "id": "p", "method": "ping" }),
            json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }),
        ]);
        assert_eq!(a.len(), 3, "a notification gets no answer");
        assert_eq!(a[0]["result"]["protocolVersion"], "2025-06-18");
        assert_eq!((&a[1]["id"], &a[1]["result"]), (&json!("p"), &json!({})));
        assert!(a[2]["result"]["tools"].as_array().unwrap().len() > 5);
        assert!(a[2]["result"].get("resultType").is_none());
    }

    #[test]
    fn a_client_without_one() {
        let a = talk(&[
            json!({ "jsonrpc": "2.0", "id": 1, "method": "server/discover", "params": { "_meta": meta(MODERN) } }),
            json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list", "params": { "_meta": meta(MODERN) } }),
            json!({ "jsonrpc": "2.0", "id": 3, "method": "tools/list", "params": { "_meta": meta("1900-01-01") } }),
            json!({ "jsonrpc": "2.0", "id": 4, "method": "server/discover" }),
        ]);
        assert_eq!(a[0]["result"]["supportedVersions"], json!([MODERN]));
        assert_eq!(
            (&a[1]["result"]["resultType"], &a[1]["result"]["cacheScope"]),
            (&json!("complete"), &json!("public"))
        );
        assert_eq!(
            (&a[2]["error"]["code"], &a[2]["error"]["data"]["requested"]),
            (&json!(VERSION), &json!("1900-01-01"))
        );
        assert_eq!(a[3]["error"]["code"], INVALID_PARAMS);
    }

    #[test]
    fn what_is_wrong_is_said_and_the_next_message_still_answered() {
        let long = "x".repeat(MAX_LINE as usize + 10);
        let input = format!(
            "nonsense\n{long}\n{}\n",
            json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": "no" } })
        );
        let mut out = Vec::new();
        serve(input.as_bytes(), &mut out).unwrap();
        let codes: Vec<i64> = String::from_utf8(out)
            .unwrap()
            .lines()
            .map(|l| serde_json::from_str::<Value>(l).unwrap()["error"]["code"].as_i64().unwrap())
            .collect();
        assert_eq!(codes, [PARSE, INVALID_REQUEST, INVALID_PARAMS]);
        // A tool that can't do it: the assistant reads why.
        let a = talk(&[json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": "get_mission", "arguments": {} } })]);
        assert_eq!(a[0]["result"]["isError"], true);
    }
}
