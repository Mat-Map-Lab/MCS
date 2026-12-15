//! PLAN screen commands: mission catalog, vehicle transfer (mission / fence / rally), files,
//! the plan kept across restarts (`.mission`), KML import, terrain (lookups, the maps' terrain
//! overlay range).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use mcs_vehicle::kml;
use mcs_vehicle::mission::{self, Mission, MissionKind};
use mcs_vehicle::mission_commands::{self, Catalog};
use mcs_map::srtm::Terrain;
use mcs_map::terrain_source::{TerrainDataset, TerrainUse};
use mcs_map::terrain_heatmap::TerrainRange;
use mcs_vehicle::missionfile::{self, ExportFormat, LoadedFile, PlanFile};
use mcs_vehicle::convert::LogKind;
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

/// Runs a mission transfer on a worker thread, one at a time, reporting progress as
/// `mission-progress` events.
async fn transfer<T: Send + 'static>(
    app: AppHandle,
    state: &AppState,
    op: TransferOp,
    kind: MissionKind,
    f: impl FnOnce(&mcs_vehicle::hub::Hub, &(dyn Fn(usize, usize) + Sync)) -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    if state.mission_busy.swap(true, Ordering::SeqCst) {
        return Err("another mission transfer is in progress".into());
    }
    let hub = state.hub.clone();
    let busy = state.mission_busy.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        let progress = |done, total| {
            crate::emit_ui(&app, TransferProgress { op, kind, done, total });
        };
        f(&hub, &progress)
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
pub async fn mission_download(
    app: AppHandle,
    state: State<'_, AppState>,
    sysid: u8,
    kind: MissionKind,
) -> Result<Mission, String> {
    transfer(app, &state, TransferOp::Download, kind, move |hub, p| mission::download(hub, sysid, kind, p)).await
}

#[tauri::command]
pub async fn mission_upload(
    app: AppHandle,
    state: State<'_, AppState>,
    sysid: u8,
    kind: MissionKind,
    mission: Mission,
) -> Result<(), String> {
    transfer(app, &state, TransferOp::Upload, kind, move |hub, p| mission::upload(hub, sysid, kind, &mission, p)).await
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
            LoadedFile::Log { mission: mcs_vehicle::convert::join_lists([t.mission, t.fence, t.rally]), warnings }
        }),
    })
}

/// Save the whole plan as a `.mission` file.
#[tauri::command]
pub async fn plan_save_file(path: String, plan: PlanFile) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        std::fs::write(&path, missionfile::write(&plan, GENERATOR)).map_err(|e| format!("{path}: {e}"))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn mission_save_file(path: String, mission: Mission) -> Result<(), String> {
    std::fs::write(&path, wpfile::write(&mission)).map_err(|e| format!("{path}: {e}"))
}

/// What wrote a `.mission` file ("MCS 0.5.0").
const GENERATOR: &str = concat!("MCS ", env!("CARGO_PKG_VERSION"));

/// Where the plan is kept between runs: `%LOCALAPPDATA%\MCS\plan.mission`, or `MCS_PLAN_FILE`
/// (driving MCS from a script, so the user's own plan is never touched).
pub(crate) fn autosave_path() -> Option<PathBuf> {
    if let Some(f) = std::env::var_os("MCS_PLAN_FILE") {
        return Some(PathBuf::from(f));
    }
    std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("MCS").join("plan.mission"))
}

/// What `plan_restore` found.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub(crate) struct PlanRestore {
    /// The plan as it was left; null when none was kept (first run) or it couldn't be read.
    plan: Option<PlanFile>,
    /// Why a kept plan couldn't be read, and where it was moved (for the user); null if it could.
    problem: Option<String>,
}

/// Read the kept plan. One that can't be read (another version, damaged) is moved aside to
/// `plan.unreadable.mission` (replacing an older one), never overwritten by the next autosave.
pub(crate) fn restore_from(path: &Path) -> PlanRestore {
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return PlanRestore::default(),
        Err(e) => return PlanRestore { plan: None, problem: Some(format!("{}: {e}", path.display())) },
    };
    match missionfile::parse(&text) {
        Ok(plan) => PlanRestore { plan: Some(plan), problem: None },
        Err(e) => {
            let aside = path.with_extension("unreadable.mission");
            let moved = std::fs::rename(path, &aside).map(|_| format!("; it was moved to {}", aside.display()));
            let problem = format!("The plan from the last run couldn't be opened: {e}{}", moved.unwrap_or_default());
            log::warn!("{problem}");
            PlanRestore { plan: None, problem: Some(problem) }
        }
    }
}

/// Write the kept plan whole (a new file renamed over the old one: never half written).
pub(crate) fn autosave_to(path: &Path, plan: &PlanFile) -> Result<(), String> {
    let err = |e: std::io::Error| format!("{}: {e}", path.display());
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(err)?;
    }
    let tmp = path.with_extension("mission.new");
    std::fs::write(&tmp, missionfile::write(plan, GENERATOR)).map_err(err)?;
    std::fs::rename(&tmp, path).map_err(err)
}

/// The plan as it was when MCS last ran (startup).
#[tauri::command]
pub async fn plan_restore() -> Result<PlanRestore, String> {
    let Some(path) = autosave_path() else { return Ok(PlanRestore::default()) };
    tauri::async_runtime::spawn_blocking(move || restore_from(&path)).await.map_err(|e| e.to_string())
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
    let Some(path) = autosave_path() else { return Ok(()) };
    tauri::async_runtime::spawn_blocking(move || autosave_to(&path, &plan)).await.map_err(|e| e.to_string())?
}

/// Export the plan to another program's format (QGroundControl `.plan`, Google Earth `.kml`);
/// returns what that format couldn't hold, for the user.
#[tauri::command]
pub async fn plan_export(path: String, plan: PlanFile, format: ExportFormat, vehicle: QgcVehicle) -> Result<Vec<String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let name = Path::new(&path).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let (text, warnings) = missionfile::export(&plan, format, &name, vehicle);
        std::fs::write(&path, text).map_err(|e| format!("{path}: {e}"))?;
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
pub async fn terrain_range(
    state: State<'_, AppState>,
    west: f64,
    south: f64,
    east: f64,
    north: f64,
    level: u32,
) -> Result<TerrainRange, String> {
    let heatmap = state.heatmap.clone();
    tauri::async_runtime::spawn_blocking(move || heatmap.range(west, south, east, north, level)).await.map_err(|e| e.to_string())
}

/// Ground elevation at one point (the map's cursor readout, a mission's home), from the terrain
/// the user chose for `purpose`. `fetch`: download what is missing (the maps ask only when
/// zoomed in, as Mission Planner).
#[tauri::command]
pub async fn terrain_at(state: State<'_, AppState>, lat: f64, lon: f64, fetch: bool, purpose: TerrainUse) -> Result<TerrainAt, String> {
    let terrain = state.terrain.clone();
    let t = tauri::async_runtime::spawn_blocking(move || terrain.lookup(purpose, lat, lon, fetch)).await.map_err(|e| e.to_string())?;
    let (elevation, status) = match t.terrain {
        Terrain::Height(h) => (Some(h), TerrainStatus::Ok),
        Terrain::Ocean => (Some(0.0), TerrainStatus::Ocean),
        Terrain::Downloading => (None, TerrainStatus::Downloading),
        Terrain::Missing => (None, TerrainStatus::Missing),
        Terrain::Offline => (None, TerrainStatus::Offline),
    };
    Ok(TerrainAt { elevation, status, dataset: t.dataset })
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let plan = PlanFile { name: "kept".into(), ..Default::default() };
        autosave_to(&path, &plan).unwrap();
        autosave_to(&path, &plan).unwrap(); // over an existing one
        assert_eq!(restore_from(&path), PlanRestore { plan: Some(plan), problem: None });
        assert!(!path.with_extension("mission.new").exists());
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
        let _ = std::fs::remove_dir_all(dir);
    }
}
