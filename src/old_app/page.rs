//! The earlier web planner's settings and plan, in the storage of this browser.

use std::io;
use std::path::{Path, PathBuf};

use super::Settings;
use crate::mission::kept;
use crate::platform::{Edition, edition};

/// Its settings, a key each.
const SETTINGS: &str = "mcs.";
const PLAN: &str = "mcs-web.plan.mission";

fn storage() -> Option<web_sys::Storage> {
    web_sys::window()?.local_storage().ok()?
}

/// Only a name: there are no folders. The demo starts afresh.
pub fn folder() -> Option<PathBuf> {
    (edition() == Edition::Planner).then(PathBuf::new)
}

#[expect(clippy::unnecessary_wraps, reason = "as the desktop's")]
pub fn read(_: &Path) -> io::Result<Settings> {
    let Some(s) = storage() else { return Ok(Settings::new()) };
    let keys = (0..s.length().unwrap_or(0)).filter_map(|i| s.key(i).ok()?);
    let one = |k: String| Some((k.strip_prefix(SETTINGS)?.to_string(), serde_json::from_str(&s.get_item(&k).ok()??).ok()?));
    Ok(keys.filter_map(one).collect())
}

/// Its plan, until this one keeps its own: before the kept plan is read. The old one stays.
pub fn take_plan() {
    let Some(file) = kept::file().filter(|f| folder().is_some() && !f.exists()) else {
        return;
    };
    let Some(text) = storage().and_then(|s| s.get_item(PLAN).ok()?) else { return };
    match std::fs::write(&file, text) {
        Ok(()) => log::info!("the plan of the earlier web planner comes over"),
        Err(e) => log::warn!("the plan of the earlier web planner isn't taken over: {e}"),
    }
}
