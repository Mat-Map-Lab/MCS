//! Tauri shell: wires `mcs-vehicle` to the web UI.
//!
//! * Commands (`invoke` from TypeScript) → [`Hub`] methods.
//! * A pump thread sends a `telemetry` snapshot to the UI at a fixed rate, independent of how fast
//!   (or slowly) messages arrive, so the UI frame rate never depends on the link.
//! * Hub events become `status-text`, `command-ack`, `link-status` and `vehicle-found` events.
//! * `mcstile://` serves map tiles from Mission Planner's cache (see `mcs_map::tiles`).
//! * `mcsplugin://` serves the pages plugin runs wrote (see `plugins`).
//! * `log::…!` lines go to the system log (`syslog`: the System Log panel, `%LOCALAPPDATA%\MCS\mcs.log`).

mod config;
mod dronecan;
mod firmware;
mod ftp;
#[cfg(test)]
mod ipc_tests;
mod joystick;
mod keep_awake;
mod logic;
mod net;
mod page_crash;
mod passthrough;
mod plan;
mod plugin_commands;
mod plugin_services;
mod plugins;
mod popouts;
mod review;
mod rtk;
mod sim;
mod startup;
mod syslog;
mod tlog;
mod vehicle_logs;
mod video;

use std::io::Write;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use crate::keep_awake::KeepAwake;
use mcs_map::terrain_contours;
use mcs_map::terrain_heatmap::{self, TerrainHeatmap};
use mcs_map::terrain_source::{TerrainSettings, TerrainSources, TerrainUse};
use mcs_map::tiles::TileStore;
use mcs_vehicle::hub::{Hub, HubEvent, LinkStatus};
use mcs_vehicle::link::{self, LinkConfig, PortInfo};
use mcs_vehicle::modes::{self, ModeInfo};
use mcs_vehicle::relay::{RelayConfig, RelayStatus};
use mcs_vehicle::sitl::Sitl;
use tauri::http::Response;
use tauri::webview::{NewWindowFeatures, NewWindowResponse, PageLoadEvent};
use tauri::{AppHandle, Emitter, Manager, Runtime, State, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent};

/// UI update rate. 30 Hz is smooth for the HUD and costs very little.
const TELEMETRY_HZ: u64 = 30;
/// How often ADS-B traffic goes to the UI: receivers report each aircraft about once a second.
const TRAFFIC_PERIOD: Duration = Duration::from_millis(500);

pub(crate) struct AppState {
    pub hub: Arc<Hub>,
    pub tiles: Arc<TileStore>,
    /// Ground heights: SRTM or the AWS Terrain Tiles, as the user chose (SYSTEM > Settings).
    pub terrain: Arc<TerrainSources>,
    /// The maps' "Terrain" overlay (from `terrain`).
    pub heatmap: Arc<TerrainHeatmap>,
    pub sitl: Arc<Sitl>,
    /// Only one mission transfer at a time.
    pub mission_busy: Arc<AtomicBool>,
    /// Only one parameter download at a time.
    pub param_busy: Arc<AtomicBool>,
    /// Stops the running MAVFTP transfer (VEHICLE > MAVFTP).
    pub ftp_cancel: Arc<ftp::FtpCancel>,
    /// Stops the running onboard log list or download (vehicle_logs.rs).
    pub logs_cancel: Arc<ftp::FtpCancel>,
    /// Keeps Windows awake while a vehicle is connected (SYSTEM > Settings).
    pub keep_awake: Arc<KeepAwake>,
}

// ------------------------------------------------------------------ commands
// `async` commands run on a worker thread, never the UI/main thread.

#[tauri::command]
async fn list_ports() -> Vec<PortInfo> {
    link::list_serial_ports()
}

#[tauri::command]
async fn connect(state: State<'_, AppState>, config: LinkConfig) -> Result<(), String> {
    // A new link replaces the open one: the Hub's closing hook releases the joystick on it first.
    let hub = state.hub.clone();
    tauri::async_runtime::spawn_blocking(move || hub.connect(config))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn disconnect(state: State<'_, AppState>) -> Result<(), String> {
    // The Hub's closing hook releases the joystick while the link still works.
    let hub = state.hub.clone();
    tauri::async_runtime::spawn_blocking(move || hub.disconnect()).await.map_err(|e| e.to_string())
}

#[tauri::command]
async fn link_status(state: State<'_, AppState>) -> Result<LinkStatus, String> {
    Ok(state.hub.link_status())
}

#[tauri::command]
async fn arm(state: State<'_, AppState>, sysid: u8, arm: bool, force: bool) -> Result<(), String> {
    state.hub.arm(sysid, arm, force)
}

#[tauri::command]
async fn set_mode(state: State<'_, AppState>, sysid: u8, mode: u32) -> Result<(), String> {
    state.hub.set_mode(sysid, mode)
}

#[tauri::command]
async fn run_prearm_checks(state: State<'_, AppState>, sysid: u8) -> Result<(), String> {
    state.hub.run_prearm_checks(sysid)
}

#[tauri::command]
async fn rtl(state: State<'_, AppState>, sysid: u8) -> Result<(), String> {
    state.hub.rtl(sysid)
}

/// Make mission item `seq` (vehicle numbering) the current one.
#[tauri::command]
async fn set_mission_current(state: State<'_, AppState>, sysid: u8, seq: u16) -> Result<(), String> {
    state.hub.set_mission_current(sysid, seq)
}

#[tauri::command]
async fn get_modes(state: State<'_, AppState>, sysid: u8) -> Result<Vec<ModeInfo>, String> {
    Ok(modes::modes(state.hub.firmware_of(sysid)).to_vec())
}

/// Flight modes of a firmware, for editors that work without a vehicle (SYSTEM > Logic Functions).
#[tauri::command]
async fn modes_for(firmware: modes::Firmware) -> Vec<ModeInfo> {
    modes::modes(firmware).to_vec()
}

/// Read a whole text file (UTF-8), e.g. imported logic functions.
#[tauri::command]
async fn text_file_read(path: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || std::fs::read_to_string(&path).map_err(|e| format!("{path}: {e}")))
        .await
        .map_err(|e| e.to_string())?
}

/// Write a whole text file (UTF-8), e.g. exported logic functions.
#[tauri::command]
async fn text_file_write(path: String, text: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || std::fs::write(&path, text).map_err(|e| format!("{path}: {e}")))
        .await
        .map_err(|e| e.to_string())?
}

/// Any MAVLink command (COMMAND_LONG) by number, e.g. from a logic function.
#[tauri::command]
async fn send_command(state: State<'_, AppState>, sysid: u8, command: u16, params: [f32; 7]) -> Result<(), String> {
    state.hub.command_by_number(sysid, command, params)
}

/// A VEHICLE setup command (calibrations, reboot, fast RC_CHANNELS for radio calibration): waits for
/// the vehicle's answer (gyro / level calibration answer only when done, up to 30 s).
#[tauri::command]
async fn setup_command(state: State<'_, AppState>, sysid: u8, command: mcs_vehicle::calibration::SetupCommand) -> Result<String, String> {
    let hub = state.hub.clone();
    tauri::async_runtime::spawn_blocking(move || hub.setup_command(sysid, command))
        .await
        .map_err(|e| e.to_string())?
}

/// The MAVLink Inspector: every message type on the link per component, with rates; field values
/// for the `open` ones. Polled while the panel is open.
#[tauri::command]
async fn mavlink_inspector(
    state: State<'_, AppState>,
    open: Vec<mcs_vehicle::inspector::InspectorKey>,
) -> Result<mcs_vehicle::inspector::InspectorSnapshot, String> {
    Ok(state.hub.inspector().snapshot(&open))
}

/// The Link Stats panel: bytes, packets, losses, gaps and radio levels of the open link, with
/// the last minutes second by second. Polled while the panel is open.
#[tauri::command]
async fn link_stats(state: State<'_, AppState>) -> Result<mcs_vehicle::link_stats::LinkStatsSnapshot, String> {
    Ok(state.hub.link_stats())
}

/// Start the link stats over (the panel's Reset; a new link starts over by itself): the counting
/// `epoch` the panel shows, so a newer link's numbers are never cleared. False: not cleared (it
/// was already replaced).
#[tauri::command]
async fn link_stats_reset(state: State<'_, AppState>, epoch: u64) -> Result<bool, String> {
    Ok(state.hub.reset_link_stats(epoch))
}

/// The extra value sources telemetry carries from now on (VehicleState.sources): the ones the
/// HUD's user items show.
#[tauri::command]
async fn watch_sources(state: State<'_, AppState>, ids: Vec<String>) -> Result<(), String> {
    state.hub.watch_sources(ids);
    Ok(())
}

/// New samples of the values a live graph shows (DATA > Tuning, Gyro / Accel).
#[tauri::command]
async fn graph_samples(state: State<'_, AppState>, request: mcs_vehicle::graphs::GraphRequest) -> Result<mcs_vehicle::graphs::GraphSamples, String> {
    Ok(state.hub.graph_samples(&request))
}

/// Names of the values a vehicle sent by name (NAMED_VALUE_FLOAT / INT), for picking a source.
#[tauri::command]
async fn named_values(state: State<'_, AppState>, sysid: u8) -> Result<Vec<String>, String> {
    Ok(state.hub.named_values(sysid))
}

/// Stop waiting for a dropped link to come back; does nothing when it is open again.
#[tauri::command]
async fn stop_reconnecting(state: State<'_, AppState>) -> Result<(), String> {
    let hub = state.hub.clone();
    tauri::async_runtime::spawn_blocking(move || hub.stop_reconnecting())
        .await
        .map_err(|e| e.to_string())
}

/// Open a serial link again by itself after it drops (SYSTEM > Settings setting, sent by the UI at
/// start and when changed).
#[tauri::command]
async fn set_auto_reconnect(state: State<'_, AppState>, enabled: bool) -> Result<(), String> {
    state.hub.set_auto_reconnect(enabled);
    Ok(())
}

/// The MAVLink system id MCS sends with (SYSTEM > Settings > Connection, sent by the UI at start
/// and when changed; 1-255). Applies to an open link straight away.
#[tauri::command]
async fn set_gcs_sysid(sysid: u8) -> Result<(), String> {
    mcs_vehicle::link::set_gcs_sysid(sysid)
}

/// SYSTEM > GCS Relay: run the endpoints other ground stations connect to (at start, and when
/// changed). Opening ports and serial devices blocks, so it runs off the UI thread.
#[tauri::command]
async fn relay_configure(state: State<'_, AppState>, config: RelayConfig) -> Result<RelayStatus, String> {
    let hub = state.hub.clone();
    tauri::async_runtime::spawn_blocking(move || hub.relay().configure(&config))
        .await
        .map_err(|e| e.to_string())?
}

/// The relay's endpoints and the ground stations on them.
#[tauri::command]
async fn relay_status(state: State<'_, AppState>) -> Result<RelayStatus, String> {
    let hub = state.hub.clone();
    tauri::async_runtime::spawn_blocking(move || hub.relay().status())
        .await
        .map_err(|e| e.to_string())
}

/// Disconnect a ground station from a server endpoint (kept out until the endpoint opens again).
#[tauri::command]
async fn relay_kick(state: State<'_, AppState>, endpoint: String, client: u64) -> Result<(), String> {
    let hub = state.hub.clone();
    tauri::async_runtime::spawn_blocking(move || hub.relay().kick(&endpoint, client))
        .await
        .map_err(|e| e.to_string())?
}

/// Keep Windows from sleeping / locking while a vehicle is connected (SYSTEM > Settings setting,
/// sent by the UI at start and when changed). The telemetry pump holds or releases it.
#[tauri::command]
async fn set_keep_awake(state: State<'_, AppState>, enabled: bool) -> Result<(), String> {
    state.keep_awake.set_enabled(enabled);
    Ok(())
}

#[tauri::command]
async fn set_map_online(state: State<'_, AppState>, online: bool) -> Result<(), String> {
    net::set_online_box(&state, online)
}

/// Whether missing Google / Bing tiles are downloaded (and whether this PC's policy forbids it).
#[tauri::command]
async fn tile_policy(state: State<'_, AppState>) -> Result<mcs_map::tiles::TilePolicy, String> {
    Ok(state.tiles.tile_policy())
}

/// Turn Google / Bing tile downloads on or off (SYSTEM > Settings). Refused (stays off) when the
/// PC's policy locks them off; returns the policy now in force.
#[tauri::command]
async fn set_commercial_tiles(state: State<'_, AppState>, enabled: bool) -> Result<mcs_map::tiles::TilePolicy, String> {
    state.tiles.set_commercial_downloads(enabled)
}

/// The tile servers the user added (SYSTEM > Settings), all of them. Refused as a whole, with the
/// reason, if any can't be used (bad id or address).
#[tauri::command]
async fn set_custom_tile_servers(state: State<'_, AppState>, servers: Vec<mcs_map::tiles::CustomTileServer>) -> Result<(), String> {
    state.tiles.set_custom_servers(servers)
}

/// Move the mouse cursor by (dx, dy) physical pixels: a map being dragged wraps the cursor to its
/// opposite edge (panels/map/dragWrap.ts). Desktop coordinates, so it works over pop-outs too.
#[tauri::command]
async fn move_cursor_by(app: AppHandle, dx: f64, dy: f64) -> Result<(), String> {
    let main = app.get_webview_window("main").ok_or("no main window")?;
    let p = app.cursor_position().map_err(|e| e.to_string())?;
    let o = main.inner_position().map_err(|e| e.to_string())?;
    let x = (p.x + dx).round() as i32 - o.x;
    let y = (p.y + dy).round() as i32 - o.y;
    main.set_cursor_position(tauri::PhysicalPosition::new(x, y)).map_err(|e| e.to_string())
}

/// ⚙ > Inspect (dev builds only): the WebView's developer tools for the window that asked.
/// WebView2's own right-click menu is off (`no_default_context_menu`), so this replaces its Inspect.
#[tauri::command]
async fn open_devtools(window: WebviewWindow) -> Result<(), String> {
    #[cfg(debug_assertions)]
    {
        window.open_devtools();
        Ok(())
    }
    #[cfg(not(debug_assertions))]
    {
        let _ = window;
        Err("Developer tools are only in dev builds.".into())
    }
}

/// For the map's "VFR chart is N days out of date" advisory (FAA sectional layer).
#[tauri::command]
async fn chart_status(state: State<'_, AppState>) -> Result<mcs_map::tiles::ChartStatus, String> {
    let tiles = state.tiles.clone();
    tauri::async_runtime::spawn_blocking(move || tiles.chart_status())
        .await
        .map_err(|e| e.to_string())
}

/// For the maps' looping overlays (IEM / NOAA radar, a user's loop server): the frames now (the
/// radar services are asked at most once a minute).
#[tauri::command]
async fn loop_status(state: State<'_, AppState>, source: mcs_map::frame_loop::LoopSource) -> Result<mcs_map::frame_loop::LoopStatus, String> {
    let tiles = state.tiles.clone();
    tauri::async_runtime::spawn_blocking(move || tiles.loop_status(&source))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn map_cache_dir(state: State<'_, AppState>) -> Result<String, String> {
    Ok(state.tiles.root().display().to_string())
}

#[derive(serde::Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
struct DataDirInfo {
    /// The data folder in use now (holds `gmapcache\TileDBv3\…` and `srtm\`).
    dir: String,
    /// The default folder (`tiles::default_data_dir`): the one chosen in the installer, else
    /// Mission Planner's if installed, else `%ProgramData%\MCS`.
    default_dir: String,
    exists: bool,
    /// Map layers with tiles in the folder; `null` = no map cache there.
    map_layers: Option<Vec<String>>,
    /// Terrain `.hgt` tiles; `null` = no `srtm` folder there.
    terrain_tiles: Option<usize>,
    /// AWS Terrain Tiles (`terrarium\<z>\<x>\<y>.png`); `null` = no `terrarium` folder there.
    terrarium_tiles: Option<usize>,
}

/// Choose the data folder map tiles and terrain are read from (and downloaded tiles written
/// to), laid out like Mission Planner's: `None` / empty = the default folder. Returns what
/// the folder holds, so the UI can show whether it is the right one.
#[tauri::command]
async fn set_data_dir(state: State<'_, AppState>, dir: Option<String>) -> Result<DataDirInfo, String> {
    let (tiles, terrain) = (state.tiles.clone(), state.terrain.clone());
    tauri::async_runtime::spawn_blocking(move || {
        let default_dir = mcs_map::tiles::default_data_dir();
        let dir = match dir.as_deref().map(str::trim) {
            Some(d) if !d.is_empty() => std::path::PathBuf::from(d),
            _ => default_dir.clone(),
        };
        tiles.set_root(mcs_map::tiles::cache_dir_in(&dir));
        terrain.set_data_dir(&dir);
        DataDirInfo {
            exists: dir.is_dir(),
            map_layers: tiles.layers_present(),
            terrain_tiles: mcs_map::srtm::count_tiles(&mcs_map::srtm::dir_in(&dir)),
            terrarium_tiles: mcs_map::terrain_tiles::count_tiles(&mcs_map::terrain_tiles::dir_in(&dir)),
            dir: dir.display().to_string(),
            default_dir: default_dir.display().to_string(),
        }
    })
    .await
    .map_err(|e| e.to_string())
}

/// Which terrain answers ground heights, and where the other may fill its gaps (SYSTEM >
/// Settings > Map and terrain data; the UI sends the saved choice as it starts).
#[tauri::command]
async fn set_terrain_settings(state: State<'_, AppState>, settings: TerrainSettings) -> Result<(), String> {
    state.terrain.set_settings(settings);
    Ok(())
}

/// How much memory (MB) loaded SRTM squares may take (SETTINGS > General > Map and terrain data;
/// the UI sends the saved choice as it starts).
#[tauri::command]
async fn set_terrain_memory(state: State<'_, AppState>, megabytes: u32) -> Result<(), String> {
    state.terrain.srtm().set_cache_limit((megabytes as usize).saturating_mul(1 << 20));
    Ok(())
}

// ------------------------------------------------------------------ events to the UI

/// An event the UI listens to. Every event is declared once, in `ui_events!` below (name =>
/// payload type); `npm run check:contract` turns that list into src/core/generated/events.ts,
/// which types the UI's `onEvent`. Emit only through [`emit_ui`] (the check rejects a bare
/// `.emit(`).
pub(crate) trait UiEvent: serde::Serialize + Clone {
    const NAME: &'static str;
}

macro_rules! ui_events {
    ($($name:literal => $ty:ty,)*) => {
        $(impl UiEvent for $ty {
            const NAME: &'static str = $name;
        })*
    };
}

ui_events! {
    "telemetry" => mcs_vehicle::hub::Snapshot,
    "status-text" => mcs_vehicle::hub::StatusText,
    "gcs-message" => GcsMessage,
    "command-ack" => mcs_vehicle::hub::CommandAck,
    "link-status" => LinkStatus,
    "vehicle-found" => VehicleFound,
    "param-progress" => config::ParamProgress,
    "ftp-progress" => ftp::FtpTransferProgress,
    "vehicle-log-progress" => vehicle_logs::VehicleLogProgress,
    "mission-progress" => plan::TransferProgress,
    "sitl-event" => mcs_vehicle::sitl::SitlEvent,
    "logic" => mcs_logic::runner::LogicEvent,
    "adsb" => Vec<mcs_vehicle::adsb::AdsbAircraft>,
    "plugin-progress" => plugins::PluginProgress,
    "plugin-service" => plugin_services::PluginServiceState,
    "plugin-map" => plugin_services::PluginMapChange,
    "plugin-page" => plugin_services::PluginPageMessage,
    "tlog" => tlog::TlogState,
    "joystick" => mcs_joystick::runner::JoystickEvent,
    "net-status" => mcs_net::NetStatus,
    "net-ask" => mcs_net::NetAsk,
}

/// A vehicle appeared on the link: its system id.
#[derive(Clone, serde::Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(transparent)]
pub(crate) struct VehicleFound(u8);

/// A message from MCS itself about a vehicle (e.g. terrain it asked for that MCS can't send),
/// shown in the Messages panel as MCS's, not the vehicle's.
#[derive(Clone, serde::Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(transparent)]
pub(crate) struct GcsMessage(mcs_vehicle::hub::StatusText);

/// Ground heights for the vehicles' terrain requests: the terrain the user chose (use
/// "Vehicle"), downloading what is missing as the Ground readout does (unless MCS is offline).
fn terrain_source(terrain: Arc<TerrainSources>) -> mcs_vehicle::terrain::TerrainSource {
    use mcs_map::srtm::{Terrain, tile_name};
    use mcs_vehicle::terrain::{GroundHeight, TerrainGap};
    Arc::new(move |lat, lon| {
        let gap = |gap| GroundHeight::Unavailable {
            area: tile_name(lat.floor() as i32, lon.floor() as i32),
            gap,
        };
        match terrain.lookup(TerrainUse::Vehicle, lat, lon, true).terrain {
            Terrain::Height(h) => GroundHeight::Height(h),
            Terrain::Ocean => GroundHeight::Height(0.0),
            Terrain::Downloading => gap(TerrainGap::Downloading),
            Terrain::Offline => gap(TerrainGap::Offline),
            Terrain::Missing => gap(TerrainGap::NoData),
        }
    })
}

/// Send an event to every window.
pub(crate) fn emit_ui<R: Runtime, E: UiEvent>(app: &AppHandle<R>, payload: E) {
    let _ = app.emit(E::NAME, payload);
}

fn forward_event<R: Runtime>(app: &AppHandle<R>, e: HubEvent) {
    match e {
        HubEvent::StatusText(s) => emit_ui(app, s),
        HubEvent::CommandAck(a) => emit_ui(app, a),
        HubEvent::Link(l) => emit_ui(app, l),
        HubEvent::VehicleFound { sysid } => {
            emit_ui(app, VehicleFound(sysid));
            passthrough::vehicle_found(app, sysid);
        }
        HubEvent::GcsMessage(m) => emit_ui(app, GcsMessage(m)),
    }
}

/// Emits telemetry at a fixed rate. Skips unchanged frames, but still sends at least twice a
/// second so "time since heartbeat" / link-lost indicators keep moving. Also keeps Windows awake
/// while a vehicle is connected, when the user wants that (`KeepAwake`), and sends ADS-B traffic
/// every [`TRAFFIC_PERIOD`] while there is any (and once more when the last aircraft goes), and
/// the `tlog` event when the telemetry log recorded or played changes (`tlog::TlogEvents`).
fn spawn_telemetry_pump<R: Runtime>(app: AppHandle<R>, hub: Arc<Hub>, keep_awake: Arc<KeepAwake>) {
    std::thread::Builder::new()
        .name("telemetry-pump".into())
        .spawn(move || {
            let period = Duration::from_millis(1000 / TELEMETRY_HZ);
            let mut last_version = u64::MAX;
            let mut last_sent = Instant::now();
            let mut traffic_sent = Instant::now();
            let mut had_traffic = false;
            let mut tlog_events = tlog::TlogEvents::default();
            loop {
                let started = Instant::now();
                // The playback looked at before and after the snapshot, and sent before it: a
                // snapshot is sent only when no seek finished meanwhile (the player moves the
                // epoch between clearing the old moment and showing the new one), so the UI
                // always knows which run of the log it is of (a seek never joins the flight
                // track to where the vehicle was before it). Otherwise it goes next time.
                let before = tlog::state(&hub);
                let snap = hub.snapshot();
                let after = tlog::state(&hub);
                let one_run = tlog::same_run(&before, &after);
                if let Some(state) = tlog_events.next(after) {
                    emit_ui(&app, state);
                }
                keep_awake.update(snap.vehicles.iter().any(|v| v.connected));
                if one_run && (snap.version != last_version || last_sent.elapsed() > Duration::from_millis(500)) {
                    last_version = snap.version;
                    last_sent = Instant::now();
                    emit_ui(&app, snap);
                }
                if traffic_sent.elapsed() >= TRAFFIC_PERIOD {
                    traffic_sent = Instant::now();
                    let traffic = hub.traffic();
                    if !traffic.is_empty() || had_traffic {
                        had_traffic = !traffic.is_empty();
                        emit_ui(&app, traffic);
                    }
                }
                std::thread::sleep(period.saturating_sub(started.elapsed()));
            }
        })
        .expect("spawn telemetry pump");
}

/// `mcstile://localhost/<Layer>/<z>/<x>/<y>` (on Windows: `http://mcstile.localhost/...`): map
/// tiles, and the terrain heatmap's (layer [`terrain_heatmap::LAYER`]).
fn tile_response(tiles: &TileStore, heatmap: &TerrainHeatmap, path: &str) -> Response<Vec<u8>> {
    let parts: Vec<&str> = path.trim_matches('/').split('/').collect();
    let parsed = match parts.as_slice() {
        [layer, z, x, y] => match (z.parse(), x.parse(), y.parse()) {
            (Ok(z), Ok(x), Ok(y)) => Some((*layer, z, x, y)),
            _ => None,
        },
        _ => None,
    };
    // Heatmap tiles change as terrain downloads and are quick to draw again: never cached by
    // the WebView (a tile drawn while a square downloaded would come back after a restart).
    let (tile, cache) = match parsed {
        Some((terrain_heatmap::LAYER, z, x, y)) => (
            heatmap.tile(z, x, y).map(|bytes| mcs_map::tiles::Tile {
                content_type: "image/png",
                bytes,
            }),
            "no-store",
        ),
        Some((layer, z, x, y)) => (tiles.get(layer, z, x, y), "max-age=86400"),
        // The 3D views' terrain around one point, within a radius (m, the default left out):
        // `Terrain3d/<lat>,<lon>[,<radius>]/z/x/y`.
        None => match parts.as_slice() {
            [terrain_heatmap::LAYER_3D, focus, z, x, y] => {
                let tile = match (terrain_heatmap::Radius3d::parse_focus(focus), z.parse(), x.parse(), y.parse()) {
                    (Some((f, r)), Ok(z), Ok(x), Ok(y)) => heatmap.tile_3d(f, r, z, x, y),
                    _ => None,
                };
                (
                    tile.map(|bytes| mcs_map::tiles::Tile {
                        content_type: "image/png",
                        bytes,
                    }),
                    "no-store",
                )
            }
            // Contour lines over that terrain, every `interval` m: `TerrainContours/<lat>,<lon>[,<radius>]/<interval>/z/x/y`.
            [terrain_contours::LAYER, focus, interval, z, x, y] => {
                let tile = match (
                    terrain_heatmap::Radius3d::parse_focus(focus),
                    interval.parse::<f64>(),
                    z.parse(),
                    x.parse(),
                    y.parse(),
                ) {
                    (Some((f, r)), Ok(i), Ok(z), Ok(x), Ok(y)) => terrain_contours::tile(heatmap, f, r, i, z, x, y),
                    _ => None,
                };
                (
                    tile.map(|bytes| mcs_map::tiles::Tile {
                        content_type: "image/png",
                        bytes,
                    }),
                    "no-store",
                )
            }
            _ => (None, ""),
        },
    };
    let builder = Response::builder().header("Access-Control-Allow-Origin", "*");
    match tile {
        Some(t) => builder
            .status(200)
            .header("Content-Type", t.content_type)
            .header("Cache-Control", cache)
            .body(t.bytes),
        None => builder.status(404).body(Vec::new()),
    }
    .unwrap_or_else(|_| Response::new(Vec::new()))
}

/// Panics in any thread are written to `%LOCALAPPDATA%\MCS\crash.log` and the system log (worker
/// panics are caught and the app keeps running; this keeps a record for bug reports). A panic
/// that repeats (the same place, e.g. once per MAVLink message) is written at most every 10 s,
/// with how many were skipped, so it can't fill the disk or flush the system log.
fn install_panic_log() {
    use std::collections::HashMap;
    use std::sync::{Mutex, OnceLock};
    static SEEN: OnceLock<Mutex<HashMap<String, mcs_util::log_throttle::LogThrottle>>> = OnceLock::new();
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let place = info.location().map(|l| format!("{}:{}", l.file(), l.line())).unwrap_or_default();
        let allowed = {
            let mut seen = SEEN.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner());
            if seen.len() > 256 {
                seen.clear();
            }
            seen.entry(place)
                .or_insert_with(|| mcs_util::log_throttle::LogThrottle::new(Duration::from_secs(10)))
                .allow()
        };
        let Some(skipped) = allowed else { return };
        let note = mcs_util::log_throttle::skipped_note(skipped);
        let thread = std::thread::current();
        let thread = thread.name().unwrap_or("?");
        if let Some(dir) = std::env::var_os("LOCALAPPDATA") {
            let dir = std::path::PathBuf::from(dir).join("MCS");
            let _ = std::fs::create_dir_all(&dir);
            if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("crash.log")) {
                let _ = writeln!(f, "[{:?}] thread '{thread}': {info}{note}", std::time::SystemTime::now());
            }
        }
        syslog::record(syslog::LogLevel::Error, "mcs::panic", format!("thread '{thread}': {info}{note}"));
        default_hook(info);
    }));
}

/// The main window, built here (tauri.conf.json has `"create": false`) so it can allow pop-out
/// windows: panels popped out of the dock open as real OS windows via `window.open` on MCS's own
/// pages. Their content stays driven by the main window's JavaScript, so telemetry, the mission
/// being edited and settings are shared without copying. Any other URL is refused.
///
/// Pop-outs are Tauri windows rather than WebView2's default popups, which show a URL bar. Their
/// title follows the page's `document.title` (set from the active panel in GroupActions.tsx).
fn create_main_window(app: &tauri::App) -> tauri::Result<()> {
    let config = app
        .config()
        .app
        .windows
        .iter()
        .find(|w| w.label == "main")
        .cloned()
        .expect("tauri.conf.json defines the main window");
    let handle = app.handle().clone();
    let count = AtomicUsize::new(0);
    let background = background_window();
    let maximized = config.maximized && !background;
    let mut builder = WebviewWindowBuilder::from_config(app.handle(), &config)?;
    if background {
        // Shown as it is created: only then does Windows show it without activating it (a
        // later show() takes the focus).
        builder = builder
            .visible(true)
            .focused(false)
            .maximized(false)
            .inner_size(1600.0, 900.0)
            .always_on_bottom(true);
    }
    let main = builder
        // Title from the page: "MCS - Mission Control System <version> - <firmware> on <board>" (VehicleTitle.tsx).
        .on_document_title_changed(|window, title| {
            let _ = window.set_title(&title);
        })
        // Paste in a text field's right-click menu reads the clipboard (shell/editMenu.ts).
        .enable_clipboard_access()
        .on_new_window(move |url, features| {
            if !is_app_url(&url) {
                return NewWindowResponse::Deny;
            }
            let label = format!("{POPOUT_PREFIX}{}", count.fetch_add(1, Ordering::Relaxed));
            match create_popout_window(&handle, label, features) {
                Ok(window) => NewWindowResponse::Create { window },
                Err(e) => {
                    log::error!("pop-out window: {e}");
                    NewWindowResponse::Deny
                }
            }
        })
        // Created hidden (`"visible": false`) and shown once the page has loaded, so the native
        // window never paints its default light background before WebView2 is ready.
        .on_page_load(move |window, payload| {
            if payload.event() == PageLoadEvent::Started {
                startup::mark("rust:page-started");
                let page = page_crash::Page::at(payload.url().path());
                page_crash::RECOVERY.lock().unwrap_or_else(|e| e.into_inner()).loading(page, Instant::now());
            }
            if payload.event() == PageLoadEvent::Finished {
                startup::mark("rust:page-loaded");
                if !background {
                    reveal_main_window(&window, maximized);
                }
            }
        })
        .build()?;

    #[cfg(windows)]
    no_default_context_menu(&main)?;
    #[cfg(windows)]
    no_smartscreen(&main)?;
    #[cfg(windows)]
    allow_camera(&main)?;
    #[cfg(windows)]
    reload_after_page_crash(&main)?;

    // Fallback: never leave the window hidden if the page fails to load.
    if !background {
        let late = main.clone();
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_secs(5));
            reveal_main_window(&late, maximized);
        });
    }

    // Pop-outs are driven by the main window: they can't outlive it.
    let handle = app.handle().clone();
    main.on_window_event(move |event| {
        if matches!(event, WindowEvent::Destroyed) {
            for (label, window) in handle.webview_windows() {
                if label.starts_with(POPOUT_PREFIX) {
                    let _ = window.destroy();
                }
            }
        }
    });
    Ok(())
}

/// A test instance that must not disturb the person at the PC (`MCS_BACKGROUND=1`, set by
/// `.agents/skills/drive-mcs/launch.mjs --background`): the main window opens 1600 × 900, behind
/// every other window, without taking the focus, and never reveals or focuses itself.
fn background_window() -> bool {
    std::env::var_os("MCS_BACKGROUND").is_some_and(|v| v == "1")
}

/// Show the main window the first time only (a dev reload must not re-maximize it).
fn reveal_main_window(window: &WebviewWindow, maximized: bool) {
    static SHOWN: AtomicBool = AtomicBool::new(false);
    if SHOWN.swap(true, Ordering::SeqCst) {
        return;
    }
    if maximized {
        let _ = window.maximize();
    }
    let _ = window.show();
    startup::mark("rust:window-shown");
    let _ = window.set_focus();
}

/// Window labels of pop-outs (no capability lists them, so they get no plugin permissions).
const POPOUT_PREFIX: &str = "popout-";

/// An empty window for `window.open` to load its page into, at the place it asked for.
fn create_popout_window(app: &AppHandle, label: String, features: NewWindowFeatures) -> tauri::Result<WebviewWindow> {
    let blank = "about:blank".parse().expect("valid url");
    // The UI asks Rust for things about this window (keep on top, size: popouts.rs) by its label.
    let label_script = format!("window.__MCS_WINDOW_LABEL__ = {};", serde_json::to_string(&label).expect("a string"));
    let window = WebviewWindowBuilder::new(app, label, WebviewUrl::External(blank))
        .title("MCS")
        .initialization_script(label_script)
        // Same dark background as the app (styles.css --bg), so no white flash while loading.
        .background_color(tauri::window::Color(0x1e, 0x20, 0x22, 0xff))
        // Tauri's file-drop handler blocks HTML drag and drop on Windows (dragging panel tabs).
        // The main window has it off too: `dragDropEnabled` in tauri.conf.json.
        .disable_drag_drop_handler()
        .enable_clipboard_access()
        .window_features(features)
        // No Windows title bar: MCS draws its own, with the window's buttons (keep on top, return,
        // menu) beside minimize / maximize / close (shell/PopoutTitleBar.tsx, popouts.rs). Tauri
        // still resizes it from its edges; the shadow gives it Windows 11's frame and corners.
        .decorations(false)
        .shadow(true)
        .on_navigation(is_app_url)
        .on_document_title_changed(|window, title| {
            let _ = window.set_title(&title);
        })
        .build()?;

    #[cfg(windows)]
    no_default_context_menu(&window)?;
    #[cfg(windows)]
    no_smartscreen(&window)?;
    #[cfg(windows)]
    destroy_on_js_close(&window)?;

    // Destroying the window outright skips the page's `beforeunload`, which is how dockview puts
    // the panel back in MCS. So close it from the page, and destroy it only if that doesn't work.
    let popout = window.clone();
    window.on_window_event(move |event| match event {
        WindowEvent::Focused(true) => popouts::focused(popout.app_handle(), popout.label()),
        WindowEvent::Destroyed => popouts::forget(popout.label()),
        WindowEvent::CloseRequested { api, .. } => {
            api.prevent_close();
            let _ = popout.eval("window.close()");
            let popout = popout.clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_secs(1));
                let _ = popout.destroy();
            });
        }
        _ => {}
    });
    Ok(window)
}

/// No WebView2 right-click menu (Back, Reload, Print, Inspect…): the only right-click menus are
/// MCS's own (their `contextmenu` handlers still run). Dev tools are under ⚙ > Inspect in dev builds.
#[cfg(windows)]
fn no_default_context_menu(window: &WebviewWindow) -> tauri::Result<()> {
    window.with_webview(|webview| {
        // SAFETY: COM calls on the WebView's own thread, where `with_webview` runs this.
        let off = unsafe {
            webview
                .controller()
                .CoreWebView2()
                .and_then(|w| w.Settings())
                .and_then(|s| s.SetAreDefaultContextMenusEnabled(false))
        };
        if let Err(e) = off {
            log::error!("right-click menu: {e}");
        }
    })
}

/// The Video panel may open the capture device the user chose, without WebView2's own question: a
/// Block there would be kept in the profile, with no page in MCS to undo it. Windows' camera
/// privacy setting still decides. Only MCS's own page (not a plugin's), and only the camera.
/// <https://learn.microsoft.com/en-us/microsoft-edge/webview2/reference/win32/icorewebview2permissionrequestedeventargs>
#[cfg(windows)]
fn allow_camera(window: &WebviewWindow) -> tauri::Result<()> {
    use webview2_com::Microsoft::Web::WebView2::Win32::{COREWEBVIEW2_PERMISSION_KIND_CAMERA, COREWEBVIEW2_PERMISSION_STATE_ALLOW};
    window.with_webview(|webview| {
        let handler = webview2_com::PermissionRequestedEventHandler::create(Box::new(|_, args| {
            let Some(args) = args else { return Ok(()) };
            let mut kind = Default::default();
            let mut uri = windows_core::PWSTR::null();
            // SAFETY: COM calls on the WebView's own thread, in its event; `uri` is freed by `take_pwstr`.
            unsafe {
                args.PermissionKind(&mut kind)?;
                args.Uri(&mut uri)?;
                let ours = webview2_com::take_pwstr(uri).parse().is_ok_and(|u| is_app_url(&u));
                if kind == COREWEBVIEW2_PERMISSION_KIND_CAMERA && ours {
                    args.SetState(COREWEBVIEW2_PERMISSION_STATE_ALLOW)?;
                }
            }
            Ok(())
        }));
        // SAFETY: COM calls on the WebView's own thread, where `with_webview` runs this.
        let added = unsafe {
            let mut token = 0;
            webview
                .controller()
                .CoreWebView2()
                .and_then(|w| w.add_PermissionRequested(&handler, &mut token))
        };
        if let Err(e) = added {
            log::warn!("the camera permission can't be answered by MCS: {e}");
        }
    })
}

/// WebView2's SmartScreen checks send what the WebView opens to Microsoft (RFC #148: always off).
/// MCS opens only its own pages; links go to the system browser and files are saved by Rust, so
/// it protects nothing here. `IsReputationCheckingRequired` (ICoreWebView2Settings8, WebView2
/// 1.0.1722.45+; applies to every WebView of the user data folder, from the next navigation):
/// <https://learn.microsoft.com/en-us/microsoft-edge/webview2/reference/win32/icorewebview2settings8>.
/// wry's default browser arguments (kept: MCS sets none) also disable `msSmartScreenProtection`.
#[cfg(windows)]
fn no_smartscreen(window: &WebviewWindow) -> tauri::Result<()> {
    use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Settings8;
    use windows_core::Interface;
    window.with_webview(|webview| {
        // SAFETY: COM calls on the WebView's own thread, where `with_webview` runs this.
        let off = unsafe {
            webview
                .controller()
                .CoreWebView2()
                .and_then(|w| w.Settings())
                .and_then(|s| s.cast::<ICoreWebView2Settings8>())
                .and_then(|s| s.SetIsReputationCheckingRequired(false))
        };
        // An older runtime without the setting: wry's arguments still turn SmartScreen off.
        if let Err(e) = off {
            log::warn!("SmartScreen setting: {e}");
        }
    })
}

/// A process behind the main window's page failed (WebView2's `ProcessFailed`): logged, and a dead
/// page renderer reloaded instead of leaving the window frozen, or replaced by the recovery page
/// when it keeps dying (`page_crash.rs`); the reloaded page says so (a toast). Pop-outs are
/// closed first: their pages are driven by the main window's, which is gone (the reloaded page
/// opens them again from the saved layout).
#[cfg(windows)]
fn reload_after_page_crash(window: &WebviewWindow) -> tauri::Result<()> {
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_PROCESS_FAILED_KIND, COREWEBVIEW2_PROCESS_FAILED_REASON, ICoreWebView2ProcessFailedEventArgs2,
    };
    use windows_core::Interface;
    let main = window.clone();
    // Raised about every 15 s while the page hangs: one line a minute.
    let unresponsive = mcs_util::log_throttle::LogThrottle::new(Duration::from_secs(60));
    window.with_webview(move |webview| {
        let main = main.clone();
        let handler = webview2_com::ProcessFailedEventHandler::create(Box::new(move |_, args| {
            let Some(args) = args else { return Ok(()) };
            let mut kind = COREWEBVIEW2_PROCESS_FAILED_KIND::default();
            // SAFETY: COM calls on the WebView's own thread, in its event callback.
            unsafe { args.ProcessFailedKind(&mut kind)? };
            let kind = kind.0;
            // Reason and exit code: WebView2 1.0.1108+ (an older runtime: left out of the line).
            let (reason, exit_code) = match args.cast::<ICoreWebView2ProcessFailedEventArgs2>() {
                Ok(a) => {
                    let mut reason = COREWEBVIEW2_PROCESS_FAILED_REASON::default();
                    let mut code = 0;
                    // SAFETY: as above.
                    let reason = unsafe { a.Reason(&mut reason) }.ok().map(|_| reason.0);
                    let code = unsafe { a.ExitCode(&mut code) }.ok().map(|_| code);
                    (reason, code)
                }
                Err(_) => (None, None),
            };
            if kind == page_crash::kind::RENDER_PROCESS_UNRESPONSIVE && unresponsive.allow().is_none() {
                return Ok(());
            }
            let dead = kind == page_crash::kind::RENDER_PROCESS_EXITED;
            let next = dead.then(|| page_crash::RECOVERY.lock().unwrap_or_else(|e| e.into_inner()).crash(Instant::now()));
            let r = page_crash::respond(kind, reason, exit_code, next);
            match r.level {
                syslog::LogLevel::Error => log::error!("{}", r.text),
                _ => log::warn!("{}", r.text),
            }
            if let Some(reload) = r.reload {
                page_crash::record(page_crash::PageCrash {
                    reason: reason.and_then(page_crash::PageCrashReason::from_webview2),
                    in_a_row: next.map_or(1, |(_, n)| n),
                });
                // Not from inside the WebView2 callback (destroying a pop-out closes its WebView).
                let main = main.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(reload.delay);
                    for (label, w) in main.app_handle().webview_windows() {
                        if label.starts_with(POPOUT_PREFIX) {
                            let _ = w.destroy();
                        }
                    }
                    let loaded = match reload.page {
                        page_crash::Page::Main => main.reload(),
                        page_crash::Page::Recovery => main.navigate(recovery_url(main.app_handle())),
                    };
                    if let Err(e) = loaded {
                        log::error!("reloading the main window's page failed: {e}");
                    }
                });
            }
            Ok(())
        }));
        let mut token = 0;
        // SAFETY: COM calls on the WebView's own thread, where `with_webview` runs this.
        let added = unsafe { webview.controller().CoreWebView2().and_then(|w| w.add_ProcessFailed(&handler, &mut token)) };
        if let Err(e) = added {
            log::error!("page crash handler: {e}");
        }
    })
}

/// The recovery page's URL: from the Vite dev server in dev, else the bundled app's.
#[cfg(windows)]
fn recovery_url(app: &AppHandle) -> tauri::Url {
    let dev = app.config().build.dev_url.clone().filter(|_| tauri::is_dev());
    let base = dev.unwrap_or_else(|| "http://tauri.localhost/".parse().expect("valid url"));
    base.join(page_crash::RECOVERY_FILE).expect("valid url")
}

/// On `window.close()` wry destroys only the WebView inside the window, leaving an empty frame
/// on screen; destroy the window too.
#[cfg(windows)]
fn destroy_on_js_close(window: &WebviewWindow) -> tauri::Result<()> {
    let popout = window.clone();
    window.with_webview(move |webview| {
        let handler = webview2_com::WindowCloseRequestedEventHandler::create(Box::new(move |_, _| {
            // Not from inside the WebView2 callback: destroying closes the WebView itself.
            let popout = popout.clone();
            std::thread::spawn(move || {
                let _ = popout.destroy();
            });
            Ok(())
        }));
        let mut token = 0;
        // SAFETY: COM calls on the WebView's own thread, where `with_webview` runs this.
        let added = unsafe {
            webview
                .controller()
                .CoreWebView2()
                .and_then(|w| w.add_WindowCloseRequested(&handler, &mut token))
        };
        if let Err(e) = added {
            log::error!("pop-out close handler: {e}");
        }
    })
}

/// MCS's own pages: the Vite dev server, or the bundled app (tauri://localhost on macOS/Linux,
/// http(s)://tauri.localhost on Windows). `about:blank` is how browsers start a popup.
fn is_app_url(url: &tauri::Url) -> bool {
    match url.scheme() {
        "about" => url.path() == "blank",
        "tauri" => url.host_str() == Some("localhost"),
        "http" | "https" => matches!((url.host_str(), url.port()), (Some("tauri.localhost"), _) | (Some("localhost"), Some(1420))),
        _ => false,
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    startup::mark("rust:main");
    syslog::install();
    install_panic_log();
    // Online mode before any request: the saved settings and the administrator's policy.
    net::init();

    let tiles = Arc::new(TileStore::at_default_dir());
    let terrain = Arc::new(TerrainSources::at_default_dir());
    let heatmap = Arc::new(TerrainHeatmap::new(terrain.clone()));
    let (tiles_for_protocol, heatmap_for_protocol) = (tiles.clone(), heatmap.clone());

    tauri::Builder::default()
        .register_asynchronous_uri_scheme_protocol("mcstile", move |_ctx, request, responder| {
            let (tiles, heatmap) = (tiles_for_protocol.clone(), heatmap_for_protocol.clone());
            let path = request.uri().path().to_string();
            // Disk/network I/O off the UI thread; many tiles load in parallel.
            tauri::async_runtime::spawn_blocking(move || {
                responder.respond(tile_response(&tiles, &heatmap, &path));
            });
        })
        .register_asynchronous_uri_scheme_protocol("mcsplugin", move |_ctx, request, responder| {
            let path = request.uri().path().to_string();
            tauri::async_runtime::spawn_blocking(move || responder.respond(plugins::plugin_response(&path)));
        })
        .register_asynchronous_uri_scheme_protocol("mcsvideo", move |ctx, request, responder| {
            let videos = ctx.app_handle().state::<video::VideoApp>().0.clone();
            let path = request.uri().path().to_string();
            let range = request.headers().get("range").and_then(|v| v.to_str().ok()).map(str::to_string);
            tauri::async_runtime::spawn_blocking(move || responder.respond(video::file_response(&videos, &path, range.as_deref())));
        })
        .manage(video::VideoApp::default())
        .manage(plugins::PluginHost::new())
        .manage(plugin_services::Services::default())
        .manage(plugin_commands::InFlight::default())
        .manage(Arc::new(dronecan::DroneCanHost::default()))
        .manage(Arc::new(passthrough::PassthroughHost::at(passthrough::file())))
        .manage(Arc::new(firmware::FirmwareHost::default()))
        .manage(review::OpenReview::default())
        .setup(move |app| {
            startup::mark("rust:setup");
            create_main_window(app)?;
            startup::mark("rust:window-created");
            let handle = app.handle().clone();
            let hub = Arc::new(Hub::new(move |e| forward_event(&handle, e)));
            hub.set_terrain_source(Some(terrain_source(terrain.clone())));
            // Telemetry logs are recorded by default (Mission Planner does too); the UI sends the
            // user's choice (SYSTEM > Settings) as it starts.
            hub.set_log_dir(Some(tlog::default_dir(app.handle())));
            mcs_vehicle::reconnect::start(&hub, Default::default());
            let keep_awake = Arc::new(KeepAwake::new());
            spawn_telemetry_pump(app.handle().clone(), hub.clone(), keep_awake.clone());
            plugin_services::spawn_pump(app.handle().clone(), hub.clone());
            // Optional auto-connect, e.g. MCS_AUTOCONNECT=udp:14550 (handy for SITL / dev).
            if let Some(cfg) = std::env::var("MCS_AUTOCONNECT").ok().and_then(|s| LinkConfig::parse(&s)) {
                let hub = hub.clone();
                let handle = app.handle().clone();
                std::thread::spawn(move || {
                    // Give the UI a moment to register its event listeners.
                    std::thread::sleep(Duration::from_millis(1500));
                    let (description, playback) = (cfg.describe(), cfg.is_playback());
                    if let Err(e) = hub.connect(cfg) {
                        // A log that can't be read leaves a link opened meanwhile open, and a
                        // wait for one that dropped (RECONNECTING, Stop waiting): neither is
                        // reported as disconnected (the log says why).
                        if hub.link_config().is_some() || hub.link_status().reconnecting {
                            log::warn!("auto-connect {description}: {e}");
                            return;
                        }
                        forward_event(
                            &handle,
                            HubEvent::Link(LinkStatus {
                                link: hub.link_id(),
                                connected: false,
                                description: format!("auto-connect {description}"),
                                error: Some(e),
                                playback,
                                reconnecting: false,
                            }),
                        );
                    }
                });
            }
            let mission_busy = Arc::new(AtomicBool::new(false));
            app.manage(logic::start(app.handle(), hub.clone(), mission_busy.clone(), logic::store_path()));
            app.manage(joystick::start(app.handle(), hub.clone(), Box::new(mcs_joystick::pad::SystemPads::default())));
            app.manage(rtk::start(hub.clone()));
            app.manage(AppState {
                hub,
                tiles,
                terrain,
                heatmap,
                // Simulators shipped with the installer ($INSTDIR\sitl; tauri.conf.json resources).
                sitl: Arc::new(match app.path().resource_dir() {
                    Ok(res) => Sitl::new(Sitl::default_root()).with_bundled(res.join("sitl")),
                    Err(_) => Sitl::new(Sitl::default_root()),
                }),
                mission_busy,
                param_busy: Arc::new(AtomicBool::new(false)),
                ftp_cancel: Arc::default(),
                logs_cancel: Arc::default(),
                keep_awake,
            });
            // The maps and terrain follow the saved network state; questions and status to the UI.
            net::apply_state(&app.state::<AppState>(), mcs_net::config::state());
            net::start(app.handle());
            sim::autostart_from_env(app.handle());
            startup::mark("rust:setup-done");
            Ok(())
        })
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .invoke_handler(tauri::generate_handler![
            list_ports,
            firmware::firmware_file_info,
            firmware::firmware_builds,
            firmware::firmware_versions,
            firmware::firmware_flash,
            firmware::firmware_state,
            firmware::firmware_cancel,
            firmware::firmware_dfu_devices,
            firmware::firmware_install_bootloader,
            connect,
            disconnect,
            link_status,
            arm,
            set_mode,
            rtl,
            set_mission_current,
            run_prearm_checks,
            get_modes,
            modes_for,
            send_command,
            setup_command,
            mavlink_inspector,
            link_stats,
            link_stats_reset,
            watch_sources,
            named_values,
            graph_samples,
            text_file_read,
            text_file_write,
            set_map_online,
            net::net_status,
            net::net_overview,
            net::net_set_state,
            net::net_set_group,
            net::net_set_mirror,
            net::net_answer,
            net::net_pending_asks,
            set_keep_awake,
            set_auto_reconnect,
            set_gcs_sysid,
            relay_configure,
            relay_status,
            relay_kick,
            stop_reconnecting,
            map_cache_dir,
            chart_status,
            loop_status,
            tile_policy,
            set_commercial_tiles,
            set_custom_tile_servers,
            move_cursor_by,
            open_devtools,
            popouts::set_popout_on_top,
            popouts::resize_popout,
            popouts::popout_window,
            config::params_download,
            dronecan::dronecan_connect,
            dronecan::dronecan_disconnect,
            dronecan::dronecan_state,
            dronecan::dronecan_inspector,
            dronecan::dronecan_inspect,
            dronecan::dronecan_stats,
            dronecan::dronecan_message_types,
            dronecan::dronecan_set_filter,
            dronecan::dronecan_params_read,
            dronecan::dronecan_params_cancel,
            dronecan::dronecan_param_set,
            dronecan::dronecan_param_opcode,
            dronecan::dronecan_restart,
            dronecan::dronecan_update,
            dronecan::dronecan_update_cancel,
            dronecan::dronecan_find_update,
            dronecan::dronecan_check_updates,
            dronecan::dronecan_passthrough_start,
            dronecan::dronecan_passthrough_stop,
            passthrough::passthrough_state,
            passthrough::passthrough_ports,
            passthrough::passthrough_start,
            passthrough::passthrough_finish,
            passthrough::passthrough_forget,
            ftp::ftp_list,
            ftp::ftp_download,
            ftp::ftp_upload,
            ftp::ftp_read_text,
            ftp::ftp_remove,
            ftp::ftp_create_dir,
            ftp::ftp_rename,
            ftp::ftp_crc,
            ftp::ftp_cancel,
            vehicle_logs::vehicle_logs,
            vehicle_logs::vehicle_log_download,
            vehicle_logs::vehicle_logs_cancel,
            config::param_set,
            config::param_read,
            config::params_commit,
            config::param_meta,
            config::param_docs_catalog,
            config::param_docs_download,
            config::param_docs_export,
            config::param_docs_import,
            config::param_docs_remove,
            config::params_load_file,
            config::params_save_file,
            plan::mission_catalog,
            plan::mission_download,
            plan::mission_upload,
            plan::kml_load_file,
            plan::plan_load_file,
            plan::plan_save_file,
            plan::plan_export,
            plan::mission_save_file,
            plan::plan_restore,
            plan::plan_startup_file,
            plan::plan_files_existing,
            plan::plan_autosave,
            plan::plan_keep_aside,
            plan::terrain_elevations,
            plan::antenna_los,
            plan::terrain_at,
            plan::terrain_range,
            plan::terrain_range_around,
            plan::change_altitude,
            plan::fly_to,
            set_data_dir,
            set_terrain_settings,
            set_terrain_memory,
            sim::sitl_start,
            sim::sitl_stop,
            sim::sitl_status,
            sim::sitl_frames,
            sim::startup_screen,
            startup::startup_report,
            syslog::system_log,
            syslog::system_log_write,
            page_crash::take_page_crash,
            syslog::debug_info,
            logic::logic_state,
            logic::logic_set_rules,
            logic::logic_set_controls,
            logic::logic_press,
            logic::logic_set_switch,
            logic::logic_select_vehicle,
            logic::logic_answer,
            logic::logic_plan_reply,
            logic::logic_set_hold_in_playback,
            joystick::joystick_preset,
            joystick::joystick_state,
            joystick::joystick_set_config,
            joystick::joystick_start,
            joystick::joystick_stop,
            rtk::rtk_connect,
            rtk::rtk_disconnect,
            rtk::rtk_set_inject,
            rtk::rtk_status,
            rtk::rtk_survey_in,
            rtk::rtk_use_position,
            rtk::ntrip_mountpoints,
            video::video_open,
            video::video_take,
            video::video_close,
            video::video_fetch,
            video::video_whep,
            plugins::plugins_list,
            plugins::plugins_folder,
            plugins::plugin_add,
            plugins::plugin_remove,
            plugins::plugin_set_enabled,
            plugins::plugin_set_values,
            plugins::plugin_run,
            plugins::plugin_cancel,
            plugins::plugin_set_granted,
            plugins::plugin_set_autostart,
            plugins::plugin_set_send_without_asking,
            plugins::plugin_set_send_without_asking_armed,
            plugin_commands::plugin_page_command,
            plugin_services::plugin_services,
            plugin_services::plugin_service_start,
            plugin_services::plugin_service_stop,
            plugin_services::plugins_mission,
            plugin_services::plugin_page_to_service,
            plugin_services::plugin_marker_moved,
            tlog::set_tlog_recording,
            tlog::tlog_state,
            tlog::tlog_set_playing,
            tlog::tlog_seek,
            tlog::tlog_play,
            tlog::tlog_set_speed,
            review::review_open,
            review::review_close,
            review::review_series,
            review::review_fit,
            review::review_param_docs,
            review::review_startup_file,
            review::review_link_tlog,
            review::review_find_tlogs,
            review::review_field_docs,
        ])
        .build(tauri::generate_context!())
        .expect("error while building MCS")
        .run(|app, event| {
            // Never leave a simulator running in the background after MCS closes.
            if let tauri::RunEvent::Exit = event {
                // The joystick is never dropped (the process exits): release the sticks now, off
                // this thread and waited for briefly.
                joystick::release_on_exit(app);
                if let Some(state) = app.try_state::<AppState>() {
                    state.sitl.stop();
                }
            }
        });
}
