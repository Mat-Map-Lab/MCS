//! PLAN screen commands: mission catalog, vehicle transfer (mission / fence / rally), files,
//! KML import, terrain (lookups, the maps' terrain overlay range).

use std::sync::atomic::Ordering;

use mcs_vehicle::kml;
use mcs_vehicle::mission::{self, Mission, MissionKind};
use mcs_vehicle::mission_commands::{self, Catalog};
use mcs_map::srtm::Terrain;
use mcs_map::terrain_heatmap::TerrainRange;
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

/// `.waypoints` files hold missions, fences and rally points alike (as Mission Planner writes
/// them, with a home line first).
#[tauri::command]
pub async fn mission_load_file(path: String) -> Result<Mission, String> {
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{path}: {e}"))?;
    wpfile::parse(&text).map_err(|e| format!("{path}: {e}"))
}

#[tauri::command]
pub async fn mission_save_file(path: String, mission: Mission) -> Result<(), String> {
    std::fs::write(&path, wpfile::write(&mission)).map_err(|e| format!("{path}: {e}"))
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

/// Ground elevation (m AMSL) from the SRTM cache, for each point; `null` where unknown. Missing
/// tiles are queued for download (as any terrain lookup in Mission Planner): ask again later.
#[tauri::command]
pub async fn terrain_elevations(state: State<'_, AppState>, points: Vec<(f64, f64)>) -> Result<Vec<Option<f64>>, String> {
    let srtm = state.srtm.clone();
    tauri::async_runtime::spawn_blocking(move || {
        points
            .iter()
            .map(|(lat, lon)| match srtm.lookup(*lat, *lon, true) {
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

/// The lowest and highest ground within 30 km of a point (the vehicle): the 3D views' color
/// scale, and how much of that circle has terrain (`known`). Squares within it start
/// downloading (while the maps are Online). `level`: the tile level the view shows.
#[tauri::command]
pub async fn terrain_range_around(state: State<'_, AppState>, lat: f64, lon: f64, level: u32) -> Result<TerrainRange, String> {
    let heatmap = state.heatmap.clone();
    tauri::async_runtime::spawn_blocking(move || heatmap.range_around(lat, lon, level)).await.map_err(|e| e.to_string())
}

/// Ground elevation at one point (the map's cursor readout). `fetch`: download the tile if it is
/// missing (the maps ask only when zoomed in, as Mission Planner).
#[tauri::command]
pub async fn terrain_at(state: State<'_, AppState>, lat: f64, lon: f64, fetch: bool) -> Result<TerrainAt, String> {
    let srtm = state.srtm.clone();
    let t = tauri::async_runtime::spawn_blocking(move || srtm.lookup(lat, lon, fetch)).await.map_err(|e| e.to_string())?;
    Ok(match t {
        Terrain::Height(h) => TerrainAt { elevation: Some(h), status: TerrainStatus::Ok },
        Terrain::Ocean => TerrainAt { elevation: Some(0.0), status: TerrainStatus::Ocean },
        Terrain::Downloading => TerrainAt { elevation: None, status: TerrainStatus::Downloading },
        Terrain::Missing => TerrainAt { elevation: None, status: TerrainStatus::Missing },
        Terrain::Offline => TerrainAt { elevation: None, status: TerrainStatus::Offline },
    })
}
