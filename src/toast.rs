//! Toasts (src/shell/toast.ts): what came of something the user just did, over the bottom of the
//! window. They move nothing in the layout and go away by themselves.
//!
//! `toast::info(ctx, "Saved")`, `toast::warn(..)`, `toast::bad(..)`: from any thread.

use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, Context, Id};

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

/// What is said now (tests).
pub fn texts(ctx: &Context) -> Vec<String> {
    let all: Vec<Toast> = ctx.data(|d| d.get_temp(id())).unwrap_or_default();
    all.into_iter().map(|t| t.text).collect()
}

/// Draw them (the app, last). Pointing at one keeps it, a click closes it.
pub fn ui(ctx: &Context) {
    let mut all: Vec<Toast> = ctx.data(|d| d.get_temp(id())).unwrap_or_default();
    if all.is_empty() {
        return;
    }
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
                    let r = r.response.interact(egui::Sense::click()).on_hover_text("Click to close");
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
        // Said meanwhile by another thread.
        let kept: &mut Vec<Toast> = d.get_temp_mut_or_default(id());
        let new: Vec<_> = kept.iter().filter(|k| k.until > now + stays(k.severity)).cloned().collect();
        *kept = all;
        kept.extend(new);
    });
}
