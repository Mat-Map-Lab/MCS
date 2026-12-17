//! Plugin services (`mcs_plugin::service`): starting and stopping them, feeding them what they
//! subscribed to (telemetry from the Hub, the PLAN mission from the UI) within their permissions,
//! and passing what they send to the UI.
//!
//! Nothing here waits on a service, and a service can't flood the UI: its lines are handled on
//! its own thread and only *stored* (status, map changes coalesced by id, page messages in a
//! short queue); the pump thread sends telemetry and flushes what is stored to the UI at most
//! [`PUMP_HZ`] times a second.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use mcs_plugin::manifest::PluginPermission;
use mcs_plugin::registry::PluginInfo;
use mcs_plugin::run::{RunSpec, Stream};
use mcs_plugin::service::{self, FromPlugin, Line, LogLevel, Service, Topic};
use mcs_vehicle::hub::Hub;
use mcs_vehicle::mission::Mission;
use serde::Serialize;
use serde_json::json;
use tauri::{AppHandle, Manager, Runtime, State};

use crate::plugin_commands::PluginCommand;
use crate::plugins::PluginHost;

const PUMP_HZ: u64 = 10;
/// Page messages kept for the UI between pump ticks, per service.
const PAGE_QUEUE: usize = 32;
/// Log lines a service may write to the system log per [`LOG_WINDOW`]; the rest are counted.
const LOG_LINES: usize = 20;
const LOG_WINDOW: Duration = Duration::from_secs(10);
/// Services that start with MCS start this long after it, well after the first frame.
const AUTOSTART_DELAY: Duration = Duration::from_secs(3);

/// Where a plugin's service is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "lowercase")]
pub(crate) enum ServiceState {
    Running,
    /// Stopped by the user or MCS, or exited with code 0.
    Stopped,
    /// Exited by itself with an error, or couldn't start.
    Failed,
}

/// A service's state and its latest status line (`plugin-service` event).
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub(crate) struct PluginServiceState {
    pub plugin: String,
    pub state: ServiceState,
    pub status: String,
}

/// A change to what a plugin draws on the maps (`plugin-map` event; pages draw through the UI).
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(tag = "change", rename_all = "camelCase")]
pub(crate) enum PluginMapChange {
    /// GeoJSON (`null`: remove the overlay).
    #[serde(rename_all = "camelCase")]
    Overlay {
        plugin: String,
        id: String,
        #[cfg_attr(feature = "ts", ts(type = "unknown"))]
        geojson: Option<serde_json::Value>,
    },
    #[serde(rename_all = "camelCase")]
    Marker {
        plugin: String,
        id: String,
        lat: f64,
        lon: f64,
        label: String,
        draggable: bool,
    },
    #[serde(rename_all = "camelCase")]
    RemoveMarker { plugin: String, id: String },
    /// Everything of this plugin's service goes (it stopped).
    #[serde(rename_all = "camelCase")]
    Clear { plugin: String },
}

/// A message from a service to its page(s) (`plugin-page` event).
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub(crate) struct PluginPageMessage {
    pub plugin: String,
    #[cfg_attr(feature = "ts", ts(type = "unknown"))]
    pub data: serde_json::Value,
}

/// What a running service has sent that the UI hasn't been given yet.
#[derive(Default)]
struct Pending {
    status: Option<String>,
    map: BTreeMap<(u8, String), PluginMapChange>,
    pages: VecDeque<serde_json::Value>,
}

struct Running {
    service: Service,
    name: String,
    granted: Vec<PluginPermission>,
    subs: Mutex<Subs>,
    pending: Mutex<Pending>,
    status: Mutex<String>,
}

#[derive(Default)]
struct Subs {
    telemetry_hz: Option<f64>,
    mission: bool,
    telemetry_sent: Option<Instant>,
    telemetry_version: u64,
}

/// The running services, by plugin id.
#[derive(Default)]
pub(crate) struct Services {
    running: Mutex<HashMap<String, Arc<Running>>>,
    /// The PLAN mission as the UI last sent it (for services subscribing later).
    mission: Mutex<Option<Mission>>,
}

impl Services {
    fn get(&self, id: &str) -> Option<Arc<Running>> {
        self.running.lock().unwrap().get(id).cloned()
    }

    /// Ask plugin `id`'s service to stop (if it runs); returns at once.
    pub fn stop(&self, id: &str) {
        if let Some(r) = self.get(id) {
            log::info!("plugin {id}: stopping its service");
            r.service.stop();
        }
    }
}

fn refuse(r: &Running, what: &str, why: String) {
    log::warn!("plugin {}: {what} refused: {why}", r.name);
    r.service.send(&json!({ "type": "refused", "what": what, "why": why }));
}

fn mission_message(m: &Option<Mission>) -> serde_json::Value {
    json!({ "type": "mission", "mission": m })
}

/// Start plugin `info`'s service (it must be on, working and a service).
pub(crate) fn start<R: Runtime>(app: &AppHandle<R>, host: &PluginHost, info: &PluginInfo) -> Result<(), String> {
    let services = app.state::<Services>();
    let m = info.manifest.as_ref().ok_or("no manifest")?;
    let id = m.id.clone();
    if services.get(&id).is_some_and(|r| r.service.running()) {
        return Ok(());
    }
    let args = m.service_args(&info.dir, &info.values).ok_or_else(|| format!("{} has no service", m.name))?;
    let exe = PathBuf::from(info.exe.as_ref().ok_or("its program is missing")?);
    let spec = RunSpec {
        exe,
        args,
        cwd: PathBuf::from(&info.dir),
        timeout: Duration::ZERO,
        env: vec![("PYTHONUNBUFFERED".into(), "1".into()), ("MCS_PLUGIN_SERVICE".into(), "1".into())],
    };
    log::info!("plugin {id}: starting its service: {} {}", spec.exe.display(), spec.args.join(" "));
    let name = m.name.clone();
    let line_app = app.clone();
    let (exit_app, exit_exe) = (app.clone(), spec.exe.clone());
    let (line_id, exit_id) = (id.clone(), id.clone());
    let mut log_window = (Instant::now(), 0usize);
    let service = host.supervisor().start_service(
        &spec,
        move |stream, line| on_line(&line_app, &line_id, stream, &line, &mut log_window),
        move |code| on_exit(&exit_app, &exit_id, &exit_exe, code),
    )?;
    let running = Arc::new(Running {
        service,
        name,
        granted: info.granted.clone(),
        subs: Mutex::default(),
        pending: Mutex::default(),
        status: Mutex::new("Starting".into()),
    });
    running.service.send(&json!({
        "type": "hello",
        "protocol": mcs_plugin::manifest::PROTOCOL,
        "plugin": id,
        "granted": info.granted,
        "params": info.values,
    }));
    services.running.lock().unwrap().insert(id.clone(), running);
    crate::emit_ui(
        app,
        PluginServiceState {
            plugin: id,
            state: ServiceState::Running,
            status: "Starting".into(),
        },
    );
    Ok(())
}

fn on_line<R: Runtime>(app: &AppHandle<R>, id: &str, stream: Stream, line: &str, log_window: &mut (Instant, usize)) {
    let services = app.state::<Services>();
    let Some(r) = services.get(id) else { return };
    let mut log = |level: LogLevel, text: &str| {
        if log_window.0.elapsed() > LOG_WINDOW {
            if log_window.1 > LOG_LINES {
                log::warn!("plugin {id}: {} more lines not logged", log_window.1 - LOG_LINES);
            }
            *log_window = (Instant::now(), 0);
        }
        log_window.1 += 1;
        if log_window.1 <= LOG_LINES {
            match level {
                LogLevel::Info => log::info!("plugin {id}: {text}"),
                LogLevel::Warn => log::warn!("plugin {id}: {text}"),
            }
        }
    };
    if stream == Stream::Stderr {
        log(LogLevel::Warn, line);
        return;
    }
    let msg = match service::parse(line) {
        Line::Message(m) => m,
        Line::Text(t) => return log(LogLevel::Info, &t),
        Line::Bad(why) => return refuse(&r, "message", why),
    };
    let map_ok = || {
        let ok = r.granted.contains(&PluginPermission::Map);
        if !ok {
            refuse(&r, "map", "the map permission isn't granted (SETTINGS > Plugins)".into());
        }
        ok
    };
    match msg {
        FromPlugin::Subscribe { topics, hz } => {
            let mut subs = r.subs.lock().unwrap();
            let allowed = |t: Topic| {
                let ok = r.granted.contains(&t.permission());
                if !ok {
                    refuse(&r, "subscribe", format!("{t:?} needs the {:?} permission (SETTINGS > Plugins)", t.permission()));
                }
                ok
            };
            subs.telemetry_hz = (topics.contains(&Topic::Telemetry) && allowed(Topic::Telemetry)).then(|| service::clamp_hz(hz));
            subs.telemetry_sent = None;
            subs.telemetry_version = u64::MAX;
            let mission = topics.contains(&Topic::Mission) && allowed(Topic::Mission);
            if mission && !subs.mission {
                r.service.set_latest(Topic::Mission, &mission_message(&services.mission.lock().unwrap()));
            }
            subs.mission = mission;
        }
        FromPlugin::Status { text } => {
            let text: String = text.chars().take(200).collect();
            *r.status.lock().unwrap() = text.clone();
            r.pending.lock().unwrap().status = Some(text);
        }
        FromPlugin::Log { level, text } => log(level, &text),
        FromPlugin::Page { data } => {
            let mut p = r.pending.lock().unwrap();
            if p.pages.len() >= PAGE_QUEUE {
                p.pages.pop_front();
            }
            p.pages.push_back(data);
        }
        FromPlugin::Overlay { id: oid, geojson } => {
            if map_ok() {
                r.pending.lock().unwrap().map.insert(
                    (0, oid.clone()),
                    PluginMapChange::Overlay {
                        plugin: id.into(),
                        id: oid,
                        geojson,
                    },
                );
            }
        }
        FromPlugin::Marker {
            id: mid,
            lat,
            lon,
            label,
            draggable,
        } => {
            if map_ok() {
                if !(lat.is_finite() && lon.is_finite() && lat.abs() <= 90.0 && lon.abs() <= 180.0) {
                    return refuse(&r, "marker", format!("{lat}, {lon} is not a position"));
                }
                let change = PluginMapChange::Marker {
                    plugin: id.into(),
                    id: mid.clone(),
                    lat,
                    lon,
                    label,
                    draggable,
                };
                r.pending.lock().unwrap().map.insert((1, mid), change);
            }
        }
        FromPlugin::RemoveMarker { id: mid } => {
            if map_ok() {
                r.pending
                    .lock()
                    .unwrap()
                    .map
                    .insert((1, mid.clone()), PluginMapChange::RemoveMarker { plugin: id.into(), id: mid });
            }
        }
        FromPlugin::Command { command } => {
            let cmd: PluginCommand = match serde_json::from_value(serde_json::Value::Object(command)) {
                Ok(c) => c,
                Err(e) => return refuse(&r, "command", e.to_string()),
            };
            let r2 = r.clone();
            crate::plugin_commands::run(app, id, cmd, move |result| {
                let mut msg = serde_json::to_value(result).unwrap_or_default();
                msg["type"] = "commandResult".into();
                r2.service.send(&msg);
            });
        }
    }
}

fn on_exit<R: Runtime>(app: &AppHandle<R>, id: &str, exe: &Path, code: Option<i32>) {
    let services = app.state::<Services>();
    let mut running = services.running.lock().unwrap();
    // Only if it is still the one listed (not one started again since).
    if running.get(id).is_some_and(|r| !r.service.running()) {
        running.remove(id);
    }
    drop(running);
    let failed = code != Some(0) && code.is_some();
    let status = match code {
        Some(0) => "Stopped".to_string(),
        Some(c) => mcs_plugin::manifest::explain_exit(exe, code).map_or_else(|| format!("Stopped with exit code {c}"), |why| format!("Stopped: {why}")),
        None => "Stopped".to_string(),
    };
    if failed {
        log::warn!("plugin {id}: its service {}", status.to_lowercase());
    } else {
        log::info!("plugin {id}: its service stopped");
    }
    crate::emit_ui(app, PluginMapChange::Clear { plugin: id.into() });
    crate::emit_ui(
        app,
        PluginServiceState {
            plugin: id.into(),
            state: if failed { ServiceState::Failed } else { ServiceState::Stopped },
            status,
        },
    );
}

/// Every [`PUMP_HZ`]: telemetry to the services that subscribed (when due and changed), and what
/// they sent to the UI. Also starts the services that start with MCS, once.
pub(crate) fn spawn_pump<R: Runtime>(app: AppHandle<R>, hub: Arc<Hub>) {
    std::thread::Builder::new()
        .name("plugin-services".into())
        .spawn(move || {
            let started = Instant::now();
            let mut autostarted = false;
            let period = Duration::from_millis(1000 / PUMP_HZ);
            loop {
                let tick = Instant::now();
                if !autostarted && started.elapsed() >= AUTOSTART_DELAY {
                    autostarted = true;
                    autostart(&app);
                }
                let services = app.state::<Services>();
                let all: Vec<(String, Arc<Running>)> = services.running.lock().unwrap().iter().map(|(k, v)| (k.clone(), v.clone())).collect();
                if all.is_empty() {
                    std::thread::sleep(period);
                    continue;
                }
                let wants_telemetry = all.iter().any(|(_, r)| r.subs.lock().unwrap().telemetry_hz.is_some());
                let snap = wants_telemetry.then(|| hub.snapshot());
                let mut telemetry: Option<serde_json::Value> = None;
                for (id, r) in &all {
                    if let Some(snap) = &snap {
                        let mut subs = r.subs.lock().unwrap();
                        if let Some(hz) = subs.telemetry_hz {
                            let due = subs.telemetry_sent.is_none_or(|t| t.elapsed().as_secs_f64() >= 1.0 / hz - 0.01);
                            if due && subs.telemetry_version != snap.version {
                                let msg = telemetry.get_or_insert_with(|| json!({ "type": "telemetry", "vehicles": snap.vehicles }));
                                r.service.set_latest(Topic::Telemetry, msg);
                                subs.telemetry_sent = Some(Instant::now());
                                subs.telemetry_version = snap.version;
                            }
                        }
                    }
                    let pending = std::mem::take(&mut *r.pending.lock().unwrap());
                    if let Some(status) = pending.status {
                        crate::emit_ui(
                            &app,
                            PluginServiceState {
                                plugin: id.clone(),
                                state: ServiceState::Running,
                                status,
                            },
                        );
                    }
                    for change in pending.map.into_values() {
                        crate::emit_ui(&app, change);
                    }
                    for data in pending.pages {
                        crate::emit_ui(&app, PluginPageMessage { plugin: id.clone(), data });
                    }
                }
                std::thread::sleep(period.saturating_sub(tick.elapsed()));
            }
        })
        .expect("spawn plugin services pump");
}

fn autostart<R: Runtime>(app: &AppHandle<R>) {
    let host = app.state::<PluginHost>();
    for info in host.registry().list() {
        let wanted = info.autostart && info.enabled && info.error.is_none() && info.manifest.as_ref().is_some_and(|m| m.service.is_some());
        if wanted && let Err(e) = start(app, &host, &info) {
            log::warn!("plugin {}: its service didn't start: {e}", info.dir);
        }
    }
}

// ------------------------------------------------------------------ commands

/// Every running service's state (for a UI opened after they started).
#[tauri::command]
pub async fn plugin_services(services: State<'_, Services>) -> Result<Vec<PluginServiceState>, String> {
    let running = services.running.lock().unwrap();
    Ok(running
        .iter()
        .filter(|(_, r)| r.service.running())
        .map(|(id, r)| PluginServiceState {
            plugin: id.clone(),
            state: ServiceState::Running,
            status: r.status.lock().unwrap().clone(),
        })
        .collect())
}

#[tauri::command]
pub async fn plugin_service_start<R: Runtime>(app: AppHandle<R>, id: String) -> Result<(), String> {
    let host = app.state::<PluginHost>();
    let info = host.registry().find(&id)?;
    start(&app, &host, &info)
}

#[tauri::command]
pub async fn plugin_service_stop(services: State<'_, Services>, id: String) -> Result<(), String> {
    services.stop(&id);
    Ok(())
}

/// The PLAN mission changed (unsaved edits included; `None`: empty): to the services that
/// subscribed to it.
#[tauri::command]
pub async fn plugins_mission(services: State<'_, Services>, mission: Option<Mission>) -> Result<(), String> {
    let msg = mission_message(&mission);
    *services.mission.lock().unwrap() = mission;
    for r in services.running.lock().unwrap().values() {
        if r.subs.lock().unwrap().mission {
            r.service.set_latest(Topic::Mission, &msg);
        }
    }
    Ok(())
}

/// Plugin `id`'s page posted `data` for its service.
#[tauri::command]
pub async fn plugin_page_to_service(services: State<'_, Services>, id: String, data: serde_json::Value) -> Result<(), String> {
    let r = services.get(&id).ok_or("its service isn't running")?;
    r.service.send(&json!({ "type": "page", "data": data }));
    Ok(())
}

/// The user dragged marker `marker` of plugin `id`'s service.
#[tauri::command]
pub async fn plugin_marker_moved(services: State<'_, Services>, id: String, marker: String, lat: f64, lon: f64) -> Result<(), String> {
    if let Some(r) = services.get(&id) {
        r.service.send(&json!({ "type": "markerMoved", "id": marker, "lat": lat, "lon": lon }));
    }
    Ok(())
}
