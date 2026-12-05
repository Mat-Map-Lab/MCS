//! Plugins (`mcs-plugin`): running them and serving their pages.
//!
//! Phase 0: one hard-wired plugin, AntennaLOS (`plugins\antenna-los\AntennaLOS.exe` in
//! `mcs_plugin::paths::plugins_dir`), run on the PLAN mission from the "Antenna LOS" panel. MCS
//! writes the mission, fetches missing terrain with its own downloader (so the maps' Online box
//! decides; the plugin never downloads), runs it, and the panel shows the page it wrote, served
//! by `mcsplugin://` into a sandboxed iframe.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use mcs_map::srtm::{self, Srtm, Terrain};
use mcs_plugin::paths;
use mcs_plugin::run::{Ended, RunSpec, Stream, Supervisor};
use mcs_vehicle::mission::{Mission, MissionItem};
use mcs_vehicle::wpfile;
use serde::Serialize;
use tauri::http::Response;
use tauri::{AppHandle, Manager, State};

use crate::AppState;

const ANTENNA_LOS: &str = "antenna-los";
/// A run that takes longer is stuck: killed.
const RUN_TIMEOUT: Duration = Duration::from_secs(300);
/// AntennaLOS loads terrain this far around the mission (its `--pad-km` default), so the GCS
/// can be moved around in its page.
const PAD_M: f64 = 3000.0;
/// How long to wait for missing terrain squares to download.
const TERRAIN_WAIT: Duration = Duration::from_secs(180);
/// Plugin output lines written to the system log per run; the panel still shows them all.
const LOG_LINES: usize = 200;

/// Plugin pages may run their own scripts and nothing else: no network, no forms, no popups, no
/// navigating MCS (the `sandbox` here holds even if the page is opened outside the panel's
/// sandboxed iframe).
const PAGE_CSP: &str = "sandbox allow-scripts; default-src 'none'; script-src 'unsafe-inline' 'unsafe-eval' blob:; \
    style-src 'unsafe-inline'; img-src data: blob:; font-src data:; worker-src blob:; connect-src 'none'";

/// Runs plugins one at a time.
pub(crate) struct PluginHost {
    supervisor: Supervisor,
    busy: AtomicBool,
    cancel: AtomicBool,
}

impl PluginHost {
    pub fn new() -> Self {
        Self { supervisor: Supervisor::new(), busy: AtomicBool::new(false), cancel: AtomicBool::new(false) }
    }
}

/// A line a running plugin printed (or MCS's own step while preparing its run).
#[derive(Clone, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub(crate) struct PluginProgress {
    plugin: String,
    line: String,
}

/// A finished run.
#[derive(Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub(crate) struct PluginRunResult {
    /// The page to show, as a path under the `mcsplugin://` protocol (`antenna-los/out.html`).
    page: String,
    /// How long the run took, s.
    seconds: f64,
}

/// Run AntennaLOS on `mission` (the PLAN mission, unsaved edits included). Progress comes as
/// `plugin-progress` events.
#[tauri::command]
pub async fn plugin_antenna_los_run(
    app: AppHandle,
    state: State<'_, AppState>,
    host: State<'_, PluginHost>,
    mission: Mission,
) -> Result<PluginRunResult, String> {
    if host.busy.swap(true, Ordering::SeqCst) {
        return Err("AntennaLOS is already running".into());
    }
    host.cancel.store(false, Ordering::SeqCst);
    let srtm = state.srtm.clone();
    // The worker thread gets the host from the app handle: `State` borrows this call.
    let handle = app.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        let host = handle.state::<PluginHost>();
        run_antenna_los(&handle, &host, &srtm, &mission)
    })
    .await
    .map_err(|e| e.to_string());
    host.busy.store(false, Ordering::SeqCst);
    result?
}

/// Stop the plugin that is running (if any).
#[tauri::command]
pub async fn plugin_cancel(host: State<'_, PluginHost>) -> Result<(), String> {
    host.cancel.store(true, Ordering::SeqCst);
    Ok(())
}

fn run_antenna_los(app: &AppHandle, host: &PluginHost, srtm: &Srtm, mission: &Mission) -> Result<PluginRunResult, String> {
    let started = Instant::now();
    let say = |line: &str| crate::emit_ui(app, PluginProgress { plugin: ANTENNA_LOS.into(), line: line.into() });

    let exe = paths::plugins_dir().join(ANTENNA_LOS).join("AntennaLOS.exe");
    if !exe.is_file() {
        return Err(format!("AntennaLOS is not installed: put AntennaLOS.exe in {}", exe.parent().unwrap().display()));
    }
    let points = nav_points(mission);
    if points.len() < 2 {
        return Err("The mission needs a home position and at least one waypoint.".into());
    }
    let dir = paths::runs_dir().join(ANTENNA_LOS);
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let out = dir.join("out.html");
    let _ = std::fs::remove_file(&out);
    let wp = dir.join("mission.waypoints");
    std::fs::write(&wp, wpfile::write(mission)).map_err(|e| format!("{}: {e}", wp.display()))?;

    let ocean = fetch_terrain(srtm, &points, host, &say)?;

    let mut args = vec![
        path_arg(&wp),
        "-o".into(),
        path_arg(&out),
        "--no-open".into(),
        "--srtm-dir".into(),
        path_arg(&srtm.dir()),
    ];
    if ocean {
        args.push("--allow-missing-terrain".into());
    }
    say("Starting AntennaLOS");
    log::info!("plugin {ANTENNA_LOS}: {} {}", exe.display(), args.join(" "));
    let spec = RunSpec { exe, args, cwd: dir.clone(), timeout: RUN_TIMEOUT };
    let mut logged = 0;
    let mut errors: Vec<String> = Vec::new();
    let ended = host.supervisor.run(&spec, &host.cancel, |stream, line| {
        say(line);
        if logged < LOG_LINES {
            logged += 1;
            match stream {
                Stream::Stdout => log::info!("plugin {ANTENNA_LOS}: {line}"),
                Stream::Stderr => log::warn!("plugin {ANTENNA_LOS}: {line}"),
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
    match ended {
        Ended::Exited(Some(0)) if out.is_file() => {
            log::info!("plugin {ANTENNA_LOS}: done in {seconds:.1} s");
            Ok(PluginRunResult { page: format!("{ANTENNA_LOS}/out.html"), seconds })
        }
        Ended::Exited(code) => {
            let why = if errors.is_empty() { format!("it stopped with exit code {code:?}") } else { errors.join("\n") };
            Err(format!("AntennaLOS failed: {why}"))
        }
        Ended::TimedOut => Err(format!("AntennaLOS took over {} s and was stopped", RUN_TIMEOUT.as_secs())),
        Ended::Cancelled => Err("Cancelled".into()),
    }
}

/// Home and every navigation point with a position (lat, lon in degrees).
fn nav_points(mission: &Mission) -> Vec<(f64, f64)> {
    const GLOBAL_FRAMES: [u8; 6] = [0, 3, 5, 6, 10, 11];
    let positional = |i: &MissionItem| {
        // MAV_CMD_NAV_* (16-95) in a global frame, not 0,0 ("here" on TAKEOFF).
        i.command >= 16 && i.command <= 95 && GLOBAL_FRAMES.contains(&i.frame) && (i.x != 0.0 || i.y != 0.0)
    };
    mission.home.iter().chain(mission.items.iter()).filter(|i| positional(i)).map(|i| (i.x, i.y)).collect()
}

/// The 1° terrain squares around `points` (with [`PAD_M`]), downloaded first when missing and the
/// maps are online. Returns whether any of them is ocean (no tile exists).
fn fetch_terrain(srtm: &Srtm, points: &[(f64, f64)], host: &PluginHost, say: &dyn Fn(&str)) -> Result<bool, String> {
    let (mut s, mut n, mut w, mut e) = (90.0f64, -90.0f64, 180.0f64, -180.0f64);
    for &(lat, lon) in points {
        s = s.min(lat);
        n = n.max(lat);
        w = w.min(lon);
        e = e.max(lon);
    }
    let pad_lat = PAD_M / 111_320.0;
    let pad_lon = PAD_M / (111_320.0 * ((s + n) / 2.0).to_radians().cos().max(0.05));
    let (s, n, w, e) = (s - pad_lat, n + pad_lat, w - pad_lon, e + pad_lon);
    let mut ocean = false;
    let mut offline = Vec::new();
    for la in s.floor() as i32..=n.floor() as i32 {
        for lo in w.floor() as i32..=e.floor() as i32 {
            let name = srtm::tile_name(la, lo);
            let waited = Instant::now();
            let mut said = false;
            loop {
                if host.cancel.load(Ordering::SeqCst) {
                    return Err("Cancelled".into());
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
                    // Missing at the centre can be a void in a tile that is there: AntennaLOS fills those.
                    Terrain::Height(_) | Terrain::Missing => break,
                }
            }
        }
    }
    if !offline.is_empty() {
        return Err(format!(
            "Terrain {} is not on this PC and the maps are offline: turn the maps' Online box on, or copy the tiles into {}.",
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
    let Some(path): Option<PathBuf> = paths::resolve(&paths::runs_dir(), url_path) else {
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
