//! The earlier app (React in a web view, up to 0.10) kept most settings, the screens and their
//! layouts in the web view's local storage. On a first start they come over from there, once:
//! read off the UI thread, then applied like a profile. The old data is never changed, and what is
//! set here already stays. What is left out on purpose: docs/parity.md, "Saved data".
//!
//! Windows only. Tauri gave the web view the folder `%LOCALAPPDATA%\<identifier>`; WebView2 and
//! Chromium, which it is made of, put the storage in the rest of the path.

mod leveldb;
#[cfg(test)]
mod tests;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError};

use eframe::egui::Context;
use serde_json::{Value, json};

use crate::App;
use crate::connection::away;
use crate::dock::Dock;
use crate::profile::parts::{self, CATEGORIES, SCREENS};
use crate::profile::{self, FORMAT, Here, Plan, Profile, dockview};
use crate::settings::Key;

type Settings = BTreeMap<String, Value>;

/// False: tried, and the old files couldn't be opened (the earlier MCS still ran). Again next time.
const DONE: Key<bool> = Key::new("oldApp.broughtOver", || true);
/// The page's origin, as the storage names it.
const ORIGIN: &str = "http://tauri.localhost";
const RTK: &str = "rtk.settings.v1";
/// Never in a profile, but the same on the same PC.
const MORE: [&str; 12] = [
    "video.streams.v1",
    "relay.config.v1",
    "profiles.presets.v1",
    "terrain.memoryMb",
    "logReview.recent",
    "logReview.lastDir",
    "plan.lastHome",
    "plan.defaultAlt",
    "plan.defaultFrame",
    "plan.defaultWpRadius",
    "plan.defaultFenceRadius",
    "plan.family",
];

pub struct Pending {
    found: Receiver<Option<Settings>>,
    /// No layouts were kept here yet either.
    layouts: bool,
}

/// `MCS_OLD_STORAGE` names another folder. A trial run with files of its own never sees the user's.
fn folder() -> Option<PathBuf> {
    if let Some(own) = std::env::var_os("MCS_OLD_STORAGE") {
        return Some(own.into());
    }
    let trial = ["MCS_NATIVE_SETTINGS", "MCS_NATIVE_LAYOUT"].iter().any(|v| std::env::var_os(v).is_some());
    let local = std::env::var_os("LOCALAPPDATA").filter(|_| cfg!(windows) && !trial)?;
    Some(Path::new(&local).join("com.mcs.app"))
}

/// `first`: nothing was saved here before.
pub fn look(first: bool, dock: &Dock, ctx: &Context) -> Option<Pending> {
    let dir = folder().filter(|_| first || (DONE.is_saved() && !DONE.get()))?;
    Some(Pending {
        found: away(ctx, move || match read(&dir) {
            Ok(s) => Some(s),
            Err(e) => {
                log::warn!("the earlier app's settings can't be read now: {e}");
                None
            }
        }),
        layouts: dock.is_new(),
    })
}

/// All it kept, by its keys. None at all, when there was no earlier app.
fn read(app: &Path) -> std::io::Result<Settings> {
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

/// The old settings as a profile of everything in it.
fn as_profile(old: &Settings) -> Result<Profile, String> {
    let pick = |mut is: Box<dyn FnMut(&str) -> bool + '_>| -> Settings { old.iter().filter(|(k, _)| is(k)).map(|(k, v)| (k.clone(), v.clone())).collect() };
    let mut all = Vec::new();
    for c in &CATEGORIES {
        let settings = pick(Box::new(|k| c.keys.contains(&k)));
        if !settings.is_empty() {
            all.push(json!({ "id": c.id, "label": c.name, "settings": settings }));
        }
    }
    let listed = old.get(SCREENS).and_then(Value::as_array).cloned();
    for screen in listed.unwrap_or_else(profile::built_in_screens).into_iter().filter(profile::is_tiled) {
        let Some(id) = screen.get("id").and_then(Value::as_str) else { continue };
        let layout = profile::app_layout(id);
        let panels = old.get(&layout).map(dockview::panels).unwrap_or_default();
        let settings = pick(Box::new(|k| {
            let (base, copy) = k.split_once('@').unwrap_or((k, ""));
            k == layout || (parts::is_panel_key(base) && (copy.is_empty() || panels.iter().any(|p| p == copy)))
        }));
        all.push(json!({ "id": format!("screen:{id}"), "label": id, "screen": screen, "settings": settings }));
    }
    Profile::read(&json!({ "format": FORMAT, "name": "the earlier MCS", "parts": all }))
}

/// What comes in: nothing that is set here already.
fn plan(old: &Settings, here: &Here, layouts: bool) -> Result<Plan, String> {
    let p = as_profile(old)?;
    let mut plan = profile::plan(&p, &p.parts.iter().map(|p| p.id.clone()).collect(), here);
    plan.writes
        .extend(MORE.iter().filter_map(|k| Some(((*k).to_string(), Some(old.get(*k)?.clone())))));
    plan.writes
        .retain(|k, _| if profile::is_docks(k) { layouts } else { !here.values.contains_key(k) });
    Ok(plan)
}

impl App {
    /// Once, when they are read.
    pub(crate) fn bring_over(&mut self, ctx: &Context) {
        let Some(p) = &self.old_app else { return };
        let old = match p.found.try_recv() {
            Err(TryRecvError::Empty) => return,
            found => found.ok().flatten(),
        };
        let layouts = p.layouts;
        self.old_app = None;
        DONE.set(&old.is_some());
        let Some(mut old) = old.filter(|o| !o.is_empty()) else { return };
        let rtk = old.remove(RTK);
        match plan(&old, &Here::now(&self.dock, None), layouts) {
            Ok(plan) => {
                log::info!("{} settings of the earlier app come over", plan.writes.len());
                for w in &plan.warnings {
                    log::info!("not brought over: {w}");
                }
                self.apply_profile(ctx, "Settings of the earlier MCS".into(), plan);
                self.services.take_over(rtk);
            }
            Err(e) => log::warn!("the earlier app's settings: {e}"),
        }
    }
}
