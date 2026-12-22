//! The example plugins in `examples/plugins/` (the plugin author kit), run for real through the
//! same supervisor and protocol as in MCS: their manifests read, the interpreter found the way MCS
//! finds it, a run writes the page, and the service answers MCS's messages. An example whose
//! interpreter isn't installed on this PC (`node`, `python`) is skipped, and says so.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use mcs_plugin::manifest::{self, PluginManifest};
use mcs_plugin::run::{Ended, RunSpec, Stream, Supervisor};
use mcs_plugin::service::{self, FromPlugin, Line, Topic};
use serde_json::{Value, json};

fn example(lang: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/plugins")
        .join(lang)
        .join("breadcrumbs")
}

/// Its manifest and program, or None (skipped) when its interpreter isn't installed here.
fn load(lang: &str) -> Option<(PathBuf, PluginManifest, PathBuf)> {
    // Not canonicalize(): on Windows that gives a `\\?\` path, where `/` in `{plugin}/main.py` is
    // not a separator (python can't open it). MCS passes plain paths, as absolute() does.
    let dir = std::path::absolute(example(lang)).expect("the example is in the repo");
    assert!(dir.is_dir(), "the example is in the repo");
    let m = manifest::read(&dir).expect("its manifest reads");
    let Ok(exe) = m.find_exe(&dir) else {
        eprintln!("skipped: {} isn't installed", m.exe);
        return None;
    };
    // The Microsoft Store's python shortcut is found on PATH but can't run anything.
    let works = std::process::Command::new(&exe).arg("--version").output().is_ok_and(|o| o.status.success());
    if !works {
        eprintln!("skipped: {} doesn't run ({})", m.exe, exe.display());
        return None;
    }
    Some((dir, m, exe))
}

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("mcs-example-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn a_run_puts_its_page_in_the_run_folder(lang: &str) {
    let Some((dir, m, exe)) = load(lang) else { return };
    let run = tmp(&format!("run-{lang}"));
    let builtin = BTreeMap::from([("run", run.display().to_string()), ("plugin", dir.display().to_string())]);
    let spec = RunSpec {
        exe,
        args: m.expand_args(&builtin, &m.values(&BTreeMap::new())),
        cwd: run.clone(),
        timeout: Duration::from_secs(m.timeout_s.into()),
        env: vec![("PYTHONUNBUFFERED".into(), "1".into())],
    };
    let mut lines = Vec::new();
    let ended = Supervisor::new()
        .run(&spec, &AtomicBool::new(false), |s, l| lines.push((s, l.to_string())))
        .unwrap();
    assert_eq!(ended, Ended::Exited(Some(0)), "{lines:?}");
    assert_eq!(lines, [(Stream::Stdout, "Page ready".to_string())]);
    assert!(run.join(m.page.as_deref().unwrap()).is_file());
    let _ = std::fs::remove_dir_all(&run);
}

enum Got {
    Message(FromPlugin),
    Exit(Option<i32>),
}

/// The next message from the service (other lines are skipped), within 10 s.
fn next(rx: &Receiver<Got>) -> FromPlugin {
    let until = Instant::now() + Duration::from_secs(10);
    match rx.recv_timeout(until.saturating_duration_since(Instant::now())).expect("an answer in time") {
        Got::Message(m) => m,
        Got::Exit(code) => panic!("the service exited ({code:?})"),
    }
}

fn vehicle(lat: f64) -> Value {
    json!({ "sysid": 1, "connected": true, "hasPosition": true, "lat": lat, "lon": -87.6086, "modeName": "AUTO" })
}

fn the_service_follows_the_vehicle_and_sends_rtl_for_its_page(lang: &str) {
    let Some((dir, m, exe)) = load(lang) else { return };
    let spec = RunSpec {
        exe,
        args: m.service_args(&dir.display().to_string(), &BTreeMap::new()).expect("it has a service"),
        cwd: dir.clone(),
        timeout: Duration::ZERO,
        env: vec![("PYTHONUNBUFFERED".into(), "1".into())],
    };
    let (tx, rx) = mpsc::channel();
    let tx2 = tx.clone();
    let sup = Supervisor::new();
    let svc = sup
        .start_service(
            &spec,
            move |stream, line| match (stream, service::parse(&line)) {
                (Stream::Stdout, Line::Message(m)) => drop(tx.send(Got::Message(m))),
                (Stream::Stdout, Line::Bad(why)) => panic!("not a message MCS knows: {why}"),
                (_, other) => eprintln!("{other:?}"),
            },
            move |code| drop(tx2.send(Got::Exit(code))),
        )
        .expect("the service starts");

    let params: BTreeMap<_, _> = m.values(&BTreeMap::new());
    svc.send(&json!({ "type": "hello", "protocol": 1, "plugin": m.id, "granted": ["telemetry", "map", "command"], "params": params }));
    assert_eq!(
        next(&rx),
        FromPlugin::Subscribe {
            topics: vec![Topic::Telemetry],
            hz: Some(2.0)
        }
    );
    assert_eq!(
        next(&rx),
        FromPlugin::Status {
            text: "Waiting for a vehicle".into()
        }
    );

    // The first position: the Base marker goes there.
    svc.set_latest(Topic::Telemetry, &json!({ "type": "telemetry", "vehicles": [vehicle(41.8594)] }));
    assert_eq!(
        next(&rx),
        FromPlugin::Marker {
            id: "base".into(),
            lat: 41.8594,
            lon: -87.6086,
            label: "Base".into(),
            draggable: true
        }
    );
    assert_eq!(
        next(&rx),
        FromPlugin::Status {
            text: "AUTO, 0 m from base".into()
        }
    );
    assert!(matches!(next(&rx), FromPlugin::Page { data } if data["distanceM"] == 0.0));

    // 0.001° north (111 m): the track is drawn.
    svc.set_latest(Topic::Telemetry, &json!({ "type": "telemetry", "vehicles": [vehicle(41.8604)] }));
    let FromPlugin::Overlay { id, geojson: Some(g) } = next(&rx) else {
        panic!("the track")
    };
    assert_eq!((id.as_str(), g["geometry"]["coordinates"].as_array().unwrap().len()), ("track", 2));
    assert_eq!(
        next(&rx),
        FromPlugin::Status {
            text: "AUTO, 111 m from base".into()
        }
    );
    next(&rx); // its page's copy

    // The page's RTL button, through the service.
    svc.send(&json!({ "type": "page", "data": { "action": "rtl" } }));
    let FromPlugin::Command { command } = next(&rx) else { panic!("a command") };
    assert_eq!(Value::Object(command), json!({ "id": "rtl", "sysid": 1, "kind": "rtl" }));
    svc.send(&json!({ "type": "commandResult", "id": "rtl", "what": "change mode to RTL", "ok": true, "detail": "accepted", "mission": null }));
    assert!(matches!(next(&rx), FromPlugin::Log { text, .. } if text == "change mode to RTL: accepted"));
    assert!(matches!(next(&rx), FromPlugin::Page { data } if data["result"] == "change mode to RTL: accepted"));

    svc.stop();
    let until = Instant::now() + Duration::from_secs(5);
    loop {
        match rx.recv_timeout(until.saturating_duration_since(Instant::now())).expect("it exits on stop") {
            Got::Exit(code) => break assert_eq!(code, Some(0), "it exits by itself on stop"),
            Got::Message(_) => {}
        }
    }
}

#[test]
fn node_example_run() {
    a_run_puts_its_page_in_the_run_folder("node");
}

#[test]
fn node_example_service() {
    the_service_follows_the_vehicle_and_sends_rtl_for_its_page("node");
}

#[test]
fn python_example_run() {
    a_run_puts_its_page_in_the_run_folder("python");
}

#[test]
fn python_example_service() {
    the_service_follows_the_vehicle_and_sends_rtl_for_its_page("python");
}
