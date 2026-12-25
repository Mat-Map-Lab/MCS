//! The folder MCS keeps its own small files in.

use std::ffi::OsString;
use std::path::PathBuf;

/// `%LOCALAPPDATA%\MCS`; macOS: `~/Library/Application Support/MCS`; Linux: `$XDG_DATA_HOME/MCS`, else
/// `~/.local/share/MCS`. Not made here. None when the system names no such folder.
pub fn app_dir() -> Option<PathBuf> {
    find(|name| std::env::var_os(name))
}

fn find(var: impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    let var = |name| var(name).filter(|v| !v.is_empty()).map(PathBuf::from);
    let dir = var("LOCALAPPDATA").or_else(|| {
        let home = var("HOME");
        if cfg!(target_os = "macos") {
            home.map(|h| h.join("Library").join("Application Support"))
        } else {
            var("XDG_DATA_HOME").or_else(|| home.map(|h| h.join(".local").join("share")))
        }
    })?;
    Some(dir.join("MCS"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_systems_folder_an_empty_name_is_none() {
        let of = |vars: &[(&str, &str)]| find(|n| vars.iter().find(|v| v.0 == n).map(|v| v.1.into()));
        let at = |parts: &[&str]| Some(parts.iter().collect::<PathBuf>());
        assert_eq!(of(&[("LOCALAPPDATA", "local"), ("HOME", "home")]), at(&["local", "MCS"]));
        assert_eq!(of(&[("LOCALAPPDATA", "")]), None);
        let home = of(&[("HOME", "home"), ("XDG_DATA_HOME", "")]);
        if cfg!(target_os = "macos") {
            assert_eq!(home, at(&["home", "Library", "Application Support", "MCS"]));
        } else {
            assert_eq!(home, at(&["home", ".local", "share", "MCS"]));
            assert_eq!(of(&[("HOME", "home"), ("XDG_DATA_HOME", "data")]), at(&["data", "MCS"]));
        }
    }
}
