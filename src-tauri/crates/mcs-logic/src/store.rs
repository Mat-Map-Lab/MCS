//! The logic functions' file (`%LOCALAPPDATA%\MCS\logic.json`): the functions and the user's
//! buttons / switches, in the same format as an export ("mcs-logic-functions"), so the file is
//! also a backup the editor can import. Switch positions are not saved.
//!
//! Reading is lenient: a function or control that can't be understood (written by a newer MCS, or
//! edited by hand) is skipped and reported, never the whole file.

use std::path::Path;

use serde::Serialize;
use serde_json::Value;

use crate::model::{LogicControl, LogicRule};

pub const FORMAT: &str = "mcs-logic-functions";

#[derive(Debug, Default, Clone, PartialEq)]
pub struct Stored {
    pub rules: Vec<LogicRule>,
    pub controls: Vec<LogicControl>,
    /// What was skipped, for the log.
    pub skipped: Vec<String>,
}

#[derive(Serialize)]
struct File<'a> {
    format: &'a str,
    version: u32,
    rules: &'a [LogicRule],
    controls: &'a [LogicControl],
}

/// The file's text for these functions and controls.
pub fn to_text(rules: &[LogicRule], controls: &[LogicControl]) -> String {
    serde_json::to_string_pretty(&File { format: FORMAT, version: 1, rules, controls }).expect("plain data serialises")
}

/// Functions and controls from a file's text.
pub fn parse(text: &str) -> Result<Stored, String> {
    let v: Value = serde_json::from_str(text).map_err(|e| format!("not a logic functions file: {e}"))?;
    if v.get("format").and_then(Value::as_str) != Some(FORMAT) {
        return Err("not a logic functions file".into());
    }
    let mut out = Stored::default();
    let list = |key: &str| v.get(key).and_then(Value::as_array).cloned().unwrap_or_default();
    for r in list("rules") {
        match serde_json::from_value::<LogicRule>(r.clone()) {
            Ok(rule) => out.rules.push(rule),
            Err(e) => out.skipped.push(format!("function {}: {e}", r.get("name").unwrap_or(&Value::Null))),
        }
    }
    for c in list("controls") {
        match serde_json::from_value::<LogicControl>(c.clone()) {
            Ok(c) => out.controls.push(c),
            Err(e) => out.skipped.push(format!("button / switch {}: {e}", c.get("name").unwrap_or(&Value::Null))),
        }
    }
    Ok(out)
}

/// Read the file; `Ok(None)` when there is none yet.
pub fn load(path: &Path) -> Result<Option<Stored>, String> {
    match std::fs::read_to_string(path) {
        Ok(text) => parse(&text).map(Some).map_err(|e| format!("{}: {e}", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}

/// Write the file whole (a new file renamed over the old one: never half written).
pub fn save(path: &Path, rules: &[LogicRule], controls: &[LogicControl]) -> Result<(), String> {
    let err = |e: std::io::Error| format!("{}: {e}", path.display());
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(err)?;
    }
    let tmp = path.with_extension("json.new");
    std::fs::write(&tmp, to_text(rules, controls)).map_err(err)?;
    std::fs::rename(&tmp, path).map_err(err)
}

#[cfg(test)]
mod tests {
    use super::*;

    const UI_EXPORT: &str = r#"{
      "format": "mcs-logic-functions", "version": 1,
      "rules": [
        { "id": "r1", "name": "Low battery", "enabled": true, "confirm": true, "match": "all", "holdSec": 5,
          "conditions": [{ "id": "c1", "input": "field:batteryRemaining", "op": "lt", "values": [25] }],
          "actions": [{ "id": "a1", "kind": "hudText", "when": "start", "params": { "text": "LOW", "color": "red", "size": "large" } }] },
        { "id": "r2", "name": "Old", "match": "any",
          "conditions": [{ "id": "c2", "input": "distFromPoint", "op": "gt", "values": [2000], "arg": "41.8, -87.6" }],
          "actions": [] },
        { "id": "r3", "name": "From the future", "conditions": [], "actions": [{ "id": "a3", "kind": "teleport", "params": {} }] }
      ],
      "controls": [{ "id": "b1", "name": "Release", "type": "button" }, { "id": "x", "name": "Dial", "type": "dial" }]
    }"#;

    #[test]
    fn reads_what_the_ui_wrote_and_skips_what_it_cannot_understand() {
        let s = parse(UI_EXPORT).unwrap();
        assert_eq!(s.rules.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), ["Low battery", "Old"]);
        assert!(s.rules[1].enabled && s.rules[1].confirm, "missing enabled / confirm = on");
        assert_eq!(s.rules[1].conditions[0].arg.as_deref(), Some("41.8, -87.6"));
        assert_eq!(s.controls.len(), 1);
        assert_eq!(s.skipped.len(), 2, "{:?}", s.skipped);
        assert!(parse(r#"{"rules": []}"#).is_err());
        assert!(parse("not json").is_err());
    }

    #[test]
    fn round_trips_through_the_file() {
        let s = parse(UI_EXPORT).unwrap();
        let dir = std::env::temp_dir().join(format!("mcs-logic-store-{}", std::process::id()));
        let path = dir.join("logic.json");
        assert_eq!(load(&path).unwrap(), None, "no file yet");
        save(&path, &s.rules, &s.controls).unwrap();
        let back = load(&path).unwrap().unwrap();
        assert_eq!((back.rules, back.controls), (s.rules, s.controls));
        let _ = std::fs::remove_dir_all(dir);
    }
}
