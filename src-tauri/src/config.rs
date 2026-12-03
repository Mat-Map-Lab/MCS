//! CONFIG screen commands: vehicle parameters (download / set / commit), their documentation,
//! and .param files.

use std::sync::atomic::Ordering;

use mcs_core::modes::Firmware;
use mcs_core::param_meta::{self, MetaSet};
use mcs_core::params::{self, ParamSet};
use serde::Serialize;
use tauri::{AppHandle, State};

use crate::AppState;

#[derive(Clone, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub(crate) struct ParamProgress {
    done: usize,
    total: usize,
}

/// Read every parameter from the vehicle (one download at a time), reporting `param-progress`.
#[tauri::command]
pub async fn params_download(app: AppHandle, state: State<'_, AppState>, sysid: u8) -> Result<ParamSet, String> {
    if state.param_busy.swap(true, Ordering::SeqCst) {
        return Err("parameters are already being read".into());
    }
    let hub = state.hub.clone();
    let busy = state.param_busy.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        let progress = |done, total| {
            crate::emit_ui(&app, ParamProgress { done, total });
        };
        params::download(&hub, sysid, &progress)
    })
    .await
    .map_err(|e| e.to_string());
    busy.store(false, Ordering::SeqCst);
    result?
}

/// Set one parameter; returns the value the autopilot reports back.
#[tauri::command]
pub async fn param_set(state: State<'_, AppState>, sysid: u8, name: String, value: f64, ptype: u8) -> Result<f64, String> {
    let hub = state.hub.clone();
    tauri::async_runtime::spawn_blocking(move || params::set(&hub, sysid, &name, value, ptype))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn params_commit(state: State<'_, AppState>, sysid: u8) -> Result<(), String> {
    params::commit(&state.hub, sysid)
}

/// Parameter documentation for a vehicle type (may download ArduPilot's file; see param_meta).
#[tauri::command]
pub async fn param_meta(firmware: Firmware) -> Result<MetaSet, String> {
    tauri::async_runtime::spawn_blocking(move || param_meta::load(firmware, &param_meta::default_cache_dir(), true))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn params_load_file(path: String) -> Result<Vec<(String, f64)>, String> {
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{path}: {e}"))?;
    params::parse_param_file(&text).map_err(|e| format!("{path}: {e}"))
}

#[tauri::command]
pub async fn params_save_file(path: String, params: Vec<(String, f64)>) -> Result<(), String> {
    std::fs::write(&path, params::write_param_file(&params)).map_err(|e| format!("{path}: {e}"))
}
