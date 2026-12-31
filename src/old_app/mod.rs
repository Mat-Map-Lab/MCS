//! The earlier app (React in a web view, up to 0.10) kept most settings, the screens and their
//! layouts in the web view's local storage. On a first start they come over from there, once:
//! read off the UI thread, then applied like a profile. The old data is never changed, and what is
//! set here already stays. What is left out on purpose: docs/parity.md, "Saved data".
//!
//! In a page the web planner's, of the same browser: its settings and its plan (`page.rs`).
//!
//! The desktop: Windows only. Tauri gave the web view the folder `%LOCALAPPDATA%\<identifier>`; WebView2 and
//! Chromium, which it is made of, put the storage in the rest of the path.

#[cfg(not(target_arch = "wasm32"))]
mod leveldb;
#[cfg_attr(target_arch = "wasm32", path = "page.rs")]
pub mod storage;
#[cfg(test)]
mod tests;

use std::collections::BTreeMap;
use std::sync::mpsc::{Receiver, TryRecvError};

use eframe::egui::Context;
use serde_json::{Value, json};

use crate::App;
use crate::connection::away;
use crate::dock::Dock;
use crate::profile::parts::{self, CATEGORIES, SCREENS};
use crate::profile::{self, FORMAT, Here, Plan, Profile, dockview};
use crate::settings::Key;
use storage::{folder, read};

type Settings = BTreeMap<String, Value>;

/// False: tried, and the old files couldn't be opened (the earlier MCS still ran). Again next time.
const DONE: Key<bool> = Key::new("oldApp.broughtOver", || true);
const RTK: &str = "rtk.settings.v1";
/// Never in a profile, but the same on the same PC.
const MORE: [&str; 13] = [
    "ui.language.v1",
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

/// The old settings as a profile of everything in it.
fn as_profile(old: &Settings) -> Result<Profile, String> {
    let pick = |mut is: Box<dyn FnMut(&str) -> bool + '_>| -> Settings { old.iter().filter(|(k, _)| is(k)).map(|(k, v)| (k.clone(), v.clone())).collect() };
    let mut all = Vec::new();
    for c in &CATEGORIES {
        let settings = pick(Box::new(|k| c.keys.contains(&k)));
        if !settings.is_empty() {
            all.push(json!({ "id": c.id, "label": c.name.english(), "settings": settings }));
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

impl App<'_> {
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
                mcs_ui::i18n::apply_saved();
                mcs_ui::theme::set_fonts(ctx);
                self.services.take_over(rtk);
            }
            Err(e) => log::warn!("the earlier app's settings: {e}"),
        }
    }
}
