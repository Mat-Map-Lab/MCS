//! VEHICLE screen commands: vehicle parameters (download / set / commit), their documentation,
//! and .param files.

use std::sync::atomic::Ordering;

use mcs_vehicle::modes::Firmware;
use mcs_vehicle::param_meta::{self, DocsCatalog, DocsFile, MetaSet};
use mcs_vehicle::params::{self, ParamSet};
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

/// Read every parameter from a component of system `sysid` (one download at a time), reporting
/// `param-progress`. `compid`: the component picked in the connection bar; None is the autopilot.
#[tauri::command]
pub async fn params_download(app: AppHandle, state: State<'_, AppState>, sysid: u8, compid: Option<u8>) -> Result<ParamSet, String> {
    if state.param_busy.swap(true, Ordering::SeqCst) {
        return Err("parameters are already being read".into());
    }
    let hub = state.hub.clone();
    let busy = state.param_busy.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        let progress = |done, total| {
            crate::emit_ui(&app, ParamProgress { done, total });
        };
        params::download(&hub, sysid, compid, &progress)
    })
    .await
    .map_err(|e| e.to_string());
    busy.store(false, Ordering::SeqCst);
    result?
}

/// Set one parameter of a component (None: the autopilot); returns the value it reports back.
/// `link`: `LinkStatus.link` when the value was chosen; fails once another link is open.
#[tauri::command]
pub async fn param_set(state: State<'_, AppState>, link: u64, sysid: u8, compid: Option<u8>, name: String, value: f64, ptype: u8) -> Result<f64, String> {
    let hub = state.hub.clone();
    tauri::async_runtime::spawn_blocking(move || params::set(&hub, link, sysid, compid, &name, value, ptype))
        .await
        .map_err(|e| e.to_string())?
}

/// Read one parameter of vehicle `sysid`'s autopilot by name (not the full list): the few values
/// the maps and the waypoint table use where a mission item leaves a field to the autopilot.
#[tauri::command]
pub async fn param_read(state: State<'_, AppState>, sysid: u8, name: String) -> Result<f64, String> {
    let hub = state.hub.clone();
    tauri::async_runtime::spawn_blocking(move || params::read_one(&hub, sysid, &name).map(|(value, _)| value))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn params_commit(state: State<'_, AppState>, sysid: u8, compid: Option<u8>) -> Result<(), String> {
    params::commit(&state.hub, sysid, compid)
}

/// Parameter documentation for a vehicle type (may download ArduPilot's file; see param_meta).
/// `sysid`: the vehicle the parameters are from, so the documentation can match its firmware
/// version; None (parameters from a file) gives the latest.
#[tauri::command]
pub async fn param_meta(state: State<'_, AppState>, firmware: Firmware, sysid: Option<u8>) -> Result<MetaSet, String> {
    let version = sysid.and_then(|id| state.hub.snapshot().vehicles.into_iter().find(|v| v.sysid == id)?.firmware_version);
    tauri::async_runtime::spawn_blocking(move || param_meta::load(firmware, version.as_ref(), &param_meta::default_cache_dir(), true))
        .await
        .map_err(|e| e.to_string())?
}

/// Parameter documentation available for offline use, per vehicle type (SYSTEM > Settings).
#[tauri::command]
pub async fn param_docs_catalog() -> Result<Vec<DocsCatalog>, String> {
    tauri::async_runtime::spawn_blocking(|| param_meta::catalog(&param_meta::default_cache_dir(), true))
        .await
        .map_err(|e| e.to_string())
}

/// Download one release's documentation ("4.5.7"), or the latest (None), for use offline.
#[tauri::command]
pub async fn param_docs_download(firmware: Firmware, version: Option<String>) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || param_meta::download(firmware, version.as_deref(), &param_meta::default_cache_dir()))
        .await
        .map_err(|e| e.to_string())?
}

/// Delete one release's parameter dictionary ("4.5.7"), or the latest copy (None), from this PC.
#[tauri::command]
pub async fn param_docs_remove(firmware: Firmware, version: Option<String>) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || param_meta::remove(firmware, version.as_deref(), &param_meta::default_cache_dir()))
        .await
        .map_err(|e| e.to_string())?
}

/// Every documentation file on this PC, compressed, for a UI profile.
#[tauri::command]
pub async fn param_docs_export() -> Result<Vec<DocsFile>, String> {
    tauri::async_runtime::spawn_blocking(|| param_meta::export(&param_meta::default_cache_dir()))
        .await
        .map_err(|e| e.to_string())
}

/// Store documentation files from a UI profile; returns how many were new to this PC.
#[tauri::command]
pub async fn param_docs_import(files: Vec<DocsFile>) -> Result<usize, String> {
    tauri::async_runtime::spawn_blocking(move || param_meta::import(&param_meta::default_cache_dir(), &files))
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
