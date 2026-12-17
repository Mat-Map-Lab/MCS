//! The web endpoint over real sockets (127.0.0.1 only), with a fake app behind it: pairing,
//! what Monitor and Control may run, the browser's files, events, disconnecting, allowed addresses.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use mcs_vehicle::relay::{RelayAccess, RelayConfig, RelayEndpoint, RelayTransport};
use serde_json::{Value, json};

use super::{Host, Remote};

#[derive(Default)]
struct FakeHost {
    /// What happened, in order, for checking what Disconnect waits for: a command with
    /// `"hold": true`, and watching "slow", stay in their hand-off until `release` is sent to.
    order: Mutex<Vec<String>>,
    release: Mutex<Option<std::sync::mpsc::Receiver<()>>>,
    invoked: Mutex<Vec<(String, Value)>>,
    watched: Mutex<Vec<(String, Vec<String>)>>,
    notices: Mutex<Vec<String>>,
}

impl FakeHost {
    /// "<what> start", then wait for the test's release, then "<what> end".
    fn held(&self, what: &str) {
        self.order.lock().unwrap().push(format!("{what} start"));
        let release = self.release.lock().unwrap().take().expect("a release channel");
        release.recv_timeout(Duration::from_secs(10)).expect("released");
        self.order.lock().unwrap().push(format!("{what} end"));
    }

    fn saw(&self, what: &str) -> bool {
        self.order.lock().unwrap().iter().any(|e| e == what)
    }
}

/// Wait (up to 10 s) for `f`.
fn wait_for(mut f: impl FnMut() -> bool) {
    let since = std::time::Instant::now();
    while !f() {
        assert!(since.elapsed() < Duration::from_secs(10), "waited too long");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Disconnect browser `id` on a thread of its own, once something is held in its hand-off:
/// checks that Disconnect, started, doesn't return while the hand-off is held, then releases it.
fn disconnect_during_hand_off(web: &Arc<Served>, id: u64, release: std::sync::mpsc::Sender<()>) {
    wait_for(|| web.host.saw("hand-off start"));
    let kicking = {
        let web = web.clone();
        std::thread::spawn(move || {
            web.host.order.lock().unwrap().push("disconnect start".into());
            web.remote.kick("web", id).unwrap();
            web.host.order.lock().unwrap().push("disconnected".into());
        })
    };
    wait_for(|| web.host.saw("disconnect start"));
    std::thread::sleep(Duration::from_millis(200));
    assert!(!web.host.saw("disconnected"), "Disconnect returned during a hand-off");
    release.send(()).unwrap();
    kicking.join().unwrap();
    assert_eq!(
        *web.host.order.lock().unwrap(),
        ["hand-off start", "disconnect start", "hand-off end", "disconnected"]
    );
}

impl Host for FakeHost {
    fn invoke(&self, cmd: String, args: Value, reply: Box<dyn FnOnce(Result<Value, Value>) + Send>) {
        if args.get("hold") == Some(&Value::Bool(true)) {
            self.held("hand-off");
        }
        self.invoked.lock().unwrap().push((cmd.clone(), args.clone()));
        match cmd.as_str() {
            "fails" => reply(Err(json!("it failed"))),
            // A command reading the file it was given, as plan_load_file does.
            "plan_load_file" => reply(
                std::fs::read_to_string(args["path"].as_str().unwrap())
                    .map(Value::String)
                    .map_err(|e| json!(e.to_string())),
            ),
            "plan_save_file" => reply(
                std::fs::write(args["path"].as_str().unwrap(), "saved plan")
                    .map(|()| Value::Null)
                    .map_err(|e| json!(e.to_string())),
            ),
            _ => reply(Ok(json!({ "ran": cmd }))),
        }
    }
    fn asset(&self, path: &str) -> Option<(Vec<u8>, String)> {
        match path {
            "/index.html" => Some((
                b"<head><script type=\"module\" src=\"/assets/main.js\"></script></head>".to_vec(),
                "text/html".into(),
            )),
            "/assets/app.js" => Some((b"app".to_vec(), "text/javascript".into())),
            _ => None,
        }
    }
    fn tile(&self, path: &str) -> tauri::http::Response<Vec<u8>> {
        tauri::http::Response::builder().status(200).body(format!("tile {path}").into_bytes()).unwrap()
    }
    fn plugin_page(&self, path: &str) -> tauri::http::Response<Vec<u8>> {
        tauri::http::Response::builder()
            .status(200)
            .body(format!("plugin {path}").into_bytes())
            .unwrap()
    }
    fn watch_sources(&self, who: &str, ids: Vec<String>) {
        if ids.iter().any(|i| i == "slow") {
            self.held("hand-off");
        }
        self.watched.lock().unwrap().push((who.into(), ids));
    }
    fn notice(&self, _severity: u8, text: String) {
        self.notices.lock().unwrap().push(text);
    }
    /// MCS has heard WP_RADIUS (and no other parameter) and the mission (no fence).
    fn known(&self, cmd: &str, args: &Value) -> Option<Value> {
        match (cmd, args.get("name").and_then(Value::as_str), args.get("kind").and_then(Value::as_str)) {
            ("param_read", Some("WP_RADIUS"), _) => Some(json!(90.0)),
            ("mission_download", _, Some("mission")) => Some(json!({ "home": null, "items": [] })),
            _ => None,
        }
    }
}

/// A query value as a browser sends it (every byte outside the unreserved set escaped).
fn q(s: &str) -> String {
    s.bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}

fn endpoint(access: RelayAccess, allowed: &[&str]) -> RelayConfig {
    RelayConfig {
        enabled: true,
        endpoints: vec![RelayEndpoint {
            id: "web".into(),
            enabled: true,
            transport: RelayTransport::Web { port: 0, local_only: true },
            access,
            answer_reads: false,
            allowed_ips: allowed.iter().map(|s| s.to_string()).collect(),
        }],
    }
}

struct Served {
    remote: Remote,
    host: Arc<FakeHost>,
    port: u16,
}

impl Served {
    fn start(access: RelayAccess) -> Served {
        let remote = Remote::default();
        let host = Arc::new(FakeHost::default());
        remote.set_host(host.clone());
        let status = remote.configure(&endpoint(access, &[])).unwrap();
        assert!(status[0].running, "{:?}", status[0].error);
        Served {
            port: status[0].local_port.unwrap(),
            remote,
            host,
        }
    }

    fn code(&self) -> String {
        self.remote.status()[0].pairing_code.clone().unwrap()
    }

    /// A paired browser's cookie.
    fn pair(&self) -> String {
        let r = self.ask("POST", "/mcs/pair", &[PAGE], &json!({ "code": self.code() }).to_string());
        assert_eq!(r.status, 200, "{}", r.body);
        let cookie = r.header("set-cookie").expect("a session cookie");
        assert!(cookie.contains("HttpOnly") && cookie.contains("SameSite=Strict"), "{cookie}");
        cookie.split(';').next().unwrap().to_string()
    }

    fn ask(&self, method: &str, path: &str, headers: &[(&str, &str)], body: &str) -> Answer {
        ask(self.port, method, path, headers, body.as_bytes())
    }

    fn invoke(&self, cookie: &str, cmd: &str, args: Value) -> Answer {
        self.ask(
            "POST",
            "/mcs/invoke",
            &[PAGE, ("Cookie", cookie)],
            &json!({ "cmd": cmd, "args": args }).to_string(),
        )
    }
}

/// What the page's own requests carry.
const PAGE: (&str, &str) = ("X-MCS-Remote", "1");

struct Answer {
    status: u16,
    head: String,
    body: String,
}

impl Answer {
    fn header(&self, name: &str) -> Option<&str> {
        self.head
            .lines()
            .find_map(|l| l.split_once(':').filter(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, v)| v.trim()))
    }
    fn json(&self) -> Value {
        serde_json::from_str(&self.body).unwrap_or(Value::Null)
    }
}

fn ask(port: u16, method: &str, path: &str, headers: &[(&str, &str)], body: &[u8]) -> Answer {
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    let mut req = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\nContent-Length: {}\r\n",
        body.len()
    );
    for (n, v) in headers {
        req.push_str(&format!("{n}: {v}\r\n"));
    }
    req.push_str("\r\n");
    // A connection MCS closes at once (an address kept out) may refuse the writes: its answer,
    // none (status 0), is still read below.
    let _ = s.write_all(req.as_bytes()).and_then(|()| s.write_all(body));
    let mut out = Vec::new();
    let _ = s.read_to_end(&mut out);
    let text = String::from_utf8_lossy(&out).to_string();
    let (head, body) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
    let status = head.split_whitespace().nth(1).and_then(|s| s.parse().ok()).unwrap_or(0);
    Answer {
        status,
        head: head.to_string(),
        body: body.to_string(),
    }
}

#[test]
fn the_page_is_public_everything_else_needs_pairing() {
    let web = Served::start(RelayAccess::Control);
    // Not paired: the pairing page (the bridge script, asking for the code), never the app.
    let page = web.ask("GET", "/", &[], "");
    assert_eq!(page.status, 200);
    assert!(
        page.body.contains("data-mcs-pair") && page.body.contains("/mcs-remote.js") && !page.body.contains("main.js"),
        "{}",
        page.body
    );
    assert!(page.header("content-security-policy").unwrap().contains("default-src 'self'"));
    assert_eq!(
        web.ask("GET", "/assets/app.js", &[], "").body,
        "app",
        "the app's files are public (it is open source)"
    );
    assert_eq!(
        web.ask("GET", "/index.html", &[], "").header("location"),
        Some("/"),
        "the desktop page has no bridge"
    );
    assert_eq!(web.ask("GET", "/assets/../x", &[], "").status, 404);
    assert_eq!(web.invoke("mcs_session_0=nope", "link_status", json!({})).status, 401);
    assert_eq!(web.ask("GET", "/mcs/session", &[], "").status, 401);
    assert_eq!(web.ask("GET", "/mcstile/osm/1/0/0", &[], "").status, 401);
    assert_eq!(web.ask("GET", "/mcs/events", &[], "").status, 401);
    assert!(web.host.invoked.lock().unwrap().is_empty());
}

#[test]
fn pairing_needs_the_code_and_the_page_itself() {
    let web = Served::start(RelayAccess::Monitor);
    let code = web.code();
    assert_eq!(code.len(), 6);
    let wrong = if code == "000000" { "111111" } else { "000000" };
    let r = web.ask("POST", "/mcs/pair", &[PAGE], &json!({ "code": wrong }).to_string());
    assert_eq!(r.status, 403);
    assert!(r.json()["err"].as_str().unwrap().contains("GCS Relay"));
    // Another site's page: no X-MCS-Remote (it would need a preflight), or its own Origin.
    assert_eq!(web.ask("POST", "/mcs/pair", &[], &json!({ "code": code }).to_string()).status, 403);
    assert_eq!(
        web.ask(
            "POST",
            "/mcs/pair",
            &[PAGE, ("Origin", "http://evil.example")],
            &json!({ "code": code }).to_string()
        )
        .status,
        403
    );
    assert_eq!(
        web.ask(
            "POST",
            "/mcs/pair",
            &[PAGE, ("Sec-Fetch-Site", "cross-site")],
            &json!({ "code": code }).to_string()
        )
        .status,
        403
    );
    let cookie = web.pair();
    // Paired: the app's own page, with the bridge put before its script.
    let page = web.ask("GET", "/", &[("Cookie", &cookie)], "").body;
    let (bridge, app) = (page.find("/mcs-remote.js").expect("the bridge"), page.find("/assets/main.js").expect("the app"));
    assert!(bridge < app, "{page}");
    let session = web.ask("GET", "/mcs/session", &[("Cookie", &cookie)], "").json();
    assert_eq!(session["access"], "monitor");
    assert_eq!(web.remote.status()[0].clients.len(), 1);
    // A command from another site carrying the cookie (if a browser sent it) is still refused.
    assert_eq!(web.ask("POST", "/mcs/invoke", &[("Cookie", &cookie)], r#"{"cmd":"link_status"}"#).status, 403);
}

#[test]
fn wrong_codes_change_the_code() {
    let web = Served::start(RelayAccess::Monitor);
    let code = web.code();
    let wrong = if code == "000000" { "111111" } else { "000000" };
    let port = web.port;
    let tries: Vec<_> = (0..super::WRONG_CODES)
        .map(|_| std::thread::spawn(move || ask(port, "POST", "/mcs/pair", &[PAGE], json!({ "code": wrong }).to_string().as_bytes()).status))
        .collect();
    assert!(tries.into_iter().all(|t| t.join().unwrap() == 403));
    assert_ne!(web.code(), code);
    assert!(web.host.notices.lock().unwrap().iter().any(|n| n.contains("the code was changed")));
}

#[test]
fn monitor_watches_control_commands_and_the_pc_keeps_its_settings() {
    let web = Served::start(RelayAccess::Monitor);
    let cookie = web.pair();
    assert_eq!(web.invoke(&cookie, "link_status", json!({})).json(), json!({ "ok": { "ran": "link_status" } }));
    let refused = web.invoke(&cookie, "arm", json!({ "sysid": 1, "arm": true, "force": false }));
    assert_eq!(refused.status, 403);
    assert!(refused.json()["err"].as_str().unwrap().contains("only watch"));
    assert_eq!(web.remote.status()[0].clients[0].blocked, 1);

    // Full control, at once: the browser stays connected.
    web.remote.configure(&endpoint(RelayAccess::Control, &[])).unwrap();
    assert_eq!(
        web.invoke(&cookie, "arm", json!({ "sysid": 1, "arm": true, "force": false })).json(),
        json!({ "ok": { "ran": "arm" } })
    );
    assert_eq!(web.remote.status()[0].clients[0].to_vehicle, 1);
    assert_eq!(web.invoke(&cookie, "fails", json!({})).status, 403, "unknown commands are refused");
    for host_only in ["relay_configure", "set_data_dir", "plugin_add", "net_set_state"] {
        assert_eq!(web.invoke(&cookie, host_only, json!({})).status, 403, "{host_only}");
    }
    // About MCS's own window: answered, not run.
    assert_eq!(web.invoke(&cookie, "move_cursor_by", json!({ "dx": 5, "dy": 5 })).json(), json!({ "ok": null }));
    let ran: Vec<String> = web.host.invoked.lock().unwrap().iter().map(|(c, _)| c.clone()).collect();
    assert_eq!(ran, ["link_status", "arm"]);
}

/// As a Monitor relay endpoint: a watching browser's reads are answered from what MCS already
/// heard (the vehicle is never asked), and its graphs don't change the vehicle's message rates.
/// With control, they go to the vehicle.
#[test]
fn a_watching_browser_reads_what_mcs_knows() {
    let web = Served::start(RelayAccess::Monitor);
    let cookie = web.pair();
    assert_eq!(
        web.invoke(&cookie, "param_read", json!({ "sysid": 1, "name": "WP_RADIUS" })).json(),
        json!({ "ok": 90.0 })
    );
    let unknown = web.invoke(&cookie, "param_read", json!({ "sysid": 1, "name": "ARSPD_FBW_MIN" }));
    assert!(unknown.json()["err"].as_str().unwrap().contains("hasn't been read on the MCS PC"));
    assert_eq!(
        web.invoke(&cookie, "mission_download", json!({ "sysid": 1, "kind": "mission" })).json(),
        json!({ "ok": { "home": null, "items": [] } })
    );
    assert!(web.invoke(&cookie, "mission_download", json!({ "sysid": 1, "kind": "fence" })).json()["err"].is_string());
    let graph = json!({ "request": { "sysid": 1, "ids": ["roll"], "after": 0, "hz": 25 } });
    assert_eq!(web.invoke(&cookie, "graph_samples", graph.clone()).status, 200);
    {
        let ran = web.host.invoked.lock().unwrap();
        assert_eq!(ran.len(), 1, "only the graph ran: {ran:?}");
        assert_eq!(ran[0].1["request"]["hz"], Value::Null, "without its rate");
    }
    assert_eq!(web.remote.status()[0].clients[0].blocked, 0, "nothing refused");

    web.remote.configure(&endpoint(RelayAccess::Control, &[])).unwrap();
    assert_eq!(
        web.invoke(&cookie, "param_read", json!({ "sysid": 1, "name": "ARSPD_FBW_MIN" })).json(),
        json!({ "ok": { "ran": "param_read" } })
    );
    web.invoke(&cookie, "graph_samples", graph);
    assert_eq!(web.host.invoked.lock().unwrap()[2].1["request"]["hz"], 25, "with control, the rate is asked");
}

#[test]
fn a_browser_uses_only_its_own_files() {
    let web = Served::start(RelayAccess::Monitor);
    let cookie = web.pair();
    let outside = std::env::temp_dir().join("mcs-remote-outside.mission");
    let r = web.invoke(&cookie, "plan_load_file", json!({ "path": outside }));
    assert_eq!(r.status, 403);
    assert!(r.json()["err"].as_str().unwrap().contains("files it sent"));

    let up = ask(
        web.port,
        "POST",
        "/mcs/upload?name=..%5C..%5Cfield%201.mission",
        &[PAGE, ("Cookie", &cookie)],
        b"uploaded plan",
    );
    assert_eq!(up.status, 200, "{}", up.body);
    let path = up.json()["path"].as_str().unwrap().to_string();
    assert!(path.ends_with("field 1.mission"), "{path}");
    assert_eq!(
        web.invoke(&cookie, "plan_load_file", json!({ "path": path })).json(),
        json!({ "ok": "uploaded plan" })
    );

    let dir = web.ask("GET", "/mcs/session", &[("Cookie", &cookie)], "").json()["dir"]
        .as_str()
        .unwrap()
        .to_string();
    let save = std::path::Path::new(&dir).join("out.mission");
    assert_eq!(web.invoke(&cookie, "plan_save_file", json!({ "path": save, "plan": {} })).status, 200);
    let down = web.ask("GET", &format!("/mcs/download?path={}", q(save.to_str().unwrap())), &[("Cookie", &cookie)], "");
    assert_eq!((down.status, down.body.as_str()), (200, "saved plan"));
    assert!(down.header("content-disposition").unwrap().contains("out.mission"));
    let other = web.ask(
        "GET",
        &format!("/mcs/download?path={}", q(outside.to_str().unwrap())),
        &[("Cookie", &cookie)],
        "",
    );
    assert_eq!(other.status, 404);

    // Ended with the session: its folder goes.
    let id = web.remote.status()[0].clients[0].id;
    web.remote.kick("web", id).unwrap();
    assert!(!std::path::Path::new(&dir).exists());
}

#[test]
fn hud_sources_are_kept_per_browser() {
    let web = Served::start(RelayAccess::Monitor);
    let cookie = web.pair();
    assert_eq!(web.invoke(&cookie, "watch_sources", json!({ "ids": ["gps2"] })).json(), json!({ "ok": null }));
    let id = web.remote.status()[0].clients[0].id;
    assert_eq!(
        web.host.watched.lock().unwrap().as_slice(),
        [(format!("browser {id}"), vec!["gps2".to_string()])]
    );
    assert!(web.host.invoked.lock().unwrap().is_empty());
    web.remote.kick("web", id).unwrap();
    assert_eq!(
        web.host.watched.lock().unwrap().last().unwrap().1,
        Vec::<String>::new(),
        "its sources go with it"
    );
}

/// Read an event stream until `until` shows up (or the connection ends, or the read timeout).
fn read_until(s: &mut TcpStream, until: &str) -> String {
    read_to(s, until).0
}

/// What `read_until` reads, and whether the server closed the connection (false: it showed up,
/// or the read timed out with the connection still open).
fn read_to(s: &mut TcpStream, until: &str) -> (String, bool) {
    let mut seen = String::new();
    let mut buf = [0u8; 4096];
    while !seen.contains(until) {
        match s.read(&mut buf) {
            Ok(0) => return (seen, true),
            Ok(n) => seen.push_str(&String::from_utf8_lossy(&buf[..n])),
            Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => return (seen, false),
            Err(_) => return (seen, true), // reset by the server: closed too
        }
    }
    (seen, false)
}

#[test]
fn events_reach_the_browser_and_end_when_it_is_disconnected() {
    let web = Served::start(RelayAccess::Monitor);
    let cookie = web.pair();
    let mut s = TcpStream::connect(("127.0.0.1", web.port)).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    write!(s, "GET /mcs/events HTTP/1.1\r\nHost: x\r\nCookie: {cookie}\r\n\r\n").unwrap();
    let head = read_until(&mut s, "retry: 2000");
    assert!(head.starts_with("HTTP/1.1 200") && head.contains("text/event-stream"), "{head}");

    web.remote.broadcast("net-ask", &json!({ "group": "maps" }));
    web.remote.broadcast("joystick", &json!({ "kind": "button", "pressed": true }));
    web.remote.broadcast("logic", &json!({ "type": "needPlan", "request": 7 }));
    web.remote.broadcast(
        "logic",
        &json!({ "type": "missionWritten", "sysid": 1, "mission": { "home": null, "items": [] }, "plan": true }),
    );
    web.remote.broadcast("status-text", &json!({ "text": "hello" }));
    let got = read_until(&mut s, "hello");
    assert!(!got.contains("needPlan"), "the PC's PLAN answers for the planned mission, never a browser's");
    assert!(
        got.contains(r#""type":"missionWritten""#) && got.contains(r#""plan":false"#),
        "a browser's own plan isn't marked written: {got}"
    );
    assert!(got.contains(r#"data: {"event":"status-text","payload":{"text":"hello"}}"#), "{got}");
    assert!(!got.contains("net-ask"), "the PC's own questions stay on the PC");
    assert!(!got.contains("joystick"), "the PC's joystick buttons run their actions once, there");

    let id = web.remote.status()[0].clients[0].id;
    web.remote.kick("web", id).unwrap();
    let (_, closed) = read_to(&mut s, "never");
    assert!(closed, "the stream is closed, not left open");
    // Kept out: a new connection from the address is closed at once.
    assert_eq!(web.ask("GET", "/", &[], "").status, 0);
    assert_eq!(web.invoke(&cookie, "link_status", json!({})).status, 0);
}

#[test]
fn the_latest_telemetry_replaces_one_not_sent() {
    let sub = super::Subscriber::new(Arc::new(tokio::sync::Notify::new()));
    for i in 0..3 {
        assert!(sub.push("telemetry", true, bytes::Bytes::from(format!("t{i}"))));
        assert!(sub.push("status-text", false, bytes::Bytes::from(format!("s{i}"))));
    }
    let items: Vec<String> = sub
        .queue
        .lock()
        .unwrap()
        .items
        .iter()
        .map(|(_, b)| String::from_utf8_lossy(b).to_string())
        .collect();
    assert_eq!(items, ["t2", "s0", "s1", "s2"]);
    // A browser that stopped reading is dropped, not kept growing.
    for _ in 0..super::MAX_QUEUED {
        sub.push("status-text", false, bytes::Bytes::from_static(b"x"));
    }
    assert!(sub.closed.load(std::sync::atomic::Ordering::SeqCst));
}

#[test]
fn addresses_not_allowed_are_closed() {
    let web = Served::start(RelayAccess::Control);
    let cookie = web.pair();
    web.remote.configure(&endpoint(RelayAccess::Control, &["10.1.2.3"])).unwrap();
    assert!(web.remote.status()[0].clients.is_empty(), "the session from 127.0.0.1 ended");
    assert_eq!(web.invoke(&cookie, "link_status", json!({})).status, 0);
    assert!(web.remote.configure(&endpoint(RelayAccess::Control, &["not an ip"])).is_err());
}

#[test]
fn tiles_and_plugin_pages_for_a_paired_browser() {
    let web = Served::start(RelayAccess::Monitor);
    let cookie = web.pair();
    assert_eq!(web.ask("GET", "/mcstile/osm/3/2/1", &[("Cookie", &cookie)], "").body, "tile /osm/3/2/1");
    assert_eq!(
        web.ask("GET", "/mcsplugin/los/out.html", &[("Cookie", &cookie)], "").body,
        "plugin /los/out.html"
    );
}

#[test]
fn off_closes_the_endpoint() {
    let web = Served::start(RelayAccess::Monitor);
    let mut off = endpoint(RelayAccess::Monitor, &[]);
    off.enabled = false;
    assert!(web.remote.configure(&off).unwrap().is_empty());
    std::thread::sleep(Duration::from_millis(200));
    assert!(TcpStream::connect(("127.0.0.1", web.port)).is_err() || web.ask("GET", "/", &[], "").status == 0);
}

/// A command whose body was still arriving when the PC disconnected the browser never runs.
#[test]
fn a_command_sent_while_being_disconnected_never_runs() {
    let web = Served::start(RelayAccess::Control);
    let cookie = web.pair();
    let body = json!({ "cmd": "arm", "args": { "sysid": 1, "arm": true, "force": false } }).to_string();
    let mut s = TcpStream::connect(("127.0.0.1", web.port)).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    write!(
        s,
        "POST /mcs/invoke HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nX-MCS-Remote: 1\r\nCookie: {cookie}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        web.port,
        body.len()
    )
    .unwrap();
    s.write_all(&body.as_bytes()[..10]).unwrap();
    std::thread::sleep(Duration::from_millis(300));
    let id = web.remote.status()[0].clients[0].id;
    web.remote.kick("web", id).unwrap();
    s.write_all(&body.as_bytes()[10..]).unwrap();
    let (answer, _) = read_to(&mut s, "not paired");
    assert!(answer.starts_with("HTTP/1.1 401"), "{answer}");
    assert!(web.host.invoked.lock().unwrap().is_empty(), "arm never ran");
}

/// Control is the vehicle's, not the PC's: a browser never picks a program for it to run, nor a
/// file of its own to play back.
#[test]
fn control_never_runs_a_program_or_opens_a_file_on_the_pc() {
    let web = Served::start(RelayAccess::Control);
    let cookie = web.pair();
    let sitl = |custom: Value| json!({ "options": { "vehicle": "plane", "customBinary": custom, "extraArgs": "" } });
    assert_eq!(web.invoke(&cookie, "sitl_start", sitl("C:\\Users\\x\\uploaded.exe".into())).status, 403);
    assert_eq!(web.invoke(&cookie, "sitl_start", sitl(Value::Null)).status, 200, "the downloaded SITL is fine");
    let outside = std::env::temp_dir().join("private.tlog");
    assert_eq!(
        web.invoke(&cookie, "connect", json!({ "config": { "kind": "tlog", "path": outside } })).status,
        403
    );
    let up = ask(web.port, "POST", "/mcs/upload?name=flight.tlog", &[PAGE, ("Cookie", &cookie)], b"log");
    let path = up.json()["path"].as_str().unwrap().to_string();
    assert_eq!(
        web.invoke(&cookie, "connect", json!({ "config": { "kind": "tlog", "path": path } })).status,
        200,
        "one it sent"
    );
    assert_eq!(
        web.invoke(&cookie, "connect", json!({ "config": { "kind": "udpIn", "port": 14550 } })).status,
        200
    );
    assert_eq!(web.invoke(&cookie, "review_series", json!({})).status, 403, "LOG REVIEW's open log is the PC's");
    let ran: Vec<String> = web.host.invoked.lock().unwrap().iter().map(|(c, _)| c.clone()).collect();
    assert_eq!(ran, ["sitl_start", "connect", "connect"]);
}

/// As the relay's endpoints: a telemetry log played back on the PC isn't shared.
#[test]
fn a_log_played_back_is_not_shared() {
    let web = Served::start(RelayAccess::Control);
    let cookie = web.pair();
    let mut s = TcpStream::connect(("127.0.0.1", web.port)).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    write!(s, "GET /mcs/events HTTP/1.1\r\nHost: x\r\nCookie: {cookie}\r\n\r\n").unwrap();
    read_until(&mut s, "retry: 2000");

    let playing =
        json!({ "link": 4, "connected": true, "description": "C:\\logs\\secret flight.tlog", "error": null, "playback": true, "reconnecting": false });
    web.remote.broadcast("link-status", &playing);
    web.remote.broadcast("telemetry", &json!({ "lat": 41.9 }));
    web.remote.broadcast("status-text", &json!({ "text": "from the log" }));
    web.remote.broadcast("net-status", &json!({ "state": "online" }));
    let got = read_until(&mut s, "online");
    assert!(
        got.contains("logs aren't shared") && !got.contains("secret flight") && !got.contains("41.9") && !got.contains("from the log"),
        "{got}"
    );

    let status = web.invoke(&cookie, "link_status", json!({})).json();
    assert_eq!(status["ok"]["connected"], false);
    assert!(
        web.invoke(&cookie, "arm", json!({ "sysid": 1, "arm": true, "force": false })).json()["err"]
            .as_str()
            .unwrap()
            .contains("aren't shared")
    );
    assert_eq!(
        web.invoke(&cookie, "mission_catalog", json!({})).json(),
        json!({ "ok": { "ran": "mission_catalog" } })
    );
    assert_eq!(web.host.invoked.lock().unwrap().len(), 1, "only the catalog ran");

    web.remote.broadcast(
        "link-status",
        &json!({ "link": 5, "connected": true, "description": "UDP", "error": null, "playback": false, "reconnecting": false }),
    );
    web.remote.broadcast("status-text", &json!({ "text": "live again" }));
    assert!(read_until(&mut s, "live again").contains("live again"));
}

/// A browser that reconnects its event stream leaves no old ones behind.
#[test]
fn an_ended_event_stream_leaves_its_session() {
    let web = Served::start(RelayAccess::Monitor);
    let cookie = web.pair();
    let streams = || web.remote.views.read().unwrap()[0].sessions.lock().unwrap()[0].streams.lock().unwrap().len();
    for _ in 0..3 {
        let mut s = TcpStream::connect(("127.0.0.1", web.port)).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        write!(s, "GET /mcs/events HTTP/1.1\r\nHost: x\r\nCookie: {cookie}\r\n\r\n").unwrap();
        read_until(&mut s, "retry: 2000");
    } // each closed by the browser
    let mut left = streams();
    for _ in 0..100 {
        if left == 0 {
            break;
        }
        web.remote.broadcast("status-text", &json!({ "text": "x" })); // a write notices the close
        std::thread::sleep(Duration::from_millis(50));
        left = streams();
    }
    assert_eq!(left, 0);
}

/// An endpoint opened again on the port this configure closed waits for the old one to let go.
/// (A port below the OS's ephemeral range: one picked by the OS could be handed to another test
/// as soon as it is free.)
#[test]
fn an_endpoint_opened_again_on_the_same_port_opens() {
    let port = (23_000..24_000)
        .find(|p| std::net::TcpListener::bind(("127.0.0.1", *p)).is_ok())
        .expect("a free port");
    let remote = Remote::default();
    remote.set_host(Arc::new(FakeHost::default()));
    let mut first = endpoint(RelayAccess::Monitor, &[]);
    first.endpoints[0].transport = RelayTransport::Web { port, local_only: true };
    assert!(remote.configure(&first).unwrap()[0].running);
    let mut again = first.clone();
    again.endpoints[0].id = "web2".into();
    let status = remote.configure(&again).unwrap();
    assert!(status[0].running, "{:?}", status[0].error);
    assert_eq!(status[0].local_port, Some(port));
}

/// Disconnect waits for a command being handed to MCS at that moment (held there until
/// Disconnect has started), so nothing the browser asked for runs after it returns.
#[test]
fn disconnect_waits_for_a_command_being_handed_over() {
    let web = Arc::new(Served::start(RelayAccess::Control));
    let (release, held) = std::sync::mpsc::channel();
    *web.host.release.lock().unwrap() = Some(held);
    let cookie = web.pair();
    let id = web.remote.status()[0].clients[0].id;
    let asking = {
        let (web, cookie) = (web.clone(), cookie.clone());
        std::thread::spawn(move || {
            web.invoke(&cookie, "arm", json!({ "sysid": 1, "arm": true, "force": false, "hold": true }))
                .status
        })
    };
    disconnect_during_hand_off(&web, id, release);
    assert_eq!(asking.join().unwrap(), 200, "handed over before the disconnect: it runs");
    assert_eq!(
        web.invoke(&cookie, "arm", json!({ "sysid": 1, "arm": true, "force": false })).status,
        0,
        "nothing after it"
    );
}

/// HUD sources being registered when the browser is disconnected never outlast it.
#[test]
fn disconnect_waits_for_hud_sources_being_registered() {
    let web = Arc::new(Served::start(RelayAccess::Monitor));
    let (release, held) = std::sync::mpsc::channel();
    *web.host.release.lock().unwrap() = Some(held);
    let cookie = web.pair();
    let id = web.remote.status()[0].clients[0].id;
    let asking = {
        let (web, cookie) = (web.clone(), cookie.clone());
        std::thread::spawn(move || web.invoke(&cookie, "watch_sources", json!({ "ids": ["slow"] })).status)
    };
    disconnect_during_hand_off(&web, id, release);
    asking.join().unwrap();
    let who = format!("browser {id}");
    let watched = web.host.watched.lock().unwrap();
    assert_eq!(
        watched.iter().rev().find(|(w, _)| *w == who).unwrap().1,
        Vec::<String>::new(),
        "cleared last: {watched:?}"
    );
}

/// What a browser keeps on the PC is bounded, files written by commands too: once its folder
/// is full, uploads and writes are refused, and room comes back when files go.
#[test]
fn a_browsers_files_are_bounded() {
    let web = Served::start(RelayAccess::Monitor);
    let cookie = web.pair();
    let dir = web.ask("GET", "/mcs/session", &[("Cookie", &cookie)], "").json()["dir"]
        .as_str()
        .unwrap()
        .to_string();
    // Its folder full (a sparse file of the limit's size, as if commands had written it).
    let big = std::path::Path::new(&dir).join("big.bin");
    std::fs::File::create(&big).unwrap().set_len(super::MAX_SESSION_FILES).unwrap();
    let write = web.invoke(
        &cookie,
        "text_file_write",
        json!({ "path": std::path::Path::new(&dir).join("a.txt"), "text": "x" }),
    );
    assert!(write.json()["err"].as_str().unwrap().contains("full"), "{}", write.body);
    let up = ask(web.port, "POST", "/mcs/upload?name=b.txt", &[PAGE, ("Cookie", &cookie)], b"y");
    assert_eq!(up.status, 413);
    assert!(std::fs::read_dir(&dir).unwrap().count() == 1, "a refused upload leaves nothing");
    std::fs::remove_file(&big).unwrap();
    assert_eq!(ask(web.port, "POST", "/mcs/upload?name=b.txt", &[PAGE, ("Cookie", &cookie)], b"y").status, 200);
    assert_eq!(
        web.invoke(
            &cookie,
            "text_file_write",
            json!({ "path": std::path::Path::new(&dir).join("a.txt"), "text": "x" })
        )
        .status,
        200
    );
}

/// A command writing a file has its size known only once written: into a full folder it is
/// refused; one that takes the folder over the limit is undone.
#[test]
fn a_write_that_overfills_a_browsers_folder_is_undone() {
    let web = Served::start(RelayAccess::Monitor);
    let cookie = web.pair();
    let dir = std::path::PathBuf::from(web.ask("GET", "/mcs/session", &[("Cookie", &cookie)], "").json()["dir"].as_str().unwrap());
    let big = std::fs::File::create(dir.join("big.bin")).unwrap();
    big.set_len(super::MAX_SESSION_FILES).unwrap(); // exactly full
    let save = |name: &str| web.invoke(&cookie, "plan_save_file", json!({ "path": dir.join(name), "plan": {} })).json();
    assert!(save("a.mission")["err"].as_str().unwrap().contains("full"));
    assert!(!dir.join("a.mission").exists());
    big.set_len(super::MAX_SESSION_FILES - 5).unwrap(); // room for 5 bytes; the fake save writes 10
    assert!(save("b.mission")["err"].as_str().unwrap().contains("full"));
    assert!(!dir.join("b.mission").exists(), "undone");
    big.set_len(super::MAX_SESSION_FILES - 100).unwrap();
    assert_eq!(save("c.mission"), json!({ "ok": null }));
    assert!(dir.join("c.mission").exists());
}

/// Two uploads at once don't both take the same room: the second waits for the first, then
/// sees what is left.
#[test]
fn uploads_at_once_share_the_room_there_is() {
    let web = Arc::new(Served::start(RelayAccess::Monitor));
    let cookie = web.pair();
    let dir = std::path::PathBuf::from(web.ask("GET", "/mcs/session", &[("Cookie", &cookie)], "").json()["dir"].as_str().unwrap());
    std::fs::File::create(dir.join("big.bin"))
        .unwrap()
        .set_len(super::MAX_SESSION_FILES - 10)
        .unwrap();
    // The first: 8 bytes, half sent.
    let mut first = TcpStream::connect(("127.0.0.1", web.port)).unwrap();
    first.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    write!(first, "POST /mcs/upload?name=a.bin HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nX-MCS-Remote: 1\r\nCookie: {cookie}\r\nContent-Length: 8\r\nConnection: close\r\n\r\n1234", web.port).unwrap();
    wait_for(|| dir.join("a.bin").exists());
    // The second, 6 bytes, meanwhile: it would fit in what the first leaves unsent, so it must wait.
    let second = {
        let (web, cookie) = (web.clone(), cookie.clone());
        std::thread::spawn(move || ask(web.port, "POST", "/mcs/upload?name=b.bin", &[PAGE, ("Cookie", &cookie)], b"abcdef").status)
    };
    std::thread::sleep(Duration::from_millis(200));
    first.write_all(b"5678").unwrap();
    let (answer, _) = read_to(&mut first, "\"path\"");
    assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");
    assert_eq!(second.join().unwrap(), 413, "only 2 bytes were left for it");
    assert!(!dir.join("b.bin").exists());
}
