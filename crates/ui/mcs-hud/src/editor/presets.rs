//! Kept layouts (src/layout/presetStore.ts, HudPresets.tsx): the built-in one and three of the
//! user's. Loading one replaces the layout in use, which is always saved as it is.

use mcs_ui::tr;
use std::collections::BTreeMap;
use std::time::{SystemTime, UNIX_EPOCH};

use egui::{self, ComboBox, Id, Ui};
use mcs_util::local_time::from_unix_local;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::super::layout::{LAYOUT, Layout};
use super::{head, muted};
use mcs_platform::settings::Key;
use mcs_ui::confirm::Risky;

const PRESETS: Key<Presets> = Key::new("hud.presets.v1", Presets::default);
/// What a HUD panel shows: a preset's id; else the layout in use.
const SHOWS: Key<String> = Key::new("hud.shows", String::new);
/// The one last loaded or saved: the list says "Preset 2 (modified)".
const ACTIVE: Key<String> = Key::new("hud.preset.active", || DEFAULT.into());
const DEFAULT: &str = "default";
const SLOTS: [&str; 3] = ["1", "2", "3"];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Preset {
    layout: Layout,
    /// Unix time, ms.
    #[serde(default)]
    saved_at: f64,
}

/// By slot; one that can't be read is an empty one.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(from = "BTreeMap<String, Value>")]
struct Presets(BTreeMap<String, Preset>);

impl From<BTreeMap<String, Value>> for Presets {
    fn from(saved: BTreeMap<String, Value>) -> Self {
        let read = |(slot, v)| Some((slot, serde_json::from_value(v).ok()?));
        Self(saved.into_iter().filter_map(read).collect())
    }
}

impl Presets {
    /// What was added since a preset was saved is at its default place in it, the user's items
    /// hidden.
    fn layout(&self, id: &str) -> Option<Layout> {
        if id == DEFAULT {
            Some(Layout::default())
        } else {
            self.0.get(id).map(|p| p.layout.clone())
        }
    }

    /// Those that look as `now` does.
    fn like(&self, now: &Layout) -> Vec<&'static str> {
        let ids = [DEFAULT].into_iter().chain(SLOTS);
        ids.filter(|id| self.layout(id).is_some_and(|l| l.looks_like(now))).collect()
    }
}

fn name(id: &str) -> String {
    if id == DEFAULT {
        tr!("Default (system)").into()
    } else {
        tr!("a HUD layout preset" => "Preset {id}", id)
    }
}

/// The layout of this copy of the HUD. A preset that is gone: the one in use.
pub fn layout_of(copy: &str) -> Layout {
    let id = SHOWS.at(copy).get();
    let preset = if id.is_empty() { None } else { PRESETS.get().layout(&id) };
    preset.unwrap_or_else(|| LAYOUT.get())
}

/// Which layout this copy of the HUD shows, in its tab's menu.
pub fn menu(ui: &mut Ui, copy: &str) {
    let (key, presets) = (SHOWS.at(copy), PRESETS.get());
    let id = key.get();
    let there = |id: &str| presets.layout(id).is_some();
    let current = if there(&id) { id.as_str() } else { "" };
    ui.menu_button(tr!("Layout"), |ui| {
        let hint = tr!("The one SETTINGS > HUD layout edits");
        let r = ui.radio(current.is_empty(), tr!("Layout in use")).on_hover_text(hint);
        let mut picked = r.clicked().then_some("");
        for id in [DEFAULT].into_iter().chain(SLOTS) {
            let text = if there(id) {
                name(id)
            } else {
                tr!("a preset slot" => "{name} (empty)", name = name(id))
            };
            if ui.add_enabled(there(id), egui::RadioButton::new(current == id, text)).clicked() {
                picked = Some(id);
            }
        }
        if let Some(id) = picked {
            key.set(&id.to_string());
            ui.close();
        }
    });
}

fn when(p: &Preset) -> String {
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let t = from_unix_local((p.saved_at.max(0.0) / 1000.0) as u64);
    let month = MONTHS.get(usize::from(t.month.clamp(1, 12)) - 1).unwrap_or(&"?");
    format!("{month} {}, {:02}:{:02}", t.day, t.hour, t.minute)
}

/// The preset to load, once the user says so: the layout in use isn't kept in any.
#[derive(Default)]
pub struct Loading(Option<String>);

impl Loading {
    /// True: another layout was loaded.
    pub fn ui(&mut self, ui: &mut Ui) -> bool {
        let mut loaded = false;
        head(ui, tr!("Presets"), |ui| {
            let hint = tr!("Put every element back to its default place and size; your own items are hidden, not deleted");
            if ui.button(tr!("Reset HUD")).on_hover_text(hint).clicked() {
                LAYOUT.reset();
                loaded = true;
            }
        });
        let (presets, now, active) = (PRESETS.get(), LAYOUT.get(), ACTIVE.get());
        let like = presets.like(&now);
        let shown = if like.contains(&active.as_str()) {
            Some(active.as_str())
        } else {
            like.first().copied()
        };
        let text = match shown {
            Some(id) => name(id),
            None if active == DEFAULT => tr!("Custom layout (not saved)").into(),
            None => tr!("{activeName} (modified)", activeName = name(&active)),
        };
        let mut asked = None;
        ui.add_space(6.0);
        let list = ComboBox::from_id_salt("hud preset").width(ui.available_width()).selected_text(text);
        let r = list.show_ui(ui, |ui| {
            for id in [DEFAULT].into_iter().chain(SLOTS) {
                let saved = presets.0.get(id);
                let text = match saved {
                    _ if id == DEFAULT => name(id),
                    Some(p) => format!("{} · {}", name(id), when(p)),
                    None => tr!("a preset slot" => "{name} (empty)", name = name(id)),
                };
                let choice = egui::Button::selectable(shown == Some(id), text);
                if ui.add_enabled(id == DEFAULT || saved.is_some(), choice).clicked() {
                    asked = Some(id.to_string());
                }
            }
        });
        r.response
            .on_hover_text(tr!("Load a saved HUD layout. Default (system) is the built-in layout."));
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.label(muted(ui, tr!("Save as")));
            // All as wide, with room for the question.
            let size = egui::vec2(((ui.available_width() - 8.0) / 3.0).floor(), 24.0);
            let font = egui::FontId::proportional(12.5);
            for id in SLOTS {
                let (name, saved) = (name(id), presets.0.get(id));
                let hint = saved.map_or_else(
                    || tr!("Save the current layout as {name}", name),
                    |p| tr!("Replace {name} (saved {saved}) with the current layout", name, saved = when(p)),
                );
                // Only a slot that holds another layout is asked about.
                let save = if saved.is_some() && !like.contains(&id) {
                    let b = Risky::new("overwritePreset", id, &name).question(tr!("Overwrite?"));
                    b.font(font.clone()).size(size).ui(ui, &hint)
                } else {
                    let text = egui::RichText::new(&name).font(font.clone());
                    ui.add_sized(size, egui::Button::new(text)).on_hover_text(hint).clicked()
                };
                if save {
                    let at = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis());
                    let mut all = presets.clone();
                    let layout = now.whole();
                    all.0.insert(id.into(), Preset { layout, saved_at: at as f64 });
                    PRESETS.set(&all);
                    ACTIVE.set(&id.into());
                }
            }
        });
        if let Some(id) = asked {
            if like.is_empty() {
                self.0 = Some(id);
            } else {
                loaded |= load(&presets, &id);
            }
        }
        loaded | self.ask(ui, &presets)
    }

    fn ask(&mut self, ui: &Ui, presets: &Presets) -> bool {
        let Some(id) = &self.0 else { return false };
        let (mut yes, mut no) = (false, false);
        let r = egui::Modal::new(Id::unique("load hud preset")).show(ui.ctx(), |ui| {
            ui.set_max_width(380.0);
            ui.label(tr!("The current layout isn't saved in a preset and will be replaced."));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                yes = ui.button(tr!("button: load a preset" => "Load {name}", name = name(id))).clicked();
                no = ui.button(tr!("Cancel")).clicked();
            });
        });
        if yes {
            load(presets, id);
        }
        if yes || no || r.should_close() {
            self.0 = None;
        }
        yes
    }
}

fn load(presets: &Presets, id: &str) -> bool {
    let Some(l) = presets.layout(id) else { return false };
    if id == DEFAULT {
        LAYOUT.reset();
    } else {
        LAYOUT.set(&l);
    }
    ACTIVE.set(&id.into());
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_copy_shows_its_own_layout() {
        PRESETS.set(&serde_json::from_str(r#"{"1":{"layout":{"gps":{"x":0.1,"y":0.9,"scale":2,"visible":true}}}}"#).unwrap());
        SHOWS.at("one").set(&"1".into());
        SHOWS.at("gone").set(&"3".into());
        let looks = |copy: &str, as_: &Layout| layout_of(copy).looks_like(as_);
        let preset = PRESETS.get().layout("1").unwrap();
        assert!(looks("one", &preset) && !looks("", &preset));
        assert!(looks("gone", &LAYOUT.get()), "an empty preset: the layout in use");
    }

    #[test]
    fn a_preset_is_told_by_how_it_looks() {
        // As the earlier app saves them.
        let text = r#"{"2":{"layout":{"gps":{"x":0.5,"y":0.5,"scale":2,"visible":true}},"savedAt":1760000000000},"3":7}"#;
        let p: Presets = serde_json::from_str(text).unwrap();
        assert_eq!(p.0.len(), 1);
        assert_eq!(p.like(&Layout::default()), ["default"]);
        let two = p.layout("2").unwrap();
        assert_eq!(p.like(&two.whole()), ["2"]);
        assert!(p.layout("3").is_none());
        let mut moved = two.clone();
        let mut place = moved.place("clock");
        place.x = 0.3;
        moved.put("clock", place);
        assert!(p.like(&moved).is_empty());
        let again: Presets = serde_json::from_str(&serde_json::to_string(&p).unwrap()).unwrap();
        assert_eq!(again, p);
    }
}
