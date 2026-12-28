//! One of the user's own elements (src/layout/UserItemEditor.tsx): its text, the value in it and
//! how they show.

use egui::color_picker::{Alpha, color_edit_button_srgba};
use egui::{self, ComboBox, TextEdit, Ui};
use mcs_ui::tr;
use mcs_vehicle::hub::Hub;

use super::super::items::{ITEMS, MARK, MAX_DECIMALS, MAX_TEXT, Side, UserItem};
use super::{COLUMN, muted};
use crate::plots::picker::{self, Picker};
use mcs_ui::theme;

const NAME: f32 = 64.0;

#[derive(Default)]
pub struct ItemEditor {
    /// The item whose source is being chosen.
    picking: Option<String>,
    picker: Picker,
}

fn row(ui: &mut Ui, name: &str, add: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        super::fields::named(ui, NAME, name);
        add(ui);
    });
}

/// Add one; its element id.
pub fn add() -> String {
    let (mut all, item) = (ITEMS.get(), UserItem::blank());
    let id = item.id.clone();
    all.0.push(item);
    ITEMS.set(&all);
    id
}

pub fn delete(id: &str) {
    let mut all = ITEMS.get();
    all.0.retain(|i| i.id != id);
    ITEMS.set(&all);
}

impl ItemEditor {
    pub fn ui(&mut self, ui: &mut Ui, id: &str, hub: &Hub, sysid: Option<u8>) {
        let mut all = ITEMS.get();
        let Some(item) = all.0.iter_mut().find(|i| i.id == id) else { return };
        let before = item.clone();
        let none = tr!("None (text only)");
        let label = if item.source.is_empty() { none } else { picker::label(&item.source) }.to_string();
        let wide = COLUMN - NAME - 36.0;
        row(ui, tr!("Text"), |ui| {
            let hint = if item.source.is_empty() { tr!("Your text") } else { &label };
            let edit = TextEdit::singleline(&mut item.text).char_limit(MAX_TEXT).hint_text(hint).desired_width(wide);
            ui.add(edit)
                .on_hover_text(tr!("What the item says. The value goes after it, or where you write {mark}", mark = MARK));
        });
        ui.label(muted(ui, &tr!("The value follows the text, or goes where you write {mark}.", mark = MARK)));
        let picking = self.picking.as_deref() == Some(id);
        row(ui, tr!("where a value comes from" => "Source"), |ui| {
            let b = egui::Button::new(format!("{label} ⏷")).selected(picking).truncate();
            let r = ui.add_sized([wide, 22.0], b);
            if r.on_hover_text(tr!("Choose the value this item shows")).clicked() {
                self.picking = (!picking).then(|| id.to_string());
            }
        });
        if self.picking.as_deref() == Some(id) {
            let mut picked = ui.button(none).clicked().then(String::new);
            ui.scope(|ui| {
                // The list takes the height it is given.
                let r = ui.available_rect_before_wrap();
                let area = egui::Rect::from_min_size(r.min, egui::vec2(r.width(), 300.0));
                let mut list = ui.new_child(egui::UiBuilder::new().max_rect(area));
                let chosen = std::slice::from_ref(&item.source);
                picked = picked.take().or(self.picker.ui(&mut list, hub, sysid, chosen, false, 0.0));
                ui.advance_cursor_after_rect(list.min_rect());
            });
            if let Some(s) = picked {
                // The first one also names the item.
                if item.text.is_empty() && !s.is_empty() {
                    item.text = picker::label(&s).chars().take(MAX_TEXT).collect();
                }
                item.source = s;
                self.picking = None;
            }
        }
        let words = picker::find(&item.source).is_some_and(|s| s.text);
        row(ui, tr!("Decimals"), |ui| {
            ui.add_enabled_ui(!item.source.is_empty() && !words, |ui| {
                let name = |n: Option<usize>| n.map_or(tr!("number of decimals" => "Automatic").into(), |n| n.to_string());
                ComboBox::from_id_salt("decimals")
                    .selected_text(name(item.decimals))
                    .width(100.0)
                    .show_ui(ui, |ui| {
                        for n in std::iter::once(None).chain((0..=MAX_DECIMALS).map(Some)) {
                            ui.selectable_value(&mut item.decimals, n, name(n));
                        }
                    });
            });
        });
        row(ui, tr!("Align"), |ui| {
            let all = [
                (Side::Left, tr!("text alignment" => "Left")),
                (Side::Center, tr!("text alignment" => "Center")),
                (Side::Right, tr!("text alignment" => "Right")),
            ];
            let now = all.iter().find(|a| a.0 == item.align).map_or("", |a| a.1);
            let r = ComboBox::from_id_salt("align").selected_text(now).width(100.0).show_ui(ui, |ui| {
                for (side, name) in all {
                    ui.selectable_value(&mut item.align, side, name);
                }
            });
            r.response.on_hover_text(tr!("Which end stays in place when the text gets longer or shorter"));
        });
        row(ui, tr!("Color"), |ui| {
            let mut c = item.color32();
            if color_edit_button_srgba(ui, &mut c, Alpha::Opaque).changed() {
                item.color = theme::to_hex(c);
            }
        });
        ui.add_enabled(!item.source.is_empty(), egui::Checkbox::new(&mut item.show_unit, tr!("Show the unit")));
        ui.separator();
        if *item != before {
            ITEMS.set(&all);
        }
    }
}
