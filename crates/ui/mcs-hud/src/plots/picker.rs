//! The list to pick a live value from (src/panels/hud/SourcePicker.tsx): every readout, every
//! extra source and what the vehicle sends by name.

use mcs_ui::tr;
use std::collections::HashMap;
use std::sync::OnceLock;

use egui::{self, RichText, Sense, Ui, vec2};
use mcs_vehicle::hub::Hub;
use mcs_vehicle::readouts::{Quantity, READOUTS};
use mcs_vehicle::sources;

use mcs_ui::theme;
use mcs_ui::units::Units;

pub const NAMED: &str = "named:";

pub struct Source {
    pub id: &'static str,
    pub label: &'static str,
    pub group: &'static str,
    quantity: Option<Quantity>,
    /// Its unit when it has no quantity.
    fixed: &'static str,
    decimals: usize,
    /// A word, not a number.
    pub text: bool,
    /// The parameters it is worked out with.
    pub params: &'static [&'static str],
}

impl Source {
    pub fn unit(&self, u: &Units) -> &'static str {
        self.quantity.map_or(self.fixed, |q| u.label(q))
    }

    /// What a value is multiplied by to be shown in that unit.
    pub fn factor(&self, u: &Units) -> f64 {
        self.quantity.map_or(1.0, |q| u.convert(q, 1.0))
    }

    pub fn decimals(&self, u: &Units) -> usize {
        self.quantity.map_or(self.decimals, |q| u.decimals(q, self.decimals))
    }
}

/// Every source with a fixed id, in the order they are listed.
pub fn all() -> &'static [Source] {
    static ALL: OnceLock<Vec<Source>> = OnceLock::new();
    ALL.get_or_init(|| {
        let readouts = READOUTS.iter().map(|d| Source {
            id: d.id,
            label: d.label,
            group: tr!("Main readouts"),
            quantity: d.quantity,
            fixed: d.unit.unwrap_or(""),
            decimals: d.decimals.into(),
            text: d.text,
            params: &[],
        });
        let extra = sources::defs().map(|d| Source {
            id: &d.id,
            label: &d.label,
            group: &d.group,
            quantity: d.quantity,
            fixed: d.unit.unwrap_or(""),
            decimals: d.decimals.into(),
            text: d.text,
            params: d.params.unwrap_or(&[]),
        });
        readouts.chain(extra).collect()
    })
}

/// None: a named value, or not in this version.
pub fn find(id: &str) -> Option<&'static Source> {
    static BY_ID: OnceLock<HashMap<&'static str, &'static Source>> = OnceLock::new();
    BY_ID.get_or_init(|| all().iter().map(|s| (s.id, s)).collect()).get(id).copied()
}

pub fn label(id: &str) -> &str {
    find(id).map_or(id.strip_prefix(NAMED).unwrap_or(id), |s| s.label)
}

enum Row {
    Group(&'static str),
    Known(&'static Source),
    Named(String),
}

#[derive(Default)]
pub struct Picker {
    find: String,
    name: String,
}

impl Picker {
    /// The id clicked, if one was. `numbers`: leave out sources that are words. The list takes the
    /// height there is but `below`.
    pub fn ui(&mut self, ui: &mut Ui, hub: &Hub, sysid: Option<u8>, chosen: &[String], numbers: bool, below: f32) -> Option<String> {
        let t = theme::of(ui.ctx());
        let mut picked = None;
        ui.add(
            egui::TextEdit::singleline(&mut self.find)
                .hint_text(tr!("Find a source…"))
                .desired_width(f32::INFINITY),
        );
        let find = self.find.to_lowercase();
        let words: Vec<&str> = find.split_whitespace().collect();
        let matches = |group: &str, label: &str| {
            let text = format!("{group} {label}").to_lowercase();
            words.iter().all(|w| text.contains(w))
        };
        let mut rows = Vec::new();
        let mut group = "";
        for s in all().iter().filter(|s| !(numbers && s.text) && matches(s.group, s.label)) {
            if s.group != group {
                group = s.group;
                rows.push(Row::Group(group));
            }
            rows.push(Row::Known(s));
        }
        let mut named = sysid.map(|id| hub.named_values(id)).unwrap_or_default();
        named.retain(|n| matches(tr!("Named values"), n));
        if !named.is_empty() {
            rows.push(Row::Group(tr!("Named values")));
            rows.extend(named.into_iter().map(Row::Named));
        }
        const ROW: f32 = 22.0;
        let height = (ui.available_height() - below - 32.0).max(60.0);
        egui::Frame::new()
            .stroke(egui::Stroke::new(1.0, t.border))
            .corner_radius(3)
            .inner_margin(2)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.set_height(height - 6.0);
                ui.spacing_mut().item_spacing.y = 0.0;
                if rows.is_empty() {
                    ui.label(RichText::new(tr!("Nothing matches.")).small().weak());
                }
                egui::ScrollArea::vertical().auto_shrink(false).show_rows(ui, ROW, rows.len(), |ui, range| {
                    for row in rows.get(range).unwrap_or_default() {
                        let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::click());
                        let text = |x: f32, s: &str, font, color| {
                            let at = egui::pos2(rect.left() + x, rect.center().y);
                            ui.painter_at(rect).text(at, egui::Align2::LEFT_CENTER, s, font, color);
                        };
                        let (id, label) = match row {
                            Row::Group(g) => {
                                text(6.0, g, theme::bold(11.0), t.text_muted);
                                continue;
                            }
                            Row::Known(s) => (s.id.to_string(), s.label),
                            Row::Named(n) => (format!("{NAMED}{n}"), n.as_str()),
                        };
                        if chosen.contains(&id) {
                            ui.painter().rect_filled(rect, 3.0, t.accent.gamma_multiply(0.14));
                        } else if r.hovered() {
                            ui.painter().rect_filled(rect, 3.0, t.bg_panel);
                        }
                        text(12.0, label, egui::FontId::proportional(t.font_size), t.text);
                        if r.clicked() {
                            picked = Some(id);
                        }
                    }
                });
            });
        ui.horizontal(|ui| {
            let edit = egui::TextEdit::singleline(&mut self.name).hint_text(tr!("Named value…")).char_limit(10);
            let hint = tr!("A value the vehicle sends by name (NAMED_VALUE_FLOAT, for example from a Lua script). Type its name exactly; the ones heard since connecting are in the list above");
            let r = ui.add(edit.desired_width(ui.available_width() - 60.0)).on_hover_text(hint);
            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            let name = self.name.trim();
            if (ui.add_enabled(!name.is_empty(), egui::Button::new(tr!("button: use this named value" => "Use"))).clicked() || enter) && !name.is_empty() {
                picked = Some(format!("{NAMED}{name}"));
            }
        });
        picked
    }
}
