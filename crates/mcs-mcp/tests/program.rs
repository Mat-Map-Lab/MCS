//! The program as an assistant starts it: a mission made in a file, and one open in an MCS (a plan and
//! its endpoint here, on 127.0.0.1).

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use mcs_mcp::live::Server;
use mcs_mcp::ops::Ground;
use mcs_planner::plan::Plan;
use serde_json::{Value, json};

struct Assistant {
    child: Child,
    to: ChildStdin,
    from: BufReader<ChildStdout>,
}

impl Assistant {
    fn start(door: &Path) -> Self {
        Self::start_with(door, &std::env::temp_dir())
    }

    fn start_with(door: &Path, temp: &Path) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_mcs-mcp"))
            .env("MCS_MCP_FILE", door)
            .envs(["TMPDIR", "TEMP", "TMP"].map(|name| (name, temp)))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let (to, from) = (child.stdin.take().unwrap(), BufReader::new(child.stdout.take().unwrap()));
        Self { child, to, from }
    }

    fn call(&mut self, tool: &str, args: Value) -> Result<Value, String> {
        let m = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": tool, "arguments": args } });
        writeln!(self.to, "{m}").unwrap();
        let mut line = String::new();
        self.from.read_line(&mut line).unwrap();
        let r = &serde_json::from_str::<Value>(&line).unwrap()["result"];
        let text = r["content"][0]["text"].as_str().unwrap().to_string();
        if r["isError"] == true {
            Err(text)
        } else {
            Ok(serde_json::from_str(&text).unwrap())
        }
    }
}

impl Drop for Assistant {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("mcs-mcp-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn a_mission_in_a_file() {
    let dir = folder("file");
    let (file, copy) = (dir.join("a.mission"), dir.join("a.waypoints"));
    let mut a = Assistant::start(&dir.join("none.json"));
    a.call("create_mission", json!({ "path": file, "name": "Test" })).unwrap();
    assert!(a.call("create_mission", json!({ "path": file })).unwrap_err().contains("exists"));
    let on = |more: Value| {
        let mut args = json!({ "mission": file, "vehicle": "copter" });
        args.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        args
    };
    assert!(a.call("get_mission", json!({ "mission": file })).unwrap_err().contains("vehicle"));
    a.call("set_home", on(json!({ "lat": 41.0, "lon": -87.0, "altMsl": 180 }))).unwrap();
    let items = json!([{ "command": "TAKEOFF", "alt": 30 }, { "command": "WAYPOINT", "lat": 41.01, "lon": -87, "alt": 40, "fields": { "hold": 5 } }]);
    let old = a.call("add_items", on(json!({ "items": items }))).unwrap()["revision"].clone();
    let m = a.call("get_mission", on(json!({}))).unwrap();
    assert_eq!((&m["name"], &m["mission"]["count"], &m["revision"]), (&json!("Test"), &json!(2), &old));
    assert_eq!(m["mission"]["rows"][1]["fields"]["hold"], 5.0);
    a.call("update_items", on(json!({ "revision": old, "changes": [{ "row": 2, "alt": 55 }] })))
        .unwrap();
    assert!(
        a.call("delete_items", on(json!({ "revision": old, "rows": [2] })))
            .unwrap_err()
            .contains("changed")
    );
    assert_eq!(a.call("check_mission", on(json!({}))).unwrap()["found"], json!([]));

    a.call("convert_mission", json!({ "from": file, "to": copy })).unwrap();
    assert!(
        a.call("convert_mission", json!({ "from": file, "to": copy }))
            .unwrap_err()
            .contains("overwrite")
    );
    let (read, _) = mcs_mission::convert::read_text(&std::fs::read_to_string(&copy).unwrap()).unwrap();
    assert_eq!((read.mission.len(), read.mission[1].item.z), (2, 55.0));
    assert!(
        a.call("get_mission", json!({ "mission": "a.mission", "vehicle": "copter" }))
            .unwrap_err()
            .contains("full path")
    );
    let far = a.call("get_mission", on(json!({ "from": u64::MAX }))).unwrap();
    assert_eq!((&far["mission"]["rows"], far["mission"].get("nextFrom")), (&json!([]), None));
    assert!(a.call("get_mission", json!({ "mission": "live" })).unwrap_err().contains("AI assistants"));
    std::fs::remove_dir_all(dir).unwrap();
}

/// Two assistants change one file from the same revision, over and over: each time only one can. They
/// were started differently, each with a temporary folder of its own.
#[test]
fn two_assistants_on_one_file() {
    let dir = folder("two");
    let file = dir.join("a.mission");
    let mut both = ["t1", "t2"].map(|t| {
        let temp = dir.join(t);
        std::fs::create_dir_all(&temp).unwrap();
        Assistant::start_with(&dir.join("none.json"), &temp)
    });
    let mut revision = both[0].call("create_mission", json!({ "path": file })).unwrap()["revision"].clone();
    for round in 1..=20 {
        let items = json!([{ "command": "TAKEOFF", "alt": 30 }]);
        let args = json!({ "mission": file, "vehicle": "copter", "revision": revision, "items": items });
        let done = std::thread::scope(|s| {
            let calls = both.each_mut().map(|a| s.spawn(|| a.call("add_items", args.clone())));
            calls.map(|c| c.join().unwrap())
        });
        let saved: Vec<&Value> = done.iter().flatten().collect();
        assert_eq!(saved.len(), 1, "round {round}: {done:?}");
        revision = saved[0]["revision"].clone();
        let m = both[0].call("get_mission", json!({ "mission": file, "vehicle": "copter" })).unwrap();
        assert_eq!(m["mission"]["count"], round);
    }
    drop(both);
    let left = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name());
    assert_eq!(
        left.filter(|n| n != "t1" && n != "t2").collect::<Vec<_>>(),
        ["a.mission"],
        "nothing is left beside it"
    );
    std::fs::remove_dir_all(dir).unwrap();
}

/// What a format can't hold is said, and not counted as written.
#[test]
fn what_a_conversion_loses() {
    let dir = folder("lost");
    let file = dir.join("a.mission");
    let mut a = Assistant::start(&dir.join("none.json"));
    a.call("create_mission", json!({ "path": file })).unwrap();
    let on = json!({ "mission": file, "vehicle": "copter" });
    let with = |key: &str, v: Value| {
        let mut args = on.clone();
        args[key] = v;
        args
    };
    let items = json!([{ "command": "TAKEOFF", "alt": 30 }, { "command": "WAYPOINT", "lat": 41, "lon": -87, "alt": 40, "fields": { "hold": 5 } }]);
    a.call("add_items", with("items", items)).unwrap();
    a.call("add_fence", with("shape", json!({ "returnPoint": [41, -87] }))).unwrap();
    let mut convert = |to: &str| {
        a.call("convert_mission", json!({ "from": file, "to": dir.join(to), "vehicle": "copter" }))
            .unwrap()
    };
    let kml = convert("a.kml");
    assert_eq!(kml["items"], json!({ "mission": 1, "fence": 1, "rally": 0 }));
    assert!(kml["lost"].to_string().contains("Altitudes") && kml["lost"].to_string().contains("without a position"));
    let plan = convert("a.plan");
    assert_eq!(plan["items"], json!({ "mission": 2, "fence": 0, "rally": 0 }));
    drop(a);
    std::fs::remove_dir_all(dir).unwrap();
}

/// A file a newer MCS wrote is read, never changed; a copy is.
#[test]
fn a_newer_file_is_never_written_over() {
    let dir = folder("newer");
    let (file, copy) = (dir.join("a.mission"), dir.join("copy.mission"));
    let mut a = Assistant::start(&dir.join("none.json"));
    a.call("create_mission", json!({ "path": file })).unwrap();
    let newer = std::fs::read_to_string(&file).unwrap().replacen('{', "{\"weather\":{\"wind\":5},", 1);
    std::fs::write(&file, &newer).unwrap();
    let read = a.call("get_mission", json!({ "mission": file, "vehicle": "copter" })).unwrap();
    assert!(read["warning"].to_string().contains("weather"), "{read}");
    let items = json!([{ "command": "WAYPOINT", "lat": 41, "lon": -87, "alt": 40 }]);
    let add = |to: &Path| json!({ "mission": to, "vehicle": "copter", "items": items });
    assert!(a.call("add_items", add(&file)).unwrap_err().contains("convert_mission"));
    let over = json!({ "from": file, "to": file, "overwrite": true });
    assert!(a.call("convert_mission", over).unwrap_err().contains("another name"));
    let made = a.call("convert_mission", json!({ "from": file, "to": copy })).unwrap();
    assert!(made["lost"].to_string().contains("weather"), "{made}");
    a.call("add_items", add(&copy)).unwrap();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), newer);
    // Nor with a byte order mark before it, or a byte that isn't text in it.
    let marked = format!("\u{feff}{newer}").into_bytes();
    let bad = [newer.trim_end().trim_end_matches('}').as_bytes(), b",\"by\":\"\xff\"}"].concat();
    for odd in [marked, bad] {
        std::fs::write(&file, &odd).unwrap();
        let over = json!({ "from": copy, "to": file, "overwrite": true });
        assert!(a.call("convert_mission", over).unwrap_err().contains("another name"));
        assert_eq!(std::fs::read(&file).unwrap(), odd);
    }
    drop(a);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn the_mission_open_in_mcs() {
    let dir = folder("live");
    let door = dir.join("mcp.json");
    let woken = Arc::new(AtomicUsize::new(0));
    let w = woken.clone();
    let server = Server::start(door.clone(), move || {
        w.fetch_add(1, Ordering::SeqCst);
    })
    .unwrap();
    let mut plan = Plan::default();
    plan.set_home(41.0, -87.0, Some(180.0), None);
    let done = Arc::new(AtomicBool::new(false));

    let (d, at, copy) = (done.clone(), door.clone(), dir.join("copy.mission"));
    let assistant = std::thread::spawn(move || {
        struct Done(Arc<AtomicBool>);
        impl Drop for Done {
            fn drop(&mut self) {
                self.0.store(true, Ordering::SeqCst);
            }
        }
        let _done = Done(d);
        let mut a = Assistant::start(&at);
        let live = |more: Value| {
            let mut args = json!({ "mission": "live" });
            args.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            args
        };
        let wp = json!({ "command": "WAYPOINT", "lat": 41.01, "lon": -87, "alt": 40 });
        let r = a.call("add_items", live(json!({ "items": [wp, wp] }))).unwrap();
        a.call("delete_items", live(json!({ "rows": [2], "revision": r["revision"] }))).unwrap();
        a.call("undo", live(json!({}))).unwrap();
        a.call("convert_mission", json!({ "from": "live", "to": copy })).unwrap();
        // Read from the file, with the secret changed: no answer at all.
        let mut wrong: Value = serde_json::from_str(&std::fs::read_to_string(&at).unwrap()).unwrap();
        wrong["secret"] = json!("0".repeat(64));
        std::fs::write(at.with_file_name("wrong.json"), wrong.to_string()).unwrap();
        let mut stranger = Assistant::start(&at.with_file_name("wrong.json"));
        assert!(stranger.call("get_mission", live(json!({}))).is_err());
        a.call("get_mission", live(json!({}))).unwrap()["mission"]["count"].clone()
    });
    let mut said = Vec::new();
    while !done.load(Ordering::SeqCst) {
        said.extend(server.serve(&mut plan, |_| Ground::Unknown));
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(assistant.join().unwrap(), 2);
    assert_eq!(said, ["MCP: Add 2 commands", "MCP: Delete items", "MCP: Delete items: undone"]);
    assert!(woken.load(Ordering::SeqCst) >= 4);
    assert!(plan.path.is_none() && plan.rows().len() == 2);
    let copy = mcs_mission::missionfile::parse(&std::fs::read_to_string(dir.join("copy.mission")).unwrap()).unwrap();
    assert_eq!(copy, plan.file());
    drop(server);
    assert!(!door.exists());
    std::fs::remove_dir_all(dir).unwrap();
}
