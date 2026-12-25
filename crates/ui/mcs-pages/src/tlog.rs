//! Telemetry logs (src/core/tlog.ts, src-tauri/src/tlog.rs): every MAVLink message of a connection,
//! in a .tlog of its own. The Hub records them once it has a folder; here is the user's choice.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use mcs_vehicle::hub::Hub;

use mcs_platform::settings::Key;

pub const RECORD: Key<bool> = Key::new("tlog.record", || true);
/// The folder chosen; empty: [`default_dir`].
pub const DIR: Key<String> = Key::new("tlog.dir", String::new);

/// The saved choice, before the first link is opened. `trial` (a picture or a benchmark): recorded
/// only into a folder given for it, never among the user's logs.
pub fn start(hub: &Hub, trial: bool) {
    if !trial || own_dir().is_some() {
        apply(hub);
    }
}

/// Put the choice in force, from the next connection on.
pub fn apply(hub: &Hub) {
    hub.set_log_dir((mcs_platform::DESKTOP && RECORD.get()).then(folder));
}

/// Where logs go, or would if they were recorded.
pub fn folder() -> PathBuf {
    chosen(&DIR.get()).unwrap_or_else(|| default_dir().into())
}

fn chosen(dir: &str) -> Option<PathBuf> {
    Some(dir.trim()).filter(|d| !d.is_empty()).map(PathBuf::from)
}

/// `MCS_TLOG_DIR`: for tests and trial runs.
fn own_dir() -> Option<PathBuf> {
    std::env::var_os("MCS_TLOG_DIR").filter(|d| !d.is_empty()).map(PathBuf::from)
}

/// Documents\MCS\logs, wherever Windows keeps Documents, or `MCS_TLOG_DIR`.
pub fn default_dir() -> &'static Path {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    DIR.get_or_init(|| {
        own_dir().unwrap_or_else(|| {
            let home = || std::env::var_os("USERPROFILE").map(|p| PathBuf::from(p).join("Documents"));
            let documents = documents().or_else(home).unwrap_or_else(std::env::temp_dir);
            documents.join("MCS").join("logs")
        })
    })
}

/// The user's Documents folder, wherever Windows keeps it (OneDrive moves it).
#[cfg(windows)]
fn documents() -> Option<PathBuf> {
    use std::ffi::{OsString, c_void};
    use std::os::windows::ffi::OsStringExt;
    #[repr(C)]
    struct Guid(u32, u16, u16, [u8; 8]);
    #[link(name = "shell32")]
    unsafe extern "system" {
        fn SHGetKnownFolderPath(id: *const Guid, flags: u32, token: *mut c_void, path: *mut *mut u16) -> i32;
    }
    #[link(name = "ole32")]
    unsafe extern "system" {
        fn CoTaskMemFree(p: *const c_void);
    }
    // FOLDERID_Documents
    const DOCUMENTS: Guid = Guid(0xfdd3_9ad0, 0x238f, 0x46af, [0xad, 0xb4, 0x6c, 0x85, 0x48, 0x03, 0x69, 0xc7]);
    let mut path = std::ptr::null_mut();
    // SAFETY: on success `path` is a zero-terminated string of the shell's, freed here once read.
    unsafe {
        let ok = SHGetKnownFolderPath(&DOCUMENTS, 0, std::ptr::null_mut(), &mut path) >= 0 && !path.is_null();
        let found = ok.then(|| {
            let len = (0..).take_while(|&i| *path.add(i) != 0).count();
            PathBuf::from(OsString::from_wide(std::slice::from_raw_parts(path, len)))
        });
        CoTaskMemFree(path.cast());
        found
    }
}

#[cfg(not(windows))]
fn documents() -> Option<PathBuf> {
    std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Documents"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recorded_by_default_where_the_user_said() {
        assert!(RECORD.default());
        assert_eq!(chosen("  "), None);
        assert_eq!(chosen(" D:/logs "), Some("D:/logs".into()));
        let hub = Hub::new(|_| {});
        start(&hub, false);
        assert_eq!(hub.log_dir(), Some(folder()));
    }

    #[test]
    fn a_trial_run_leaves_the_users_logs_alone() {
        let hub = Hub::new(|_| {});
        start(&hub, true);
        assert_eq!(hub.log_dir(), own_dir());
    }

    #[cfg(windows)]
    #[test]
    fn finds_documents() {
        assert!(documents().is_some_and(|d| d.is_absolute() && d.is_dir()));
    }
}
