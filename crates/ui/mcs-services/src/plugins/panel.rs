//! The Plugin panel (src/panels/plugin/PluginPanel.tsx): one plugin, chosen for each copy. A plugin
//! with a panel is drawn here; one with a window of its own or pages in the browser is started and
//! opened from here.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use egui::{self, Button, RichText, ScrollArea, Ui};
use mcs_plugin::manifest::{PluginManifest, PluginUi};
use mcs_plugin::registry::PluginInfo;
use serde_json::json;

use super::host::Host;
use super::pages::{self, Which};
use super::run::Outcome;
use super::service::{self, State};
use super::{Plugins, view_ui};
use crate::{Page, open_page, widgets};
use mcs_platform::settings::Key;
use mcs_ui::draw;
use mcs_ui::theme::{self, Theme};
use mcs_ui::tr;
use mcs_util::sync::lock;

/// The plugin a copy shows (its id).
pub const PLUGIN: Key<String> = Key::new("plugin.panel.id", String::new);

/// The plugins' names, for the tabs.
static NAMES: Mutex<BTreeMap<String, String>> = Mutex::new(BTreeMap::new());

pub fn set_names(plugins: &[PluginInfo]) {
    let named = plugins.iter().filter_map(|p| p.manifest.as_ref()).map(|m| (m.id.clone(), m.name.clone()));
    *lock(&NAMES) = named.collect();
}

/// The tab's title: the name of the plugin it shows.
pub fn title(copy: &str) -> Option<String> {
    lock(&NAMES).get(&PLUGIN.at(copy).get()).cloned()
}

/// Those a panel can show.
fn usable(p: &PluginInfo) -> Option<&PluginManifest> {
    p.manifest.as_ref().filter(|m| m.ui.is_some() && p.enabled && p.error.is_none())
}

impl Plugins {
    pub fn panel(&mut self, ui: &mut Ui, copy: &str) {
        let Some(host) = self.host.get().cloned() else { return };
        let listed = host.listed();
        if !listed.loaded {
            return;
        }
        let t = theme::of(ui.ctx());
        let key = PLUGIN.at(copy);
        let chosen = key.get();
        let all: Vec<_> = listed.plugins.iter().filter_map(|p| Some((p, usable(p)?))).collect();
        let shown = all.iter().find(|p| p.1.id == chosen).copied();
        ui.horizontal_wrapped(|ui| {
            let options: Vec<_> = all.iter().map(|p| (p.1.id.clone(), p.1.name.as_str())).collect();
            let mut choose = || widgets::choose(ui, ("plugin", copy), 180.0, &chosen, &options);
            if let Some(id) = (!options.is_empty()).then(&mut choose).flatten() {
                key.set(&id);
            }
            if let Some((p, m)) = shown {
                self.open_buttons(ui, t, &host, p, m);
            }
        });
        let Some((p, m)) = shown else {
            let text = if all.is_empty() {
                tr!("No plugin that shows something is turned on. Add one, or turn one on, in SETTINGS › Plugins.").into()
            } else if chosen.is_empty() {
                tr!("Choose a plugin.").into()
            } else {
                let name = lock(&NAMES).get(&chosen).cloned().unwrap_or(chosen);
                tr!("{name} isn't there, is turned off or has a problem: see SETTINGS › Plugins.", name)
            };
            draw::empty(ui, t, &text);
            if ui.button(tr!("Open SETTINGS › Plugins")).clicked() {
                open_page(ui.ctx(), Page::Plugins);
            }
            return;
        };
        if let Some(e) = &listed.problem {
            ui.add(egui::Label::new(RichText::new(e).color(t.danger_text)).wrap());
        }
        if m.service.is_some() {
            ui.horizontal(|ui| self.service_buttons(ui, t, &host, p, &m.id));
        }
        if m.result.is_some() {
            ui.horizontal(|ui| self.run_buttons(ui, t, &host, p, &m.id));
        }
        ui.separator();
        if m.ui == Some(PluginUi::Panel {}) {
            ScrollArea::vertical().id_salt(("view", copy, &m.id)).auto_shrink(false).show(ui, |ui| {
                self.view(ui, t, &host, m);
            });
        }
    }

    fn view(&mut self, ui: &mut Ui, t: Theme, host: &Host, m: &PluginManifest) {
        let live = lock(&host.views).get(&m.id).cloned();
        let result = match lock(&host.runs).get(&m.id).and_then(|r| r.result.clone()) {
            Some(Outcome::View(v)) => Some(v),
            _ => None,
        };
        if let Some(live) = &live {
            let pending = self.pending.entry(m.id.clone()).or_default();
            for a in ui.push_id("live", |ui| view_ui::show(ui, &live.view, pending)).inner {
                live.tell(&a);
            }
        } else if m.service.is_some() {
            let running = lock(&host.shown).get(&m.id).is_some_and(|s| s.state == State::Running);
            let text = if running {
                tr!("It hasn't sent anything to show yet.")
            } else {
                tr!("Its service isn't running: press Start.")
            };
            draw::empty(ui, t, text);
        }
        if let Some(result) = &result {
            if m.service.is_some() {
                ui.separator();
                widgets::heading(ui, tr!("Last run"));
            }
            ui.push_id("result", |ui| view_ui::show(ui, result, &mut view_ui::Pending::new()));
        }
    }

    /// Where it is seen when that isn't in MCS: the way there. On SETTINGS > Plugins too.
    pub(super) fn open_buttons(&mut self, ui: &mut Ui, t: Theme, host: &Arc<Host>, p: &PluginInfo, m: &PluginManifest) {
        let usable = usable(p).is_some();
        let id = m.id.clone();
        match &m.ui {
            Some(PluginUi::Window {}) => {
                let hint = tr!("Its own window, outside MCS. Starts its service if it isn't running.");
                if ui.add_enabled(usable, Button::new(tr!("Open window"))).on_hover_text(hint).clicked() {
                    self.act(move |h| {
                        service::start(h, &id)?;
                        service::tell(h, &id, &json!({ "type": "show" }));
                        Ok(())
                    });
                }
            }
            Some(PluginUi::Browser { page }) => {
                let mut open = |which| {
                    let (id, colors) = (id.clone(), pages::colors(t));
                    self.act(move |h| pages::open(h, &id, which, colors));
                };
                if page.is_some() {
                    let hint = tr!("In your browser, from this PC only. Starts its service if it has one.");
                    if ui.add_enabled(usable, Button::new(tr!("Open page"))).on_hover_text(hint).clicked() {
                        open(Which::Page);
                    }
                }
                if m.result.is_some() {
                    let ready = matches!(lock(&host.runs).get(&m.id).and_then(|r| r.result.as_ref()), Some(Outcome::Page));
                    let hint = tr!("What the last run wrote, in your browser");
                    if ui.add_enabled(usable && ready, Button::new(tr!("Open result"))).on_hover_text(hint).clicked() {
                        open(Which::Result);
                    }
                }
            }
            Some(PluginUi::Panel {}) | None => {}
        }
    }
}
