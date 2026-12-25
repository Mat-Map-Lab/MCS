//! Small controls the services' pages share.
//!
//! `tag` tells widgets of a kind apart. It isn't called `salt`, as in egui: CodeQL takes that for cryptography.

use eframe::egui::{self, Response, RichText, Ui};

use crate::theme;

pub fn heading(ui: &mut Ui, text: &str) {
    ui.add_space(12.0);
    ui.label(RichText::new(text).font(theme::bold(14.0)));
    ui.add_space(4.0);
}

/// The app's `.muted`.
pub fn muted(ui: &mut Ui, text: &str) -> Response {
    let color = theme::of(ui.ctx()).text_muted;
    ui.add(egui::Label::new(RichText::new(text).color(color)).wrap())
}

/// The app's `.muted.small`, on the line it is on.
pub fn small(ui: &mut Ui, text: &str) -> Response {
    let color = theme::of(ui.ctx()).text_muted;
    ui.label(RichText::new(text).color(color).small())
}

pub fn primary(ui: &mut Ui, text: &str) -> Response {
    let t = theme::of(ui.ctx());
    ui.add(theme::colored(text, t.accent_dim, t.accent))
}

/// A text field whose value is taken on Enter or on leaving it; Escape puts the old one back.
pub fn draft(ui: &mut Ui, tag: impl egui::AsIdSalt, value: &str, width: f32, hint: &str) -> (Response, Option<String>) {
    let id = ui.scope_id().with(tag);
    let mut text: String = ui.data(|d| d.get_temp(id)).unwrap_or_else(|| value.to_string());
    let r = ui.add(egui::TextEdit::singleline(&mut text).id(id.with("edit")).desired_width(width).hint_text(hint));
    if r.has_focus() {
        ui.data_mut(|d| d.insert_temp(id, text));
        return (r, None);
    }
    let edited = ui.data_mut(|d| d.remove_temp::<String>(id)).is_some();
    let escaped = ui.input(|i| i.key_pressed(egui::Key::Escape));
    let taken = (edited && r.lost_focus() && !escaped && text != value).then_some(text);
    (r, taken)
}

/// A number typed in full, taken like [`draft`]; not a number: the old one stays.
pub fn number(ui: &mut Ui, tag: impl egui::AsIdSalt, value: f64, width: f32) -> Option<f64> {
    let shown = mcs_logic::model::js_number_text(value);
    let (r, text) = draft(ui, tag, &shown, width, "");
    if r.gained_focus() {
        crate::units::select_all(ui.ctx(), r.id);
    }
    let text = text?;
    text.trim().replace(',', ".").parse::<f64>().ok().filter(|n| n.is_finite())
}

/// A drop-down; what was picked. `width` holds whatever is chosen: it doesn't resize.
pub fn choose<T: PartialEq + Clone>(ui: &mut Ui, tag: impl egui::AsIdSalt, width: f32, now: &T, options: &[(T, &str)]) -> Option<T> {
    let shown = options.iter().find(|o| o.0 == *now).map_or("", |o| o.1);
    let mut picked = None;
    egui::ComboBox::from_id_salt(tag).selected_text(shown).width(width).show_ui(ui, |ui| {
        for (value, label) in options {
            if ui.selectable_label(value == now, *label).clicked() && value != now {
                picked = Some(value.clone());
            }
        }
    });
    picked
}
