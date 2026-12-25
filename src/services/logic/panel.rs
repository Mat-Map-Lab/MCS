//! The Logic Controls tab (src/panels/logic/LogicControlsPanel.tsx): the user's buttons and
//! switches to press in flight, and a light for every logic function that is on.

use eframe::egui::{RichText, ScrollArea, Sense, Stroke, Ui, vec2};

use super::{button, link::Link, model::named};
use crate::services::{Env, Page, open_page, widgets};
use crate::theme;

/// Fixed: names don't break anew while the panel is resized.
const TILE: eframe::egui::Vec2 = vec2(112.0, 46.0);

/// A function's light.
pub fn light(ui: &mut Ui, on: bool) {
    let t = theme::of(ui.ctx());
    let (r, dot) = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
    let green = eframe::egui::Color32::from_rgb(0x30, 0xd1, 0x58);
    if on {
        ui.painter().circle_filled(r.center(), 6.5, green.gamma_multiply(0.35));
    }
    ui.painter().circle_filled(r.center(), 4.0, if on { green } else { t.led_off });
    dot.on_hover_text(if on { "Active now" } else { "Not active" });
}

pub fn ui(ui: &mut Ui, link: &Link, env: Env<'_>) {
    let t = theme::of(ui.ctx());
    ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        let (controls, rules, state) = (link.controls(), link.rules(), link.state());
        if controls.is_empty() {
            widgets::small(ui, "No buttons or switches yet.");
        }
        ui.spacing_mut().item_spacing = vec2(5.0, 5.0);
        // As many in a row as fit.
        let columns = (((ui.available_width() + 5.0) / (TILE.x + 5.0)) as usize).max(1);
        for row in controls.chunks(columns) {
            ui.horizontal(|ui| row.iter().for_each(|c| button::ui(ui, link, c, TILE, env.v)));
        }
        if rules.iter().any(|r| r.enabled) {
            ui.add_space(4.0);
            let r = ui.available_rect_before_wrap();
            ui.painter().hline(r.x_range(), r.top(), Stroke::new(1.0, t.border));
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                for r in rules.iter().filter(|r| r.enabled) {
                    let on = state.active.get(&r.id).copied().unwrap_or(false);
                    ui.horizontal(|ui| {
                        light(ui, on);
                        let color = if on { t.text } else { t.text_muted };
                        ui.label(RichText::new(named(&r.name)).size(12.0).color(color));
                    });
                    ui.add_space(7.0);
                }
            });
        }
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            for (text, page) in [("Edit buttons and switches…", Page::Controls), ("Edit logic functions…", Page::Logic)] {
                if ui.button(text).clicked() {
                    open_page(ui.ctx(), page);
                }
            }
        });
    });
}
