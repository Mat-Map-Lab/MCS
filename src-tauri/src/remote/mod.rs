//! The web endpoint (SETTINGS > GCS Relay > Web browser): a browser on another device shows the
//! MCS screens, served by MCS itself. It is one more kind of relay endpoint and shares the
//! relay's settings: Monitor or Control ([`policy`]), allowed addresses, "This PC only",
//! disconnecting a client (its address stays out until the endpoint opens again).
//!
//! * The page is the UI build MCS already holds (`remote.html`: the same bundle with
//!   `src/remote/boot.ts` first, which carries Tauri's calls over HTTP).
//! * A browser pairs once with the code shown on the GCS Relay page; it then has a session
//!   (a cookie) until the endpoint closes or it is disconnected.
//! * Commands are run by Tauri's own handler, as the main window's are ([`Host::invoke`]), after
//!   [`policy`] allows them; events go to every browser as server-sent events ([`Remote::broadcast`],
//!   called by `emit_ui`), serialized once, the latest telemetry replacing one not yet sent.
//! * Files: a browser can name only its session's folder ([`policy::path_args`]): the files it
//!   uploaded, and the ones it saves before downloading them.
//!
//! The HTTP is hyper's (server only: `mcs-net` stays the one HTTP client), on Tauri's Tokio runtime.

pub mod policy;
mod server;
#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, BTreeSet, HashSet, VecDeque};
use std::net::{IpAddr, TcpListener};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::task::Waker;
use std::time::Instant;

use bytes::Bytes;
use mcs_vehicle::hub::Hub;
use mcs_vehicle::relay::{self, RelayAccess, RelayClientStatus, RelayConfig, RelayEndpoint, RelayEndpointStatus, RelayTransport};
use serde::Serialize;
use serde_json::Value;
use tokio::sync::{Notify, watch};

/// What the server needs of the app. The app's is [`AppHost`]; the tests have a fake.
pub trait Host: Send + Sync + 'static {
    /// Run a command as the main window would; `reply` gets its result, or its error.
    fn invoke(&self, cmd: String, args: Value, reply: Box<dyn FnOnce(Result<Value, Value>) + Send>);
    /// A file of the UI build (`/remote.html`, `/assets/…`): its bytes and Content-Type.
    fn asset(&self, path: &str) -> Option<(Vec<u8>, String)>;
    /// `mcstile://localhost<path>` as the WebView gets it.
    fn tile(&self, path: &str) -> tauri::http::Response<Vec<u8>>;
    /// `mcsplugin://localhost<path>` as the WebView gets it.
    fn plugin_page(&self, path: &str) -> tauri::http::Response<Vec<u8>>;
    /// The HUD value sources a browser shows (`who`: its session), merged with the others'.
    fn watch_sources(&self, who: &str, ids: Vec<String>);
    /// A message for the user at the PC (MAV_SEVERITY, text), as the relay's notices.
    fn notice(&self, severity: u8, text: String);
    /// A read (`param_read`, `mission_download`) answered from what MCS already heard, without
    /// asking the vehicle: a watch-only browser's. None: not known yet.
    fn known(&self, cmd: &str, args: &Value) -> Option<Value>;
}

/// Wrong pairing codes in a row before the code is replaced (each also waits a second).
const WRONG_CODES: u32 = 5;
/// Events queued for a browser that isn't reading them; more and it is dropped (it reconnects).
const MAX_QUEUED: usize = 2000;
/// Events of which only the latest matters: a newer one replaces one not sent yet.
const LATEST_ONLY: &[&str] = &["telemetry", "adsb", "tlog", "net-status", "link-status"];
/// Events never sent to a browser: the PC's own questions, and its joystick (a button bound to
/// an Actions tab button runs it in the UI that hears it: a browser too would run it twice).
const NOT_FORWARDED: &[&str] = &["net-ask", "joystick"];
/// Events still sent while a telemetry log plays back (the log itself isn't shared, as the
/// relay's endpoints don't share it): `link-status` goes out too, without the log's details.
const DURING_PLAYBACK: &[&str] = &["net-status"];
/// What a browser is told while MCS plays back a telemetry log.
pub(crate) const PLAYBACK_TEXT: &str = "MCS is playing back a telemetry log on the PC: logs aren't shared with browsers";
/// What one browser may keep in its folder at once (its uploads and saves), all files together.
const MAX_SESSION_FILES: u64 = 4 * 1024 * 1024 * 1024;

/// The web endpoints, and the browsers listening to events.
#[derive(Default)]
pub struct Remote {
    host: OnceLock<Arc<dyn Host>>,
    endpoints: Mutex<Vec<Endpoint>>,
    /// The running endpoints, for status and kick (never waits on a configure opening ports).
    views: RwLock<Vec<Arc<EpShared>>>,
    events: Arc<Events>,
    next_id: Arc<AtomicU64>,
    /// The link is a telemetry log played back (from the last `link-status`).
    playback: Arc<AtomicBool>,
}

impl Remote {
    /// The app (or a test) the endpoints serve; set once, before the first configure.
    pub fn set_host(&self, host: Arc<dyn Host>) {
        let _ = self.host.set(host);
    }

    /// Send an event to every browser listening (nothing to do when none is: the cost of the
    /// endpoint while no browser is connected is this check).
    pub fn broadcast<T: Serialize>(&self, name: &'static str, payload: &T) {
        // Kept up to date with no browser listening too: one that connects mid-playback is told.
        let link = (name == "link-status").then(|| serde_json::to_value(payload).ok()).flatten();
        if let Some(l) = &link {
            self.playback
                .store(l.get("playback").and_then(Value::as_bool).unwrap_or(false), Ordering::SeqCst);
        }
        if self.events.count.load(Ordering::Relaxed) == 0 || NOT_FORWARDED.contains(&name) {
            return;
        }
        let playback = self.playback.load(Ordering::SeqCst);
        let json = match (name, link) {
            ("link-status", Some(l)) if playback => playback_link(&l).to_string(),
            _ if playback && !DURING_PLAYBACK.contains(&name) => return,
            ("logic", _) => match for_browsers(serde_json::to_value(payload).ok()) {
                Some(v) => v.to_string(),
                None => return,
            },
            _ => match serde_json::to_string(payload) {
                Ok(j) => j,
                Err(_) => return,
            },
        };
        // serde_json never writes a raw line break: one `data:` line holds it.
        let frame = Bytes::from(format!("data: {{\"event\":\"{name}\",\"payload\":{json}}}\n\n"));
        self.events.push(name, LATEST_ONLY.contains(&name), frame);
    }

    /// Run the web endpoints of `config` (the relay's own are left to it). Like the relay: one
    /// whose port changed opens again, the others keep their browsers and take the new access
    /// and allowed addresses at once.
    pub fn configure(&self, config: &RelayConfig) -> Result<Vec<RelayEndpointStatus>, String> {
        let wanted: Vec<&RelayEndpoint> = config
            .endpoints
            .iter()
            .filter(|e| config.enabled && e.enabled && e.transport.is_web())
            .collect();
        let settings: Vec<Settings> = wanted.iter().map(|e| Settings::of(e)).collect::<Result<_, _>>()?;
        let host = self.host.get().cloned();
        if host.is_none() && !wanted.is_empty() {
            return Err("MCS isn't ready to serve browsers yet".into());
        }
        let mut endpoints = self.endpoints.lock().unwrap();
        // Ports this configure closes: one opened again (e.g. "This PC only" changed) waits for
        // the old listener to let go of it.
        let mut released = HashSet::new();
        endpoints.retain(|ep| {
            let keep = ep.shared.error.lock().unwrap().is_none() && wanted.iter().any(|w| w.id == ep.config.id && w.transport == ep.config.transport);
            if !keep && let RelayTransport::Web { port, .. } = ep.config.transport {
                released.insert(port);
            }
            keep
        });
        for (w, s) in wanted.into_iter().zip(settings) {
            match endpoints.iter_mut().find(|ep| ep.config.id == w.id) {
                Some(ep) => {
                    *ep.shared.settings.write().unwrap() = s;
                    ep.config = w.clone();
                    ep.shared.revoke_disallowed();
                }
                None => {
                    let host = host.clone().expect("checked above");
                    let shared = Shared {
                        events: self.events.clone(),
                        next_id: self.next_id.clone(),
                        playback: self.playback.clone(),
                    };
                    let reopen = matches!(w.transport, RelayTransport::Web { port, .. } if released.contains(&port));
                    endpoints.push(Endpoint::start(w.clone(), s, host, shared, reopen))
                }
            }
        }
        *self.views.write().unwrap() = endpoints.iter().map(|ep| ep.shared.clone()).collect();
        Ok(self.status())
    }

    pub fn status(&self) -> Vec<RelayEndpointStatus> {
        self.views.read().unwrap().iter().map(|ep| ep.status()).collect()
    }

    /// Whether `endpoint` is one of the web endpoints (else it is the relay's).
    pub fn has(&self, endpoint: &str) -> bool {
        self.views.read().unwrap().iter().any(|ep| ep.id == endpoint)
    }

    /// Disconnect a browser; its address can't connect again until the endpoint opens again.
    pub fn kick(&self, endpoint: &str, client: u64) -> Result<(), String> {
        let ep = self
            .views
            .read()
            .unwrap()
            .iter()
            .find(|ep| ep.id == endpoint)
            .cloned()
            .ok_or("that endpoint isn't running")?;
        let session = ep.remove_session(client).ok_or("that browser isn't connected")?;
        ep.kicked.lock().unwrap().insert(session.ip);
        ep.end(&session);
        ep.host
            .notice(6, format!("GCS relay {}: disconnected the browser at {}", ep.label, session.address));
        Ok(())
    }
}

/// `link-status` as a browser gets it during playback: no link, and why (the log isn't named).
fn playback_link(l: &Value) -> Value {
    serde_json::json!({
        "link": l.get("link").cloned().unwrap_or(Value::from(0)),
        "connected": false,
        "description": "",
        "error": PLAYBACK_TEXT,
        "playback": false,
        "reconnecting": false,
    })
}

/// A logic event as browsers get it: the planned mission is the PC's PLAN's (a browser never
/// answers for it, nor marks its own plan written or replaced); None: not sent.
fn for_browsers(event: Option<Value>) -> Option<Value> {
    let mut e = event?;
    match e.get("type").and_then(Value::as_str) {
        Some("needPlan") => return None,
        Some("missionRead" | "missionWritten") => {
            e["plan"] = Value::Bool(false);
        }
        _ => {}
    }
    Some(e)
}

/// What every endpoint shares with the others.
struct Shared {
    events: Arc<Events>,
    next_id: Arc<AtomicU64>,
    playback: Arc<AtomicBool>,
}

// ------------------------------------------------------------------ settings and sessions

#[derive(Clone)]
struct Settings {
    access: RelayAccess,
    allowed: Vec<IpAddr>,
}

impl Settings {
    fn of(e: &RelayEndpoint) -> Result<Settings, String> {
        Ok(Settings {
            access: e.access,
            allowed: relay::parse_ips(&e.allowed_ips)?,
        })
    }
}

/// A paired browser.
struct Session {
    id: u64,
    token: String,
    ip: IpAddr,
    address: String,
    /// Its files: uploads, and saves waiting to be downloaded.
    dir: PathBuf,
    heard: Mutex<Instant>,
    commands: AtomicU64,
    refused: AtomicU64,
    ended: AtomicBool,
    /// Its event streams, closed when it is disconnected (each leaves the list when it ends).
    streams: Mutex<Vec<Arc<Subscriber>>>,
    /// Held (shared) while something it asked for is handed to MCS, and (alone) while it is
    /// ended: so nothing it asked for runs once Disconnect has returned.
    gate: RwLock<()>,
    /// Held while something writes in its folder (an upload, a command writing a file): one at
    /// a time, so the room each sees is the room there is.
    files: tokio::sync::Mutex<()>,
}

impl Session {
    /// Not disconnected (or left).
    fn live(&self) -> bool {
        !self.ended.load(Ordering::SeqCst)
    }

    /// `f` (handing something it asked for to MCS) if it is still live, with its end held off
    /// meanwhile; None: it has ended (the PC may disconnect it while its request is arriving).
    fn while_live<T>(&self, f: impl FnOnce() -> T) -> Option<T> {
        let _held = self.gate.read().unwrap();
        self.live().then(f)
    }

    /// What its folder holds now (its uploads and the files commands wrote for it).
    fn stored(&self) -> u64 {
        std::fs::read_dir(&self.dir)
            .map(|d| d.filter_map(|e| e.ok()?.metadata().ok()).filter(|m| m.is_file()).map(|m| m.len()).sum())
            .unwrap_or(0)
    }

    /// Room for `more` bytes in its folder (at most [`MAX_SESSION_FILES`] in all).
    fn room_for(&self, more: u64) -> bool {
        self.stored().saturating_add(more) <= MAX_SESSION_FILES
    }
}

impl Session {
    fn status(&self) -> RelayClientStatus {
        RelayClientStatus {
            id: self.id,
            address: self.address.clone(),
            sysid: None,
            compid: None,
            same_sysid_as_mcs: false,
            heard_ms_ago: Some(self.heard.lock().unwrap().elapsed().as_millis() as u64),
            to_vehicle: self.commands.load(Ordering::Relaxed),
            blocked: self.refused.load(Ordering::Relaxed),
            answered: 0,
        }
    }
}

struct EpShared {
    id: String,
    /// "web browser :14600", for notices.
    label: String,
    settings: RwLock<Settings>,
    /// Addresses disconnected by the user, kept out until the endpoint opens again.
    kicked: Mutex<HashSet<IpAddr>>,
    code: Mutex<String>,
    wrong: AtomicU32,
    sessions: Mutex<Vec<Arc<Session>>>,
    local_port: Option<u16>,
    error: Mutex<Option<String>>,
    /// This endpoint's files (each session has a folder in it); removed when it closes.
    dir: PathBuf,
    stop: watch::Sender<bool>,
    host: Arc<dyn Host>,
    events: Arc<Events>,
    next_id: Arc<AtomicU64>,
    playback: Arc<AtomicBool>,
}

impl EpShared {
    fn playback(&self) -> bool {
        self.playback.load(Ordering::SeqCst)
    }

    fn status(&self) -> RelayEndpointStatus {
        let error = self.error.lock().unwrap().clone();
        RelayEndpointStatus {
            id: self.id.clone(),
            running: error.is_none(),
            error,
            local_port: self.local_port,
            pairing_code: Some(self.code.lock().unwrap().clone()),
            clients: self.sessions.lock().unwrap().iter().map(|s| s.status()).collect(),
        }
    }

    fn access(&self) -> RelayAccess {
        self.settings.read().unwrap().access
    }

    fn allowed(&self, ip: IpAddr) -> bool {
        let s = self.settings.read().unwrap();
        (s.allowed.is_empty() || s.allowed.contains(&ip)) && !self.kicked.lock().unwrap().contains(&ip)
    }

    /// The session a request's cookie names, from the address it paired from.
    fn session(&self, token: &str, ip: IpAddr) -> Option<Arc<Session>> {
        let s = self.sessions.lock().unwrap().iter().find(|s| s.token == token && s.ip == ip).cloned()?;
        *s.heard.lock().unwrap() = Instant::now();
        Some(s)
    }

    /// Check a code; right, a new session for `ip`.
    fn pair(&self, code: &str, ip: IpAddr, address: String) -> Result<Arc<Session>, String> {
        let right = {
            let current = self.code.lock().unwrap();
            constant_time_eq(code.trim().replace(' ', "").as_bytes(), current.as_bytes())
        };
        if !right {
            if self.wrong.fetch_add(1, Ordering::SeqCst) + 1 >= WRONG_CODES {
                self.wrong.store(0, Ordering::SeqCst);
                *self.code.lock().unwrap() = new_code();
                self.host.notice(
                    4,
                    format!(
                        "GCS relay {}: {WRONG_CODES} wrong pairing codes, the last from {address}: the code was changed",
                        self.label
                    ),
                );
            }
            return Err("That isn't the code shown on the MCS PC (SETTINGS > GCS Relay).".into());
        }
        self.wrong.store(0, Ordering::SeqCst);
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let dir = self.dir.join(id.to_string());
        std::fs::create_dir_all(&dir).map_err(|e| format!("MCS couldn't make a folder for this browser's files: {e}"))?;
        let session = Arc::new(Session {
            id,
            token: new_token(),
            ip,
            address: address.clone(),
            dir,
            heard: Mutex::new(Instant::now()),
            commands: AtomicU64::new(0),
            refused: AtomicU64::new(0),
            ended: AtomicBool::new(false),
            streams: Mutex::default(),
            gate: RwLock::default(),
            files: tokio::sync::Mutex::new(()),
        });
        self.sessions.lock().unwrap().push(session.clone());
        log::info!("gcs relay {}: a browser paired ({:?})", self.label, self.access());
        self.host.notice(
            6,
            format!("GCS relay {}: the browser at {address} connected ({})", self.label, access_text(self.access())),
        );
        Ok(session)
    }

    fn remove_session(&self, id: u64) -> Option<Arc<Session>> {
        let mut sessions = self.sessions.lock().unwrap();
        let i = sessions.iter().position(|s| s.id == id)?;
        Some(sessions.remove(i))
    }

    /// A session over: its streams closed, its sources and files dropped.
    fn end(&self, session: &Session) {
        {
            // Waits for anything it asked for that is being handed to MCS right now.
            let _alone = session.gate.write().unwrap();
            session.ended.store(true, Ordering::SeqCst);
        }
        for s in session.streams.lock().unwrap().drain(..) {
            s.close();
        }
        self.host.watch_sources(&watcher(session.id), Vec::new());
        let _ = std::fs::remove_dir_all(&session.dir);
    }

    /// After a settings change: sessions from addresses no longer allowed end.
    fn revoke_disallowed(&self) {
        let gone: Vec<Arc<Session>> = {
            let mut sessions = self.sessions.lock().unwrap();
            let (keep, gone) = sessions.drain(..).partition(|s| self.allowed(s.ip));
            *sessions = keep;
            gone
        };
        for s in gone {
            self.end(&s);
        }
    }
}

fn access_text(access: RelayAccess) -> &'static str {
    match access {
        RelayAccess::Monitor => "monitor only",
        RelayAccess::Control => "full control",
    }
}

/// The name a session's HUD sources are kept under ([`SourceWatch`]).
fn watcher(session: u64) -> String {
    format!("browser {session}")
}

struct Endpoint {
    config: RelayEndpoint,
    shared: Arc<EpShared>,
}

impl Endpoint {
    /// `reopen`: this configure just closed the port, and its listener may still hold it for a
    /// moment (it closes on its own task): tried again for up to a second.
    fn start(config: RelayEndpoint, settings: Settings, host: Arc<dyn Host>, shared: Shared, reopen: bool) -> Endpoint {
        let Shared { events, next_id, playback } = shared;
        let RelayTransport::Web { port, local_only } = config.transport else {
            unreachable!("only web endpoints start here")
        };
        let label = config.transport.describe();
        let bind = || TcpListener::bind((relay::bind_ip(local_only), port)).and_then(|l| l.set_nonblocking(true).map(|()| l));
        let mut opened = bind();
        let tries = if reopen { 20 } else { 0 };
        for _ in 0..tries {
            match &opened {
                Err(e) if e.kind() == std::io::ErrorKind::AddrInUse => {
                    std::thread::sleep(std::time::Duration::from_millis(50));
                    opened = bind();
                }
                _ => break,
            }
        }
        let local_port = opened.as_ref().ok().and_then(|l| l.local_addr().ok()).map(|a| a.port());
        let (stop, stopped) = watch::channel(false);
        // Each opening has its own folder: one closing never takes another's files.
        static OPENED: AtomicU64 = AtomicU64::new(0);
        let n = OPENED.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir()
            .join("MCS")
            .join("remote")
            .join(format!("{}-{n}-{}", std::process::id(), sanitize(&config.id)));
        let shared = Arc::new(EpShared {
            id: config.id.clone(),
            label,
            settings: RwLock::new(settings),
            kicked: Mutex::default(),
            code: Mutex::new(new_code()),
            wrong: AtomicU32::new(0),
            sessions: Mutex::default(),
            local_port,
            error: Mutex::new(None),
            dir,
            stop,
            host,
            events,
            next_id,
            playback,
        });
        match opened {
            Ok(listener) => {
                tauri::async_runtime::spawn(server::accept_loop(shared.clone(), listener, stopped));
                log::info!("gcs relay {}: open ({:?})", config.transport.describe_for_log(), config.access);
            }
            Err(e) => {
                let text = if e.kind() == std::io::ErrorKind::AddrInUse {
                    "that port is already in use by another program".to_string()
                } else {
                    e.to_string()
                };
                log::warn!("gcs relay {}: could not open: {text}", config.transport.describe_for_log());
                shared.host.notice(4, format!("GCS relay {}: could not open: {text}", shared.label));
                *shared.error.lock().unwrap() = Some(text);
            }
        }
        Endpoint { config, shared }
    }
}

impl Drop for Endpoint {
    fn drop(&mut self) {
        let _ = self.shared.stop.send(true);
        let sessions: Vec<_> = self.shared.sessions.lock().unwrap().drain(..).collect();
        for s in sessions {
            self.shared.end(&s);
        }
        let _ = std::fs::remove_dir_all(&self.shared.dir);
    }
}

/// An endpoint id as a folder name.
fn sanitize(id: &str) -> String {
    id.chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' })
        .take(40)
        .collect()
}

/// Six digits, from the OS's random numbers.
fn new_code() -> String {
    let mut b = [0u8; 4];
    getrandom::fill(&mut b).expect("the OS gives random numbers");
    format!("{:06}", u32::from_le_bytes(b) % 1_000_000)
}

/// 128 random bits, as hex: a session's cookie.
fn new_token() -> String {
    let mut b = [0u8; 16];
    getrandom::fill(&mut b).expect("the OS gives random numbers");
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

// ------------------------------------------------------------------ events

/// Every browser's event stream.
#[derive(Default)]
struct Events {
    subs: Mutex<Vec<Arc<Subscriber>>>,
    count: AtomicUsize,
}

impl Events {
    fn add(&self, s: Arc<Subscriber>) {
        let mut subs = self.subs.lock().unwrap();
        subs.push(s);
        self.count.store(subs.len(), Ordering::Relaxed);
    }

    fn push(&self, name: &'static str, latest: bool, frame: Bytes) {
        let mut subs = self.subs.lock().unwrap();
        subs.retain(|s| s.push(name, latest, frame.clone()));
        self.count.store(subs.len(), Ordering::Relaxed);
    }
}

/// One browser's event stream: what is waiting to be written, and the writer to wake.
struct Subscriber {
    queue: Mutex<SubQueue>,
    closed: AtomicBool,
    /// Ends the connection when the stream is closed while hyper is stuck writing it.
    cancel: Arc<Notify>,
}

#[derive(Default)]
struct SubQueue {
    items: VecDeque<(&'static str, Bytes)>,
    waker: Option<Waker>,
}

impl Subscriber {
    fn new(cancel: Arc<Notify>) -> Subscriber {
        Subscriber {
            queue: Mutex::default(),
            closed: AtomicBool::new(false),
            cancel,
        }
    }

    /// Queue a frame; false once the stream is closed (it is then dropped from the list).
    fn push(&self, name: &'static str, latest: bool, frame: Bytes) -> bool {
        if self.closed.load(Ordering::SeqCst) {
            return false;
        }
        let mut q = self.queue.lock().unwrap();
        match q.items.iter_mut().find(|(n, _)| latest && *n == name) {
            Some(item) => item.1 = frame,
            None => q.items.push_back((name, frame)),
        }
        if q.items.len() > MAX_QUEUED {
            drop(q);
            log::info!("web browser: dropped an event stream that stopped reading");
            self.close();
            return false;
        }
        if let Some(w) = q.waker.take() {
            w.wake();
        }
        true
    }

    fn close(&self) {
        self.closed.store(true, Ordering::SeqCst);
        self.cancel.notify_one();
        if let Some(w) = self.queue.lock().unwrap().waker.take() {
            w.wake();
        }
    }
}

// ------------------------------------------------------------------ HUD sources

/// The HUD value sources telemetry carries: the main window's and each browser's, together
/// (a browser showing other items never takes the PC's away).
#[derive(Default)]
pub struct SourceWatch {
    sets: Mutex<BTreeMap<String, Vec<String>>>,
}

impl SourceWatch {
    pub fn set(&self, hub: &Hub, who: &str, ids: Vec<String>) {
        let mut sets = self.sets.lock().unwrap();
        if ids.is_empty() {
            sets.remove(who);
        } else {
            sets.insert(who.to_string(), ids);
        }
        hub.watch_sources(sets.values().flatten().cloned().collect::<BTreeSet<_>>().into_iter().collect());
    }
}

// ------------------------------------------------------------------ the app as the host

/// `mcstile://` as the app answers it.
pub type TileFn = dyn Fn(&str) -> tauri::http::Response<Vec<u8>> + Send + Sync;

/// The desktop app: its main window's command handler, its UI build, its protocols.
pub struct AppHost<R: tauri::Runtime> {
    pub app: tauri::AppHandle<R>,
    pub tiles: Box<TileFn>,
}

impl<R: tauri::Runtime> Host for AppHost<R> {
    fn invoke(&self, cmd: String, args: Value, reply: Box<dyn FnOnce(Result<Value, Value>) + Send>) {
        use tauri::Manager;
        use tauri::ipc::{CallbackFn, InvokeBody, InvokeResponse};
        let Some(window) = self.app.get_webview_window("main") else {
            return reply(Err(Value::String("MCS's window isn't open".into())));
        };
        // The main window's own origin, which the IPC takes as local.
        let Ok(mut url) = window.url() else {
            return reply(Err(Value::String("MCS's window has no address yet".into())));
        };
        url.set_path("/");
        url.set_query(None);
        url.set_fragment(None);
        let request = tauri::webview::InvokeRequest {
            cmd,
            callback: CallbackFn(0),
            error: CallbackFn(1),
            url,
            body: InvokeBody::Json(args),
            headers: Default::default(),
            invoke_key: self.app.invoke_key().to_string(),
        };
        let webview: tauri::Webview<R> = window.as_ref().clone();
        webview.on_message(
            request,
            Box::new(move |_webview, _cmd, response, _callback, _error| {
                reply(match response {
                    InvokeResponse::Ok(body) => body.deserialize::<Value>().map_err(|e| Value::String(e.to_string())),
                    InvokeResponse::Err(e) => Err(e.0),
                })
            }),
        );
    }

    fn asset(&self, path: &str) -> Option<(Vec<u8>, String)> {
        if let Some(a) = self.app.asset_resolver().get(path.to_string()) {
            return Some((a.bytes, a.mime_type));
        }
        // A dev build has no files built in (the WebView gets them from Vite): `npm run build`'s.
        if cfg!(debug_assertions) {
            let segments = server::safe_segments(path)?;
            let mut file = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../dist");
            file.extend(&segments);
            return std::fs::read(&file).ok().map(|b| (b, server::content_type(&file).to_string()));
        }
        None
    }

    fn tile(&self, path: &str) -> tauri::http::Response<Vec<u8>> {
        (self.tiles)(path)
    }

    fn plugin_page(&self, path: &str) -> tauri::http::Response<Vec<u8>> {
        crate::plugins::plugin_response(path)
    }

    fn watch_sources(&self, who: &str, ids: Vec<String>) {
        use tauri::Manager;
        if let (Some(state), Some(watch)) = (self.app.try_state::<crate::AppState>(), self.app.try_state::<SourceWatch>()) {
            watch.set(&state.hub, who, ids);
        }
    }

    fn notice(&self, severity: u8, text: String) {
        crate::notice(&self.app, severity, text);
    }
    fn known(&self, cmd: &str, args: &Value) -> Option<Value> {
        use tauri::Manager;
        let hub = &self.app.try_state::<crate::AppState>()?.hub;
        let sysid = u8::try_from(args.get("sysid")?.as_u64()?).ok()?;
        match cmd {
            "param_read" => mcs_vehicle::params::known_one(hub, sysid, args.get("name")?.as_str()?).map(Value::from),
            "mission_download" => {
                let kind = serde_json::from_value(args.get("kind")?.clone()).ok()?;
                serde_json::to_value(mcs_vehicle::mission::known(hub, sysid, kind)?).ok()
            }
            _ => None,
        }
    }
}
