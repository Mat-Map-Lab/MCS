//! What is on screen, by its text: for `--texts`, which writes it to a file beside a `--screenshot`
//! (scripts/try-screens.mjs checks the packages with it), and for the steps of `--do` that look for a text.

use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use eframe::egui::epaint::{ClippedShape, TextShape};
use eframe::egui::text::LayoutJob;
use eframe::egui::{Context, FullOutput, Plugin, Pos2, RawInput, Rect, Shape, ViewportId};

/// In place of a character that no font has: on screen it is an empty box.
const NO_SYMBOL: char = '\u{fffd}';

/// The texts of the main window as last drawn, with where. A clone sees the same ones.
#[derive(Clone, Default)]
pub struct OnScreen(Arc<Mutex<Vec<(String, Rect)>>>);

impl OnScreen {
    /// Take note of what is drawn from here on.
    pub fn follow(ctx: &Context) -> Self {
        let texts = Self::default();
        ctx.add_plugin(Recorder {
            texts: texts.clone(),
            drawing: Vec::new(),
        });
        texts
    }

    fn texts(&self) -> MutexGuard<'_, Vec<(String, Rect)>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The middle of exactly this text; of several, the one drawn last, on top.
    pub fn find(&self, text: &str) -> Option<Pos2> {
        self.texts().iter().rev().find(|t| t.0 == text).map(|t| t.1.center())
    }

    /// One text per line, in the order drawn.
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        let lines: String = self.texts().iter().map(|t| format!("{}\n", t.0)).collect();
        std::fs::write(path, lines)
    }
}

struct Recorder {
    texts: OnScreen,
    /// Windows are drawn within the main one's frame: the last is the one being drawn.
    drawing: Vec<ViewportId>,
}

impl Plugin for Recorder {
    fn debug_name(&self) -> &'static str {
        "on screen"
    }

    fn input_hook(&mut self, _: &Context, input: &mut RawInput) {
        self.drawing.push(input.viewport_id);
    }

    fn output_hook(&mut self, ctx: &Context, output: &mut FullOutput) {
        if self.drawing.pop() != Some(ViewportId::ROOT) {
            return;
        }
        let mut texts = Vec::new();
        each_text(&output.shapes, &mut |t, r| {
            let text = as_shown(ctx, &t.galley.job);
            if !text.is_empty() {
                texts.push((text, r));
            }
        });
        *self.texts.texts() = texts;
    }
}

/// On one line, with what the fonts lack replaced.
fn as_shown(ctx: &Context, job: &LayoutJob) -> String {
    let mut out = String::with_capacity(job.text.len());
    ctx.fonts_mut(|fonts| {
        for s in &job.sections {
            let part = job.text.get(s.byte_range.start.0..s.byte_range.end.0).unwrap_or_default();
            out.extend(part.chars().map(|c| match c {
                c if c.is_whitespace() => ' ',
                c if c.is_control() || fonts.has_glyph(&s.format.font_id, c) => c,
                _ => NO_SYMBOL,
            }));
        }
    });
    out.trim().into()
}

/// Every text that isn't scrolled or cut away, with where it is.
pub(crate) fn each_text(shapes: &[ClippedShape], f: &mut dyn FnMut(&TextShape, Rect)) {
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

#[cfg(test)]
mod tests {
    use eframe::egui::{Align2, Color32, FontId, pos2, vec2};

    use super::*;

    #[test]
    fn tells_what_is_drawn_and_where_but_not_what_is_cut_away() {
        let ctx = Context::default();
        let screen = OnScreen::follow(&ctx);
        let area = Rect::from_min_size(Pos2::ZERO, vec2(400.0, 300.0));
        let input = RawInput {
            screen_rect: Some(area),
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| {
            let put = |y: f32, text: &str| {
                let font = FontId::proportional(13.0);
                ui.painter().text(pos2(100.0, y), Align2::CENTER_CENTER, text, font, Color32::WHITE)
            };
            put(50.0, "two\nlines");
            put(100.0, "none: \u{e123}");
            put(900.0, "below the window");
        });
        out.textures_delta.clear();
        assert!(screen.find("two lines").is_some_and(|p| p.distance(pos2(100.0, 50.0)) < 2.0));
        assert!(screen.find("none: \u{fffd}").is_some());
        assert_eq!(screen.texts().len(), 2);
    }
}
