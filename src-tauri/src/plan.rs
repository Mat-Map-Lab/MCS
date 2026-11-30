//! PLAN screen commands: mission catalogue, vehicle transfer, files, terrain.

use std::sync::atomic::Ordering;

use mcs_core::mission::{self, Mission};
use mcs_core::mission_commands::{self, Catalogue};
use mcs_core::wpfile;
use serde::Serialize;
use tauri::{AppHandle, Emitter, State};

use crate::AppState;

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct TransferProgress {
    op: &'static str,
    done: usize,
    total: usize,
}

/// Runs a mission transfer on a worker thread, one at a time, reporting progress as
/// `mission-progress` events.
async fn transfer<T: Send + 'static>(
    app: AppHandle,
    state: &AppState,
    op: &'static str,
    f: impl FnOnce(&mcs_core::hub::Hub, &(dyn Fn(usize, usize) + Sync)) -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    if state.mission_busy.swap(true, Ordering::SeqCst) {
        return Err("another mission transfer is in progress".into());
    }
    let hub = state.hub.clone();
    let busy = state.mission_busy.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        let progress = |done, total| {
            let _ = app.emit("mission-progress", TransferProgress { op, done, total });
        };
        f(&hub, &progress)
    })
    .await
    .map_err(|e| e.to_string());
    busy.store(false, Ordering::SeqCst);
    result?
}

#[tauri::command]
pub async fn mission_catalogue() -> Catalogue {
    mission_commands::catalogue()
}

#[tauri::command]
pub async fn mission_download(app: AppHandle, state: State<'_, AppState>, sysid: u8) -> Result<Mission, String> {
    transfer(app, &state, "download", move |hub, p| mission::download(hub, sysid, p)).await
}

#[tauri::command]
pub async fn mission_upload(
    app: AppHandle,
    state: State<'_, AppState>,
    sysid: u8,
    mission: Mission,
) -> Result<(), String> {
    transfer(app, &state, "upload", move |hub, p| mission::upload(hub, sysid, &mission, p)).await
}

#[tauri::command]
pub async fn mission_load_file(path: String) -> Result<Mission, String> {
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{path}: {e}"))?;
    wpfile::parse(&text).map_err(|e| format!("{path}: {e}"))
}

#[tauri::command]
pub async fn mission_save_file(path: String, mission: Mission) -> Result<(), String> {
    std::fs::write(&path, wpfile::write(&mission)).map_err(|e| format!("{path}: {e}"))
}

/// Ground elevation (m AMSL) from the SRTM cache, for each point; `null` where unknown.
#[tauri::command]
pub async fn terrain_elevations(state: State<'_, AppState>, points: Vec<(f64, f64)>) -> Result<Vec<Option<f64>>, String> {
    let srtm = state.srtm.clone();
    tauri::async_runtime::spawn_blocking(move || {
        points.iter().map(|(lat, lon)| srtm.elevation(*lat, *lon)).collect()
    })
    .await
    .map_err(|e| e.to_string())
}
