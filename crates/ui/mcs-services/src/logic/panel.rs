//! The Logic Controls tab (src/panels/logic/LogicControlsPanel.tsx): the user's buttons and
//! switches to press in flight, and a light for every logic function that is on.

use egui::containers::menu::{MenuButton, MenuConfig};
use egui::{PopupCloseBehavior, RichText, ScrollArea, Sense, Stroke, Ui, vec2};
use mcs_ui::tr;

use super::{button, link::Link, model::named};
use crate::{Env, Page, open_page, widgets};
use mcs_platform::settings::Key;
use mcs_ui::theme;

/// Fixed: names don't break anew while the panel is resized.
const TILE: egui::Vec2 = vec2(112.0, 46.0);

/// A function's light.
pub fn light(ui: &mut Ui, on: bool) {
    let t = theme::of(ui.ctx());
    let (r, dot) = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
    let green = egui::Color32::from_rgb(0x30, 0xd1, 0x58);
    if on {
        ui.painter().circle_filled(r.center(), 6.5, green.gamma_multiply(0.35));
    }
    ui.painter().circle_filled(r.center(), 4.0, if on { green } else { t.led_off });
    dot.on_hover_text(if on { tr!("Active now") } else { tr!("Not active") });
}

/// The buttons, switches and lights this copy leaves out, by id.
const HIDDEN: Key<Vec<String>> = Key::new("controls.hidden", Vec::new);

pub fn ui(ui: &mut Ui, link: &Link, env: Env<'_>, copy: &str) {
    let t = theme::of(ui.ctx());
    let kept = HIDDEN.at(copy);
    let hidden = kept.get();
    let shown = |id: &String| !hidden.contains(id);
    ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        let (controls, rules, state) = (link.controls(), link.rules(), link.state());
        if controls.is_empty() {
            widgets::small(ui, tr!("No buttons or switches yet."));
        }
        let here: Vec<_> = controls.iter().filter(|c| shown(&c.id)).collect();
        let lights = || rules.iter().filter(|r| r.enabled && shown(&r.id));
        ui.spacing_mut().item_spacing = vec2(5.0, 5.0);
        // As many in a row as fit.
        let columns = (((ui.available_width() + 5.0) / (TILE.x + 5.0)) as usize).max(1);
        for row in here.chunks(columns) {
            ui.horizontal(|ui| row.iter().for_each(|c| button::ui(ui, link, c, TILE, env.v)));
        }
        if lights().next().is_some() {
            ui.add_space(4.0);
            let r = ui.available_rect_before_wrap();
            ui.painter().hline(r.x_range(), r.top(), Stroke::new(1.0, t.border));
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                for r in lights() {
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
            if !controls.is_empty() || rules.iter().any(|r| r.enabled) {
                let all = controls.iter().map(|c| (&c.id, named(&c.name)));
                let all = all.chain(rules.iter().filter(|r| r.enabled).map(|r| (&r.id, named(&r.name))));
                let stay = PopupCloseBehavior::CloseOnClickOutside;
                let button = MenuButton::new(tr!("Shown here ▾")).config(MenuConfig::new().close_behavior(stay));
                let (r, _) = button.ui(ui, |ui| {
                    ScrollArea::vertical().show(ui, |ui| {
                        for (id, name) in all {
                            let mut on = shown(id);
                            if ui.checkbox(&mut on, name).changed() {
                                let mut list = hidden.clone();
                                list.retain(|h| h != id);
                                if !on {
                                    list.push(id.clone());
                                }
                                kept.set(&list);
                            }
                        }
                    });
                });
                r.on_hover_text(tr!("Which buttons, switches and lights this panel shows"));
            }
            for (text, page) in [(tr!("Edit buttons and switches…"), Page::Controls), (tr!("Edit logic functions…"), Page::Logic)] {
                if ui.button(text).clicked() {
                    open_page(ui.ctx(), page);
                }
            }
        });
    });
}
