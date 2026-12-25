//! Jump to coordinates (src/panels/map/JumpTo.tsx).

use eframe::egui;

use crate::{coords, theme};

/// Not further out than this (as in the app: MapLibre's 15).
pub const ZOOM: f64 = 16.0;

#[derive(Default)]
pub struct Jump {
    text: Option<String>,
    wrong: bool,
}

impl Jump {
    /// Whether it stays open, and where to go.
    pub fn ui(&mut self, ctx: &egui::Context) -> (bool, Option<(f64, f64)>) {
        // It opens with what was typed last.
        let last = egui::Id::unique("last jump");
        let first = self.text.is_none();
        let text = self.text.get_or_insert_with(|| ctx.data(|d| d.get_temp(last)).unwrap_or_default());
        let wrong = &mut self.wrong;
        let answer = egui::Modal::new(egui::Id::unique("jump to")).show(ctx, |ui| {
            ui.set_width(330.0);
            ui.label(egui::RichText::new("Jump to").font(theme::bold(14.0)));
            let example = coords::format(41.858, -87.6085, 4, coords::FORMAT.get());
            let edit = egui::TextEdit::singleline(text).desired_width(f32::INFINITY).hint_text(example);
            let r = ui.add(edit);
            if first {
                r.request_focus();
                select_all(ctx, r.id);
            }
            *wrong &= !r.changed();
            if *wrong {
                ui.colored_label(theme::of(ui.ctx()).danger, "Not a position MCS reads.");
            } else {
                ui.weak("Decimal degrees, degrees-minutes-seconds, UTM or MGRS.");
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let size = egui::vec2(80.0, 26.0);
                let go = ui.add_enabled(!text.trim().is_empty(), egui::Button::new("Go").min_size(size));
                let go = go.clicked() || ui.input(|i| i.key_pressed(egui::Key::Enter));
                (go, ui.add(egui::Button::new("Cancel").min_size(size)).clicked())
            })
            .inner
        });
        let (go, cancel) = answer.inner;
        if go && !text.trim().is_empty() {
            ctx.data_mut(|d| d.insert_temp(last, text.clone()));
            if let Some(to) = coords::parse(text, None) {
                return (false, Some(to));
            }
            *wrong = true;
        }
        (!(cancel || answer.should_close()), None)
    }
}

/// Typing then replaces what is there.
pub fn select_all(ctx: &egui::Context, id: egui::Id) {
    use egui::text::{CCursor, CCursorRange};
    let mut s = egui::TextEdit::load_state(ctx, id).unwrap_or_default();
    s.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(0), CCursor::new(1000))));
    s.store(ctx, id);
}
