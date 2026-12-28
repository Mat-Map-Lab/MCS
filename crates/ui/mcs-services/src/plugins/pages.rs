//! A plugin's pages in the user's browser: opened by a click, never by the plugin. The server is
//! `mcs-plugin`'s; here it is joined to the plugin's service, the only thing a page can talk to.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Weak};

use egui::Color32;
use mcs_plugin::manifest::PluginUi;
use mcs_plugin::pages::{Folders, FromPage, Pages};
use serde_json::{Map, Value, json};

use super::host::Host;
use super::service::{self, State};
use mcs_ui::theme::{self, Theme};
use mcs_ui::tr;
use mcs_util::sync::lock;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Which {
    Page,
    /// What the last run wrote.
    Result,
}

/// The colors for a page, by the names saved themes have.
pub fn colors(mut t: Theme) -> Value {
    let hex = |c: Color32| Value::from(theme::to_hex(c));
    let all: Map<String, Value> = theme::VARS.iter().map(|v| (v.key.into(), hex(*(v.of)(&mut t)))).collect();
    json!({ "scheme": if t.light { "light" } else { "dark" }, "fontSize": t.font_size, "colors": all })
}

/// The folder a file is in, and its name.
fn split(root: &Path, file: &str) -> (PathBuf, String) {
    let mut parts: Vec<&str> = file.split(['/', '\\']).collect();
    let name = parts.pop().unwrap_or_default().to_string();
    (parts.iter().fold(root.to_path_buf(), |p, part| p.join(part)), name)
}

fn init(host: &Host, id: &str) -> Value {
    let running = lock(&host.shown).get(id).is_some_and(|s| s.state == State::Running);
    json!({ "type": "init", "theme": *lock(&host.theme), "running": running })
}

/// Its service started or ended: its pages are told.
pub fn state_changed(host: &Host, id: &str) {
    if let Some(p) = lock(&host.pages).get(id) {
        p.set_init(&init(host, id));
    }
}

/// Open plugin `id`'s page, with its service if it has one. Not on the UI thread; the window opens
/// the address at its next frame.
pub fn open(host: &Arc<Host>, id: &str, which: Which, theme: Value) -> Result<(), String> {
    let info = host.registry.find(id)?;
    let m = info.manifest.as_ref().ok_or("no manifest")?;
    let Some(PluginUi::Browser { page }) = &m.ui else {
        return Err(format!("{} has no pages for the browser", m.name));
    };
    if which == Which::Page && m.service.is_some() {
        service::start(host, id)?;
    }
    *lock(&host.theme) = theme;
    let page = page.as_ref().map(|p| split(Path::new(&info.dir), p));
    let run = m.result.as_ref().map(|r| split(&host.runs_dir.join(id), r));
    let folders = Folders {
        page: page.as_ref().map(|p| p.0.clone()),
        run: run.as_ref().map(|r| r.0.clone()),
    };
    let first = init(host, id);
    let mut all = lock(&host.pages);
    if host.stopping() {
        return Ok(());
    }
    if all.get(id).is_none_or(|p| *p.folders() != folders) {
        let (to, name): (Weak<Host>, String) = (Arc::downgrade(host), id.into());
        let started = Pages::start(folders, &first, move |m| hear(&to, &name, m));
        all.insert(
            id.into(),
            started.map_err(|e| tr!("{name} can't show its pages: {error}", name = m.name, error = e))?,
        );
    }
    let pages = all.get(id).ok_or_else(|| format!("{} can't show its pages", m.name))?;
    let url = match which {
        Which::Page => page.map(|p| pages.page_url(&p.1)),
        Which::Result => run.map(|r| pages.run_url(&r.1)),
    };
    lock(&host.to_open).push(url.ok_or_else(|| format!("{} has no such page", m.name))?);
    drop(all);
    // What changed meanwhile.
    state_changed(host, id);
    host.changed();
    Ok(())
}

/// On a page's connection.
fn hear(host: &Weak<Host>, id: &str, m: FromPage) -> Result<(), String> {
    let host = host.upgrade().ok_or("MCS is closing")?;
    let message = match m {
        FromPage::Opened => json!({ "type": "pageOpened" }),
        FromPage::Message(data) => json!({ "type": "page", "data": data }),
    };
    if service::tell(&host, id, &message) {
        Ok(())
    } else {
        Err("The plugin's service isn't running".into())
    }
}
