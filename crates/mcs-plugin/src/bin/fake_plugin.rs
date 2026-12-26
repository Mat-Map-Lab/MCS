//! A stand-in plugin for mcs-plugin's tests: `fake_plugin <what>`.
//!
//! * `hello`: two stdout lines, one stderr line, then $FAKE_PLUGIN_GREETING, exit 0
//! * `fail`: an error on stderr, exit 3
//! * `hang`: prints "waiting", then sleeps far longer than any test's time limit
//! * `flood <n>`: prints n numbered lines as fast as it can, exit 0
//! * `service`: a service (protocol 2 on stdin / stdout): on `hello` subscribes to telemetry and
//!   the mission at 5 Hz, says `ready`, draws an overlay and a draggable marker; reports what it
//!   gets as its status; echoes `page` data back to its page; exits on `stop` or end of input
//! * `deaf`: a service that never reads its input (MCS must not wait on it)

#![allow(clippy::unwrap_used, clippy::indexing_slicing)] // only tests run it

use std::io::{BufRead, Write};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("hello") => {
            println!("step 1");
            eprintln!("a warning");
            println!("step 2");
            println!("{}", std::env::var("FAKE_PLUGIN_GREETING").unwrap_or_default());
        }
        Some("fail") => {
            eprintln!("ERROR: no terrain");
            std::process::exit(3);
        }
        Some("hang") => {
            println!("waiting");
            std::io::stdout().flush().unwrap();
            std::thread::sleep(std::time::Duration::from_secs(600));
        }
        Some("flood") => {
            let n: usize = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(1000);
            let mut out = std::io::stdout().lock();
            for i in 0..n {
                writeln!(out, "line {i}").unwrap();
            }
        }
        Some("service") => service(),
        Some("deaf") => {
            println!("not listening");
            std::io::stdout().flush().unwrap();
            std::thread::sleep(std::time::Duration::from_secs(600));
        }
        _ => {
            eprintln!("usage: fake_plugin hello|fail|hang|flood <n>|service|deaf");
            std::process::exit(2);
        }
    }
}

fn service() {
    let say = |v: serde_json::Value| {
        let mut out = std::io::stdout().lock();
        writeln!(out, "{v}").unwrap();
        out.flush().unwrap();
    };
    let status = |text: String| say(serde_json::json!({ "type": "status", "text": text }));
    let mut telemetry = 0;
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        let msg: serde_json::Value = match serde_json::from_str(&line) {
            Ok(m) => m,
            Err(_) => continue,
        };
        match msg["type"].as_str().unwrap_or("") {
            "hello" => {
                say(serde_json::json!({ "type": "subscribe", "topics": ["telemetry", "mission"], "hz": 5 }));
                status(format!("ready, granted {}", msg["granted"]));
                say(serde_json::json!({ "type": "overlay", "id": "area", "geojson": {
                    "type": "Feature", "properties": { "stroke": "#ff8800" },
                    "geometry": { "type": "LineString", "coordinates": [[-87.61, 41.86], [-87.60, 41.87]] } } }));
                say(serde_json::json!({ "type": "marker", "id": "gcs", "lat": 41.858, "lon": -87.607, "label": "GCS", "draggable": true }));
                println!("plain text line");
            }
            "telemetry" => {
                telemetry += 1;
                status(format!("telemetry {telemetry}: {} vehicles", msg["vehicles"].as_array().map_or(0, |v| v.len())));
            }
            "mission" => status(format!("mission: {} items", msg["mission"]["items"].as_array().map_or(0, |v| v.len()))),
            "page" => say(serde_json::json!({ "type": "page", "data": msg["data"] })),
            "markerMoved" => status(format!("moved {} to {},{}", msg["id"], msg["lat"], msg["lon"])),
            "refused" => status(format!("refused: {}", msg["why"])),
            "stop" => {
                println!("bye");
                return;
            }
            _ => {}
        }
    }
}
