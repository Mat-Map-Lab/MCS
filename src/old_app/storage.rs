//! The web view's local storage, on the disk.

use std::path::{Path, PathBuf};

use super::{Settings, leveldb};

/// The page's origin, as the storage names it.
const ORIGIN: &str = "http://tauri.localhost";

/// `MCS_OLD_STORAGE` names another folder. A trial run with files of its own never sees the user's.
pub fn folder() -> Option<PathBuf> {
    if let Some(own) = std::env::var_os("MCS_OLD_STORAGE") {
        return Some(own.into());
    }
    let trial = ["MCS_NATIVE_SETTINGS", "MCS_NATIVE_LAYOUT"].iter().any(|v| std::env::var_os(v).is_some());
    let local = std::env::var_os("LOCALAPPDATA").filter(|_| cfg!(windows) && !trial)?;
    Some(Path::new(&local).join("com.mcs.app"))
}

/// All it kept, by its keys. None at all, when there was no earlier app.
pub fn read(app: &Path) -> std::io::Result<Settings> {
    let dir = app.join("EBWebView").join("Default").join("Local Storage").join("leveldb");
    if !dir.exists() {
        return Ok(Settings::new());
    }
    let prefix = format!("_{ORIGIN}\0");
    let found = leveldb::read(&dir, prefix.as_bytes())?;
    if found.damaged {
        log::warn!("the earlier app's settings are damaged: what can be read is used");
    }
    let one = |(k, v): (&Vec<u8>, &Vec<u8>)| {
        let key = string(k.get(prefix.len()..)?)?.strip_prefix("mcs.")?.to_string();
        Some((key, serde_json::from_str(&string(v)?).ok()?))
    };
    Ok(found.values.iter().filter_map(one).collect())
}

/// Chromium's: a byte that says which, then Latin-1 or UTF-16.
fn string(data: &[u8]) -> Option<String> {
    match data.split_first()? {
        (1, text) => Some(text.iter().map(|b| char::from(*b)).collect()),
        (0, text) if text.len() % 2 == 0 => {
            let units: Vec<u16> = text.as_chunks().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
            Some(String::from_utf16_lossy(&units))
        }
        _ => None,
    }
}
