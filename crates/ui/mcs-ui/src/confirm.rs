//! A button for what must not happen by accident (the app's ConfirmButton). It asks in the way
//! the user chose for it ([`crate::confirm_styles`]) and never changes size: [`Risky`].
//!
//! ```ignore
//! let asked = Risky::new("missionClear", sysid, "Clear").look(Look::danger(t)).armed(v.armed);
//! if asked.ui(ui, "Removes every item") { … }
//! ```

use crate::tr;
use std::time::{Duration, Instant};

use egui::{Color32, Event, FontId, Id, RichText, TextStyle, Ui, Vec2, vec2};

use crate::button_color::Look;
use crate::confirm_styles::{self as styles, Mode, Style};
use crate::{draw, theme};

/// How long the question waits for its answer.
const ASK: Duration = Duration::from_secs(3);
const ASK_HOLD: Duration = Duration::from_secs(5);
/// Before the window's Confirm works: not by the second click of a double click.
const SETTLE: Duration = Duration::from_millis(400);

/// For Messages, which are in English.
pub const DISARMED_ONLY: &str = "Works only while the vehicle is disarmed (SETTINGS › Confirmations)";

/// A risky button that asks as chosen on SETTINGS > Confirmations.
#[must_use]
pub struct Risky<'a> {
    key: &'a str,
    id: Id,
    label: &'a str,
    question: Option<&'a str>,
    armed: Option<bool>,
    style: Option<Style>,
    look: Option<Look>,
    font: Option<FontId>,
    size: Option<Vec2>,
    pressed: bool,
}

impl<'a> Risky<'a> {
    /// `key`: its entry in [`styles::CONFIRMABLE`]. `of`: what it does to what (the vehicle, the
    /// item): another one is another button, so an answer is never for something else than was
    /// asked.
    pub fn new(key: &'a str, of: impl egui::AsIdSalt, label: &'a str) -> Self {
        Self {
            key,
            id: Id::unique("risky").with((key, of)),
            label,
            question: None,
            armed: None,
            style: None,
            look: None,
            font: None,
            size: None,
            pressed: false,
        }
    }

    /// Else "Confirm <label>?".
    pub fn question(mut self, q: &'a str) -> Self {
        self.question = Some(q).filter(|q| !q.is_empty());
        self
    }

    /// Whether the vehicle it acts on is armed; not said: any vehicle on the link.
    pub fn armed(mut self, armed: bool) -> Self {
        self.armed = Some(armed);
        self
    }

    /// Asks like this, whatever was chosen.
    pub fn style(mut self, s: Style) -> Self {
        self.style = Some(s);
        self
    }

    pub fn look(mut self, l: Look) -> Self {
        self.look = Some(l);
        self
    }

    pub fn font(mut self, f: FontId) -> Self {
        self.font = Some(f);
        self
    }

    /// Else wide enough for its label and its question.
    pub fn size(mut self, size: Vec2) -> Self {
        self.size = Some(size);
        self
    }

    /// As a click on it: a key of the window it is in.
    pub fn pressed(mut self, yes: bool) -> Self {
        self.pressed = yes;
        self
    }

    /// Whether it was confirmed just now.
    pub fn ui(self, ui: &mut Ui, hint: &str) -> bool {
        let style = self.style.unwrap_or_else(|| styles::of(self.key));
        let armed = self.armed.unwrap_or_else(|| styles::any_armed(ui.ctx()));
        let look = self.look.unwrap_or_else(|| Look::plain(theme::of(ui.ctx())));
        let size = TextStyle::Button.resolve(ui.style()).size;
        let usual;
        Ask {
            id: self.id,
            label: self.label,
            question: match self.question {
                Some(q) => q,
                None => {
                    usual = tr!("Confirm {labelText}?", labelText = self.label);
                    &usual
                }
            },
            mode: if style.only_armed && !armed { Mode::None } else { style.mode },
            hold: Duration::from_millis(style.hold_ms.into()),
            off: !style.allow_armed && armed,
            item: false,
            look,
            font: self
                .font
                .unwrap_or_else(|| if look.strong { theme::semibold(size) } else { FontId::proportional(size) }),
            size: self.size,
            pressed: self.pressed,
        }
        .ui(ui, hint)
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum How {
    /// Click, then click again.
    Twice,
    /// Click, then press and hold this long.
    Hold(Duration),
    /// In a dialog.
    Dialog,
    /// As chosen on SETTINGS > Confirmations for this entry of [`styles::CONFIRMABLE`].
    As(&'static str),
}

/// A button with a color and size of its own. New ones: [`Risky`].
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

impl Confirm<'_> {
    /// It shows its question in place of its label.
    pub fn is_asking(ctx: &egui::Context, id: Id) -> bool {
        let s: State = ctx.data(|d| d.get_temp(id)).unwrap_or_default();
        s.asked.is_some() && ctx.cumulative_frame_nr() <= s.seen + 1
    }

    /// Whether it was confirmed just now.
    pub fn ui(self, ui: &mut Ui, hint: &str) -> bool {
        self.show(ui, None, hint)
    }

    /// As an entry of a menu: its label at the left, as light as the others', in the color given.
    pub fn menu_item(self, ui: &mut Ui, text: Color32, hint: &str) -> bool {
        self.show(ui, Some(text), hint)
    }

    fn show(self, ui: &mut Ui, item: Option<Color32>, hint: &str) -> bool {
        let style = match self.how {
            How::Twice => styles::TWICE,
            How::Hold(d) => Style {
                mode: Mode::Hold,
                hold_ms: d.as_millis() as u32,
                ..styles::TWICE
            },
            How::Dialog => Style {
                mode: Mode::Dialog,
                ..styles::TWICE
            },
            How::As(key) => styles::of(key),
        };
        let armed = styles::any_armed(ui.ctx());
        let look = Look {
            fill: self.fill,
            border: self.border,
            text: item.unwrap_or(ui.visuals().text_color()),
            ..Look::plain(theme::of(ui.ctx()))
        };
        Ask {
            id: self.id,
            label: self.label,
            question: self.question,
            mode: if style.only_armed && !armed { Mode::None } else { style.mode },
            hold: Duration::from_millis(style.hold_ms.into()),
            off: !style.allow_armed && armed,
            look,
            font: match (item, TextStyle::Button.resolve(ui.style())) {
                (Some(_), font) => font,
                (None, font) => theme::bold(font.size),
            },
            item: item.is_some(),
            size: Some(self.size),
            pressed: false,
        }
        .ui(ui, hint)
    }
}

struct Ask<'a> {
    id: Id,
    label: &'a str,
    question: &'a str,
    mode: Mode,
    hold: Duration,
    /// Not allowed now: the vehicle is armed.
    off: bool,
    look: Look,
    font: FontId,
    /// An entry of a menu.
    item: bool,
    size: Option<Vec2>,
    pressed: bool,
}

#[derive(Clone, Copy, Default)]
struct State {
    asked: Option<Instant>,
    held: Option<Instant>,
    /// It ran by being held: the end of that press is not a click.
    spent: bool,
    /// The frame it was last drawn in.
    seen: u64,
}

impl Ask<'_> {
    fn ui(self, ui: &mut Ui, hint: &str) -> bool {
        let now = Instant::now();
        let frame = ui.ctx().cumulative_frame_nr();
        let mut s: State = ui.data(|d| d.get_temp(self.id)).unwrap_or_default();
        let wait = if self.mode == Mode::Hold { ASK_HOLD } else { ASK };
        let timed = matches!(self.mode, Mode::Double | Mode::Hold);
        let late = timed && s.held.is_none() && s.asked.is_some_and(|a| now - a >= wait);
        // Away for a while (another tab, another vehicle): it starts over.
        if late || self.off || !ui.is_enabled() || self.mode == Mode::None || frame > s.seen + 1 {
            s = State::default();
        }
        s.seen = frame;
        let asking = timed && s.asked.is_some();

        let t = theme::of(ui.ctx());
        let secs = (self.hold.as_secs_f32() * 10.0).round() / 10.0;
        let hold_text = tr!("Hold {holdSecs} s", holdSecs = secs);
        let prompt = if self.mode == Mode::Hold { &hold_text } else { self.question };
        let width = |text: &str, font: &FontId| ui.painter().layout_no_wrap(text.into(), font.clone(), t.text).size().x;
        let bold = theme::bold(self.font.size);
        let edge = 2.0 * ui.spacing().button_padding.x + 2.0;
        let size = self.size.unwrap_or_else(|| {
            let asked = if timed { width(prompt, &bold) } else { 0.0 };
            vec2(width(self.label, &self.font).max(asked).ceil() + edge, ui.spacing().interact_size.y)
        });
        // Smaller rather than cut off: what it does, and what it asks, must be read.
        let (shown, font) = if asking { (prompt, bold) } else { (self.label, self.font.clone()) };
        let font = draw::no_wider(ui, shown, font, size.x - edge);
        let hold_hint = tr!("Press and hold for {holdSecs} s (letting go cancels)", holdSecs = secs);
        let hint = if asking && self.mode == Mode::Hold { &hold_hint } else { hint };
        let r = ui
            .push_id(self.id, |ui| {
                if self.off {
                    ui.disable();
                }
                let look = if asking { Look::asking(t) } else { self.look };
                look.apply(ui);
                let button = egui::Button::new(RichText::new(shown).font(font)).truncate();
                // Text at the right end, even none, puts the label at the left.
                let button = if self.item { button.right_text("") } else { button };
                let r = ui.add_sized(size, button);
                look.draw_ring(ui, r.rect);
                let r = if hint.is_empty() { r } else { r.on_hover_text(hint) };
                r.on_disabled_hover_text(if self.off {
                    tr!("Works only while the vehicle is disarmed (SETTINGS › Confirmations)")
                } else {
                    hint
                })
            })
            .inner;
        // A key held down is one press, not many.
        let repeated = ui.input(|i| i.events.iter().any(|e| matches!(e, Event::Key { repeat: true, .. })));
        let clicked = (r.clicked() || self.pressed && r.enabled()) && !s.spent && !repeated;
        s.spent &= ui.input(|i| i.pointer.any_down());

        let mut fire = false;
        match self.mode {
            Mode::None => fire = clicked,
            Mode::Double => {
                if clicked {
                    fire = s.asked.is_some();
                    s.asked = Some(now);
                }
            }
            Mode::Hold => {
                // egui's own "down on it" ends after 0.8 s, when it can be no click any more: that
                // only starts a hold, letting go ends it.
                let down = ui.input(|i| i.pointer.primary_down() && i.pointer.has_pointer());
                if s.asked.is_some() && down && (s.held.is_some() || r.is_pointer_button_down_on()) {
                    let since = *s.held.get_or_insert(now);
                    let done = (now - since).as_secs_f32() / self.hold.as_secs_f32().max(0.001);
                    let bar = r.rect.with_max_x(r.rect.left() + r.rect.width() * done.min(1.0));
                    ui.painter().rect_filled(bar, 3.0, Color32::from_white_alpha(97));
                    fire = done >= 1.0;
                    ui.ctx().request_repaint();
                } else if clicked || s.held.is_some() {
                    // Let go too early: it asks on.
                    (s.asked, s.held) = (Some(now), None);
                }
            }
            Mode::Dialog => {
                if clicked && s.asked.is_none() {
                    s.asked = Some(now);
                }
                if let Some(asked) = s.asked {
                    match self.window(ui.ctx(), t, now - asked) {
                        Some(true) => fire = true,
                        Some(false) => s.asked = None,
                        None => {}
                    }
                }
            }
        }
        if fire {
            s = State {
                spent: self.mode == Mode::Hold,
                seen: frame,
                ..State::default()
            };
        }
        if let Some(a) = s.asked.filter(|_| timed) {
            ui.ctx().request_repaint_after(wait.saturating_sub(now - a));
        }
        ui.data_mut(|d| d.insert_temp(self.id, s));
        fire
    }

    /// Confirm or Cancel; None: not answered yet.
    fn window(&self, ctx: &egui::Context, t: theme::Theme, open: Duration) -> Option<bool> {
        let settled = open > SETTLE;
        if !settled {
            ctx.request_repaint_after(SETTLE.saturating_sub(open) + Duration::from_millis(10));
        }
        let boxed = egui::Frame::popup(&ctx.global_style()).inner_margin(egui::Margin::symmetric(18, 16));
        let answer = egui::Modal::new(self.id.with("window")).frame(boxed).show(ctx, |ui| {
            ui.set_width(280.0);
            ui.label(RichText::new(self.question).font(theme::bold(15.0)));
            ui.add_space(10.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let cancel = ui.button(tr!("Cancel"));
                // Enter and Space cancel, unless the user moves on.
                if !settled && ctx.memory(|m| m.focused()) != Some(cancel.id) {
                    cancel.request_focus();
                }
                let yes = theme::colored(tr!("Confirm"), t.danger_dim, t.danger);
                (ui.add_enabled(settled, yes).clicked(), cancel.clicked())
            })
            .inner
        });
        let (yes, no) = answer.inner;
        // Unsettled, a click beside it is the second one of a double click on the button.
        if yes {
            Some(true)
        } else {
            (no || settled && answer.should_close()).then_some(false)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Modifiers, PointerButton, RawInput, pos2};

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

    impl Finger {
        /// One frame of a [`Risky`] in this style, pressing or letting go.
        fn risky(&mut self, style: Style, armed: bool, down: Option<bool>) -> bool {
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
                let b = Risky::new("reboot", 1, "Reboot").style(style).armed(armed).size(egui::vec2(200.0, 60.0));
                fired |= b.ui(ui, "");
            });
            out.textures_delta.clear();
            fired
        }

        fn press(&mut self, style: Style, armed: bool) -> bool {
            self.risky(style, armed, None) | self.risky(style, armed, Some(true)) | self.risky(style, armed, Some(false))
        }
    }

    #[test]
    fn only_while_disarmed() {
        let mut f = finger();
        let s = Style {
            allow_armed: false,
            ..styles::TWICE
        };
        assert!(!f.press(s, false));
        assert!(!f.press(s, true), "armed since the first click");
        assert!(!f.press(s, false), "and that click counts no more");
        assert!(f.press(s, false));
        let once = Style { mode: Mode::None, ..s };
        assert!(!f.press(once, true));
        assert!(f.press(once, false));
    }

    #[test]
    fn asks_only_while_armed() {
        let mut f = finger();
        let s = Style {
            only_armed: true,
            ..styles::TWICE
        };
        assert!(f.press(s, false));
        assert!(!f.press(s, true));
        assert!(f.press(s, true));
    }

    #[test]
    fn letting_go_after_a_hold_is_no_click() {
        let mut f = finger();
        let s = Style {
            mode: Mode::Hold,
            hold_ms: 40,
            ..styles::TWICE
        };
        assert!(!f.press(s, true));
        assert!(!f.risky(s, true, Some(true)));
        std::thread::sleep(Duration::from_millis(50));
        assert!(f.risky(s, true, None));
        assert!(!f.risky(s, true, Some(false)));
        assert!(!f.risky(s, true, Some(true)), "not asked: holding does nothing");
        std::thread::sleep(Duration::from_millis(50));
        assert!(!f.risky(s, true, None));
    }

    /// egui takes a press this long for no click: it counts all the same.
    #[test]
    fn a_hold_longer_than_a_click_runs() {
        let mut f = finger();
        let s = Style {
            mode: Mode::Hold,
            hold_ms: 60,
            ..styles::TWICE
        };
        assert!(!f.press(s, true));
        assert!(!f.risky(s, true, Some(true)));
        f.time += 2.0;
        assert!(!f.risky(s, true, None));
        assert!(!f.risky(s, true, None));
        std::thread::sleep(Duration::from_millis(70));
        assert!(f.risky(s, true, None));
        assert!(!f.risky(s, true, Some(false)));
        // Let go too early, and held again.
        assert!(!f.press(s, true));
        assert!(!f.risky(s, true, Some(true)));
        f.time += 2.0;
        assert!(!f.risky(s, true, None));
        assert!(!f.risky(s, true, Some(false)));
        std::thread::sleep(Duration::from_millis(70));
        assert!(!f.risky(s, true, None));
    }

    #[test]
    fn out_of_sight_it_stops_asking() {
        let mut f = finger();
        assert!(!f.press(styles::TWICE, true));
        f.click(How::Twice, "something else");
        assert!(!f.press(styles::TWICE, true));
    }

    #[test]
    fn a_window_is_not_answered_by_the_same_click() {
        let mut f = finger();
        let s = Style {
            mode: Mode::Dialog,
            ..styles::TWICE
        };
        assert!(!f.press(s, true));
        for _ in 0..3 {
            assert!(!f.press(s, true));
        }
    }
}
