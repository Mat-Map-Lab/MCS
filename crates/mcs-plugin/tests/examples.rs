//! The example plugins in `examples/plugins/` (the plugin author kit), run for real through the
//! same supervisor and protocol as in MCS: their manifests read, the interpreter found the way MCS
//! finds it, a run writes its result, and the service answers MCS's messages. An example whose
//! interpreter isn't installed on this PC (`node`, `python`) is skipped, and says so.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use mcs_plugin::manifest::{self, PluginManifest, PluginUi};
use mcs_plugin::run::{Ended, RunSpec, Stream, Supervisor};
use mcs_plugin::service::{self, FromPlugin, Line, Topic};
use mcs_plugin::view::{self, Cell, Item, View};
use serde_json::{Value, json};

/// How long an example may take to answer or end. Far more than it needs: the first start of Python or
/// Node on a GitHub PC takes 2 s mostly, but over 10 s now and then. Only one that hangs waits it out.
const PATIENCE: Duration = Duration::from_secs(60);

fn example(which: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/plugins").join(which)
}

/// Its manifest and program, or None (skipped) when its interpreter isn't installed here.
fn load(which: &str) -> Option<(PathBuf, PluginManifest, PathBuf)> {
    // Not canonicalize(): on Windows that gives a `\\?\` path, where `/` in `{plugin}/main.py` is
    // not a separator (python can't open it). MCS passes plain paths, as absolute() does.
    let dir = std::path::absolute(example(which)).expect("the example is in the repo");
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

fn a_run_lists_the_missions_legs(lang: &str) {
    let Some((dir, m, exe)) = load(&format!("{lang}/breadcrumbs")) else { return };
    let run = tmp(&format!("run-{lang}"));
    let mission = run.join("mission.waypoints");
    // Home, a takeoff without a position, two points 0.001 degrees (111 m) apart, a speed change.
    let item = |n: u8, command: u16, lat: f64| format!("{n}\t0\t3\t{command}\t0\t0\t0\t0\t{lat}\t{}\t50\t1", if lat == 0.0 { 0.0 } else { -87.6 });
    let lines = [item(0, 16, 41.0), item(1, 22, 0.0), item(2, 16, 41.001), item(3, 178, 0.0), item(4, 16, 41.002)];
    std::fs::write(&mission, format!("QGC WPL 110\n{}\n", lines.join("\n"))).unwrap();
    let builtin = BTreeMap::from([
        ("mission", mission.display().to_string()),
        ("run", run.display().to_string()),
        ("plugin", dir.display().to_string()),
    ]);
    let spec = RunSpec {
        exe,
        args: m.expand_args(&builtin, &m.values(&BTreeMap::new())),
        cwd: run.clone(),
        // Not the manifest's: that is for a user's PC.
        timeout: PATIENCE,
        env: vec![("PYTHONUNBUFFERED".into(), "1".into())],
    };
    let mut lines = Vec::new();
    let ended = Supervisor::new()
        .run(&spec, &AtomicBool::new(false), |s, l| lines.push((s, l.to_string())))
        .unwrap();
    assert_eq!(ended, Ended::Exited(Some(0)), "{lines:?}");
    assert_eq!(lines, [(Stream::Stdout, "2 legs".to_string())]);
    let text = std::fs::read_to_string(run.join(m.result.as_deref().unwrap())).unwrap();
    let result = view::read_result(&text).unwrap();
    assert!(
        matches!(result.items[0], Item::Value { value: Some(v), .. } if (v - 222.4).abs() < 0.1),
        "{text}"
    );
    assert!(
        matches!(&result.items[1], Item::Table { rows, .. } if rows.len() == 2 && rows[1][0] == Cell::Text("2 to 4".into())),
        "{text}"
    );
    let _ = std::fs::remove_dir_all(&run);
}

enum Got {
    Message(FromPlugin),
    Exit(Option<i32>),
}

/// The next message from the service (other lines are skipped), within [`PATIENCE`].
fn next(rx: &Receiver<Got>) -> FromPlugin {
    match rx.recv_timeout(PATIENCE).expect("an answer in time") {
        Got::Message(m) => m,
        Got::Exit(code) => panic!("the service exited ({code:?})"),
    }
}

fn vehicle(lat: f64) -> Value {
    json!({ "sysid": 1, "connected": true, "hasPosition": true, "lat": lat, "lon": -87.6086, "modeName": "AUTO" })
}

/// The next message, which has to be a view MCS takes.
fn next_view(rx: &Receiver<Got>) -> View {
    match next(rx) {
        FromPlugin::View { view } => view::read(view).expect("a good view"),
        other => panic!("not a view: {other:?}"),
    }
}

fn the_service_follows_the_vehicle_and_sends_rtl_from_its_panel(lang: &str) {
    let Some((dir, m, exe)) = load(&format!("{lang}/breadcrumbs")) else { return };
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
    svc.send(&json!({ "type": "hello", "protocol": 2, "plugin": m.id, "granted": ["telemetry", "map", "command"], "params": params }));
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
    assert!(next_view(&rx).items.iter().any(|i| matches!(i, Item::Button { enabled: false, .. })));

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
    assert!(matches!(next_view(&rx).items[1], Item::Value { value: Some(0.0), .. }));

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
    let revision = next_view(&rx).revision;

    // The panel's RTL button.
    svc.send(&json!({ "type": "uiAction", "id": "rtl", "revision": revision }));
    let FromPlugin::Command { command } = next(&rx) else { panic!("a command") };
    assert_eq!(Value::Object(command), json!({ "id": "rtl", "sysid": 1, "kind": "rtl" }));
    svc.send(&json!({ "type": "commandResult", "id": "rtl", "what": "change mode to RTL", "ok": true, "detail": "accepted", "mission": null }));
    assert!(matches!(next(&rx), FromPlugin::Log { text, .. } if text == "change mode to RTL: accepted"));
    assert!(matches!(&next_view(&rx).items[3], Item::Text { text, .. } if text == "change mode to RTL: accepted"));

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
    a_run_lists_the_missions_legs("node");
}

#[test]
fn node_example_service() {
    the_service_follows_the_vehicle_and_sends_rtl_from_its_panel("node");
}

#[test]
fn python_example_run() {
    a_run_lists_the_missions_legs("python");
}

#[test]
fn python_example_service() {
    the_service_follows_the_vehicle_and_sends_rtl_from_its_panel("python");
}

/// (The window one isn't started: it needs a screen.)
#[test]
fn the_other_examples_say_how_they_are_seen() {
    let read = |which: &str| manifest::read(&example(which)).unwrap();
    assert_eq!(read("python/own-window").ui, Some(PluginUi::Window {}));
    let m = read("node/browser-page");
    let Some(PluginUi::Browser { page: Some(page) }) = m.ui else {
        panic!("a page")
    };
    assert!(example("node/browser-page").join(page).is_file());
    let helper = |which: &str| std::fs::read_to_string(example(which)).unwrap();
    assert_eq!(helper("node/breadcrumbs/mcs-plugin.mjs"), helper("node/browser-page/mcs-plugin.mjs"));
    assert_eq!(helper("python/breadcrumbs/mcs_plugin.py"), helper("python/own-window/mcs_plugin.py"));
}
