//! Toasts (src/shell/toast.ts): what came of something the user just did, over the bottom of the
//! window. They move nothing in the layout and go away by themselves.
//!
//! `toast::info(ctx, "Saved")`, `toast::warn(..)`, `toast::bad(..)`: from any thread.

use crate::tr;
use std::time::{Duration, Instant};

use egui::{Color32, Context, Id, ViewportId};

use crate::theme;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Severity {
    Info,
    Warn,
    Bad,
}

/// At most this many at once; the oldest goes first.
const MOST: usize = 4;

#[derive(Clone)]
struct Toast {
    severity: Severity,
    text: String,
    until: Instant,
}

impl Toast {
    fn is(&self, other: &Self) -> bool {
        self.severity == other.severity && self.text == other.text
    }
}

fn stays(s: Severity) -> Duration {
    Duration::from_secs(match s {
        Severity::Info => 4,
        Severity::Warn => 6,
        Severity::Bad => 8,
    })
}

fn id() -> Id {
    Id::unique("toasts")
}

/// The same text shown again restarts its time.
pub fn say(ctx: &Context, severity: Severity, text: impl Into<String>) {
    show(ctx, severity, text, stays(severity));
}

/// For a time of its own.
pub fn show(ctx: &Context, severity: Severity, text: impl Into<String>, stay: Duration) {
    let text = text.into();
    let until = Instant::now() + stay;
    ctx.data_mut(|d| {
        let all: &mut Vec<Toast> = d.get_temp_mut_or_default(id());
        if let Some(t) = all.iter_mut().find(|t| t.text == text && t.severity == severity) {
            t.until = until;
        } else {
            all.push(Toast { severity, text, until });
            let over = all.len().saturating_sub(MOST);
            all.drain(..over);
        }
    });
    ctx.request_repaint();
}

pub fn info(ctx: &Context, text: impl Into<String>) {
    say(ctx, Severity::Info, text);
}

pub fn warn(ctx: &Context, text: impl Into<String>) {
    say(ctx, Severity::Warn, text);
}

pub fn bad(ctx: &Context, text: impl Into<String>) {
    say(ctx, Severity::Bad, text);
}

pub fn clear(ctx: &Context) {
    ctx.data_mut(|d| d.remove_temp::<Vec<Toast>>(id()));
}

/// What `from` still says, said in `to` (a window opened in its place).
pub(crate) fn carry_over(from: &Context, to: &Context) {
    let old: Vec<Toast> = from.data(|d| d.get_temp(id())).unwrap_or_default();
    let now = Instant::now();
    for t in old.into_iter().filter(|t| t.until > now) {
        show(to, t.severity, t.text, t.until - now);
    }
}

/// What is said now (tests).
pub fn texts(ctx: &Context) -> Vec<String> {
    let all: Vec<Toast> = ctx.data(|d| d.get_temp(id())).unwrap_or_default();
    all.into_iter().map(|t| t.text).collect()
}

/// The window the user works in, or worked in last: the one with the focus.
fn window(ctx: &Context) -> ViewportId {
    let id = Id::unique("toasts window");
    let (here, focused, there) = ctx.input(|i| {
        let there: Vec<ViewportId> = i.raw.viewports.keys().copied().collect();
        (i.raw.viewport_id, i.viewport().focused == Some(true), there)
    });
    if focused {
        ctx.data_mut(|d| d.insert_temp(id, here));
        return here;
    }
    // One closed since hands back to the main window.
    let last = ctx.data(|d| d.get_temp(id)).filter(|w| there.contains(w));
    last.unwrap_or(ViewportId::ROOT)
}

/// Draw them (each window, last), in the window the user works in. Pointing at one keeps it, a click
/// closes it.
pub fn ui(ctx: &Context) {
    if window(ctx) != ctx.viewport_id() {
        return;
    }
    let mut all: Vec<Toast> = ctx.data(|d| d.get_temp(id())).unwrap_or_default();
    if all.is_empty() {
        return;
    }
    let before = all.clone();
    let t = theme::of(ctx);
    let now = Instant::now();
    egui::Area::new(id())
        .order(egui::Order::Tooltip)
        .anchor(egui::Align2::CENTER_BOTTOM, [0.0, -30.0])
        .show(ctx, |ui| {
            ui.vertical_centered(|ui| {
                ui.spacing_mut().item_spacing.y = 6.0;
                all.retain_mut(|toast| {
                    let (fill, border) = match toast.severity {
                        Severity::Info => (Color32::from_rgb(0x1f, 0x3a, 0x52), Color32::from_rgb(0x4a, 0x90, 0xd0)),
                        Severity::Warn => (Color32::from_rgb(0x4f, 0x42, 0x16), t.warn),
                        Severity::Bad => (Color32::from_rgb(0x5a, 0x1d, 0x1d), t.danger),
                    };
                    let frame = egui::Frame::new().fill(fill).stroke(egui::Stroke::new(1.0, border)).corner_radius(4.0);
                    let r = frame.inner_margin(egui::Margin::symmetric(14, 8)).show(ui, |ui| {
                        ui.set_max_width(700.0);
                        let text = egui::RichText::new(&toast.text).color(Color32::WHITE);
                        ui.add(egui::Label::new(text).selectable(false));
                    });
                    let r = r.response.interact(egui::Sense::click()).on_hover_text(tr!("Click to close"));
                    if r.hovered() {
                        toast.until = toast.until.max(now + stays(toast.severity));
                    }
                    toast.until > now && !r.clicked()
                });
            });
        });
    if let Some(next) = all.iter().map(|t| t.until).min() {
        ctx.request_repaint_after(next - now);
    }
    ctx.data_mut(|d| {
        let kept: &mut Vec<Toast> = d.get_temp_mut_or_default(id());
        let new = said_meanwhile(&before, kept);
        all.retain(|t| !new.iter().any(|n| n.is(t)));
        *kept = all;
        kept.extend(new);
    });
}

/// What another thread said, or said again, while `before` was drawn.
fn said_meanwhile(before: &[Toast], now: &[Toast]) -> Vec<Toast> {
    let drawn = |n: &Toast| before.iter().any(|b| b.is(n) && b.until == n.until);
    now.iter().filter(|n| !drawn(n)).cloned().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One told to stay longer than its kind does was added again by every frame.
    #[test]
    fn a_long_one_is_shown_once() {
        let ctx = Context::default();
        show(&ctx, Severity::Info, "long", Duration::from_secs(8));
        for _ in 0..5 {
            ctx.run_ui(egui::RawInput::default(), |c| ui(c.ctx())).textures_delta.clear();
            assert_eq!(texts(&ctx), ["long"]);
        }
    }

    #[test]
    fn what_is_said_while_drawing_is_kept() {
        let until = Instant::now();
        let toast = |text: &str, secs| Toast {
            severity: Severity::Info,
            text: text.into(),
            until: until + Duration::from_secs(secs),
        };
        let before = [toast("old", 1), toast("again", 1)];
        let now = [toast("old", 1), toast("again", 4), toast("new", 2)];
        let new: Vec<_> = said_meanwhile(&before, &now).into_iter().map(|t| t.text).collect();
        assert_eq!(new, ["again", "new"]);
    }

    /// The window each frame says it is shown in, as frames of the main one (0) and a panel's (1).
    #[test]
    fn shows_in_the_window_the_user_works_in() {
        let ctx = Context::default();
        let panel = ViewportId::from_hash_of("panel");
        let frame = |here: ViewportId, focused: Option<ViewportId>, open: &[ViewportId]| {
            let mut input = egui::RawInput {
                viewport_id: here,
                ..Default::default()
            };
            input.viewports = open
                .iter()
                .map(|id| {
                    let info = egui::ViewportInfo {
                        focused: Some(focused == Some(*id)),
                        ..Default::default()
                    };
                    (*id, info)
                })
                .collect();
            let mut shown = ViewportId::ROOT;
            ctx.run_ui(input, |ui| shown = window(ui.ctx())).textures_delta.clear();
            shown
        };
        let (main, both) = (ViewportId::ROOT, [ViewportId::ROOT, panel]);
        assert_eq!(frame(main, None, &both), main, "before any has the focus");
        assert_eq!(frame(panel, Some(panel), &both), panel);
        assert_eq!(frame(main, Some(panel), &both), panel);
        assert_eq!(frame(main, None, &both), panel, "another program has the focus: the last one");
        assert_eq!(frame(main, None, &[main]), main, "it was closed");
    }
}
