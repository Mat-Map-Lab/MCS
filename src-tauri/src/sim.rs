//! SIMULATE screen commands: start/stop ArduPilot SITL and connect to it.

use std::time::{Duration, Instant};

use mcs_vehicle::link::LinkConfig;
use mcs_vehicle::sitl::{SITL_TCP_PORT, SitlChannel, SitlEvent, SitlFrameInfo, SitlOptions, SitlVehicle};
use serde::Serialize;
use tauri::{AppHandle, Manager, State};

use crate::AppState;

#[derive(Clone, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct SitlStatus {
    pub running: bool,
}

fn emit(app: &AppHandle, ev: SitlEvent) {
    crate::emit_ui(app, ev);
}

/// Download (if needed) and start SITL, then connect MCS to it over TCP 5760. Blocking.
pub fn start_and_connect(app: &AppHandle, options: &SitlOptions) -> Result<(), String> {
    let state = app.state::<AppState>();
    let (sitl, terrain, hub) = (state.sitl.clone(), state.terrain.clone(), state.hub.clone());
    let elevation = |lat, lon| terrain.elevation(mcs_map::terrain_source::TerrainUse::Sitl, lat, lon);
    sitl.start(options, &elevation, &|ev| emit(app, ev))?;

    // SITL waits for a GCS on serial0 before it starts simulating. Keep trying to connect
    // until it's listening (first start can take a while while it creates its EEPROM).
    emit(
        app,
        SitlEvent::Status {
            message: "Waiting for the simulator to listen on TCP 5760".into(),
            progress: None,
        },
    );
    let deadline = Instant::now() + Duration::from_secs(60);
    let cfg = LinkConfig::TcpOut {
        host: "127.0.0.1".into(),
        port: SITL_TCP_PORT,
    };
    loop {
        if !sitl.is_running() {
            let tail = sitl.log_tail(options, 15);
            let _ = sitl.poll_exit();
            return Err(format!("the simulator exited during startup.\n{tail}"));
        }
        if hub.connect(cfg.clone()).is_ok() {
            break;
        }
        if Instant::now() > deadline {
            sitl.stop();
            return Err("the simulator did not open TCP 5760 within 60 s".into());
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    emit(
        app,
        SitlEvent::Status {
            message: "Connected to simulator".into(),
            progress: Some(1.0),
        },
    );

    // Report when it exits on its own (crash, closed) so the UI can update.
    let watcher_app = app.clone();
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(Duration::from_millis(1000));
            let state = watcher_app.state::<AppState>();
            if let Some(msg) = state.sitl.poll_exit() {
                emit(&watcher_app, SitlEvent::Exited { message: msg });
                break;
            }
            if !state.sitl.is_running() {
                break; // stopped by the user
            }
        }
    });
    Ok(())
}

#[tauri::command]
pub async fn sitl_start(app: AppHandle, options: SitlOptions) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || start_and_connect(&app, &options))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn sitl_stop(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    let sitl = state.sitl.clone();
    let hub = state.hub.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let was_running = sitl.is_running();
        // Drop the link first so the reader isn't left talking to a dead socket.
        if hub.link_status().description.contains(&format!(":{SITL_TCP_PORT}")) {
            hub.disconnect();
        }
        sitl.stop();
        if was_running {
            emit(
                &app,
                SitlEvent::Exited {
                    message: "simulator stopped".into(),
                },
            );
        }
    })
    .await
    .map_err(|e| e.to_string())
}

/// The physics models ("frames") each simulated vehicle offers, in display order.
#[tauri::command]
pub async fn sitl_frames() -> Vec<SitlFrameInfo> {
    mcs_vehicle::sitl::frames()
}

#[tauri::command]
pub async fn sitl_status(state: State<'_, AppState>) -> Result<SitlStatus, String> {
    Ok(SitlStatus {
        running: state.sitl.is_running(),
    })
}

/// Dev/automation hook: `MCS_AUTOSITL=plane|quadplane|copter|heli|rover|boat` starts that
/// simulator (stable build, ArduPilot's default location) when MCS opens.
pub fn autostart_from_env(app: &AppHandle) {
    let Ok(name) = std::env::var("MCS_AUTOSITL") else { return };
    let vehicle = match name.to_ascii_lowercase().as_str() {
        "plane" => SitlVehicle::Plane,
        "quadplane" => SitlVehicle::QuadPlane,
        "copter" => SitlVehicle::Copter,
        "heli" => SitlVehicle::Heli,
        "rover" => SitlVehicle::Rover,
        "boat" => SitlVehicle::Boat,
        _ => return,
    };
    let options = SitlOptions {
        vehicle,
        frame: None,
        channel: SitlChannel::Stable,
        home_lat: 41.859430, // former Meigs Field, Chicago
        home_lon: -87.608687,
        home_alt: Some(181.0), // Meigs Field elevation (593 ft)
        heading: 0.0,
        speedup: 1,
        wipe: false,
        update: false,
        custom_binary: None,
        params_file: None,
        extra_args: String::new(),
    };
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(1500)); // let the UI register listeners
        if let Err(e) = start_and_connect(&app, &options) {
            emit(
                &app,
                SitlEvent::Exited {
                    message: format!("auto-start failed: {e}"),
                },
            );
        }
    });
}

/// Dev/automation hook: `MCS_START_SCREEN=plan|sim|data` picks the screen MCS opens on.
#[tauri::command]
pub async fn startup_screen() -> Option<String> {
    std::env::var("MCS_START_SCREEN").ok()
}
