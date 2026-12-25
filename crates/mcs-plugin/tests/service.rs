//! A real service process (src/bin/fake_plugin.rs `service` / `deaf`) through
//! `Supervisor::start_service`: the JSON conversation, stop, and that a service that never reads
//! can't make MCS wait.

use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use mcs_plugin::run::{RunSpec, Stream, Supervisor};
use mcs_plugin::service::{self, FromPlugin, Line, Service, Topic};
use serde_json::json;

enum Got {
    Line(Stream, String),
    Exit(Option<i32>),
}

fn start(sup: &Supervisor, mode: &str) -> (Service, Receiver<Got>) {
    let spec = RunSpec {
        exe: env!("CARGO_BIN_EXE_fake_plugin").into(),
        args: vec![mode.into()],
        cwd: std::env::temp_dir(),
        timeout: Duration::ZERO,
        env: vec![],
    };
    let (tx, rx) = mpsc::channel();
    let tx2 = tx.clone();
    let svc = sup
        .start_service(&spec, move |s, l| drop(tx.send(Got::Line(s, l))), move |code| drop(tx2.send(Got::Exit(code))))
        .expect("service starts");
    (svc, rx)
}

/// The next status text (skipping other lines), within 5 s.
fn status(rx: &Receiver<Got>) -> String {
    let until = Instant::now() + Duration::from_secs(5);
    loop {
        match rx.recv_timeout(until.saturating_duration_since(Instant::now())).expect("a status in time") {
            Got::Line(Stream::Stdout, l) => {
                if let Line::Message(FromPlugin::Status { text }) = service::parse(&l) {
                    return text;
                }
            }
            Got::Line(..) => {}
            Got::Exit(code) => panic!("exited ({code:?}) before a status"),
        }
    }
}

fn exit_code(rx: &Receiver<Got>, within: Duration) -> Option<i32> {
    let until = Instant::now() + within;
    loop {
        match rx.recv_timeout(until.saturating_duration_since(Instant::now())).expect("exited in time") {
            Got::Exit(code) => return code,
            Got::Line(..) => {}
        }
    }
}

#[test]
fn a_service_talks_json_and_stops_when_asked() {
    let sup = Supervisor::new();
    let (svc, rx) = start(&sup, "service");
    svc.send(&json!({ "type": "hello", "protocol": 1, "plugin": "fake", "granted": ["telemetry"], "params": {} }));

    // subscribe, status, overlay, marker, then a line that isn't JSON
    let mut lines = Vec::new();
    while lines.len() < 5 {
        if let Got::Line(Stream::Stdout, l) = rx.recv_timeout(Duration::from_secs(5)).expect("hello answered") {
            lines.push(service::parse(&l));
        }
    }
    assert_eq!(
        lines[0],
        Line::Message(FromPlugin::Subscribe {
            topics: vec![Topic::Telemetry, Topic::Mission],
            hz: Some(5.0)
        })
    );
    assert_eq!(
        lines[1],
        Line::Message(FromPlugin::Status {
            text: r#"ready, granted ["telemetry"]"#.into()
        })
    );
    assert!(matches!(&lines[2], Line::Message(FromPlugin::Overlay { id, geojson: Some(_) }) if id == "area"));
    assert!(matches!(&lines[3], Line::Message(FromPlugin::Marker { id, draggable: true, .. }) if id == "gcs"));
    assert_eq!(lines[4], Line::Text("plain text line".into()));

    // newest wins: two telemetry frames set before the writer gets to them may arrive as one
    svc.set_latest(Topic::Telemetry, &json!({ "type": "telemetry", "vehicles": [{}, {}] }));
    assert_eq!(status(&rx), "telemetry 1: 2 vehicles");
    svc.set_latest(Topic::Mission, &json!({ "type": "mission", "mission": { "items": [1, 2, 3] } }));
    assert_eq!(status(&rx), "mission: 3 items");

    svc.send(&json!({ "type": "page", "data": { "gcs": [41.9, -87.6] } }));
    loop {
        if let Got::Line(Stream::Stdout, l) = rx.recv_timeout(Duration::from_secs(5)).expect("page echoed") {
            if let Line::Message(FromPlugin::Page { data }) = service::parse(&l) {
                assert_eq!(data, json!({ "gcs": [41.9, -87.6] }));
                break;
            }
        }
    }

    assert!(svc.running());
    svc.stop();
    assert_eq!(exit_code(&rx, Duration::from_secs(5)), Some(0), "exits by itself on stop");
    assert!(!svc.running());
}

#[test]
fn a_service_that_never_reads_cant_make_mcs_wait() {
    let sup = Supervisor::new();
    let (svc, rx) = start(&sup, "deaf");
    let big = "x".repeat(4000);
    let started = Instant::now();
    for i in 0..5000 {
        svc.send(&json!({ "type": "page", "data": { "i": i, "pad": big } }));
        svc.set_latest(Topic::Telemetry, &json!({ "type": "telemetry", "i": i }));
    }
    assert!(started.elapsed() < Duration::from_secs(2), "sending took {:?}", started.elapsed());
    assert!(svc.dropped() > 0, "the queue is bounded");

    let stopped = Instant::now();
    svc.stop();
    assert!(stopped.elapsed() < Duration::from_millis(200), "stop returns at once");
    exit_code(&rx, Duration::from_secs(10));
    assert!(stopped.elapsed() >= service::STOP_GRACE - Duration::from_millis(100), "given its grace first");
    assert!(!svc.running());
}
