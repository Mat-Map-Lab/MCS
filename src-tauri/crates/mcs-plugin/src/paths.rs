//! Where plugins live and where their runs write, and turning a `mcsplugin://` URL path into a
//! file inside a run folder (never outside it).

use std::path::{Path, PathBuf};

/// The folder holding `plugins\` and `plugin-runs\`: `MCS_PLUGIN_HOME` if set (tests, driving
/// MCS from a script), else `%LOCALAPPDATA%\MCS`.
pub fn home() -> PathBuf {
    if let Some(dir) = std::env::var_os("MCS_PLUGIN_HOME").filter(|v| !v.is_empty()) {
        return PathBuf::from(dir);
    }
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join("MCS")
}

/// Installed plugins, one folder each: `plugins\<id>\`.
pub fn plugins_dir() -> PathBuf {
    home().join("plugins")
}

/// What plugin runs write (inputs MCS gives them, their pages): `plugin-runs\<id>\`.
pub fn runs_dir() -> PathBuf {
    home().join("plugin-runs")
}

/// The file a `mcsplugin://localhost/<id>/<file…>` request asks for, inside `root` (the runs
/// folder). `None` for anything that could leave it: `..`, `.`, empty parts, drive letters or
/// backslashes, percent-escapes (plugin file names are plain).
pub fn resolve(root: &Path, url_path: &str) -> Option<PathBuf> {
    let mut path = root.to_path_buf();
    let mut parts = 0;
    for part in url_path.trim_start_matches('/').split('/') {
        let bad = part.is_empty()
            || part == "."
            || part == ".."
            || part.contains(['\\', ':', '%', '\0']);
        if bad {
            return None;
        }
        path.push(part);
        parts += 1;
    }
    // At least the plugin's folder and a file in it.
    (parts >= 2).then_some(path)
}

/// The Content-Type for a plugin file, by extension.
pub fn content_type(path: &Path) -> &'static str {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    match ext.as_str() {
        "html" | "htm" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" => "application/json",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "svg" => "image/svg+xml",
        "wasm" => "application/wasm",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_files_inside_the_root_only() {
        let root = Path::new(r"C:\runs");
        assert_eq!(resolve(root, "/antenna-los/out.html"), Some(PathBuf::from(r"C:\runs\antenna-los\out.html")));
        assert_eq!(resolve(root, "/antenna-los/vendor/plotly.js"), Some(PathBuf::from(r"C:\runs\antenna-los\vendor\plotly.js")));
        for bad in [
            "/antenna-los/../secret.txt",
            "/../x/y",
            "/antenna-los/./out.html",
            "/antenna-los//out.html",
            "/antenna-los/..%2Fsecret",
            r"/antenna-los/..\secret",
            "/C:/Windows/win.ini",
            "/antenna-los",
            "/",
            "",
        ] {
            assert_eq!(resolve(root, bad), None, "{bad}");
        }
    }

    #[test]
    fn content_types() {
        assert_eq!(content_type(Path::new("a/out.HTML")), "text/html; charset=utf-8");
        assert_eq!(content_type(Path::new("a/data.json")), "application/json");
        assert_eq!(content_type(Path::new("a/blob")), "application/octet-stream");
    }
}
