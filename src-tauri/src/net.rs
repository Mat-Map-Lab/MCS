//! Online mode (RFC #148): the gate (`mcs-net`) started with the user's saved settings and the
//! administrator's policy, its commands (the status indicator, SYSTEM > Online services, the maps'
//! the network state, the question asked for a group set to Ask), and the `net-status` / `net-ask` events.
//! Vehicle links never go through the gate: going offline doesn't touch them.

use std::path::PathBuf;
use std::time::Duration;

use mcs_net::{AskAnswer, GroupSetting, NetAsk, NetOverview, NetStatus, NetworkState, Service, ServiceGroup};
use tauri::{AppHandle, Runtime, State};

use crate::{AppState, emit_ui};

/// Where the user's network settings are saved: `%LOCALAPPDATA%\MCS\network.json`, or
/// `MCS_NETWORK_FILE` (driving MCS from a script with its own settings).
fn settings_file() -> Option<PathBuf> {
    std::env::var_os("MCS_NETWORK_FILE").map(PathBuf::from).or_else(|| crate::syslog::mcs_dir().map(|d| d.join("network.json")))
}

/// Before the first request (start-up): the saved settings, the policy (registry; a
/// `mcs-policy.json` beside mcs.exe), and the version for the User-Agent.
pub(crate) fn init() {
    mcs_net::set_app_version(env!("CARGO_PKG_VERSION"));
    let exe_dir = std::env::current_exe().ok().and_then(|p| p.parent().map(PathBuf::from));
    let policy = mcs_net::policy::load(exe_dir.as_deref());
    if !policy.is_empty() {
        log::info!("network policy from {}", policy.sources.join(", "));
    }
    mcs_net::config::init(settings_file(), policy);
}

/// Questions go to the UI as `net-ask`; the status goes as `net-status` when it changes (checked
/// every second: no connection and metered change on their own).
pub(crate) fn start<R: Runtime>(app: &AppHandle<R>) {
    let handle = app.clone();
    mcs_net::set_ask_hook(move |ask| emit_ui(&handle, ask));
    let handle = app.clone();
    let _ = std::thread::Builder::new().name("net-status".into()).spawn(move || {
        let mut last: Option<NetStatus> = None;
        loop {
            let now = mcs_net::status();
            if last.as_ref() != Some(&now) {
                emit_ui(&handle, now.clone());
                last = Some(now);
            }
            std::thread::sleep(Duration::from_secs(1));
        }
    });
}

/// The maps and terrain follow the state: offline, they don't even try (and reload what they
/// show when it comes back).
pub(crate) fn apply_state(state: &AppState, s: NetworkState) {
    let online = s != NetworkState::Off;
    state.tiles.set_online(online);
    state.terrain.set_online(online);
}

#[tauri::command]
pub(crate) async fn net_status() -> Result<NetStatus, String> {
    tauri::async_runtime::spawn_blocking(mcs_net::status).await.map_err(|e| e.to_string())
}

/// Everything SYSTEM > Online services shows (asks the system proxy: may take a moment).
#[tauri::command]
pub(crate) async fn net_overview() -> Result<NetOverview, String> {
    tauri::async_runtime::spawn_blocking(mcs_net::overview).await.map_err(|e| e.to_string())
}

/// Off / Mirrors only / Online (refused while the policy locks it). Returns the status now.
#[tauri::command]
pub(crate) async fn net_set_state<R: Runtime>(app: AppHandle<R>, state: State<'_, AppState>, network: NetworkState) -> Result<NetStatus, String> {
    // A choice that couldn't be saved is still in force: applied and shown, then the error.
    let result = set_and_apply(&state, network);
    let status = mcs_net::status();
    emit_ui(&app, status.clone());
    result.map(|_| status)
}

#[tauri::command]
pub(crate) async fn net_set_group(group: ServiceGroup, setting: GroupSetting) -> Result<(), String> {
    mcs_net::config::set_group(group, setting).map(drop)
}

/// A mirror's base address for a service, or none (its own address again). Terrain Tiles the
/// old address didn't have are asked for again.
#[tauri::command]
pub(crate) async fn net_set_mirror(state: State<'_, AppState>, service: Service, base: Option<String>) -> Result<(), String> {
    let before = mcs_net::config::mirror(service);
    let result = mcs_net::config::set_mirror(service, base);
    // In force even when it couldn't be saved.
    if service == Service::TerrainTiles && mcs_net::config::mirror(service) != before {
        state.terrain.tiles().forget_misses();
    }
    result
}

/// The user's answer to a `net-ask` question.
#[tauri::command]
pub(crate) async fn net_answer(group: ServiceGroup, metered: bool, answer: AskAnswer) -> Result<(), String> {
    mcs_net::answer(group, metered, answer)
}

/// Questions asked before the UI was listening (or that a reload lost).
#[tauri::command]
pub(crate) async fn net_pending_asks() -> Result<Vec<NetAsk>, String> {
    Ok(mcs_net::pending_asks())
}

/// `set_map_online`, kept for the contract the web planner shares (its Terrain box): on is
/// Online, off is Off. The desktop UI has no such box: it sets the state with `net_set_state`.
pub(crate) fn set_online_box(state: &AppState, online: bool) -> Result<(), String> {
    set_and_apply(state, if online { NetworkState::Online } else { NetworkState::Off }).map(drop)
}

/// Set the state and apply the one in force to the maps and terrain, one change at a time (two
/// at once could leave the maps offline while the gate is online).
fn set_and_apply(state: &AppState, network: NetworkState) -> Result<NetworkState, String> {
    static ONE_AT_A_TIME: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let result = mcs_net::set_state(network);
    apply_state(state, mcs_net::config::state());
    result
}
