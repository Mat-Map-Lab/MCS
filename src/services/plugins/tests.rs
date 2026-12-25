//! Plugins as real programs without needing any: this test program starts itself again as the
//! plugin, doing only the test named in the manifest's arguments (`act_as_…`).

use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use mcs_logic::runner::{Logic, LogicEvent, LogicOptions};
use mcs_plugin::manifest::PluginPermission;
use mcs_util::sync::lock;
use mcs_vehicle::hub::Hub;
use mcs_vehicle::mavlink::dialects::ardupilotmega::{self as apm, MavCmd, MavMessage, MavModeFlag};
use mcs_vehicle::mavlink::{MavConnection, MavHeader};
use mcs_vehicle::mission::{Mission, MissionItem};
use serde_json::{Value, json};

use super::command;
use super::drawings::Drawings;
use super::host::{Host, Outside};
use super::{run, service};
use crate::services::Planned;

#[path = "../../../crates/mcs-vehicle/tests/common/mod.rs"]
mod common;

fn heartbeat(armed: bool) -> MavMessage {
    let base_mode = if armed {
        MavModeFlag::MAV_MODE_FLAG_CUSTOM_MODE_ENABLED | MavModeFlag::MAV_MODE_FLAG_SAFETY_ARMED
    } else {
        MavModeFlag::MAV_MODE_FLAG_CUSTOM_MODE_ENABLED
    };
    MavMessage::HEARTBEAT(apm::HEARTBEAT_DATA {
        base_mode,
        mavtype: apm::MavType::MAV_TYPE_FIXED_WING,
        autopilot: apm::MavAutopilot::MAV_AUTOPILOT_ARDUPILOTMEGA,
        mavlink_version: 3,
        ..Default::default()
    })
}

fn is_plugin(run: bool) -> bool {
    std::env::var_os(if run { "MCS_PLUGIN_RUN" } else { "MCS_PLUGIN_SERVICE" }).is_some()
}

fn print(v: impl std::fmt::Display) {
    // Not `println!`, which tests capture.
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{v}").and_then(|()| out.flush());
}

/// Asks for everything on `hello`, and writes down what it gets.
#[test]
fn act_as_service() {
    if !is_plugin(false) {
        return;
    }
    print("");
    let mut heard = std::fs::File::create(HEARD).unwrap();
    for line in std::io::stdin().lock().lines().map_while(Result::ok) {
        writeln!(heard, "{line}").unwrap();
        let msg: Value = serde_json::from_str(&line).unwrap_or_default();
        match msg["type"].as_str().unwrap_or_default() {
            "hello" => {
                print(json!({ "type": "subscribe", "topics": ["telemetry", "mission"], "hz": 10 }));
                print(json!({ "type": "marker", "id": "gcs", "lat": 41.8, "lon": -87.6, "label": "GCS", "draggable": true }));
                print(json!({ "type": "marker", "id": "bad", "lat": 91, "lon": 0 }));
                for id in 0..6 {
                    print(json!({ "type": "command", "id": id.to_string(), "kind": "rtl" }));
                }
                print(json!({ "type": "status", "text": "ready" }));
            }
            "stop" => return,
            _ => {}
        }
    }
}

/// Sends a view, one that is wrong, and what its pages say back to them.
#[test]
fn act_as_seen() {
    if is_plugin(true) {
        print("");
        let view = json!({ "items": [{ "type": "text", "text": "All clear" }] });
        std::fs::write(Path::new(&std::env::var_os("MCS_PLUGIN_RUN").unwrap()).join("out.json"), view.to_string()).unwrap();
        return;
    }
    if !is_plugin(false) {
        return;
    }
    print("");
    let mut heard = std::fs::File::create(HEARD).unwrap();
    for line in std::io::stdin().lock().lines().map_while(Result::ok) {
        writeln!(heard, "{line}").unwrap();
        let msg: Value = serde_json::from_str(&line).unwrap_or_default();
        match msg["type"].as_str().unwrap_or_default() {
            "hello" => {
                let button = json!({ "type": "button", "id": "rtl", "label": "Return" });
                print(json!({ "type": "view", "view": { "revision": 7, "items": [button] } }));
                print(json!({ "type": "view", "view": { "items": [button, button] } }));
            }
            "page" => print(json!({ "type": "page", "data": msg["data"] })),
            "stop" => return,
            _ => {}
        }
    }
}

/// Never reads, never stops talking, never leaves.
#[test]
fn act_as_flood() {
    if !is_plugin(false) && !is_plugin(true) {
        return;
    }
    print("");
    let until = Instant::now() + Duration::from_secs(60);
    while Instant::now() < until {
        print(json!({ "type": "status", "text": "again" }));
    }
}

/// In the plugin's folder, where its service runs.
const HEARD: &str = "heard.txt";

struct Bench {
    host: Arc<Host>,
    home: PathBuf,
    events: Receiver<LogicEvent>,
}

impl Drop for Bench {
    fn drop(&mut self) {
        self.host.stop();
        let _ = std::fs::remove_dir_all(&self.home);
    }
}

fn bench(name: &str) -> Bench {
    bench_with(name, json!({}))
}

/// `more`: of its manifest.
fn bench_with(name: &str, more: Value) -> Bench {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let home = std::env::temp_dir().join(format!("mcs-native-{name}-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    let dir = home.join("mine").join(name);
    std::fs::create_dir_all(&dir).unwrap();
    let mut manifest = json!({
        "protocol": 2, "id": name, "name": name,
        "exe": std::env::current_exe().unwrap(),
        "args": ["--exact", format!("services::plugins::tests::act_as_{name}"), "--nocapture"],
        "service": { "args": ["--exact", format!("services::plugins::tests::act_as_{name}"), "--nocapture"] },
        "permissions": ["telemetry", "mission", "map", "command"],
    });
    if let (Some(m), Value::Object(more)) = (manifest.as_object_mut(), more) {
        m.extend(more);
    }
    std::fs::write(dir.join("mcs-plugin.json"), manifest.to_string()).unwrap();
    let hub = Arc::new(Hub::new(|_| {}));
    let (tx, events) = channel();
    let tx = Mutex::new(tx);
    let options = LogicOptions {
        store: None,
        mission_busy: Arc::default(),
    };
    let logic = Logic::start(hub.clone(), options, move |e| drop(lock(&tx).send(e)));
    let outside = Outside {
        hub,
        logic: Arc::new(logic),
        planned: Planned::default(),
        drawings: Arc::new(Drawings::default()),
        wake: Box::new(|| {}),
    };
    let host = Host::at(&home, outside);
    host.registry.add(&dir).unwrap();
    let h = host.clone();
    std::thread::spawn(move || service::pump(&h));
    Bench { host, home, events }
}

impl Bench {
    fn dir(&self) -> String {
        self.host.registry.list()[0].dir.clone()
    }

    fn grant(&self, all: &[PluginPermission]) {
        self.host.registry.set_granted(Path::new(&self.dir()), all.to_vec()).unwrap();
    }

    /// What the service got so far.
    fn heard(&self) -> Vec<Value> {
        let text = std::fs::read_to_string(Path::new(&self.dir()).join(HEARD)).unwrap_or_default();
        text.lines().filter_map(|l| serde_json::from_str(l).ok()).collect()
    }

    fn count(&self, kind: &str) -> usize {
        self.heard().iter().filter(|m| m["type"] == kind).count()
    }
}

fn wait(what: &str, mut f: impl FnMut() -> bool) {
    let until = Instant::now() + Duration::from_secs(15);
    while !f() {
        assert!(Instant::now() < until, "{what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn a_service_is_refused_what_it_was_not_granted() {
    let b = bench("service");
    service::start(&b.host, "service").unwrap();
    wait("its answers never came", || b.count("commandResult") == 6 && b.count("refused") >= 4);
    let heard = b.heard();
    assert_eq!((heard[0]["type"].as_str(), heard[0]["granted"].clone()), (Some("hello"), json!([])));
    // Telemetry, mission, and a marker twice.
    assert_eq!(b.count("refused"), 4, "{heard:?}");
    let commands = heard.iter().filter(|m| m["type"] == "commandResult");
    for c in commands {
        assert_eq!(c["ok"], false);
        assert!(c["detail"].as_str().unwrap().contains("isn't granted"), "{c}");
    }
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!((b.count("telemetry"), b.count("mission")), (0, 0));
    assert!(b.host.drawings.all().is_empty());

    service::stop(&b.host, "service");
    wait("it never stopped", || lock(&b.host.shown)["service"].state == service::State::Stopped);
}

#[test]
fn a_service_gets_what_it_was_granted_and_its_commands_ask_first() {
    use PluginPermission as P;
    let b = bench("service");
    b.grant(&[P::Telemetry, P::Mission, P::Map, P::Command]);
    let vehicle = common::fake_vehicle(common::listen(&b.host.hub));
    let header = MavHeader {
        system_id: 1,
        component_id: 1,
        sequence: 0,
    };
    let beat = || {
        let _ = vehicle.send(&header, &heartbeat(false));
    };
    wait("no vehicle", || {
        beat();
        !b.host.hub.vehicle_ids().is_empty()
    });
    service::start(&b.host, "service").unwrap();
    wait("nothing arrived", || {
        beat();
        b.count("telemetry") > 0 && b.count("mission") == 1 && b.count("commandResult") >= 2
    });
    let of = |heard: &[Value], kind: &str| heard.iter().filter(|m| m["type"] == kind).cloned().collect::<Vec<_>>();
    let heard = b.heard();
    assert_eq!(of(&heard, "telemetry")[0]["vehicles"][0]["sysid"], 1);
    assert_eq!(of(&heard, "mission")[0]["mission"], Value::Null, "nothing planned");
    assert_eq!(of(&heard, "refused")[0]["what"], "marker", "91 degrees north");

    // Four wait for the user, the others are refused at once.
    let refused = of(&heard, "commandResult");
    assert_eq!(refused.len(), 2);
    assert!(refused.iter().all(|c| c["detail"] == "4 commands are already waiting"), "{refused:?}");
    let asks: Vec<_> = b
        .events
        .try_iter()
        .filter_map(|e| if let LogicEvent::Ask(a) = e { Some(a.id) } else { None })
        .collect();
    assert_eq!(asks.len(), command::MAX_IN_FLIGHT);
    for id in asks {
        b.host.logic.answer(id, false);
    }
    wait("the user's no never came", || b.count("commandResult") == 6);
    assert!(of(&b.heard(), "commandResult")[2..].iter().all(|c| c["ok"] == false));
    assert_eq!(lock(&b.host.commands)["service"], 0);

    // The mission again when it changes; a dragged marker.
    b.host.planned.set(Mission {
        home: Some(MissionItem::home(41.8, -87.6, 180.0)),
        items: Vec::new(),
    });
    b.host.drawings.marker_moved("service", "gcs", 1.0, 2.0);
    wait("no change arrived", || b.count("mission") == 2 && b.count("markerMoved") == 1);

    // Stopped, its drawings go at once.
    service::stop(&b.host, "service");
    assert!(b.host.drawings.all().is_empty());
}

#[test]
fn a_flooding_service_that_never_listens_holds_nothing_up() {
    let b = bench("flood");
    service::start(&b.host, "flood").unwrap();
    wait("never heard", || lock(&b.host.shown)["flood"].status == "again");
    // What the window does each frame.
    let mut worst = Duration::ZERO;
    for _ in 0..200 {
        let from = Instant::now();
        let _ = (lock(&b.host.shown).clone(), b.host.listed(), b.host.drawings.all());
        worst = worst.max(from.elapsed());
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(worst < Duration::from_millis(200), "{worst:?}");
    let from = Instant::now();
    b.host.stop();
    assert!(from.elapsed() < Duration::from_secs(1), "closing took {:?}", from.elapsed());
    // It doesn't leave by itself: ended after its 2 s.
    wait("still there", || lock(&b.host.services).is_empty());
}

#[test]
fn a_flooding_run_is_canceled_and_keeps_its_last_lines() {
    let b = bench("flood");
    let now = || lock(&b.host.runs).get("flood").cloned().unwrap_or_default();
    run::start(&b.host, "flood").unwrap();
    wait("no output", || now().log.len() == run::LOG_LINES);
    run::cancel(&b.host, "flood");
    wait("not canceled", || !now().running);
    let r = now();
    assert_eq!((r.failed, r.status.as_str(), r.log.len()), (true, "Canceled", run::LOG_LINES));
    assert!(b.home.join("plugin-runs/flood/job.json").is_file());
}

/// "Send without asking" is for a disarmed vehicle, and never for arming.
#[test]
fn a_trusted_plugin_still_asks_to_arm_and_while_armed() {
    let b = bench("service");
    b.grant(&[PluginPermission::Command]);
    let dir = b.dir();
    b.host.registry.set_send_without_asking(Path::new(&dir), true).unwrap();
    let vehicle = common::fake_vehicle(common::listen(&b.host.hub));
    let header = MavHeader {
        system_id: 1,
        component_id: 1,
        sequence: 0,
    };
    let armed_is = |armed: bool| {
        wait("no vehicle", || {
            let _ = vehicle.send(&header, &heartbeat(armed));
            b.host.hub.vehicle_snapshot(1).is_some_and(|v| v.armed == armed)
        });
    };
    let send = |kind: &str| command::run(&b.host, "service", serde_json::from_value(json!({ "kind": kind })).unwrap(), |_| {});
    let asked = || b.events.try_iter().any(|e| matches!(e, LogicEvent::Ask(_)));
    armed_is(false);
    send("rtl");
    assert!(!asked());
    wait("it never reached the vehicle", || {
        matches!(vehicle.recv(), Ok((_, MavMessage::COMMAND_LONG(c)))
            if matches!(c.command, MavCmd::MAV_CMD_DO_SET_MODE | MavCmd::MAV_CMD_NAV_RETURN_TO_LAUNCH))
    });
    send("arm");
    assert!(asked());
    armed_is(true);
    send("rtl");
    assert!(asked());
    b.host.registry.set_send_without_asking_armed(Path::new(&dir), true).unwrap();
    send("rtl");
    assert!(!asked());
    assert!(serde_json::from_value::<command::Command>(json!({ "kind": "launch" })).is_err());
}

fn plugins(b: &Bench) -> super::Plugins {
    b.host.refresh(None);
    let host = Arc::new(std::sync::OnceLock::new());
    let _ = host.set(b.host.clone());
    super::Plugins {
        host,
        acts: None,
        drawings: b.host.drawings.clone(),
        selected: None,
        problem: None,
        picking: Default::default(),
        editor: super::Editor::default(),
        pending: std::collections::HashMap::new(),
        shown: None,
    }
}

#[test]
fn a_panel_shows_its_view_and_a_click_reaches_the_service() {
    let b = bench_with("seen", json!({ "ui": { "type": "panel" }, "result": "out.json" }));
    let mut p = plugins(&b);
    let copy = "plugins-test-panel";
    super::panel::PLUGIN.at(copy).set(&"seen".to_string());
    assert_eq!(super::panel::title(copy).as_deref(), Some("seen"));
    let mut hand = crate::draw::testing::Hand::new(700.0, 500.0);
    let mut panel = |ui: &mut eframe::egui::Ui| p.panel(ui, copy);
    hand.frame(Vec::new(), &mut panel);
    hand.frame(Vec::new(), &mut panel);
    assert!(hand.shows("Its service isn't running: press Start."));

    service::start(&b.host, "seen").unwrap();
    // The second view has an id twice: refused, and the first stays.
    wait("the wrong view was taken", || b.count("refused") == 1);
    hand.frame(Vec::new(), &mut panel);
    hand.frame(Vec::new(), &mut panel);
    hand.click("Return", eframe::egui::PointerButton::Primary, &mut panel);
    wait("the click never came", || b.count("uiAction") == 1);
    let action = b.heard().into_iter().find(|m| m["type"] == "uiAction").unwrap();
    assert_eq!(action, json!({ "type": "uiAction", "id": "rtl", "revision": 7 }));

    run::start(&b.host, "seen").unwrap();
    wait("no result", || !lock(&b.host.runs)["seen"].running);
    hand.frame(Vec::new(), &mut panel);
    hand.frame(Vec::new(), &mut panel);
    assert!(hand.shows("All clear") && hand.shows("Return"));

    service::stop(&b.host, "seen");
    assert!(lock(&b.host.views).is_empty(), "nothing to click on any more");
}

#[test]
fn a_page_in_the_browser_talks_to_its_service_only_while_it_runs() {
    use super::pages::{self, Which};
    use std::io::Read;
    let b = bench_with("seen", json!({ "ui": { "type": "browser", "page": "web/page.html" } }));
    let web = Path::new(&b.dir()).join("web");
    std::fs::create_dir_all(&web).unwrap();
    std::fs::write(web.join("page.html"), "hello from the page").unwrap();
    pages::open(&b.host, "seen", Which::Page, json!({ "scheme": "dark" })).unwrap();
    assert!(pages::open(&b.host, "seen", Which::Result, Value::Null).is_err(), "it has none");
    let url = lock(&b.host.to_open).remove(0);
    let (host, path) = url.strip_prefix("http://").unwrap().split_once('/').unwrap();
    let ask = |head: String, body: &str| {
        let mut c = std::net::TcpStream::connect(host).unwrap();
        c.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        write!(c, "{head}\r\nHost: {host}\r\n\r\n{body}").unwrap();
        c
    };
    let all = |mut c: std::net::TcpStream| {
        let mut text = String::new();
        c.read_to_string(&mut text).unwrap();
        text
    };
    assert!(all(ask(format!("GET /{path} HTTP/1.1"), "")).ends_with("hello from the page"));
    let secret = path.split('/').next().unwrap();
    let send = || {
        let head = format!("POST /{secret}/send HTTP/1.1\r\nOrigin: http://{host}\r\nContent-Type: application/json\r\nContent-Length: 2");
        all(ask(head, "42"))
    };
    let mut events = std::io::BufReader::new(ask(format!("GET /{secret}/events HTTP/1.1"), "")).lines();
    let mut next = || loop {
        let line = events.next().expect("still open").unwrap();
        if let Some(m) = line.strip_prefix("data: ") {
            break serde_json::from_str::<Value>(m).unwrap();
        }
    };
    let first = next();
    assert_eq!(
        (&first["type"], &first["running"], &first["theme"]["scheme"]),
        (&json!("init"), &json!(true), &json!("dark"))
    );
    wait("not told of the page", || b.count("pageOpened") == 1);
    // Its manifest says browser: views are refused.
    wait("a view was taken", || b.count("refused") == 2);
    assert!(send().starts_with("HTTP/1.1 200"));
    assert_eq!(next(), json!({ "type": "service", "data": 42 }));

    service::stop(&b.host, "seen");
    wait("it never stopped", || lock(&b.host.services).is_empty());
    assert_eq!(next()["running"], false);
    assert!(send().starts_with("HTTP/1.1 409"));
    b.host.close_in(&b.dir());
    assert!(lock(&b.host.pages).is_empty());
}
