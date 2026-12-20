//! Downloading the vehicle's onboard logs with MAVLink's log messages (`mcs_vehicle::log_download`):
//! the "Download via MAVLink" window of DATA > Log Playback and REVIEW. A log goes into its vehicle's
//! folder inside the logs folder, beside the telemetry logs; one transfer at a time.

use std::io::BufWriter;
use std::path::PathBuf;

use mcs_util::local_time::from_unix_local;
use mcs_vehicle::hub::Hub;
use mcs_vehicle::log_download::{LogDownload, VehicleLog};
use mcs_vehicle::modes::Firmware;
use mcs_vehicle::tlog::free_path;
use serde::Serialize;
use tauri::{AppHandle, Runtime, State};

use crate::AppState;

/// Progress of a log download (`vehicle-log-progress`), about ten times a second.
#[derive(Clone, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub(crate) struct VehicleLogProgress {
    /// The log's number on the vehicle.
    id: u16,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    done: u64,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    total: u64,
}

/// Run `f` off the async runtime with a log transfer with `sysid`, on link `link` only.
async fn with_logs<T: Send + 'static>(
    state: &State<'_, AppState>,
    sysid: u8,
    link: u64,
    f: impl FnOnce(&Hub, &mut LogDownload) -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    let hub = state.hub.clone();
    let cancel = state.logs_cancel.register();
    tauri::async_runtime::spawn_blocking(move || {
        let mut logs = LogDownload::new(&hub, link, sysid, &cancel.flag)?;
        f(&hub, &mut logs)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// The logs on the vehicle, the latest first.
#[tauri::command]
pub(crate) async fn vehicle_logs(state: State<'_, AppState>, sysid: u8, link: u64) -> Result<Vec<VehicleLog>, String> {
    with_logs(&state, sysid, link, |_, logs| logs.list()).await
}

/// Copy `log` (as listed) into the vehicle's folder inside `dir`, the logs folder (None: the
/// default one); the file it was saved as. It has its final name only once it is whole; a file
/// there already is never replaced.
#[tauri::command]
pub(crate) async fn vehicle_log_download<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, AppState>,
    sysid: u8,
    link: u64,
    log: VehicleLog,
    dir: Option<String>,
) -> Result<String, String> {
    let root = dir
        .filter(|d| !d.trim().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| crate::tlog::default_dir(&app));
    with_logs(&state, sysid, link, move |hub, logs| {
        let folder = root.join(hub.vehicle_log_folder(sysid)?);
        std::fs::create_dir_all(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
        let name = file_name(&log);
        // PX4 writes ULog files.
        let extension = if hub.firmware_of(sysid) == Firmware::Px4 { "ulg" } else { "bin" };
        let part = free_path(&folder, &name, "part");
        let started = std::time::Instant::now();
        // Only a file this call created is removed if it fails.
        let file = std::fs::File::create_new(&part).map_err(|e| format!("{}: {e}", part.display()))?;
        let saved = (|| {
            let mut out = BufWriter::with_capacity(256 * 1024, file);
            let n = logs.download(&log, &mut out, &|done, total| {
                crate::emit_ui(&app, VehicleLogProgress { id: log.id, done, total })
            })?;
            out.into_inner().map_err(|e| e.to_string())?.sync_all().map_err(|e| e.to_string())?;
            if logs.cancelled() {
                return Err("cancelled".to_string());
            }
            let dest = free_path(&folder, &name, extension);
            std::fs::rename(&part, &dest).map_err(|e| format!("{}: {e}", dest.display()))?;
            log::info!("downloaded an onboard log over MAVLink: {n} bytes in {:.1} s", started.elapsed().as_secs_f32());
            Ok(dest.display().to_string())
        })();
        if saved.is_err() {
            let _ = std::fs::remove_file(&part);
        }
        saved
    })
    .await
}

/// `2026-12-08 14-03-22 log 12` (this PC's time zone), or `log 12` when the vehicle didn't know
/// the time.
fn file_name(log: &VehicleLog) -> String {
    match log.time_utc {
        Some(t) => format!("{} log {}", from_unix_local(t as u64).file_stamp(), log.id),
        None => format!("log {}", log.id),
    }
}

/// Stop the list or download running; what arrived of it is removed.
#[tauri::command]
pub(crate) async fn vehicle_logs_cancel(state: State<'_, AppState>) -> Result<(), String> {
    state.logs_cancel.cancel_all();
    Ok(())
}
