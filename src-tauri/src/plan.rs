//! PLAN screen commands: mission catalog, vehicle transfer (mission / fence / rally), files,
//! the plan kept across restarts (`.mission`), KML import, terrain (lookups, the maps' terrain
//! overlay range).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use mcs_map::antenna_los::{self, LosAntenna, LosRadio, LosResult};
use mcs_map::srtm::Terrain;
use mcs_map::terrain_heatmap::TerrainRange;
use mcs_map::terrain_source::{TerrainDataset, TerrainUse};
use mcs_vehicle::convert::LogKind;
use mcs_vehicle::kml;
use mcs_vehicle::mission::{self, Mission, MissionKind};
use mcs_vehicle::mission_commands::{self, Catalog};
use mcs_vehicle::missionfile::{self, ExportFormat, LoadedFile, PlanFile};
use mcs_vehicle::qgcplan::QgcVehicle;
use mcs_vehicle::wpfile;
use serde::Serialize;
use tauri::{AppHandle, State};

use crate::AppState;

#[derive(Clone, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub(crate) struct TransferProgress {
    op: TransferOp,
    kind: MissionKind,
    done: usize,
    total: usize,
}

#[derive(Clone, Copy, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "lowercase")]
pub(crate) enum TransferOp {
    Download,
    Upload,
}

/// How long a mission transfer waits for the one before it (a read from another screen: the
/// MCS window and a web browser each read the vehicle's lists when it appears) before giving up.
const TRANSFER_WAIT: std::time::Duration = std::time::Duration::from_secs(60);

/// Takes the mission-transfer lock, waiting up to `wait` for the transfer holding it. Waiting
/// (rather than refusing at once) keeps two screens reading together from refusing each other's
/// reads over and over.
async fn take_turn(busy: &AtomicBool, wait: std::time::Duration) -> Result<(), String> {
    let since = std::time::Instant::now();
    while busy.swap(true, Ordering::SeqCst) {
        if since.elapsed() >= wait {
            return Err("another mission transfer is in progress".into());
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    Ok(())
}

/// Runs a mission transfer on a worker thread, one at a time (waiting its turn), reporting
/// progress as `mission-progress` events.
async fn transfer<T: Send + 'static>(
    app: AppHandle,
    state: &AppState,
    op: TransferOp,
    kind: MissionKind,
    f: impl FnOnce(&mcs_vehicle::hub::Hub, u64, &(dyn Fn(usize, usize) + Sync)) -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    // The link it was asked on: another opened while it waited and the same system id may be
    // another vehicle, so it isn't run; once running, every message goes out on that link only
    // (`mission::download_on` / `upload_on`).
    let link = state.hub.link_id();
    take_turn(&state.mission_busy, TRANSFER_WAIT).await?;
    if state.hub.link_id() != link {
        state.mission_busy.store(false, Ordering::SeqCst);
        return Err("the link changed while this waited for another transfer: nothing was sent".into());
    }
    let hub = state.hub.clone();
    let busy = state.mission_busy.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        let progress = |done, total| {
            crate::emit_ui(&app, TransferProgress { op, kind, done, total });
        };
        f(&hub, link, &progress)
    })
    .await
    .map_err(|e| e.to_string());
    busy.store(false, Ordering::SeqCst);
    result?
}

#[tauri::command]
pub async fn mission_catalog() -> Catalog {
    mission_commands::catalog()
}

#[tauri::command]
pub async fn mission_download(app: AppHandle, state: State<'_, AppState>, sysid: u8, kind: MissionKind) -> Result<Mission, String> {
    transfer(app, &state, TransferOp::Download, kind, move |hub, link, p| {
        mission::download_on(hub, link, sysid, kind, p)
    })
    .await
}

#[tauri::command]
pub async fn mission_upload(app: AppHandle, state: State<'_, AppState>, sysid: u8, kind: MissionKind, mission: Mission) -> Result<(), String> {
    transfer(app, &state, TransferOp::Upload, kind, move |hub, link, p| {
        mission::upload_on(hub, link, sysid, kind, &mission, p)
    })
    .await
}

/// New target altitude only (Actions tab "Change Altitude"): meters in `frame` (3 relative to
/// home, 0 MSL, 10 terrain). Shares the mission-transfer lock, since both use MISSION_ACK.
#[tauri::command]
pub async fn change_altitude(state: State<'_, AppState>, sysid: u8, alt: f32, frame: u8) -> Result<(), String> {
    if state.mission_busy.swap(true, Ordering::SeqCst) {
        return Err("a mission transfer is in progress; try again when it has finished".into());
    }
    let hub = state.hub.clone();
    let busy = state.mission_busy.clone();
    let result = tauri::async_runtime::spawn_blocking(move || mission::change_altitude(&hub, sysid, alt, frame))
        .await
        .map_err(|e| e.to_string());
    busy.store(false, Ordering::SeqCst);
    result?
}

/// Fly to a point and hold there (DATA map right-click "Fly To Here" / "Fly To Here Alt"): Guided
/// mode, then the point as a guided target. `alt` in meters in `frame` (3 relative to home, 0
/// MSL, 10 terrain). Shares the mission-transfer lock, since it uses MISSION_ACK. Returns the
/// Guided mode number: the DATA map shows the point while the vehicle stays in that mode.
#[tauri::command]
pub async fn fly_to(state: State<'_, AppState>, sysid: u8, lat: f64, lon: f64, alt: f32, frame: u8) -> Result<u32, String> {
    if state.mission_busy.swap(true, Ordering::SeqCst) {
        return Err("a mission transfer is in progress; try again when it has finished".into());
    }
    let hub = state.hub.clone();
    let busy = state.mission_busy.clone();
    let result = tauri::async_runtime::spawn_blocking(move || mission::fly_to(&hub, sysid, lat, lon, alt, frame))
        .await
        .map_err(|e| e.to_string());
    busy.store(false, Ordering::SeqCst);
    result?
}

/// A plan file the user opened: a `.mission` file (the whole plan) or a `.waypoints` file
/// (missions, fences and rally points alike, as Mission Planner writes them, home line first),
/// told apart by its contents.
/// Flight logs (by extension: their contents are binary): the lists they hold.
#[tauri::command]
pub async fn plan_load_file(path: String) -> Result<LoadedFile, String> {
    tauri::async_runtime::spawn_blocking(move || {
        if let Some(f) = load_log(Path::new(&path)) {
            return f.map_err(|e| format!("{path}: {e}"));
        }
        let text = std::fs::read_to_string(&path).map_err(|e| format!("{path}: {e}"))?;
        missionfile::parse_any(&text).map_err(|e| format!("{path}: {e}"))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// A DataFlash (`.bin`, `.log`) or telemetry (`.tlog`) log's lists; None: not a log by its name.
pub(crate) fn load_log(path: &Path) -> Option<Result<LoadedFile, String>> {
    Some(match mcs_vehicle::convert::log_kind(path)? {
        LogKind::DataFlash => mcs_dataflash::log::Log::open(path).map(|log| {
            let (mission, warnings) = log.mission_items();
            LoadedFile::Log { mission, warnings }
        }),
        LogKind::Telemetry => std::fs::read(path).map_err(|e| e.to_string()).map(|data| {
            let t = mission::from_tlog(&data);
            let mut warnings = Vec::new();
            if t.mission.is_none() && t.fence.is_none() && t.rally.is_none() {
                warnings.push("The log holds no complete mission, fence or rally point transfer.".into());
            }
            LoadedFile::Log {
                mission: mcs_vehicle::convert::join_lists([t.mission, t.fence, t.rally]),
                warnings,
            }
        }),
    })
}

/// Save the whole plan as a `.mission` file.
#[tauri::command]
pub async fn plan_save_file(path: String, plan: PlanFile) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || write_whole(Path::new(&path), missionfile::write(&plan, GENERATOR).as_bytes()))
        .await
        .map_err(|e| e.to_string())?
}

/// Which of these files exist (Export asks before replacing the other files of a set). Off the
/// UI thread: a network share can take a while to answer.
#[tauri::command]
pub async fn plan_files_existing(paths: Vec<String>) -> Result<Vec<String>, String> {
    tauri::async_runtime::spawn_blocking(move || paths.into_iter().filter(|p| Path::new(p).exists()).collect())
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn mission_save_file(path: String, mission: Mission) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || write_whole(Path::new(&path), wpfile::write(&mission).as_bytes()))
        .await
        .map_err(|e| e.to_string())?
}

/// What wrote a `.mission` file ("MCS 0.5.0").
const GENERATOR: &str = concat!("MCS ", env!("CARGO_PKG_VERSION"));

/// Where the plan is kept between runs: `%LOCALAPPDATA%\MCS\plan.mission` (macOS:
/// `~/Library/Application Support/MCS`, Linux: `$XDG_DATA_HOME/MCS` or `~/.local/share/MCS`), or
/// `MCS_PLAN_FILE` (driving MCS from a script, so the user's own plan is never touched).
pub(crate) fn autosave_path() -> Option<PathBuf> {
    if let Some(f) = std::env::var_os("MCS_PLAN_FILE") {
        return Some(PathBuf::from(f));
    }
    let var = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from);
    let dir = var("LOCALAPPDATA").or_else(|| {
        let home = var("HOME");
        if cfg!(target_os = "macos") {
            home.map(|h| h.join("Library").join("Application Support"))
        } else {
            var("XDG_DATA_HOME").or_else(|| home.map(|h| h.join(".local").join("share")))
        }
    })?;
    Some(dir.join("MCS").join("plan.mission"))
}

/// Set when a kept plan that couldn't be read couldn't be moved aside either: autosave then
/// leaves the file alone (it is the only copy) until MCS starts again.
static KEEP_OFF: AtomicBool = AtomicBool::new(false);

/// What `plan_restore` found.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub(crate) struct PlanRestore {
    /// The plan as it was left; null when none was kept (first run) or it couldn't be read.
    plan: Option<PlanFile>,
    /// Why a kept plan couldn't be read, and where it was moved (for the user); null if it could.
    problem: Option<String>,
    /// The unreadable file is still in the kept plan's place: autosave must not replace it.
    #[serde(skip)]
    #[cfg_attr(feature = "ts", ts(skip))]
    keep_off: bool,
}

/// Read the kept plan. One that can't be read (another version, damaged, not text) is moved
/// aside to `plan.unreadable.mission` (replacing an older one), never overwritten by the next
/// autosave; if it can't be read or moved, autosave leaves it alone (`keep_off`).
pub(crate) fn restore_from(path: &Path) -> PlanRestore {
    let bytes = match std::fs::read(path) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return PlanRestore::default(),
        Err(e) => {
            let problem = format!(
                "The plan from the last run couldn't be read ({}: {e}); it is left as it is, and changes aren't kept until MCS starts again",
                path.display()
            );
            log::warn!("{problem}");
            return PlanRestore {
                plan: None,
                problem: Some(problem),
                keep_off: true,
            };
        }
    };
    let parsed = String::from_utf8(bytes)
        .map_err(|_| "not a text file".to_string())
        .and_then(|t| missionfile::parse(&t));
    match parsed {
        Ok(plan) => PlanRestore {
            plan: Some(plan),
            problem: None,
            keep_off: false,
        },
        Err(e) => {
            let aside = path.with_extension("unreadable.mission");
            let (moved, keep_off) = match std::fs::rename(path, &aside) {
                Ok(()) => (format!("; it was moved to {}", aside.display()), false),
                Err(m) => (
                    format!("; it couldn't be moved aside ({m}), so it is left as it is and changes aren't kept until MCS starts again"),
                    true,
                ),
            };
            let problem = format!("The plan from the last run couldn't be opened: {e}{moved}");
            // The reason can quote the file (its generator, say): only the user is told it.
            if keep_off {
                log::warn!("The plan from the last run couldn't be opened or moved aside; autosave is off until MCS starts again");
            } else {
                log::warn!("The plan from the last run couldn't be opened; it was moved to plan.unreadable.mission");
            }
            PlanRestore {
                plan: None,
                problem: Some(problem),
                keep_off,
            }
        }
    }
}

/// Write the kept plan whole (a new file renamed over the old one: never half written).
pub(crate) fn autosave_to(path: &Path, plan: &PlanFile) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    write_whole(path, missionfile::write(plan, GENERATOR).as_bytes())
}

/// A whole write's temporary file, made new (fails if anything is there, a link too), readable
/// by its owner only until it has the old file's permissions (Windows has no mode bits: a new
/// file there takes its folder's ACL).
fn create_temp(tmp: &Path) -> std::io::Result<std::fs::File> {
    let mut open = std::fs::OpenOptions::new();
    open.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut open, 0o600);
    open.open(tmp)
}

/// Write a file whole: a new file beside it, renamed over it, so a write that fails (disk
/// full, a share gone) leaves the old file as it was, never half written.
pub(crate) fn write_whole(path: &Path, bytes: &[u8]) -> Result<(), String> {
    static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let err = |e: std::io::Error| format!("{}: {e}", path.display());
    // A file of this write's own, made new (never one that is there, nor what a link there points
    // to), with the old file's permissions, renamed over the old one.
    let perms = std::fs::metadata(path).ok().map(|m| m.permissions());
    for n in 0..100u32 {
        let mut name = path.as_os_str().to_owned();
        name.push(format!(".{}-{}.new", std::process::id(), N.fetch_add(1, Ordering::Relaxed) + u64::from(n)));
        let tmp = PathBuf::from(name);
        let mut f = match create_temp(&tmp) {
            Ok(f) => f,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(err(e)),
        };
        let written = (|| {
            use std::io::Write;
            f.write_all(bytes)?;
            f.sync_all()?;
            if let Some(p) = &perms {
                f.set_permissions(p.clone())?;
            }
            drop(f);
            std::fs::rename(&tmp, path)
        })();
        if written.is_err() {
            std::fs::remove_file(&tmp).ok();
        }
        return written.map_err(err);
    }
    Err(err(std::io::Error::new(std::io::ErrorKind::AlreadyExists, "no free name for a temporary file")))
}

/// The plan as it was when MCS last ran (startup).
#[tauri::command]
pub async fn plan_restore() -> Result<PlanRestore, String> {
    let Some(path) = autosave_path() else { return Ok(PlanRestore::default()) };
    let r = tauri::async_runtime::spawn_blocking(move || restore_from(&path))
        .await
        .map_err(|e| e.to_string())?;
    KEEP_OFF.store(r.keep_off, Ordering::SeqCst);
    Ok(r)
}

/// A .mission file MCS was started with (double-clicked: `bundle.fileAssociations`; "Open with";
/// dropped on mcs.exe), once: the UI opens it after restoring the kept plan.
#[tauri::command]
pub fn plan_startup_file() -> Option<String> {
    static TAKEN: AtomicBool = AtomicBool::new(false);
    if TAKEN.swap(true, Ordering::SeqCst) {
        return None;
    }
    startup_file(std::env::args_os().skip(1).map(PathBuf::from))
}

/// The first argument that is an existing .mission file.
fn startup_file(args: impl Iterator<Item = PathBuf>) -> Option<String> {
    args.into_iter()
        .find(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("mission")) && p.is_file())
        .map(|p| p.display().to_string())
}

/// Keep the plan for the next run (the UI sends it a moment after each change).
#[tauri::command]
pub async fn plan_autosave(plan: PlanFile) -> Result<(), String> {
    let Some(path) = autosave_path() else {
        return Err("no folder to keep the plan in".into());
    };
    if KEEP_OFF.load(Ordering::SeqCst) {
        return Err(format!("{} couldn't be read or moved aside, so it isn't replaced", path.display()));
    }
    tauri::async_runtime::spawn_blocking(move || autosave_to(&path, &plan))
        .await
        .map_err(|e| e.to_string())?
}

/// Keep a plan beside the kept one, in a file of its own that nothing replaces
/// (`plan.older.mission`, then `plan.older-2.mission`, …): what an older MCS kept in its settings,
/// when the plan kept now doesn't hold it. Returns the file's path, for the user.
#[tauri::command]
pub async fn plan_keep_aside(plan: PlanFile) -> Result<String, String> {
    let Some(path) = autosave_path() else {
        return Err("no folder to keep the plan in".into());
    };
    tauri::async_runtime::spawn_blocking(move || keep_aside(&path, &plan).map(|p| p.display().to_string()))
        .await
        .map_err(|e| e.to_string())?
}

/// [`plan_keep_aside`] beside the kept plan at `kept`. Each name is claimed by creating it (it
/// fails if the file is there, even one another MCS made a moment ago), so nothing is replaced.
pub(crate) fn keep_aside(kept: &Path, plan: &PlanFile) -> Result<PathBuf, String> {
    use std::io::Write;
    if let Some(dir) = kept.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    let text = missionfile::write(plan, GENERATOR);
    for n in 1..1000 {
        let path = kept.with_file_name(if n == 1 {
            "plan.older.mission".to_string()
        } else {
            format!("plan.older-{n}.mission")
        });
        let mut f = match std::fs::OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(f) => f,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(format!("{}: {e}", path.display())),
        };
        // The name is this call's: a write that fails takes its own half-written file away.
        return match f.write_all(text.as_bytes()).and_then(|_| f.sync_all()) {
            Ok(()) => Ok(path),
            Err(e) => {
                drop(f);
                std::fs::remove_file(&path).ok();
                Err(format!("{}: {e}", path.display()))
            }
        };
    }
    Err("too many plans kept aside already".into())
}

/// Export the plan to another program's format (QGroundControl `.plan`, Google Earth `.kml`);
/// returns what that format couldn't hold, for the user.
#[tauri::command]
pub async fn plan_export(path: String, plan: PlanFile, format: ExportFormat, vehicle: QgcVehicle) -> Result<Vec<String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let name = Path::new(&path).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let (text, warnings) = missionfile::export(&plan, format, &name, vehicle);
        write_whole(Path::new(&path), text.as_bytes())?;
        Ok(warnings)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Polygons, lines and points from a Google Earth `.kml` / `.kmz` file.
#[tauri::command]
pub async fn kml_load_file(path: String) -> Result<Vec<kml::Shape>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let bytes = std::fs::read(&path).map_err(|e| format!("{path}: {e}"))?;
        kml::parse_bytes(&bytes).map_err(|e| format!("{path}: {e}"))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Ground elevation (m AMSL) for each point, from the terrain the user chose for `purpose`;
/// `null` where unknown. Missing pieces are queued for download (as any terrain lookup in
/// Mission Planner): ask again later.
#[tauri::command]
pub async fn terrain_elevations(state: State<'_, AppState>, points: Vec<(f64, f64)>, purpose: TerrainUse) -> Result<Vec<Option<f64>>, String> {
    let terrain = state.terrain.clone();
    tauri::async_runtime::spawn_blocking(move || {
        points
            .iter()
            .map(|(lat, lon)| match terrain.lookup(purpose, *lat, *lon, true).terrain {
                Terrain::Height(h) => Some(h),
                Terrain::Ocean => Some(0.0),
                _ => None,
            })
            .collect()
    })
    .await
    .map_err(|e| e.to_string())
}

/// The 3D Flight Map's Antenna LOS: each path (lat, lon, m AMSL) resampled along it, and each
/// point checked for terrain between it and `antenna` (mcs_map::antenna_los), on the terrain the
/// maps use (the 3D terrain drawn). Missing pieces are queued for download: `pending` says to ask
/// again.
#[tauri::command]
pub async fn antenna_los(state: State<'_, AppState>, antenna: LosAntenna, radio: LosRadio, paths: Vec<Vec<(f64, f64, f64)>>) -> Result<LosResult, String> {
    let terrain = state.terrain.clone();
    tauri::async_runtime::spawn_blocking(move || {
        antenna_los::analyze(&antenna, &radio, &paths, |lat, lon| terrain.lookup(TerrainUse::Maps, lat, lon, true).terrain)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[derive(Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct TerrainAt {
    /// m AMSL (0 over the ocean); `null` when not known (yet).
    elevation: Option<f64>,
    status: TerrainStatus,
    /// The dataset that answered (or, when none could, the chosen one).
    dataset: TerrainDataset,
}

#[derive(Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "lowercase")]
enum TerrainStatus {
    Ok,
    Ocean,
    Downloading,
    /// Not in the folder and not fetched.
    Missing,
    Offline,
}

/// The lowest and highest ground in a map view, for the "Terrain" overlay's color scale
/// (degrees; `level`: the tile level the map shows). Missing squares in view start downloading
/// (from level 9, while the maps are Online), and it says whether the overlay waits for any.
#[tauri::command]
pub async fn terrain_range(state: State<'_, AppState>, west: f64, south: f64, east: f64, north: f64, level: u32) -> Result<TerrainRange, String> {
    let heatmap = state.heatmap.clone();
    tauri::async_runtime::spawn_blocking(move || heatmap.range(west, south, east, north, level))
        .await
        .map_err(|e| e.to_string())
}

/// The lowest and highest ground within `radius` m of a point (the vehicle; the view's
/// radius, SETTINGS > General, kept within 5–100 km): the 3D views' color scale, and how much of
/// that circle has terrain (`known`). Squares within it start downloading (while the maps are
/// Online). `level`: the tile level the view shows.
#[tauri::command]
pub async fn terrain_range_around(state: State<'_, AppState>, lat: f64, lon: f64, radius: f64, level: u32) -> Result<TerrainRange, String> {
    let heatmap = state.heatmap.clone();
    let radius = mcs_map::terrain_heatmap::Radius3d::new(radius);
    tauri::async_runtime::spawn_blocking(move || heatmap.range_around(lat, lon, radius, level))
        .await
        .map_err(|e| e.to_string())
}

/// Ground elevation at one point (the map's cursor readout, a mission's home), from the terrain
/// the user chose for `purpose`. `fetch`: download what is missing (the maps ask only when
/// zoomed in, as Mission Planner).
#[tauri::command]
pub async fn terrain_at(state: State<'_, AppState>, lat: f64, lon: f64, fetch: bool, purpose: TerrainUse) -> Result<TerrainAt, String> {
    let terrain = state.terrain.clone();
    let t = tauri::async_runtime::spawn_blocking(move || terrain.lookup(purpose, lat, lon, fetch))
        .await
        .map_err(|e| e.to_string())?;
    let (elevation, status) = match t.terrain {
        Terrain::Height(h) => (Some(h), TerrainStatus::Ok),
        Terrain::Ocean => (Some(0.0), TerrainStatus::Ocean),
        Terrain::Downloading => (None, TerrainStatus::Downloading),
        Terrain::Missing => (None, TerrainStatus::Missing),
        Terrain::Offline => (None, TerrainStatus::Offline),
    };
    Ok(TerrainAt {
        elevation,
        status,
        dataset: t.dataset,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_transfer_waits_its_turn_then_gives_up() {
        use std::sync::Arc;
        use std::time::Duration;
        let busy = Arc::new(AtomicBool::new(true));
        let b = busy.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(250)).await;
            b.store(false, Ordering::SeqCst);
        });
        take_turn(&busy, Duration::from_secs(5)).await.expect("gets the lock once it is free");
        assert!(busy.load(Ordering::SeqCst), "and holds it");
        assert!(
            take_turn(&busy, Duration::from_millis(300)).await.is_err(),
            "still held: refused after the wait"
        );
    }

    #[test]
    fn startup_file_is_an_existing_mission_file() {
        let dir = std::env::temp_dir().join(format!("mcs-plan-startup-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("Field.MISSION");
        std::fs::write(&f, b"{}").unwrap();
        let args = [PathBuf::from("--flag"), dir.join("missing.mission"), dir.join("a.plan"), f.clone()];
        assert_eq!(startup_file(args.into_iter()), Some(f.display().to_string()));
        assert_eq!(startup_file([dir.join("a.bin")].into_iter()), None);
        std::fs::remove_dir_all(&dir).ok();
    }

    /// A fresh folder for one test (the plan file's folder is made by `autosave_to`).
    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("mcs-plan-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn nothing_kept_is_no_plan_and_no_problem() {
        assert_eq!(restore_from(&scratch("none").join("plan.mission")), PlanRestore::default());
    }

    #[test]
    fn a_kept_plan_comes_back() {
        let dir = scratch("back");
        let path = dir.join("sub").join("plan.mission");
        let plan = PlanFile {
            name: "kept".into(),
            ..Default::default()
        };
        autosave_to(&path, &plan).unwrap();
        autosave_to(&path, &plan).unwrap(); // over an existing one
        assert_eq!(
            restore_from(&path),
            PlanRestore {
                plan: Some(plan),
                problem: None,
                keep_off: false
            }
        );
        // No write's own file is left behind.
        assert_eq!(std::fs::read_dir(path.parent().unwrap()).unwrap().count(), 1);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_plan_kept_aside_never_replaces_another() {
        let dir = scratch("older");
        let kept = dir.join("plan.mission");
        let a = PlanFile {
            name: "a".into(),
            ..Default::default()
        };
        let b = PlanFile {
            name: "b".into(),
            ..Default::default()
        };
        let first = keep_aside(&kept, &a).unwrap();
        let second = keep_aside(&kept, &b).unwrap();
        assert_eq!(first, dir.join("plan.older.mission"));
        assert_eq!(second, dir.join("plan.older-2.mission"));
        assert_eq!(restore_from(&first).plan, Some(a));
        assert_eq!(restore_from(&second).plan, Some(b));
        assert!(!kept.exists(), "the kept plan isn't touched");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[cfg(unix)]
    #[test]
    fn a_whole_write_is_private_while_written_and_keeps_the_old_permissions() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("mcs-whole-perms-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        // The temporary file, before anything is written to it: its owner's only, whatever the umask.
        let tmp = dir.join("t.new");
        drop(create_temp(&tmp).unwrap());
        assert_eq!(mode(&tmp), 0o600);
        assert!(create_temp(&tmp).is_err(), "never one that is there");
        // The file replaced keeps its permissions.
        let f = dir.join("plan.mission");
        std::fs::write(&f, "old").unwrap();
        std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o640)).unwrap();
        write_whole(&f, b"new").unwrap();
        assert_eq!(mode(&f), 0o640);
        assert_eq!(std::fs::read_to_string(&f).unwrap(), "new");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_failed_write_leaves_the_old_file() {
        let dir = scratch("whole");
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("field.mission");
        write_whole(&f, b"old").unwrap();
        write_whole(&f, b"new").unwrap();
        assert_eq!(std::fs::read(&f).unwrap(), b"new");
        // A folder in the way of the rename: the write fails, the folder and nothing else is there.
        let blocked = dir.join("blocked.mission");
        std::fs::create_dir_all(blocked.join("inside")).unwrap();
        assert!(write_whole(&blocked, b"x").is_err());
        assert!(blocked.join("inside").is_dir());
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2, "no write's own file left behind");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn an_unreadable_plan_is_moved_aside_not_lost() {
        let dir = scratch("aside");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("plan.mission");
        let future = "{\"format\":\"mcs-mission\",\"version\":99,\"generator\":\"MCS 9.0.0\"}";
        std::fs::write(&path, future).unwrap();
        let r = restore_from(&path);
        assert_eq!(r.plan, None);
        let problem = r.problem.unwrap();
        assert!(problem.contains("version 99") && problem.contains("plan.unreadable.mission"), "{problem}");
        assert!(!path.exists());
        assert_eq!(std::fs::read_to_string(dir.join("plan.unreadable.mission")).unwrap(), future);
        assert!(!r.keep_off);
        // Not text at all: moved aside too.
        std::fs::write(&path, [0xff, 0xfe, 0x00, 0x7b]).unwrap();
        let r = restore_from(&path);
        assert!(r.problem.unwrap().contains("not a text file") && !path.exists() && !r.keep_off);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_plan_that_cannot_be_moved_aside_is_left_alone() {
        // A folder in the kept plan's place can't be read as a file, nor replaced by one.
        let dir = scratch("stuck");
        let path = dir.join("plan.mission");
        std::fs::create_dir_all(&path).unwrap();
        let r = restore_from(&path);
        assert!(r.keep_off && r.plan.is_none(), "{r:?}");
        let _ = std::fs::remove_dir_all(dir);
    }
}
