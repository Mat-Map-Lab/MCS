//! Plugins (`mcs-plugin`): the list (SYSTEM > Plugins), running them, serving their pages.
//!
//! A run: MCS clears the plugin's run folder, writes what its manifest asks for (the PLAN mission
//! as `mission.waypoints`, terrain fetched by MCS's own downloader so the network state decides;
//! the plugin never downloads), `job.json`, fills in its arguments and runs it through the
//! `Supervisor`. Its lines come to the UI as `plugin-progress` events; its page is served by
//! `mcsplugin://` into a sandboxed iframe (Plugin panel).

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use mcs_map::srtm::{self, Srtm, Terrain};
use mcs_plugin::manifest::{PluginInput, PluginParamValue, PluginPermission};
use mcs_plugin::paths;
use mcs_plugin::registry::{PluginInfo, Registry};
use mcs_plugin::run::{Ended, RunSpec, Stream, Supervisor};
use mcs_vehicle::mission::{Mission, MissionItem};
use mcs_vehicle::wpfile;
use serde::Serialize;
use tauri::http::Response;
use tauri::{AppHandle, Manager, Runtime, State};

use crate::AppState;

/// How long to wait for missing terrain squares to download.
const TERRAIN_WAIT: Duration = Duration::from_secs(180);
/// Plugin output lines written to the system log per run; the UI still gets them all.
const LOG_LINES: usize = 200;

/// Plugin pages may run their own scripts and nothing else: no network, no forms, no popups, no
/// navigating MCS (the `sandbox` here holds even if the page is opened outside the panel's
/// sandboxed iframe). Images, fonts, video and audio only from inside the page (`data:`, `blob:`).
const PAGE_CSP: &str = "sandbox allow-scripts; default-src 'none'; script-src 'unsafe-inline' 'unsafe-eval' blob:; \
    style-src 'unsafe-inline'; img-src data: blob:; media-src data: blob:; font-src data:; worker-src blob:; \
    connect-src 'none'";

/// The plugin list and the runs going on (one per plugin at a time).
pub(crate) struct PluginHost {
    supervisor: Supervisor,
    registry: Registry,
    plugins_dir: PathBuf,
    runs_dir: PathBuf,
    /// Cancel flags of the running plugins, by id.
    running: Mutex<HashMap<String, Arc<AtomicBool>>>,
}

impl PluginHost {
    /// In MCS's plugin home (`mcs_plugin::paths::home`).
    pub fn new() -> Self {
        Self::at(&paths::home())
    }

    /// With `plugins.json`, `plugins\` and `plugin-runs\` in `home` (tests: a scratch folder).
    pub fn at(home: &Path) -> Self {
        let plugins_dir = home.join("plugins");
        Self {
            supervisor: Supervisor::new(),
            registry: Registry::open(home.join("plugins.json"), plugins_dir.clone()),
            plugins_dir,
            runs_dir: home.join("plugin-runs"),
            running: Mutex::new(HashMap::new()),
        }
    }

    pub fn supervisor(&self) -> &Supervisor {
        &self.supervisor
    }

    pub fn registry(&self) -> &Registry {
        &self.registry
    }
}

/// Stop the service of the plugin in `dir` if it runs (it was started with what just changed).
fn stop_service_of(services: &crate::plugin_services::Services, host: &PluginHost, dir: &str) {
    let id = host.registry.list().into_iter().find(|p| p.dir == dir).and_then(|p| p.manifest).map(|m| m.id);
    if let Some(id) = id {
        services.stop(&id);
    }
}

/// Who wrote a line of a run's log.
#[derive(Clone, Copy, Serialize, PartialEq, Eq)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "lowercase")]
pub(crate) enum PluginLineKind {
    /// The plugin's standard output.
    Out,
    /// Its error output.
    Err,
    /// MCS, about the run (preparing, terrain, started, finished).
    Mcs,
}

/// A line of a plugin run's log.
#[derive(Clone, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub(crate) struct PluginProgress {
    plugin: String,
    kind: PluginLineKind,
    line: String,
}

/// A finished run.
#[derive(Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub(crate) struct PluginRunResult {
    /// The page to show, as a path under the `mcsplugin://` protocol (`antenna-los/out.html`);
    /// `null` for a plugin without a page.
    page: Option<String>,
    /// How long the run took, s.
    seconds: f64,
}

// ------------------------------------------------------------------ the list

#[tauri::command]
pub async fn plugins_list(host: State<'_, PluginHost>) -> Result<Vec<PluginInfo>, String> {
    Ok(host.registry.list())
}

/// MCS's own plugins folder (every folder in it with a manifest is listed).
#[tauri::command]
pub async fn plugins_folder(host: State<'_, PluginHost>) -> Result<String, String> {
    Ok(host.plugins_dir.display().to_string())
}

/// Add the plugin in a folder the user chose (turned on).
#[tauri::command]
pub async fn plugin_add(host: State<'_, PluginHost>, dir: String) -> Result<PluginInfo, String> {
    host.registry.add(Path::new(&dir))
}

#[tauri::command]
pub async fn plugin_remove(host: State<'_, PluginHost>, dir: String) -> Result<(), String> {
    host.registry.remove(Path::new(&dir))
}

#[tauri::command]
pub async fn plugin_set_enabled(
    host: State<'_, PluginHost>,
    services: State<'_, crate::plugin_services::Services>,
    dir: String,
    enabled: bool,
) -> Result<(), String> {
    if !enabled {
        stop_service_of(&services, &host, &dir);
    }
    host.registry.set_enabled(Path::new(&dir), enabled)
}

/// The permissions the user grants (a running service is stopped: it started with the old ones).
#[tauri::command]
pub async fn plugin_set_granted(
    host: State<'_, PluginHost>,
    services: State<'_, crate::plugin_services::Services>,
    dir: String,
    granted: Vec<PluginPermission>,
) -> Result<(), String> {
    stop_service_of(&services, &host, &dir);
    host.registry.set_granted(Path::new(&dir), granted)
}

/// Start the plugin's service with MCS (after the first frame), not only from SYSTEM > Plugins.
#[tauri::command]
pub async fn plugin_set_autostart(host: State<'_, PluginHost>, dir: String, autostart: bool) -> Result<(), String> {
    host.registry.set_autostart(Path::new(&dir), autostart)
}

/// Let the plugin's vehicle commands go without asking each time (arm / disarm still ask).
#[tauri::command]
pub async fn plugin_set_send_without_asking(host: State<'_, PluginHost>, dir: String, on: bool) -> Result<(), String> {
    host.registry.set_send_without_asking(Path::new(&dir), on)
}

/// "Send without asking" also while the vehicle is armed.
#[tauri::command]
pub async fn plugin_set_send_without_asking_armed(host: State<'_, PluginHost>, dir: String, on: bool) -> Result<(), String> {
    host.registry.set_send_without_asking_armed(Path::new(&dir), on)
}

/// The user's param values (SI); a param left out goes back to its default.
#[tauri::command]
pub async fn plugin_set_values(host: State<'_, PluginHost>, dir: String, values: BTreeMap<String, PluginParamValue>) -> Result<(), String> {
    host.registry.set_values(Path::new(&dir), values)
}

// ------------------------------------------------------------------ runs

/// Run plugin `id`. `mission`: the PLAN mission (unsaved edits included), for a plugin whose
/// inputs include it. Progress comes as `plugin-progress` events.
#[tauri::command]
pub async fn plugin_run<R: Runtime>(app: AppHandle<R>, state: State<'_, AppState>, id: String, mission: Option<Mission>) -> Result<PluginRunResult, String> {
    let host = app.state::<PluginHost>();
    let info = host.registry.find(&id)?;
    let cancel = Arc::new(AtomicBool::new(false));
    {
        let mut running = host.running.lock().unwrap();
        if running.contains_key(&id) {
            return Err(format!("{} is already running", info.manifest.as_ref().map_or(id.as_str(), |m| &m.name)));
        }
        running.insert(id.clone(), cancel.clone());
    }
    // Plugins read `.hgt` files: always the SRTM folder, whichever terrain the user chose.
    let srtm = state.terrain.srtm().clone();
    // The worker gets the host from the app handle: `State` borrows this call.
    let handle = app.clone();
    let run_id = id.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        let host = handle.state::<PluginHost>();
        run(&handle, &host, &info, &srtm, mission.as_ref(), &cancel)
    })
    .await
    .map_err(|e| e.to_string());
    host.running.lock().unwrap().remove(&run_id);
    let result = result?;
    if let Err(e) = &result {
        log::warn!("plugin {id}: {e}");
    }
    result
}

/// Stop plugin `id`'s run (if it is running).
#[tauri::command]
pub async fn plugin_cancel(host: State<'_, PluginHost>, id: String) -> Result<(), String> {
    if let Some(flag) = host.running.lock().unwrap().get(&id) {
        flag.store(true, Ordering::SeqCst);
    }
    Ok(())
}

fn run<R: Runtime>(
    app: &AppHandle<R>,
    host: &PluginHost,
    info: &PluginInfo,
    srtm: &Srtm,
    mission: Option<&Mission>,
    cancel: &AtomicBool,
) -> Result<PluginRunResult, String> {
    let started = Instant::now();
    let m = info.manifest.as_ref().expect("registry.find gives working plugins");
    let id = m.id.as_str();
    let say = |kind: PluginLineKind, line: &str| {
        crate::emit_ui(
            app,
            PluginProgress {
                plugin: id.to_string(),
                kind,
                line: line.to_string(),
            },
        );
    };
    let mcs = |line: &str| say(PluginLineKind::Mcs, line);
    mcs("Preparing");

    // A fresh run folder: nothing left from the last run can be mistaken for this one's.
    let dir = host.runs_dir.join(id);
    if dir.exists() {
        std::fs::remove_dir_all(&dir).map_err(|e| format!("could not clear {}: {e}", dir.display()))?;
    }
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let plugin_dir = PathBuf::from(&info.dir);
    let mut builtin: BTreeMap<&str, String> = BTreeMap::new();
    builtin.insert("run", path_arg(&dir));
    builtin.insert("plugin", path_arg(&plugin_dir));
    let job_path = dir.join("job.json");
    builtin.insert("job", path_arg(&job_path));

    let mut job = serde_json::json!({ "protocol": mcs_plugin::manifest::PROTOCOL, "plugin": id, "run": dir });
    let mut ocean = false;
    let points = mission.map(nav_points).unwrap_or_default();
    if m.inputs.contains(&PluginInput::Mission) {
        let mission = mission
            .filter(|_| points.len() >= 2)
            .ok_or("This plugin needs a mission with a home position and at least one waypoint (PLAN).")?;
        let wp = dir.join("mission.waypoints");
        std::fs::write(&wp, wpfile::write(mission)).map_err(|e| format!("{}: {e}", wp.display()))?;
        builtin.insert("mission", path_arg(&wp));
        job["mission"] = serde_json::json!(wp);
        if let Some(h) = &mission.home {
            job["home"] = serde_json::json!({ "lat": h.x, "lon": h.y, "altM": h.z });
        }
    }
    if m.inputs.contains(&PluginInput::Terrain) {
        if !points.is_empty() {
            ocean = fetch_terrain(srtm, &points, m.terrain_margin_m, cancel, &mcs)?;
        }
        builtin.insert("terrainDir", path_arg(&srtm.dir()));
        job["terrainDir"] = serde_json::json!(srtm.dir());
        job["terrainHasOcean"] = serde_json::json!(ocean);
    }
    job["params"] = serde_json::json!(info.values);
    std::fs::write(&job_path, serde_json::to_string_pretty(&job).unwrap()).map_err(|e| format!("{}: {e}", job_path.display()))?;

    let exe = PathBuf::from(info.exe.as_ref().expect("registry.find gives working plugins"));
    let args = m.expand_args(&builtin, &info.values);
    log::info!("plugin {id}: {} {}", exe.display(), args.join(" "));
    mcs(&format!("Starting {}", m.name));
    let spec = RunSpec {
        exe,
        args,
        cwd: dir.clone(),
        timeout: Duration::from_secs(m.timeout_s.into()),
        env: vec![
            // Python buffers output into a pipe: lines would only arrive at the end.
            ("PYTHONUNBUFFERED".into(), "1".into()),
            ("MCS_PLUGIN_RUN".into(), path_arg(&dir)),
            ("MCS_PLUGIN_JOB".into(), path_arg(&job_path)),
        ],
    };
    let mut logged = 0;
    let mut errors: Vec<String> = Vec::new();
    let ended = host.supervisor.run(&spec, cancel, |stream, line| {
        let kind = if stream == Stream::Stderr { PluginLineKind::Err } else { PluginLineKind::Out };
        say(kind, line);
        if logged < LOG_LINES {
            logged += 1;
            match stream {
                Stream::Stdout => log::info!("plugin {id}: {line}"),
                Stream::Stderr => log::warn!("plugin {id}: {line}"),
            }
        }
        if stream == Stream::Stderr {
            errors.push(line.to_string());
            if errors.len() > 10 {
                errors.remove(0);
            }
        }
    })?;
    let seconds = started.elapsed().as_secs_f64();
    let name = &m.name;
    match ended {
        Ended::Exited(Some(0)) => {
            let page = match &m.page {
                Some(page) if dir.join(page).is_file() => Some(format!("{id}/{}", page.replace('\\', "/"))),
                Some(page) => return Err(format!("{name} finished but wrote no {page} in its run folder")),
                None => None,
            };
            mcs(&format!("Done in {seconds:.1} s"));
            log::info!("plugin {id}: done in {seconds:.1} s");
            Ok(PluginRunResult { page, seconds })
        }
        Ended::Exited(code) => {
            let why = if let Some(why) = mcs_plugin::manifest::explain_exit(&spec.exe, code) {
                why
            } else if errors.is_empty() {
                format!("it stopped with exit code {}", code.map_or("none".into(), |c| c.to_string()))
            } else {
                errors.join("\n")
            };
            Err(format!("{name} failed: {why}"))
        }
        Ended::TimedOut => Err(format!("{name} took over {} s and was stopped", m.timeout_s)),
        Ended::Canceled => Err("Canceled".into()),
    }
}

/// Home and every navigation point with a position (lat, lon in degrees).
fn nav_points(mission: &Mission) -> Vec<(f64, f64)> {
    const GLOBAL_FRAMES: [u8; 6] = [0, 3, 5, 6, 10, 11];
    let positional = |i: &MissionItem| {
        // MAV_CMD_NAV_* (16-95) in a global frame, not 0,0 ("here" on TAKEOFF).
        (16..=95).contains(&i.command) && GLOBAL_FRAMES.contains(&i.frame) && (i.x != 0.0 || i.y != 0.0)
    };
    mission
        .home
        .iter()
        .chain(mission.items.iter())
        .filter(|i| positional(i))
        .map(|i| (i.x, i.y))
        .collect()
}

/// The 1° terrain squares around `points` (with `margin_m`), downloaded first when missing and the
/// maps are online. Returns whether any of them is ocean (no tile exists).
fn fetch_terrain(srtm: &Srtm, points: &[(f64, f64)], margin_m: f64, cancel: &AtomicBool, say: &dyn Fn(&str)) -> Result<bool, String> {
    let (mut s, mut n, mut w, mut e) = (90.0f64, -90.0f64, 180.0f64, -180.0f64);
    for &(lat, lon) in points {
        s = s.min(lat);
        n = n.max(lat);
        w = w.min(lon);
        e = e.max(lon);
    }
    let pad_lat = margin_m / 111_320.0;
    let pad_lon = margin_m / (111_320.0 * ((s + n) / 2.0).to_radians().cos().max(0.05));
    let (s, n, w, e) = ((s - pad_lat).max(-90.0), (n + pad_lat).min(89.999), w - pad_lon, e + pad_lon);
    let mut ocean = false;
    let mut offline = Vec::new();
    for la in s.floor() as i32..=n.floor() as i32 {
        for lo in w.floor() as i32..=e.floor() as i32 {
            let name = srtm::tile_name(la, lo);
            let waited = Instant::now();
            let mut said = false;
            loop {
                if cancel.load(Ordering::SeqCst) {
                    return Err("Canceled".into());
                }
                match srtm.lookup(la as f64 + 0.5, lo as f64 + 0.5, true) {
                    Terrain::Downloading if waited.elapsed() < TERRAIN_WAIT => {
                        if !said {
                            say(&format!("Downloading terrain {name}"));
                            said = true;
                        }
                        std::thread::sleep(Duration::from_millis(500));
                    }
                    Terrain::Downloading => return Err(format!("Terrain {name} is still downloading; try again shortly.")),
                    Terrain::Ocean => {
                        ocean = true;
                        break;
                    }
                    Terrain::Offline => {
                        offline.push(name);
                        break;
                    }
                    // Missing at the center can be a void in a tile that is there: plugins fill those.
                    Terrain::Height(_) | Terrain::Missing => break,
                }
            }
        }
    }
    if !offline.is_empty() {
        return Err(format!(
            "Terrain {} is not on this PC and it can't be downloaded now (MCS is offline, or ArduPilot terrain is off in SETTINGS > Online services): go online, or copy the tiles into {}.",
            offline.join(", "),
            srtm.dir().display()
        ));
    }
    Ok(ocean)
}

fn path_arg(p: &Path) -> String {
    p.display().to_string()
}

/// `mcsplugin://localhost/<plugin>/<file…>` (on Windows `http://mcsplugin.localhost/…`): a file a
/// plugin run wrote, under [`PAGE_CSP`].
pub(crate) fn plugin_response(url_path: &str) -> Response<Vec<u8>> {
    let not_found = || Response::builder().status(404).body(Vec::new()).unwrap();
    let Some(path) = paths::resolve(&paths::runs_dir(), url_path) else {
        return not_found();
    };
    match std::fs::read(&path) {
        Ok(body) => Response::builder()
            .header("Content-Type", paths::content_type(&path))
            .header("Content-Security-Policy", PAGE_CSP)
            .header("X-Content-Type-Options", "nosniff")
            .header("Cache-Control", "no-store")
            .body(body)
            .unwrap(),
        Err(_) => not_found(),
    }
}
