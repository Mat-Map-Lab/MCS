//! What is asked before MCS closes, whichever way the window was told to (its X, Alt+F4, the
//! taskbar): once, in one window, for a vehicle armed on the link and for changes that would be
//! lost. Closing it a second time closes, so nobody is kept in. Windows shutting down doesn't ask
//! the window (winit answers WM_QUERYENDSESSION as Windows does by itself), so nothing waits for it.

use std::time::{Duration, Instant};

use eframe::egui::{self, RichText, ViewportCommand};
use mcs_ui::confirm_styles::{self as styles, CLOSE_ARMED, Mode};
use mcs_ui::tr;
use mcs_vehicle::hub::Hub;

use crate::theme;

/// Before a click in the window counts: not the second one of a double click on the X.
const SETTLE: Duration = Duration::from_millis(400);
/// From here on closing again means it: not a double click, nor Alt+F4 held a little long.
const AGAIN: Duration = Duration::from_millis(1000);

/// What closing would do.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Loses {
    /// The link to a vehicle that is armed.
    pub armed: bool,
    /// Changes to the mission that aren't kept for the next start.
    pub mission: bool,
}

impl Loses {
    /// Asked of the link itself: what the window last heard is old while it is minimized.
    pub fn now(hub: &Hub, mission: bool) -> Self {
        let link = hub.link_status();
        // A log's vehicle isn't real.
        let real = link.connected && !link.playback && styles::of(CLOSE_ARMED).mode != Mode::None;
        Self {
            armed: real && hub.snapshot().vehicles.iter().any(|v| v.armed),
            mission,
        }
    }
}

#[derive(Default)]
pub struct Closing {
    asked: Option<(Instant, Loses)>,
    answered: bool,
}

impl Closing {
    /// `answered`: it never asks (a benchmark, a picture).
    pub fn new(answered: bool) -> Self {
        Self { asked: None, answered }
    }

    /// Each frame, also of a window that isn't drawn (minimized). `loses` is only called when the
    /// window was told to close.
    pub fn watch(&mut self, ctx: &egui::Context, loses: impl FnOnce() -> Loses) {
        if self.answered || !ctx.input(|i| i.viewport().close_requested()) {
            return;
        }
        if let Some((since, _)) = self.asked {
            if since.elapsed() >= AGAIN {
                self.answered = true;
                return;
            }
        } else {
            let loses = loses();
            if loses == Loses::default() {
                return;
            }
            self.asked = Some((Instant::now(), loses));
        }
        ctx.send_viewport_cmd(ViewportCommand::CancelClose);
        // Told from the taskbar: the question must be seen.
        if ctx.input(|i| i.viewport().minimized == Some(true)) {
            ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
        }
        ctx.send_viewport_cmd(ViewportCommand::Focus);
        ctx.request_repaint();
    }

    /// The question, while it is asked. `x`: where the window's own X is.
    pub fn ui(&mut self, ctx: &egui::Context, x: egui::Rect) {
        let Some((since, loses)) = self.asked else { return };
        let open = since.elapsed();
        let settled = open > SETTLE;
        if !settled {
            ctx.request_repaint_after(SETTLE.saturating_sub(open) + Duration::from_millis(10));
        }
        let t = theme::of(ctx);
        let boxed = egui::Frame::popup(&ctx.global_style()).inner_margin(egui::Margin::symmetric(18, 16));
        let r = egui::Modal::new(egui::Id::unique("close")).frame(boxed).show(ctx, |ui| {
            ui.set_width(330.0);
            ui.label(RichText::new(tr!("Close MCS?")).font(theme::bold(15.0)));
            if loses.armed {
                ui.label(
                    RichText::new(tr!(
                        "⚠ A vehicle is ARMED. MCS closes the link to it: no telemetry, no commands and no joystick from here."
                    ))
                    .color(t.warn),
                );
            }
            if loses.mission {
                ui.label(tr!("The mission has unsaved changes."));
            }
            ui.add_space(10.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let cancel = ui.button(tr!("Cancel"));
                // Enter and Space cancel, unless the user moves on.
                if !settled && ctx.memory(|m| m.focused()) != Some(cancel.id) {
                    cancel.request_focus();
                }
                let text = if loses.mission { tr!("Close without saving") } else { tr!("Close MCS") };
                let yes = theme::colored(text, t.danger_dim, t.danger);
                (ui.add_enabled(settled, yes).clicked(), cancel.clicked())
            })
            .inner
        });
        let (yes, no) = r.inner;
        // The window lies over the X too: a click there is not one beside the question.
        let on_x = ctx.input(|i| i.pointer.primary_clicked() && i.pointer.interact_pos().is_some_and(|p| x.contains(p)));
        if yes || on_x && open >= AGAIN {
            self.asked = None;
            self.answered = true;
            ctx.send_viewport_cmd(ViewportCommand::Close);
        } else if no || settled && !on_x && r.should_close() {
            self.asked = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Key, Modifiers, PointerButton, Pos2, RawInput, ViewportEvent, pos2};

    const X: egui::Rect = egui::Rect {
        min: pos2(754.0, 0.0),
        max: pos2(800.0, 32.0),
    };
    const ARMED: Loses = Loses { armed: true, mission: false };

    struct Window {
        ctx: egui::Context,
        closing: Closing,
        loses: Loses,
        texts: Vec<(String, Pos2)>,
    }

    #[derive(PartialEq, Debug)]
    enum After {
        Closes,
        Stays,
        Nothing,
    }

    impl Window {
        fn new(loses: Loses) -> Self {
            let ctx = egui::Context::default();
            theme::set_fonts(&ctx);
            Self {
                ctx,
                closing: Closing::default(),
                loses,
                texts: Vec::new(),
            }
        }

        fn frame(&mut self, told: bool, events: Vec<Event>) -> After {
            let mut input = RawInput {
                screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, egui::vec2(800.0, 600.0))),
                events,
                ..Default::default()
            };
            let v = input.viewports.entry(egui::ViewportId::ROOT).or_default();
            v.events.extend(told.then_some(ViewportEvent::Close));
            let mut out = self.ctx.run_ui(input, |ui| {
                self.closing.watch(ui.ctx(), || self.loses);
                self.closing.ui(ui.ctx(), X);
            });
            out.textures_delta.clear();
            self.texts.clear();
            for s in &out.shapes {
                if let egui::Shape::Text(t) = &s.shape {
                    self.texts.push((t.galley.text().into(), t.visual_bounding_rect().center()));
                }
            }
            let commands = &out.viewport_output[&egui::ViewportId::ROOT].commands;
            let canceled = commands.contains(&ViewportCommand::CancelClose);
            match (told, canceled) {
                (true, true) => After::Stays,
                (true, false) => After::Closes,
                _ if commands.contains(&ViewportCommand::Close) => After::Closes,
                _ => After::Nothing,
            }
        }

        fn click(&mut self, at: Pos2) -> After {
            self.click_with(PointerButton::Primary, at)
        }

        fn click_with(&mut self, button: PointerButton, at: Pos2) -> After {
            let button = |pressed| Event::PointerButton {
                pos: at,
                button,
                pressed,
                modifiers: Modifiers::NONE,
            };
            self.frame(false, vec![Event::PointerMoved(at)]);
            self.frame(false, vec![button(true)]);
            self.frame(false, vec![button(false)])
        }

        fn press(&mut self, text: &str) -> After {
            self.frame(false, vec![]);
            let at = self
                .texts
                .iter()
                .find(|t| t.0 == text)
                .unwrap_or_else(|| panic!("no {text}: {:?}", self.texts))
                .1;
            self.click(at)
        }

        fn asks(&mut self) -> bool {
            self.frame(false, vec![]);
            self.texts.iter().any(|t| t.0 == "Close MCS?")
        }
    }

    fn settle() {
        std::thread::sleep(SETTLE + Duration::from_millis(20));
    }

    #[test]
    fn nothing_to_lose_never_asks() {
        assert_eq!(Window::new(Loses::default()).frame(true, vec![]), After::Closes);
        let mut w = Window::new(ARMED);
        w.closing = Closing::new(true);
        assert_eq!(w.frame(true, vec![]), After::Closes, "a picture is taken and it closes");
    }

    #[test]
    fn it_closes_only_when_told_so() {
        let mut w = Window::new(ARMED);
        assert_eq!(w.frame(true, vec![]), After::Stays);
        assert!(w.asks());
        assert_eq!(w.click(X.center()), After::Nothing, "the second click of a double click");
        assert_eq!(w.press("Close MCS"), After::Nothing, "too soon to have been read");
        settle();
        w.press("Cancel");
        assert!(!w.asks());
        assert_eq!(w.frame(true, vec![]), After::Stays, "asked anew each time");
        settle();
        assert_eq!(w.press("Close MCS"), After::Closes);
        assert_eq!(w.frame(true, vec![]), After::Closes);
    }

    #[test]
    fn a_second_close_closes() {
        let mut w = Window::new(ARMED);
        w.frame(true, vec![]);
        assert_eq!(w.frame(true, vec![]), After::Stays, "Alt+F4 held");
        std::thread::sleep(AGAIN);
        assert_eq!(w.frame(true, vec![]), After::Closes);
        let mut w = Window::new(ARMED);
        w.frame(true, vec![]);
        std::thread::sleep(AGAIN);
        assert_eq!(w.click_with(PointerButton::Secondary, X.center()), After::Nothing);
        assert_eq!(w.click_with(PointerButton::Middle, X.center()), After::Nothing);
        assert_eq!(w.click(X.center()), After::Closes, "the X, under the question");
    }

    #[test]
    fn both_are_asked_in_one_window() {
        let mut w = Window::new(Loses { armed: true, mission: true });
        w.frame(true, vec![]);
        assert!(w.asks());
        assert!(w.texts.iter().any(|t| t.0.contains("ARMED")) && w.texts.iter().any(|t| t.0 == "The mission has unsaved changes."));
        settle();
        let escape = Event::Key {
            key: Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        w.frame(false, vec![escape]);
        assert!(!w.asks(), "Esc stays");
        w.frame(true, vec![]);
        settle();
        assert_eq!(w.press("Close without saving"), After::Closes);
    }

    /// Minimized, no part of the window is drawn: the question brings it back.
    #[test]
    fn a_minimized_window_comes_back_to_ask() {
        let ctx = egui::Context::default();
        let mut input = RawInput::default();
        let v = input.viewports.entry(egui::ViewportId::ROOT).or_default();
        (v.minimized, v.events) = (Some(true), vec![ViewportEvent::Close]);
        let mut closing = Closing::default();
        let out = ctx.run_logic(&input, |ctx| closing.watch(ctx, || ARMED));
        let sent = &out.viewport_commands[&egui::ViewportId::ROOT];
        for c in [ViewportCommand::CancelClose, ViewportCommand::Minimized(false), ViewportCommand::Focus] {
            assert!(sent.contains(&c), "{c:?}");
        }
    }
}
