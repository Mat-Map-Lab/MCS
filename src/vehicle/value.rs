//! A box for a parameter's number (FullParamTree.tsx ValueInput): Enter or leaving it takes the
//! value, Esc puts the old one back.

use std::time::{Duration, Instant};

use eframe::egui::{self, Align2, Id, Key, Response, Stroke, TextEdit, Ui, vec2};

use crate::params::{number, parse_number};
use crate::theme;

#[derive(Clone, Copy, Default, PartialEq)]
pub enum Look {
    #[default]
    Plain,
    /// Being written, or an edit not written yet.
    Pending,
    /// Out of range, or dangerous.
    Bad,
}

pub struct ValueBox {
    id: Id,
    value: f64,
    integer: bool,
    read_only: bool,
    look: Look,
    width: f32,
    right: bool,
    /// Up / Down and the wheel change it by this, inside the range.
    step: Option<f64>,
    range: Option<(f64, f64)>,
    /// A stepped value is taken by itself this long after the last step.
    settle: Option<Duration>,
    nudge: f64,
}

#[derive(Clone)]
struct Edit {
    text: String,
    stepped: Option<Instant>,
    /// Last drawn.
    seen: Instant,
}

/// `v` moved by `step`, kept in the range, without float dust (0.1 + 0.2).
pub fn stepped(v: f64, step: f64, range: Option<(f64, f64)>) -> f64 {
    let next = ((v + step) * 1e6).round() / 1e6;
    range.map_or(next, |(lo, hi)| next.min(hi).max(lo))
}

impl ValueBox {
    /// `id`: of the parameter and where it is shown.
    pub fn new(id: Id, value: f64, integer: bool) -> Self {
        Self {
            id,
            value,
            integer,
            read_only: false,
            look: Look::Plain,
            width: 80.0,
            right: false,
            step: None,
            range: None,
            settle: None,
            nudge: 0.0,
        }
    }

    #[must_use]
    pub fn read_only(mut self, on: bool) -> Self {
        self.read_only = on;
        self
    }

    #[must_use]
    pub fn look(mut self, look: Look) -> Self {
        self.look = look;
        self
    }

    #[must_use]
    pub fn width(mut self, width: f32) -> Self {
        self.width = width;
        self
    }

    /// The number at the right end.
    #[must_use]
    pub fn right(mut self) -> Self {
        self.right = true;
        self
    }

    #[must_use]
    pub fn step(mut self, step: Option<f64>, range: Option<(f64, f64)>) -> Self {
        (self.step, self.range) = (step, range);
        self
    }

    #[must_use]
    pub fn settle(mut self, after: Duration) -> Self {
        self.settle = Some(after);
        self
    }

    /// Stepped this many times just now, by buttons beside it.
    #[must_use]
    pub fn nudge(mut self, steps: f64) -> Self {
        self.nudge = steps;
        self
    }

    /// The value typed, once.
    pub fn ui(self, ui: &mut Ui) -> (Response, Option<f64>) {
        let t = theme::of(ui.ctx());
        let mut edit: Option<Edit> = ui.data(|d| d.get_temp(self.id));
        // Left before it was taken: not written long after, when its page is opened again.
        if edit.as_ref().is_some_and(|e| e.seen.elapsed() > Duration::from_secs(1)) {
            edit = None;
        }
        let shown = number(self.value, self.integer);
        let focused = ui.memory(|m| m.has_focus(self.id));
        if !self.read_only && self.step.is_some() {
            let keys = if focused { self.steps(ui) } else { 0.0 };
            let by = keys + self.nudge * self.step.unwrap_or(0.0);
            if by != 0.0 {
                let from = edit.as_ref().and_then(|e| parse_number(&e.text)).unwrap_or(self.value);
                edit = Some(Edit {
                    text: number(stepped(from, by, self.range), self.integer),
                    stepped: Some(Instant::now()),
                    seen: Instant::now(),
                });
            }
        }
        let waiting = self.settle.is_some() && edit.as_ref().is_some_and(|e| e.stepped.is_some());
        let mut text = edit.as_ref().map_or(shown, |e| e.text.clone());
        let border = match self.look {
            Look::Bad => Some(t.danger),
            Look::Pending => Some(t.warn),
            Look::Plain if waiting => Some(t.warn),
            Look::Plain => None,
        };
        let r = ui
            .scope(|ui| {
                if let Some(b) = border {
                    let w = &mut ui.visuals_mut().widgets;
                    for s in [&mut w.inactive, &mut w.hovered, &mut w.active] {
                        s.bg_stroke = Stroke::new(1.0, b);
                    }
                }
                let field = TextEdit::singleline(&mut text)
                    .id(self.id)
                    .margin(vec2(5.0, 2.0))
                    .align(if self.right { Align2::RIGHT_CENTER } else { Align2::LEFT_CENTER })
                    .interactive(!self.read_only);
                ui.add_sized([self.width, 22.0], field)
            })
            .inner;
        if r.gained_focus() {
            select_all(ui.ctx(), self.id, text.len());
        }
        let mut done = None;
        if r.lost_focus() {
            let escaped = ui.input(|i| i.key_pressed(Key::Escape));
            let typed = edit.is_some() || r.changed();
            done = parse_number(&text).filter(|_| typed && !escaped);
            edit = None;
        } else if r.has_focus() {
            if r.changed() {
                edit = Some(Edit {
                    text,
                    stepped: None,
                    seen: Instant::now(),
                });
            }
        } else if !waiting {
            edit = None;
        }
        if let (Some(after), Some(since)) = (self.settle, edit.as_ref().and_then(|e| e.stepped)) {
            let left = after.saturating_sub(since.elapsed());
            if left.is_zero() {
                done = edit.take().and_then(|e| parse_number(&e.text));
            } else {
                ui.ctx().request_repaint_after(left);
            }
        }
        ui.data_mut(|d| match edit {
            Some(mut e) => {
                e.seen = Instant::now();
                d.insert_temp(self.id, e);
            }
            None => d.remove::<Edit>(self.id),
        });
        let done = done.map(|v| if self.integer { v.round() } else { v }).filter(|v| *v != self.value);
        let r = if self.read_only { r.on_hover_text("Read-only") } else { r };
        (r, done)
    }

    /// What the arrow keys and the wheel ask for.
    fn steps(&self, ui: &mut Ui) -> f64 {
        let step = self.step.unwrap_or(0.0);
        let over = ui.ctx().read_response(self.id).is_some_and(|r| r.hovered());
        ui.input_mut(|i| {
            let none = egui::Modifiers::NONE;
            let keys = i.count_and_consume_key(none, Key::ArrowUp) as f64 - i.count_and_consume_key(none, Key::ArrowDown) as f64;
            let mut wheel = 0.0;
            if over {
                i.events.retain(|e| {
                    if let egui::Event::MouseWheel { delta, .. } = e {
                        wheel += f64::from(delta.y.signum()) * f64::from(u8::from(delta.y != 0.0));
                        return false;
                    }
                    true
                });
                // The page doesn't scroll away under it.
                i.smooth_scroll_delta.y = 0.0;
            }
            (keys + wheel) * step
        })
    }
}

fn select_all(ctx: &egui::Context, id: Id, len: usize) {
    use egui::text::{CCursor, CCursorRange};
    let mut s = TextEdit::load_state(ctx, id).unwrap_or_default();
    s.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(0), CCursor::new(len))));
    s.store(ctx, id);
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{Event, Modifiers, RawInput};

    fn frame(ctx: &egui::Context, value: f64, events: Vec<Event>, focus: bool) -> Option<f64> {
        let mut got = None;
        let id = Id::unique("box");
        let input = RawInput { events, ..Default::default() };
        let mut out = ctx.run_ui(input, |ui| {
            if focus {
                ui.memory_mut(|m| m.request_focus(id));
            }
            got = got.or(ValueBox::new(id, value, false).step(Some(0.1), Some((0.0, 1.0))).ui(ui).1);
        });
        out.textures_delta.clear();
        got
    }

    fn key(key: Key) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }
    }

    #[test]
    fn enter_takes_it_escape_does_not() {
        let ctx = egui::Context::default();
        theme::set_fonts(&ctx);
        assert_eq!(frame(&ctx, 0.5, vec![], true), None);
        frame(&ctx, 0.5, vec![], false);
        frame(&ctx, 0.5, vec![Event::Text("0,75".into())], false);
        let got = [vec![key(Key::Enter)], vec![], vec![]].map(|e| frame(&ctx, 0.5, e, false));
        assert_eq!(got.iter().flatten().collect::<Vec<_>>(), [&0.75], "typed over the old value, once");

        frame(&ctx, 0.5, vec![], true);
        frame(&ctx, 0.5, vec![], false);
        frame(&ctx, 0.5, vec![Event::Text("0.9".into())], false);
        let got = [vec![key(Key::Escape)], vec![], vec![]].map(|e| frame(&ctx, 0.5, e, false));
        assert_eq!(got.iter().flatten().count(), 0);

        frame(&ctx, 0.95, vec![], true);
        frame(&ctx, 0.95, vec![key(Key::ArrowUp)], false);
        let got = [vec![key(Key::Enter)], vec![], vec![]].map(|e| frame(&ctx, 0.95, e, false));
        assert_eq!(got.iter().flatten().collect::<Vec<_>>(), [&1.0], "kept in the range");
    }
}
