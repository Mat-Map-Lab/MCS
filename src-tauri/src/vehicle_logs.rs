//! Downloading the vehicle's onboard logs with MAVLink's log messages (`mcs_vehicle::log_download`):
//! the "Download via MAVLink" window of DATA > Log Playback and REVIEW. A log goes into its vehicle's
//! folder inside the logs folder, beside the telemetry logs; one transfer at a time.

use std::io::BufWriter;
use std::path::{Path, PathBuf};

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
            let dest = publish(&part, &folder, &name, extension)?;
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

/// Move the whole `part` to a free name in `folder` (`name.extension`, else `name (2).extension`, ...),
/// never over anything there: a name taken after it looked free means the next one.
fn publish(part: &Path, folder: &Path, name: &str, extension: &str) -> Result<PathBuf, String> {
    for n in 1u32.. {
        let dest = folder.join(if n == 1 {
            format!("{name}.{extension}")
        } else {
            format!("{name} ({n}).{extension}")
        });
        // Not `exists()`: a broken link counts as taken.
        if std::fs::symlink_metadata(&dest).is_ok() {
            continue;
        }
        match move_new(part, &dest) {
            Ok(()) => return Ok(dest),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(format!("{}: {e}", dest.display())),
        }
    }
    Err(format!("{}: no free name for {name}", folder.display()))
}

/// Rename `from` to `to` only if no file is there (checked as it moves): `AlreadyExists` if one is.
#[cfg(windows)]
fn move_new(from: &Path, to: &Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::{MOVEFILE_WRITE_THROUGH, MoveFileExW};
    let wide = |p: &Path| p.as_os_str().encode_wide().chain([0]).collect::<Vec<u16>>();
    let (from, to) = (wide(from), wide(to));
    // Without MOVEFILE_REPLACE_EXISTING (what std::fs::rename passes) a file at `to` stops it.
    if unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), MOVEFILE_WRITE_THROUGH) } == 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(())
}

/// Rename `from` to `to` only if no file is there (checked as it moves): `AlreadyExists` if one is.
#[cfg(not(windows))]
fn move_new(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::hard_link(from, to)?;
    std::fs::remove_file(from)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn publish_never_replaces_a_file() {
        let dir = std::env::temp_dir().join(format!("mcs-publish-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("log 1.bin"), b"old").unwrap();
        let part = dir.join("log 1.part");
        std::fs::write(&part, b"new").unwrap();
        // The name was free when chosen, then taken.
        assert!(matches!(move_new(&part, &dir.join("log 1.bin")), Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists));
        let dest = publish(&part, &dir, "log 1", "bin").unwrap();
        assert_eq!(dest, dir.join("log 1 (2).bin"));
        assert_eq!(std::fs::read(dir.join("log 1.bin")).unwrap(), b"old");
        assert_eq!(std::fs::read(&dest).unwrap(), b"new");
        assert!(!part.exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
