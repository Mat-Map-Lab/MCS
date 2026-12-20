//! VEHICLE > MAVFTP commands: the files of a vehicle component over MAVLink FTP
//! (`mcs_vehicle::ftp`). One conversation at a time (the parameter download included); a read or
//! write reports `ftp-progress` and stops on `ftp_cancel`.

use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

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
const TEXT_MAX: u32 = 256 * 1024;

/// The cancel flags of the transfer commands running or waiting for their turn (FTP's, and in a
/// list of their own the log downloads', vehicle_logs.rs): `ftp_cancel` stops them all, and each command starts with a flag of its own (a cancel never carries over).
#[derive(Default)]
pub(crate) struct FtpCancel(Mutex<Vec<Arc<AtomicBool>>>);

impl FtpCancel {
    pub(crate) fn register(self: &Arc<Self>) -> CancelToken {
        let flag = Arc::new(AtomicBool::new(false));
        self.0.lock().unwrap().push(flag.clone());
        CancelToken { all: self.clone(), flag }
    }

    pub(crate) fn cancel_all(&self) {
        for f in self.0.lock().unwrap().iter() {
            f.store(true, Ordering::SeqCst);
        }
    }
}

/// One command's cancel flag, unregistered when it ends.
pub(crate) struct CancelToken {
    all: Arc<FtpCancel>,
    pub(crate) flag: Arc<AtomicBool>,
}

impl Drop for CancelToken {
    fn drop(&mut self) {
        self.all.0.lock().unwrap().retain(|f| !Arc::ptr_eq(f, &self.flag));
    }
}

/// Run `f` with an FTP conversation with component `compid` (None: the autopilot) of `sysid`,
/// off the async runtime; only on link `link` when given (else the one open now).
async fn with_ftp<T: Send + 'static>(
    state: &State<'_, AppState>,
    link: Option<u64>,
    sysid: u8,
    compid: Option<u8>,
    f: impl FnOnce(&mut Ftp) -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    // Cancellable from now on, while it waits for another conversation to end too.
    let token = state.ftp_cancel.register();
    with_ftp_as(state, token, link, sysid, compid, f).await
}

/// [`with_ftp`] for a command that registered its cancel flag earlier (before work of its own).
async fn with_ftp_as<T: Send + 'static>(
    state: &State<'_, AppState>,
    token: CancelToken,
    link: Option<u64>,
    sysid: u8,
    compid: Option<u8>,
    f: impl FnOnce(&mut Ftp) -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    let hub = state.hub.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let hub: &Hub = &hub;
        // The conversation stays on the link the target was found on: the one the page saw it
        // on (`link`, `LinkStatus::link`), if it says.
        let now = hub.link_id();
        if link.is_some_and(|l| l != now) {
            return Err("the link changed".into());
        }
        let link = now;
        let (compid, _) = hub.component_target(sysid, compid)?;
        let mut ftp = Ftp::new_on(hub, link, sysid, compid).cancel_on(&token.flag);
        ftp.cancelled()?;
        f(&mut ftp)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// The entries of a folder on the vehicle ("/" is the root), folders first.
#[tauri::command]
pub async fn ftp_list(state: State<'_, AppState>, sysid: u8, compid: Option<u8>, link: Option<u64>, path: String) -> Result<Vec<FtpEntry>, String> {
    with_ftp(&state, link, sysid, compid, move |ftp| ftp.list(&path)).await
}

/// Copy a file from the vehicle to `dest` on this PC (creating its folder); returns its size in
/// bytes. `replace`: a file already at `dest` is replaced (only once the new copy is whole); else
/// it is kept and the result is None. `within`: `dest` must be inside this folder (a folder
/// download, whose names come from the vehicle).
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn ftp_download<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, AppState>,
    sysid: u8,
    compid: Option<u8>,
    link: Option<u64>,
    path: String,
    dest: String,
    replace: bool,
    within: Option<String>,
) -> Result<Option<u64>, String> {
    let dest = match &within {
        Some(root) => inside(Path::new(root), Path::new(&dest))?,
        None => PathBuf::from(&dest),
    };
    if !replace && dest.exists() {
        return Ok(None);
    }
    with_ftp(&state, link, sysid, compid, move |ftp| {
        let progress = |done, total| {
            crate::emit_ui(
                &app,
                FtpTransferProgress {
                    path: path.clone(),
                    direction: FtpDirection::Download,
                    done,
                    total,
                },
            )
        };
        let data = ftp.read(&path, &progress)?;
        // A folder download puts files in subfolders of the one picked (real folders: a link
        // there could lead elsewhere).
        if let Some(dir) = dest.parent() {
            match &within {
                Some(root) => folders_inside(Path::new(root), dir)?,
                None => std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?,
            }
        }
        let saved = if replace { save_replacing(&dest, &data) } else { save_new(&dest, &data) };
        let saved = saved.map_err(|e| format!("{}: {e}", dest.display()))?;
        if saved {
            log::info!("downloaded {} bytes from the vehicle over MAVLink FTP", data.len());
        }
        Ok(saved.then_some(data.len() as u64))
    })
    .await
}

/// `dest` when it is inside `root` and names no `..`, drive or device: a name from the vehicle
/// can't put a file anywhere else.
fn inside(root: &Path, dest: &Path) -> Result<PathBuf, String> {
    let bad = || format!("{} is outside the folder picked", dest.display());
    let rest = dest.strip_prefix(root).map_err(|_| bad())?;
    for c in rest.components() {
        let Component::Normal(name) = c else { return Err(bad()) };
        let name = name.to_string_lossy();
        let stem = name.split('.').next().unwrap_or_default().trim_end().to_ascii_uppercase();
        let device = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
            || (stem.len() == 4 && (stem.starts_with("COM") || stem.starts_with("LPT")) && stem.as_bytes()[3].is_ascii_digit());
        if device || name.contains(':') || name.ends_with(['.', ' ']) {
            return Err(format!("{name}: not a name a file on this PC can have"));
        }
    }
    if rest.as_os_str().is_empty() {
        return Err(bad());
    }
    Ok(dest.to_path_buf())
}

/// Make `dir` and the folders between it and `root` (inside `root`, as [`inside`] checked),
/// each a real folder: a link or junction among them is refused, whoever made it.
fn folders_inside(root: &Path, dir: &Path) -> Result<(), String> {
    let rest = dir.strip_prefix(root).map_err(|_| format!("{} is outside the folder picked", dir.display()))?;
    let mut at = root.to_path_buf();
    for c in rest.components() {
        at.push(c);
        match std::fs::create_dir(&at) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(format!("{}: {e}", at.display())),
        }
        let meta = std::fs::symlink_metadata(&at).map_err(|e| format!("{}: {e}", at.display()))?;
        if meta.file_type().is_symlink() || !meta.is_dir() {
            return Err(format!("{}: a link or a file, not a folder: nothing is saved through it", at.display()));
        }
    }
    Ok(())
}

/// Write `data` to a new file beside `dest` (a name no one else has), then move it into place:
/// a failed write leaves the old file.
fn save_replacing(dest: &Path, data: &[u8]) -> std::io::Result<bool> {
    use std::io::Write;
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let name = dest.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let (part, mut f) = loop {
        let n = N.fetch_add(1, Ordering::Relaxed);
        let part = dest.with_file_name(format!(".{name}.{}-{n}.part", std::process::id()));
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&part) {
            Ok(f) => break (part, f),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    };
    let result = f.write_all(data).and_then(|_| f.sync_all());
    drop(f);
    let result = result.and_then(|_| std::fs::rename(&part, dest));
    if result.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    result.map(|_| true)
}

/// Write `data` to `dest` only if no file is there (checked as it is created): false if one is.
fn save_new(dest: &Path, data: &[u8]) -> std::io::Result<bool> {
    use std::io::Write;
    let mut f = match std::fs::OpenOptions::new().write(true).create_new(true).open(dest) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => return Ok(false),
        Err(e) => return Err(e),
    };
    let result = f.write_all(data).and_then(|_| f.sync_all());
    if result.is_err() {
        drop(f);
        let _ = std::fs::remove_file(dest);
    }
    result.map(|_| true)
}

/// Copy `source` from this PC to `path` on the vehicle (replacing a file there), checked by the
/// vehicle's CRC32.
#[tauri::command]
pub async fn ftp_upload<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, AppState>,
    sysid: u8,
    compid: Option<u8>,
    link: Option<u64>,
    source: String,
    path: String,
) -> Result<(), String> {
    // Cancellable while the file is read from this PC too.
    let token = state.ftp_cancel.register();
    let data = tauri::async_runtime::spawn_blocking({
        let source = source.clone();
        move || std::fs::read(&source).map_err(|e| format!("{source}: {e}"))
    })
    .await
    .map_err(|e| e.to_string())??;
    with_ftp_as(&state, token, link, sysid, compid, move |ftp| {
        let progress = |done, total| {
            crate::emit_ui(
                &app,
                FtpTransferProgress {
                    path: path.clone(),
                    direction: FtpDirection::Upload,
                    done,
                    total,
                },
            )
        };
        ftp.write(&path, &data, &progress)?;
        log::info!("uploaded {} bytes to the vehicle over MAVLink FTP", data.len());
        Ok(())
    })
    .await
}

/// A file on the vehicle as text (invalid UTF-8 replaced), for viewing; at most 256 KiB.
#[tauri::command]
pub async fn ftp_read_text<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, AppState>,
    sysid: u8,
    compid: Option<u8>,
    link: Option<u64>,
    path: String,
) -> Result<String, String> {
    with_ftp(&state, link, sysid, compid, move |ftp| {
        let progress = |done, total| {
            crate::emit_ui(
                &app,
                FtpTransferProgress {
                    path: path.clone(),
                    direction: FtpDirection::Download,
                    done,
                    total,
                },
            )
        };
        match ftp.read_at_most(&path, TEXT_MAX, &progress)? {
            Some(data) => Ok(String::from_utf8_lossy(&data).into_owned()),
            None => Err(format!("{path} is too big to view (over {} KiB): download it instead", TEXT_MAX / 1024)),
        }
    })
    .await
}

/// Delete a file, or an empty folder.
#[tauri::command]
pub async fn ftp_remove(state: State<'_, AppState>, sysid: u8, compid: Option<u8>, link: Option<u64>, path: String, kind: FtpEntryKind) -> Result<(), String> {
    with_ftp(&state, link, sysid, compid, move |ftp| match kind {
        FtpEntryKind::File => ftp.remove_file(&path),
        FtpEntryKind::Dir => ftp.remove_dir(&path),
    })
    .await
}

#[tauri::command]
pub async fn ftp_create_dir(state: State<'_, AppState>, sysid: u8, compid: Option<u8>, link: Option<u64>, path: String) -> Result<(), String> {
    with_ftp(&state, link, sysid, compid, move |ftp| ftp.create_dir(&path)).await
}

/// Rename or move a file or folder.
#[tauri::command]
pub async fn ftp_rename(state: State<'_, AppState>, sysid: u8, compid: Option<u8>, link: Option<u64>, from: String, to: String) -> Result<(), String> {
    with_ftp(&state, link, sysid, compid, move |ftp| ftp.rename(&from, &to)).await
}

/// The vehicle's CRC32 of a file (None: the vehicle can't compute one).
#[tauri::command]
pub async fn ftp_crc(state: State<'_, AppState>, sysid: u8, compid: Option<u8>, link: Option<u64>, path: String) -> Result<Option<u32>, String> {
    with_ftp(&state, link, sysid, compid, move |ftp| ftp.crc(&path)).await
}

/// Stop the running listing, read or write, and any waiting for their turn (an upload's
/// partial file is removed).
#[tauri::command]
pub async fn ftp_cancel(state: State<'_, AppState>) -> Result<(), String> {
    state.ftp_cancel.cancel_all();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folder_downloads_stay_inside_the_folder() {
        let root = std::env::temp_dir().join("logs");
        let under = |parts: &[&str]| parts.iter().fold(root.clone(), |p, c| p.join(c));
        assert!(inside(&root, &under(&["APM", "1.BIN"])).is_ok());
        let outside = std::env::temp_dir().join("other").join("x");
        for bad in [
            under(&["..", "x"]),
            outside,
            root.clone(),
            under(&["a", "..", "..", "x"]),
            under(&["CON.txt"]),
            under(&["a:b"]),
            under(&["x."]),
        ] {
            assert!(inside(&root, &bad).is_err(), "{}", bad.display());
        }
    }

    #[test]
    fn folder_downloads_never_go_through_a_link() {
        let base = std::env::temp_dir().join(format!("mcs-ftp-link-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let (root, elsewhere) = (base.join("picked"), base.join("elsewhere"));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::create_dir_all(&elsewhere).unwrap();
        let link = root.join("APM");
        #[cfg(windows)] // a junction: no privilege needed, unlike a symbolic link
        let made = std::process::Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .arg(&link)
            .arg(&elsewhere)
            .output()
            .is_ok_and(|o| o.status.success());
        #[cfg(unix)]
        let made = std::os::unix::fs::symlink(&elsewhere, &link).is_ok();
        assert!(made, "link made");
        assert!(folders_inside(&root, &root.join("APM").join("LOGS")).is_err());
        assert!(!elsewhere.join("LOGS").exists(), "nothing made through the link");
        folders_inside(&root, &root.join("real").join("LOGS")).unwrap();
        assert!(root.join("real").join("LOGS").is_dir());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn saving_keeps_or_replaces_as_asked() {
        let dir = std::env::temp_dir().join(format!("mcs-ftp-save-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("a.bin");
        std::fs::write(&f, b"old").unwrap();
        assert!(!save_new(&f, b"new").unwrap(), "kept");
        assert_eq!(std::fs::read(&f).unwrap(), b"old");
        std::fs::write(dir.join("a.bin.part"), b"someone's").unwrap();
        assert!(save_replacing(&f, b"new").unwrap());
        assert_eq!(std::fs::read(&f).unwrap(), b"new");
        assert_eq!(
            std::fs::read(dir.join("a.bin.part")).unwrap(),
            b"someone's",
            "a file of that name is left alone"
        );
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2, "no temporary file left");
        assert!(save_new(&dir.join("b.bin"), b"b").unwrap());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
