//! Plugin services (src-tauri/src/plugin_services.rs): started and stopped, fed what they
//! subscribed to within their permissions, and heard. Nothing here waits on a service, and one that
//! floods can't hold up the window: its lines are handled on its own thread and only stored; the
//! pump looks ten times a second whether there is something new to draw.

use mcs_ui::tr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use mcs_plugin::manifest::{self, PluginPermission, PluginUi};
use mcs_plugin::run::{RunSpec, Stream};
use mcs_plugin::service::{self, FromPlugin, Line, LogLevel, Service, Topic};
use mcs_plugin::view::{self, Action, View};
use mcs_util::sync::lock;
use mcs_vehicle::mission::Mission;
use serde_json::{Value, json};

use super::command;
use super::drawings::{Marker, shapes};
use super::host::Host;
use super::pages;

const PUMP: Duration = Duration::from_millis(100);
/// PLAN's mission is looked at this often: a waypoint being dragged isn't sent at every step.
const MISSION_EVERY: Duration = Duration::from_millis(500);
/// Services that start with MCS start this long after it, well after the first frame.
const AUTOSTART_DELAY: Duration = Duration::from_secs(3);
/// Lines a service may write to the system log per window; the rest are counted.
const LOG_LINES: usize = 20;
const LOG_WINDOW: Duration = Duration::from_secs(10);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Running,
    /// By the user or MCS, or it exited with code 0.
    Stopped,
    /// Exited by itself with an error.
    Failed,
}

/// Where a service is, and what it last said.
#[derive(Debug, Clone, PartialEq)]
pub struct Shown {
    pub state: State,
    pub status: String,
}

pub struct Running {
    service: Service,
    number: u64,
    name: String,
    granted: Vec<PluginPermission>,
    ui: Option<PluginUi>,
    subs: Mutex<Subs>,
    /// Asked to stop: what it still says does nothing any more.
    stopping: AtomicBool,
}

/// A panel as its service last described it, and the way back.
#[derive(Clone)]
pub struct Live {
    pub view: Arc<View>,
    to: Arc<Running>,
}

impl Live {
    /// What the user did in it. Never waits.
    pub fn tell(&self, a: &Action) {
        if self.to.stopping.load(Ordering::SeqCst) {
            return;
        }
        let mut m = json!({ "type": "uiAction", "id": a.id, "revision": self.view.revision });
        if let (Some(v), Some(m)) = (&a.value, m.as_object_mut()) {
            m.insert("value".into(), v.clone());
        }
        self.to.service.send(&m);
    }
}

/// To plugin `id`'s service; whether one runs. Not on the UI thread.
pub fn tell(host: &Host, id: &str, m: &Value) -> bool {
    let running = lock(&host.services).get(id).cloned();
    let Some(r) = running.filter(|r| r.service.running() && !r.stopping.load(Ordering::SeqCst)) else {
        return false;
    };
    r.service.send(m);
    true
}

#[derive(Default)]
struct Subs {
    telemetry_hz: Option<f64>,
    telemetry_sent: Option<Instant>,
    telemetry_version: Option<u64>,
    /// Subscribed to the mission: the one it was sent last (inner None: there is none).
    mission: Option<Option<Mission>>,
}

/// PLAN's mission for plugins: None when it has no home and no items.
fn planned(host: &Host) -> Option<Mission> {
    Some(host.planned.get()).filter(|m| m.home.is_some() || !m.items.is_empty())
}

fn mission_message(m: Option<&Mission>) -> Value {
    json!({ "type": "mission", "mission": m })
}

fn show(host: &Host, id: &str, state: State, status: impl Into<String>) {
    let status = status.into();
    let was = lock(&host.shown).insert(id.into(), Shown { state, status });
    if was.is_none_or(|w| w.state != state) {
        pages::state_changed(host, id);
    }
    host.changed();
}

/// Start plugin `id`'s service (it must be on, working and a service). Not on the UI thread.
pub fn start(host: &Arc<Host>, id: &str) -> Result<(), String> {
    let info = host.registry.find(id)?;
    let m = info.manifest.as_ref().ok_or("no manifest")?;
    let args = m.service_args(&info.dir, &info.values).ok_or_else(|| format!("{} has no service", m.name))?;
    let spec = RunSpec {
        exe: PathBuf::from(info.exe.as_ref().ok_or("its program is missing")?),
        args,
        cwd: PathBuf::from(&info.dir),
        timeout: Duration::ZERO,
        env: vec![("PYTHONUNBUFFERED".into(), "1".into()), ("MCS_PLUGIN_SERVICE".into(), "1".into())],
    };
    // Held until it is listed: its first words wait for that (`on_line`).
    let mut running = lock(&host.services);
    if host.stopping() || running.get(id).is_some_and(|r| r.service.running()) {
        return Ok(());
    }
    log::info!("plugin {id}: starting its service: {} {}", spec.exe.display(), spec.args.join(" "));
    static NUMBER: AtomicU64 = AtomicU64::new(1);
    let number = NUMBER.fetch_add(1, Ordering::Relaxed);
    let (h, line_id, mut log) = (host.clone(), id.to_string(), SystemLog::new(id));
    let (exit_h, exit_id, exe) = (host.clone(), id.to_string(), spec.exe.clone());
    let service = host.supervisor.start_service(
        &spec,
        move |stream, line| on_line(&h, &line_id, number, stream, &line, &mut log),
        move |code| on_exit(&exit_h, &exit_id, number, &exe, code),
    )?;
    service.send(&json!({
        "type": "hello",
        "protocol": manifest::PROTOCOL,
        "plugin": id,
        "granted": info.granted,
        "params": info.values,
    }));
    let r = Running {
        service,
        number,
        name: m.name.clone(),
        granted: info.granted.clone(),
        ui: m.ui.clone(),
        subs: Mutex::default(),
        stopping: AtomicBool::new(false),
    };
    host.drawings.clear(id);
    lock(&host.views).remove(id);
    show(host, id, State::Running, tr!("plugin run status" => "Starting"));
    running.insert(id.into(), Arc::new(r));
    Ok(())
}

/// Ask plugin `id`'s service to stop, if it runs: it has 2 s. Its drawings go at once.
pub fn stop(host: &Host, id: &str) {
    if let Some(r) = lock(&host.services).get(id) {
        log::info!("plugin {id}: stopping its service");
        r.stopping.store(true, Ordering::SeqCst);
        r.service.stop();
        host.drawings.clear(id);
        lock(&host.views).remove(id);
        host.changed();
    }
}

/// The window closes: all are asked to stop; those still there after `wait` end with MCS (their
/// job object closes with it).
pub fn stop_all(host: &Host, wait: Duration) {
    let all: Vec<_> = lock(&host.services).values().cloned().collect();
    for r in &all {
        r.stopping.store(true, Ordering::SeqCst);
        r.service.stop();
    }
    let until = Instant::now() + wait;
    while Instant::now() < until && all.iter().any(|r| r.service.running()) {
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// A service's lines in the system log, a few per window.
struct SystemLog {
    id: String,
    since: Instant,
    lines: usize,
}

impl SystemLog {
    fn new(id: &str) -> Self {
        Self {
            id: id.into(),
            since: Instant::now(),
            lines: 0,
        }
    }

    fn line(&mut self, level: LogLevel, text: &str) {
        let id = &self.id;
        if self.since.elapsed() > LOG_WINDOW {
            if self.lines > LOG_LINES {
                log::warn!("plugin {id}: {} more lines not logged", self.lines - LOG_LINES);
            }
            (self.since, self.lines) = (Instant::now(), 0);
        }
        self.lines += 1;
        if self.lines <= LOG_LINES {
            match level {
                LogLevel::Info => log::info!("plugin {id}: {text}"),
                LogLevel::Warn => log::warn!("plugin {id}: {text}"),
            }
        }
    }
}

/// On the service's own thread.
fn on_line(host: &Arc<Host>, id: &str, number: u64, stream: Stream, line: &str, log: &mut SystemLog) {
    let Some(r) = lock(&host.services).get(id).filter(|r| r.number == number).cloned() else {
        return;
    };
    if stream == Stream::Stderr {
        return log.line(LogLevel::Warn, line);
    }
    let mut refuse = |what: &str, why: String| {
        log.line(LogLevel::Warn, &format!("{what} refused: {why}"));
        r.service.send(&json!({ "type": "refused", "what": what, "why": why }));
    };
    let msg = match service::parse(line) {
        Line::Message(m) => m,
        Line::Text(t) => return log.line(LogLevel::Info, &t),
        Line::Bad(why) => return refuse("message", why),
    };
    if r.stopping.load(Ordering::SeqCst) && !matches!(msg, FromPlugin::Log { .. }) {
        return;
    }
    let draws = matches!(msg, FromPlugin::Overlay { .. } | FromPlugin::Marker { .. } | FromPlugin::RemoveMarker { .. });
    if draws && !r.granted.contains(&PluginPermission::Map) {
        return refuse("map", "the map permission isn't granted (SETTINGS > Plugins)".into());
    }
    match msg {
        FromPlugin::Subscribe { topics, hz } => {
            let mut allowed = |t: Topic| {
                let ok = r.granted.contains(&t.permission());
                if topics.contains(&t) && !ok {
                    refuse("subscribe", format!("{t:?} needs the {:?} permission (SETTINGS > Plugins)", t.permission()));
                }
                topics.contains(&t) && ok
            };
            let telemetry_hz = allowed(Topic::Telemetry).then(|| service::clamp_hz(hz));
            let mission = allowed(Topic::Mission).then(|| planned(host));
            if let Some(m) = &mission {
                r.service.set_latest(Topic::Mission, &mission_message(m.as_ref()));
            }
            *lock(&r.subs) = Subs {
                telemetry_hz,
                mission,
                ..Subs::default()
            };
        }
        FromPlugin::Status { text } => show(host, id, State::Running, text.chars().take(200).collect::<String>()),
        FromPlugin::Log { level, text } => log.line(level, &text),
        FromPlugin::View { view } => {
            if r.ui != Some(PluginUi::Panel {}) {
                return refuse("view", "its manifest doesn't have \"ui\": { \"type\": \"panel\" }".into());
            }
            if view.is_null() {
                lock(&host.views).remove(id);
            } else {
                match view::read(view) {
                    Ok(v) => drop(lock(&host.views).insert(id.into(), Live { view: Arc::new(v), to: r })),
                    Err(why) => return refuse("view", why),
                }
            }
            host.changed();
        }
        FromPlugin::Page { data } => {
            if let Some(p) = lock(&host.pages).get(id) {
                p.send(&json!({ "type": "service", "data": data }));
            }
        }
        FromPlugin::Overlay { id: overlay, geojson } => {
            let shapes = geojson.map(|g| Arc::new(shapes(&g)));
            host.drawings.change(id, &r.name, |d| {
                match shapes {
                    Some(s) => d.overlays.insert(overlay, s),
                    None => d.overlays.remove(&overlay),
                };
            });
            host.changed();
        }
        FromPlugin::Marker {
            id: marker,
            lat,
            lon,
            label,
            draggable,
        } => {
            if !(lat.abs() <= 90.0 && lon.abs() <= 180.0) {
                return refuse("marker", format!("{lat}, {lon} is not a position"));
            }
            let m = Marker { lat, lon, label, draggable };
            host.drawings.change(id, &r.name, |d| drop(d.markers.insert(marker, m)));
            host.changed();
        }
        FromPlugin::RemoveMarker { id: marker } => {
            host.drawings.change(id, &r.name, |d| drop(d.markers.remove(&marker)));
            host.changed();
        }
        FromPlugin::Command { command } => match serde_json::from_value(Value::Object(command)) {
            Ok(c) => {
                let to = r.clone();
                command::run(host, id, c, move |o| {
                    let mut msg = match serde_json::to_value(o) {
                        Ok(Value::Object(m)) => m,
                        _ => serde_json::Map::new(),
                    };
                    msg.insert("type".into(), "commandResult".into());
                    to.service.send(&Value::Object(msg));
                });
            }
            Err(e) => refuse("command", e.to_string()),
        },
    }
}

fn on_exit(host: &Host, id: &str, number: u64, exe: &Path, code: Option<i32>) {
    let mut running = lock(&host.services);
    // Started again meanwhile: that one's state stands.
    if running.get(id).is_none_or(|r| r.number != number) {
        return;
    }
    let asked = running.remove(id).is_some_and(|r| r.stopping.load(Ordering::SeqCst));
    let failed = !asked && code.is_some_and(|c| c != 0);
    let status = match code {
        Some(c) if failed => match manifest::explain_exit(exe, code) {
            Some(why) => {
                log::warn!("plugin {id}: its service stopped: {why}");
                tr!("Stopped: {error}", error = why)
            }
            None => {
                log::warn!("plugin {id}: its service stopped with exit code {c}");
                tr!("Stopped with exit code {code}", code = c)
            }
        },
        _ => {
            log::info!("plugin {id}: its service stopped");
            tr!("service state" => "Stopped").into()
        }
    };
    host.drawings.clear(id);
    lock(&host.views).remove(id);
    show(host, id, if failed { State::Failed } else { State::Stopped }, status);
}

/// Until the window closes: what the services subscribed to, when due and changed, and the window
/// woken when they had something to show.
pub fn pump(host: &Arc<Host>) {
    let started = Instant::now();
    let (mut autostarted, mut mission_at) = (false, started);
    while !host.stopping() {
        let tick = Instant::now();
        if !autostarted && started.elapsed() >= AUTOSTART_DELAY {
            autostarted = true;
            autostart(host);
        }
        let all: Vec<_> = lock(&host.services).values().cloned().collect();
        if all.iter().any(|r| lock(&r.subs).telemetry_hz.is_some()) {
            send_telemetry(host, &all);
        }
        if tick - mission_at >= MISSION_EVERY {
            mission_at = tick;
            send_mission(host, &all);
        }
        for m in host.drawings.take_moved() {
            if let Some(r) = lock(&host.services).get(&m.plugin) {
                r.service.send(&json!({ "type": "markerMoved", "id": m.marker, "lat": m.lat, "lon": m.lon }));
            }
        }
        host.wake_if_changed();
        std::thread::sleep(PUMP.saturating_sub(tick.elapsed()));
    }
}

fn send_telemetry(host: &Host, to: &[Arc<Running>]) {
    let snapshot = host.hub.snapshot();
    let mut message = None;
    for r in to {
        let mut subs = lock(&r.subs);
        let Some(hz) = subs.telemetry_hz else { continue };
        let due = subs.telemetry_sent.is_none_or(|t| t.elapsed().as_secs_f64() >= 1.0 / hz - 0.01);
        if due && subs.telemetry_version != Some(snapshot.version) {
            let m = message.get_or_insert_with(|| json!({ "type": "telemetry", "vehicles": snapshot.vehicles }));
            r.service.set_latest(Topic::Telemetry, m);
            subs.telemetry_sent = Some(Instant::now());
            subs.telemetry_version = Some(snapshot.version);
        }
    }
}

fn send_mission(host: &Host, to: &[Arc<Running>]) {
    let mut now = None;
    for r in to {
        let mut subs = lock(&r.subs);
        let Some(sent) = &mut subs.mission else { continue };
        let now = now.get_or_insert_with(|| planned(host));
        if sent != now {
            r.service.set_latest(Topic::Mission, &mission_message(now.as_ref()));
            sent.clone_from(now);
        }
    }
}

fn autostart(host: &Arc<Host>) {
    for p in host.registry.list() {
        let service = p.manifest.as_ref().filter(|m| m.service.is_some());
        let Some(m) = service.filter(|_| p.autostart && p.enabled && p.error.is_none()) else {
            continue;
        };
        if let Err(e) = start(host, &m.id) {
            log::warn!("plugin {}: its service didn't start: {e}", m.id);
        }
    }
}
