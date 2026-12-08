//! CONFIG > MAVFTP commands: the files of a vehicle component over MAVLink FTP
//! (`mcs_vehicle::ftp`). One conversation at a time (the parameter download included); a read or
//! write reports `ftp-progress` and stops on `ftp_cancel`.

use std::sync::atomic::Ordering;

use mcs_vehicle::ftp::{Ftp, FtpEntry, FtpEntryKind};
use mcs_vehicle::hub::Hub;
use serde::Serialize;
use tauri::{AppHandle, Runtime, State};

use crate::AppState;

/// Which way a transfer goes.
#[derive(Clone, Copy, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "lowercase")]
pub(crate) enum FtpDirection {
    Download,
    Upload,
}

/// Progress of a file transfer (`ftp-progress`).
#[derive(Clone, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub(crate) struct FtpTransferProgress {
    /// The file on the vehicle.
    path: String,
    direction: FtpDirection,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    done: u64,
    /// 0 when the vehicle didn't say how big the file is.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    total: u64,
}

/// Largest file `ftp_read_text` shows.
const TEXT_MAX: usize = 256 * 1024;

/// Run `f` with an FTP conversation with component `compid` (None: the autopilot) of `sysid`,
/// off the async runtime.
async fn with_ftp<T: Send + 'static>(
    state: &State<'_, AppState>,
    sysid: u8,
    compid: Option<u8>,
    f: impl FnOnce(&mut Ftp) -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    let hub = state.hub.clone();
    let cancel = state.ftp_cancel.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let hub: &Hub = &hub;
        let (compid, _) = hub.component_target(sysid, compid)?;
        let ftp = Ftp::new(hub, sysid, compid);
        // A cancel meant for an earlier transfer doesn't stop this one.
        cancel.store(false, Ordering::SeqCst);
        let mut ftp = ftp.cancel_on(&cancel);
        f(&mut ftp)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// The entries of a folder on the vehicle ("/" is the root), folders first.
#[tauri::command]
pub async fn ftp_list(state: State<'_, AppState>, sysid: u8, compid: Option<u8>, path: String) -> Result<Vec<FtpEntry>, String> {
    with_ftp(&state, sysid, compid, move |ftp| ftp.list(&path)).await
}

/// Copy a file from the vehicle to `dest` on this PC (creating its folder); returns its size in bytes.
#[tauri::command]
pub async fn ftp_download<R: Runtime>(app: AppHandle<R>, state: State<'_, AppState>, sysid: u8, compid: Option<u8>, path: String, dest: String) -> Result<u64, String> {
    with_ftp(&state, sysid, compid, move |ftp| {
        let progress = |done, total| crate::emit_ui(&app, FtpTransferProgress { path: path.clone(), direction: FtpDirection::Download, done, total });
        let data = ftp.read(&path, &progress)?;
        // A folder download puts files in subfolders of the one picked.
        if let Some(dir) = std::path::Path::new(&dest).parent() {
            std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        }
        std::fs::write(&dest, &data).map_err(|e| format!("{dest}: {e}"))?;
        log::info!("downloaded {} bytes from the vehicle over MAVLink FTP", data.len());
        Ok(data.len() as u64)
    })
    .await
}

/// Copy `source` from this PC to `path` on the vehicle (replacing a file there), checked by the
/// vehicle's CRC32.
#[tauri::command]
pub async fn ftp_upload<R: Runtime>(app: AppHandle<R>, state: State<'_, AppState>, sysid: u8, compid: Option<u8>, source: String, path: String) -> Result<(), String> {
    let data = tauri::async_runtime::spawn_blocking({
        let source = source.clone();
        move || std::fs::read(&source).map_err(|e| format!("{source}: {e}"))
    })
    .await
    .map_err(|e| e.to_string())??;
    with_ftp(&state, sysid, compid, move |ftp| {
        let progress = |done, total| crate::emit_ui(&app, FtpTransferProgress { path: path.clone(), direction: FtpDirection::Upload, done, total });
        ftp.write(&path, &data, &progress)?;
        log::info!("uploaded {} bytes to the vehicle over MAVLink FTP", data.len());
        Ok(())
    })
    .await
}

/// A file on the vehicle as text (invalid UTF-8 replaced), for viewing; at most 256 KiB.
#[tauri::command]
pub async fn ftp_read_text<R: Runtime>(app: AppHandle<R>, state: State<'_, AppState>, sysid: u8, compid: Option<u8>, path: String) -> Result<String, String> {
    with_ftp(&state, sysid, compid, move |ftp| {
        let progress = |done, total| crate::emit_ui(&app, FtpTransferProgress { path: path.clone(), direction: FtpDirection::Download, done, total });
        let data = ftp.read(&path, &progress)?;
        if data.len() > TEXT_MAX {
            return Err(format!("{path} is too big to view ({} KiB): download it instead", data.len() / 1024));
        }
        Ok(String::from_utf8_lossy(&data).into_owned())
    })
    .await
}

/// Delete a file, or an empty folder.
#[tauri::command]
pub async fn ftp_remove(state: State<'_, AppState>, sysid: u8, compid: Option<u8>, path: String, kind: FtpEntryKind) -> Result<(), String> {
    with_ftp(&state, sysid, compid, move |ftp| match kind {
        FtpEntryKind::File => ftp.remove_file(&path),
        FtpEntryKind::Dir => ftp.remove_dir(&path),
    })
    .await
}

#[tauri::command]
pub async fn ftp_create_dir(state: State<'_, AppState>, sysid: u8, compid: Option<u8>, path: String) -> Result<(), String> {
    with_ftp(&state, sysid, compid, move |ftp| ftp.create_dir(&path)).await
}

/// Rename or move a file or folder.
#[tauri::command]
pub async fn ftp_rename(state: State<'_, AppState>, sysid: u8, compid: Option<u8>, from: String, to: String) -> Result<(), String> {
    with_ftp(&state, sysid, compid, move |ftp| ftp.rename(&from, &to)).await
}

/// The vehicle's CRC32 of a file (None: the vehicle can't compute one).
#[tauri::command]
pub async fn ftp_crc(state: State<'_, AppState>, sysid: u8, compid: Option<u8>, path: String) -> Result<Option<u32>, String> {
    with_ftp(&state, sysid, compid, move |ftp| ftp.crc(&path)).await
}

/// Stop the running listing, read or write (an upload's partial file is removed).
#[tauri::command]
pub async fn ftp_cancel(state: State<'_, AppState>) -> Result<(), String> {
    state.ftp_cancel.store(true, Ordering::SeqCst);
    Ok(())
}
