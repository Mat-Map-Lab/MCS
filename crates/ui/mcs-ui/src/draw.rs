//! Text and lists drawn by hand, for the panels that show thousands of rows.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

use egui::epaint::{ClippedShape, TextShape};
use egui::text::{LayoutJob, TextFormat, TextWrapping};
use egui::text_selection::LabelSelectionState;
use egui::{Align2, Color32, CursorIcon, FontId, Galley, Id, Pos2, Rect, Response, RichText, Sense, Shape, Stroke, Ui, pos2, vec2};

use crate::theme::{self, Theme};

/// In a row that wraps: go to the next line unless this much room is left (egui does it for
/// single widgets only).
pub fn wrap(ui: &mut Ui, width: f32) {
    if ui.layout().main_wrap() && ui.available_size_before_wrap().x < width {
        ui.end_row();
    }
}

/// Muted text at the end of a toolbar.
pub fn at_end(ui: &mut Ui, t: Theme, text: String) -> egui::Response {
    let right = egui::Layout::right_to_left(egui::Align::Center);
    let label = egui::Label::new(RichText::new(text).size(11.0).color(t.text_muted)).truncate();
    ui.with_layout(right, |ui| ui.add(label.sense(Sense::hover()))).inner
}

/// The app's `.panel-empty`.
pub fn empty(ui: &mut Ui, t: Theme, text: &str) {
    egui::Frame::new()
        .inner_margin(16.0)
        .show(ui, |ui| ui.add(egui::Label::new(RichText::new(text).color(t.text_muted)).wrap()));
}

fn job(text: &str, font: FontId, color: Color32) -> LayoutJob {
    // The app's line height, 1.35, in whole points.
    let format = TextFormat {
        line_height: Some((font.size * 1.35).round()),
        ..TextFormat::simple(font, color)
    };
    LayoutJob::single_section(text.into(), format)
}

/// Text on one line, cut off with "…" at `width`.
pub fn line(ui: &Ui, text: &str, font: FontId, color: Color32, width: f32) -> Arc<Galley> {
    let mut job = job(text, font, color);
    job.wrap = TextWrapping::truncate_at_width(width.max(0.0));
    ui.painter().layout_job(job)
}

/// Text wrapped at `width`, within words where it must.
pub fn wrapped(ui: &Ui, text: &str, font: FontId, color: Color32, width: f32, align: egui::Align) -> Arc<Galley> {
    let mut job = job(text, font, color);
    job.wrap.max_width = width.max(1.0);
    job.halign = align;
    ui.painter().layout_job(job)
}

/// Draw text that can be selected. `pos`: its top left, or top right if it is aligned right.
pub fn selectable(ui: &Ui, id: Id, pos: Pos2, galley: Arc<Galley>) {
    let r = ui.interact(galley.rect.translate(pos.to_vec2()), id, Sense::click_and_drag());
    let r = r.on_hover_cursor(CursorIcon::Text);
    LabelSelectionState::label_text_selection(ui, &r, pos, galley, Color32::PLACEHOLDER, Stroke::NONE);
}

/// Part of a scrolled list: `top` and `height` from the start of the list, which starts at `at`.
pub fn span(at: Pos2, width: f32, top: f32, height: f32) -> Rect {
    Rect::from_min_size(pos2(at.x, at.y + top), vec2(width, height))
}

/// `g` in the middle of `r`'s height, from `x`.
pub fn put(ui: &Ui, r: Rect, x: f32, g: Arc<Galley>) {
    let y = (r.center().y - g.size().y / 2.0).round();
    ui.painter().galley(pos2(x, y), g, Color32::PLACEHOLDER);
}

/// The browser's search field: with a cross to empty it.
pub fn search_box(ui: &mut Ui, text: &mut String, hint: &str, width: f32) -> Response {
    let edit = egui::TextEdit::singleline(text).hint_text(hint);
    let r = ui.add_sized([width, 24.0], edit);
    if !text.is_empty() {
        let t = theme::of(ui.ctx());
        let cross = Rect::from_center_size(r.rect.right_center() - vec2(11.0, 0.0), vec2(18.0, 20.0));
        let c = ui.interact(cross, r.id.with("clear"), Sense::click()).on_hover_cursor(CursorIcon::Default);
        ui.painter().rect_filled(cross, 0.0, t.bg_input);
        let color = if c.hovered() { t.text } else { t.text_muted };
        ui.painter().text(cross.center(), Align2::CENTER_CENTER, "✕", FontId::proportional(11.0), color);
        if c.clicked() {
            text.clear();
            r.request_focus();
        }
    }
    r
}

/// Breaks text into lines from its letters' widths alone: thousands of texts can be measured in a
/// frame, and one drawn as it was broken is as high as it was measured.
pub struct Breaker {
    ctx: egui::Context,
    font: FontId,
    ascii: [f32; 128],
    others: RefCell<HashMap<char, f32>>,
}

impl Breaker {
    pub fn new(ui: &Ui, font: FontId) -> Self {
        let ascii = ui.fonts_mut(|f| std::array::from_fn(|i| f.glyph_width(&font, i as u8 as char)));
        Self {
            ctx: ui.ctx().clone(),
            font,
            ascii,
            others: RefCell::default(),
        }
    }

    fn char(&self, c: char) -> f32 {
        if let Some(w) = self.ascii.get(c as usize) {
            return *w;
        }
        *self
            .others
            .borrow_mut()
            .entry(c)
            .or_insert_with(|| self.ctx.fonts_mut(|f| f.glyph_width(&self.font, c)))
    }

    pub fn width(&self, text: &str) -> f32 {
        text.chars().map(|c| self.char(c)).sum()
    }

    /// The text with a line break wherever it reaches `width`: between words, or within one that
    /// is longer than a line. Its own white space counts as single spaces, as in the browser.
    pub fn broken(&self, text: &str, width: f32) -> String {
        let mut out = String::with_capacity(text.len() + 8);
        let mut x = 0.0;
        for word in text.split_whitespace() {
            let w = self.width(word);
            if x > 0.0 {
                let space = self.char(' ');
                if x + space + w > width {
                    out.push('\n');
                    x = 0.0;
                } else {
                    out.push(' ');
                    x += space;
                }
            }
            if w <= width {
                out.push_str(word);
                x += w;
                continue;
            }
            for c in word.chars() {
                let w = self.char(c);
                if x > 0.0 && x + w > width {
                    out.push('\n');
                    x = 0.0;
                }
                out.push(c);
                x += w;
            }
        }
        out
    }
}

/// The lines of a text broken with [`Breaker::broken`].
pub fn line_count(broken: &str) -> usize {
    1 + broken.bytes().filter(|b| *b == b'\n').count()
}

/// Text already broken into lines.
pub fn block(ui: &Ui, broken: &str, font: FontId, color: Color32) -> Arc<Galley> {
    wrapped(ui, broken, font, color, f32::INFINITY, egui::Align::LEFT)
}

/// Lines of the app's height (1.35), as [`line`] and [`block`] draw them.
pub fn line_height(size: f32) -> f32 {
    (size * 1.35).round()
}

/// The largest size, to half a point, at which `text` fits `room` in one line; never under `least`.
pub fn fitted_size(ui: &Ui, text: &str, font: fn(f32) -> FontId, room: egui::Vec2, least: f32) -> f32 {
    const PROBE: f32 = 20.0;
    let size_at = |size: f32| ui.painter().layout_no_wrap(text.into(), font(size), Color32::WHITE).size();
    let probe = size_at(PROBE);
    let scale = (room.x / probe.x.max(1.0)).min(room.y / probe.y.max(1.0));
    let mut size = ((PROBE * scale * 2.0).floor() / 2.0).clamp(least, 40.0_f32.max(least));
    // Letters don't grow quite evenly.
    while size > least && (size_at(size).x > room.x || size_at(size).y > room.y) {
        size = (size - 0.5).max(least);
    }
    size
}

/// `font`, smaller where `text` would be wider than `room` in one line; never under 7 points.
pub fn no_wider(ui: &Ui, text: &str, mut font: FontId, room: f32) -> FontId {
    const LEAST: f32 = 7.0;
    let width = |font: &FontId| ui.painter().layout_no_wrap(text.into(), font.clone(), Color32::WHITE).size().x;
    let wide = width(&font);
    if wide > room {
        font.size = (font.size * room / wide).max(LEAST);
    }
    // Letters don't shrink quite evenly.
    while font.size > LEAST && width(&font) > room {
        font.size = (font.size - 0.25).max(LEAST);
    }
    font
}

/// Every text that isn't scrolled or cut away, with where it is.
pub fn each_text(shapes: &[ClippedShape], f: &mut dyn FnMut(&TextShape, Rect)) {
    fn look(s: &Shape, clip: Rect, f: &mut dyn FnMut(&TextShape, Rect)) {
        match s {
            Shape::Vec(all) => all.iter().for_each(|s| look(s, clip, f)),
            Shape::Text(t) => {
                let r = t.galley.rect.translate(t.pos.to_vec2());
                if clip.intersects(r) {
                    f(t, r);
                }
            }
            _ => {}
        }
    }
    shapes.iter().for_each(|s| look(&s.shape, s.clip_rect, f));
}

/// A panel used as a person would, without a window: for tests. Always there, not behind a feature: Cargo
/// would compile this crate twice for it.
#[allow(clippy::panic)] // a test that finds no such text fails
pub mod testing {
    use egui::{Event, Modifiers, PointerButton, Pos2, Rect, Ui};

    pub struct Hand {
        pub ctx: egui::Context,
        size: egui::Vec2,
        /// What was drawn last, with where.
        texts: Vec<(String, Rect)>,
        time: f64,
    }

    impl Hand {
        pub fn new(width: f32, height: f32) -> Self {
            let ctx = egui::Context::default();
            crate::theme::set_fonts(&ctx);
            Self {
                ctx,
                size: egui::vec2(width, height),
                texts: Vec::new(),
                time: 0.0,
            }
        }

        pub fn frame(&mut self, events: Vec<Event>, panel: &mut dyn FnMut(&mut Ui)) {
            // Far enough apart that two clicks aren't a double one.
            self.time += 0.5;
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)),
                time: Some(self.time),
                events,
                ..Default::default()
            };
            let mut out = self.ctx.run_ui(input, |ui| panel(ui));
            out.textures_delta.clear();
            self.texts.clear();
            super::each_text(&out.shapes, &mut |t, r| self.texts.push((t.galley.text().into(), r)));
        }

        pub fn shows(&self, text: &str) -> bool {
            self.texts.iter().any(|t| t.0.replace('\n', " ") == text)
        }

        pub fn count(&self) -> usize {
            self.texts.len()
        }

        fn at(&self, text: &str) -> Pos2 {
            let found = self.texts.iter().find(|t| t.0.replace('\n', " ") == text);
            found.unwrap_or_else(|| panic!("no {text:?} in {:?}", self.texts)).1.center()
        }

        pub fn point(&mut self, text: &str, panel: &mut dyn FnMut(&mut Ui)) {
            let at = self.at(text);
            self.frame(vec![Event::PointerMoved(at)], panel);
            self.frame(Vec::new(), panel);
        }

        pub fn click(&mut self, text: &str, button: PointerButton, panel: &mut dyn FnMut(&mut Ui)) {
            let pos = self.at(text);
            self.point(text, panel);
            for pressed in [true, false] {
                let modifiers = Modifiers::NONE;
                let e = Event::PointerButton {
                    pos,
                    button,
                    pressed,
                    modifiers,
                };
                self.frame(vec![e], panel);
            }
            self.frame(Vec::new(), panel);
        }

        pub fn write(&mut self, text: &str, panel: &mut dyn FnMut(&mut Ui)) {
            self.frame(vec![Event::Text(text.into())], panel);
            self.frame(Vec::new(), panel);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fitted_line_fills_its_room() {
        let mut hand = testing::Hand::new(400.0, 300.0);
        hand.frame(Vec::new(), &mut |ui| {
            for (text, x, y) in [("Auto", 104.0, 28.0), ("Reboot Vehicle", 104.0, 28.0), ("Set Loiter Radius", 70.0, 60.0)] {
                let size = fitted_size(ui, text, FontId::proportional, egui::vec2(x, y), 8.0);
                let at = |size| ui.painter().layout_no_wrap(text.into(), FontId::proportional(size), Color32::WHITE).size();
                assert!(at(size).x <= x && at(size).y <= y, "{text}: {size}");
                assert!(at(size + 1.5).x > x || at(size + 1.5).y > y, "{text}: {size} could be larger");
            }
            assert_eq!(fitted_size(ui, "Reboot Vehicle", FontId::proportional, egui::vec2(5.0, 5.0), 8.0), 8.0);
        });
    }

    #[test]
    fn a_label_too_wide_shrinks_and_others_stay() {
        let ctx = egui::Context::default();
        crate::theme::set_fonts(&ctx);
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            for size in [11.0, 13.0, 16.0, 20.0] {
                let font = no_wider(ui, "DISCONNECT", crate::theme::bold(size), 86.0);
                let wide = ui.painter().layout_no_wrap("DISCONNECT".into(), font.clone(), Color32::WHITE).size().x;
                assert!(wide <= 86.0 && font.size > 7.0, "{size}: {wide} wide at {}", font.size);
                assert_eq!(no_wider(ui, "OK", crate::theme::bold(size), 86.0).size, size);
            }
        });
        out.textures_delta.clear();
    }

    #[test]
    fn broken_text_fits_its_width_and_keeps_its_words() {
        let mut hand = testing::Hand::new(400.0, 300.0);
        hand.frame(Vec::new(), &mut |ui| {
            let font = FontId::proportional(13.0);
            let b = Breaker::new(ui, font.clone());
            let long = "x".repeat(200);
            for text in [
                "The quick brown fox jumps over the lazy dog, again and again; à la carte",
                &long,
                "one  \n two",
                "",
            ] {
                let broken = b.broken(text, 120.0);
                let words: Vec<_> = text.split_whitespace().collect();
                assert_eq!(broken.replace('\n', " ").replace(' ', ""), words.concat());
                let g = block(ui, &broken, font.clone(), Color32::WHITE);
                assert!(g.size().x <= 124.0, "{} wide", g.size().x);
                assert_eq!(g.size().y, line_count(&broken) as f32 * line_height(13.0));
            }
            assert_eq!(b.broken("one  \n two", 120.0), "one two");
        });
    }
}
