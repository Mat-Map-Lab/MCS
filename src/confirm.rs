//! A button for what must not happen by accident (the app's ConfirmButton). It asks in place and
//! never changes size.

use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, Id, RichText, Stroke, Ui, Vec2};

use crate::theme;

/// How long the question waits for its answer.
const ASK: Duration = Duration::from_secs(3);
const ASK_HOLD: Duration = Duration::from_secs(5);

#[derive(Clone, Copy, PartialEq)]
pub enum How {
    /// Click, then click again.
    Twice,
    /// Click, then press and hold this long.
    Hold(Duration),
    /// In a dialog.
    Dialog,
}

pub struct Confirm<'a> {
    /// What it does to what: another vehicle or command is another button, so an answer is never
    /// for something else than was asked.
    pub id: Id,
    pub label: &'a str,
    pub question: &'a str,
    pub how: How,
    pub fill: Color32,
    pub border: Color32,
    pub size: Vec2,
}

#[derive(Clone, Copy, Default)]
struct State {
    asked: Option<Instant>,
    held: Option<Instant>,
}

impl Confirm<'_> {
    /// It shows its question in place of its label.
    pub fn is_asking(ctx: &egui::Context, id: Id) -> bool {
        let s: State = ctx.data(|d| d.get_temp(id)).unwrap_or_default();
        s.asked.is_some()
    }

    /// Whether it was confirmed just now.
    pub fn ui(self, ui: &mut Ui, hint: &str) -> bool {
        let now = Instant::now();
        let mut s: State = ui.data(|d| d.get_temp(self.id)).unwrap_or_default();
        let wait = if matches!(self.how, How::Hold(_)) { ASK_HOLD } else { ASK };
        if !ui.is_enabled() || (self.how != How::Dialog && s.held.is_none() && s.asked.is_some_and(|a| now - a >= wait)) {
            s = State::default();
        }
        let in_place = s.asked.is_some() && self.how != How::Dialog;
        let hold_text;
        let text = match self.how {
            How::Hold(d) if in_place => {
                hold_text = format!("Hold {} s", d.as_secs_f32());
                &hold_text
            }
            _ if in_place => self.question,
            _ => self.label,
        };
        let mut text = RichText::new(text).font(theme::bold(ui.style().text_styles[&egui::TextStyle::Button].size));
        let (mut fill, mut border) = (self.fill, self.border);
        if in_place {
            text = text.color(Color32::WHITE);
            (fill, border) = (theme::of(ui.ctx()).danger, Color32::from_rgb(0xff, 0x80, 0x80));
        }
        let button = egui::Button::new(text).fill(fill).stroke(Stroke::new(1.0, border)).truncate();
        let hint = if in_place && matches!(self.how, How::Hold(_)) { self.question } else { hint };
        let r = ui.add_sized(self.size, button).on_hover_text(hint).on_disabled_hover_text(hint);

        let mut fire = false;
        match self.how {
            How::Twice => {
                if r.clicked() {
                    fire = s.asked.is_some();
                    s.asked = Some(now);
                }
            }
            How::Hold(d) => {
                if s.asked.is_some() && r.is_pointer_button_down_on() {
                    let since = *s.held.get_or_insert(now);
                    let done = (now - since).as_secs_f32() / d.as_secs_f32();
                    let bar = r.rect.with_max_x(r.rect.left() + r.rect.width() * done.min(1.0));
                    ui.painter().rect_filled(bar, 3.0, Color32::from_white_alpha(90));
                    fire = done >= 1.0;
                    ui.ctx().request_repaint();
                } else if r.clicked() || s.held.is_some() {
                    // Let go too early: it asks on.
                    s = State { asked: Some(now), held: None };
                }
            }
            How::Dialog => {
                if r.clicked() {
                    s.asked = Some(now);
                } else if let Some(asked) = s.asked {
                    let answer = egui::Modal::new(self.id.with("dialog")).show(ui.ctx(), |ui| {
                        ui.set_min_width(260.0);
                        ui.label(self.question);
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            // Not by the second click of a double-click.
                            let t = theme::of(ui.ctx());
                            let yes = theme::colored(self.label, t.danger_dim, t.danger);
                            let yes = ui.add_enabled(now - asked > Duration::from_millis(400), yes).clicked();
                            (yes, ui.button("Cancel").clicked())
                        })
                        .inner
                    });
                    fire = answer.inner.0;
                    if answer.inner.1 || answer.should_close() {
                        s.asked = None;
                    }
                    ui.ctx().request_repaint_after(Duration::from_millis(400));
                }
            }
        }
        if fire {
            s = State::default();
        }
        if let Some(a) = s.asked.filter(|_| self.how != How::Dialog) {
            ui.ctx().request_repaint_after(wait.saturating_sub(now - a));
        }
        ui.data_mut(|d| d.insert_temp(self.id, s));
        fire
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{Event, Modifiers, PointerButton, RawInput, pos2};

    struct Finger {
        ctx: egui::Context,
        time: f64,
    }

    impl Finger {
        fn frame(&mut self, how: How, id: &str, enabled: bool, down: Option<bool>) -> bool {
            let at = pos2(40.0, 20.0);
            let mut events = vec![Event::PointerMoved(at)];
            events.extend(down.map(|pressed| Event::PointerButton {
                pos: at,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            }));
            self.time += 0.05;
            let input = RawInput {
                events,
                time: Some(self.time),
                ..Default::default()
            };
            let mut fired = false;
            let mut out = self.ctx.run_ui(input, |ui| {
                ui.add_enabled_ui(enabled, |ui| {
                    let c = Confirm {
                        id: Id::unique(id),
                        label: "Arm",
                        question: "Confirm Arm?",
                        how,
                        fill: Color32::RED,
                        border: Color32::RED,
                        size: egui::vec2(200.0, 60.0),
                    };
                    fired |= c.ui(ui, "");
                });
            });
            out.textures_delta.clear();
            fired
        }

        fn click(&mut self, how: How, id: &str) -> bool {
            self.frame(how, id, true, None) | self.frame(how, id, true, Some(true)) | self.frame(how, id, true, Some(false))
        }
    }

    fn finger() -> Finger {
        let ctx = egui::Context::default();
        theme::set_fonts(&ctx);
        Finger { ctx, time: 0.0 }
    }

    #[test]
    fn one_click_never_does_it() {
        let mut f = finger();
        assert!(!f.click(How::Twice, "arm 1"));
        assert!(!f.click(How::Twice, "arm 2"), "asked for another vehicle");
        assert!(f.click(How::Twice, "arm 2"));
        assert!(!f.click(How::Twice, "arm 2"), "asks again every time");
        f.frame(How::Twice, "arm 2", false, None);
        assert!(!f.click(How::Twice, "arm 2"), "disabled meanwhile: asked anew");
    }

    #[test]
    fn holding_too_short_does_nothing() {
        let mut f = finger();
        let how = How::Hold(Duration::from_millis(60));
        assert!(!f.click(how, "safe"));
        assert!(!f.click(how, "safe"), "let go at once");
        assert!(!f.frame(how, "safe", true, Some(true)));
        std::thread::sleep(Duration::from_millis(70));
        assert!(f.frame(how, "safe", true, None));
        assert!(!f.frame(how, "safe", true, None), "once");
    }
}
