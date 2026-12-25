//! What the VEHICLE pages that act on hardware share (src/vehicle/setupKit.tsx): what they are
//! handed, work off the UI thread, commands with their answer, and the look of their parts.

use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::Instant;

use eframe::egui::{self, Color32, Context, Id, Margin, RichText, Stroke, Ui, vec2};
use mcs_vehicle::hub::Snapshot;
use mcs_vehicle::modes::Firmware;
use mcs_vehicle::vehicle::VehicleState;

use crate::actions::Commands;
use crate::confirm::{Confirm, How};
use crate::messages::Messages;
use crate::params;
use crate::setup_screen;
use crate::theme::{self, Theme};

/// The autopilot's parameters, as these pages use them.
pub trait Params {
    /// Read, on this connection, from the connected vehicle's autopilot: they can be written.
    fn editable(&self) -> bool;
    /// All of them as read, by name; empty: not read.
    fn all(&self) -> Vec<(String, f64)>;
    /// Which reading of them this is.
    fn generation(&self) -> u64 {
        0
    }
}

/// The store's, as known this frame.
impl Params for params::View {
    fn editable(&self) -> bool {
        self.editable()
    }

    fn all(&self) -> Vec<(String, f64)> {
        self.list.params.iter().map(|p| (p.name.clone(), p.value)).collect()
    }

    fn generation(&self) -> u64 {
        self.list.generation
    }
}

/// No parameters read.
pub struct NoParams;

impl Params for NoParams {
    fn editable(&self) -> bool {
        false
    }

    fn all(&self) -> Vec<(String, f64)> {
        Vec::new()
    }
}

/// What a page is handed each frame.
#[derive(Clone, Copy)]
pub struct Cx<'a> {
    /// The vehicle shown; it may have gone quiet ([`Cx::live`]).
    pub vehicle: Option<&'a VehicleState>,
    pub snapshot: Option<&'a Snapshot>,
    pub commands: &'a Commands,
    pub messages: &'a Messages,
    pub params: &'a dyn Params,
}

impl<'a> Cx<'a> {
    pub fn of(cx: &'a setup_screen::Cx<'a>) -> Self {
        Self {
            vehicle: cx.vehicle,
            snapshot: cx.snapshot,
            commands: cx.commands,
            messages: cx.messages,
            params: cx.p,
        }
    }

    /// The vehicle, while its heartbeats arrive.
    pub fn live(&self) -> Option<&'a VehicleState> {
        self.vehicle.filter(|v| v.connected)
    }

    pub fn px4(&self) -> bool {
        self.live().is_some_and(|v| v.firmware == Firmware::Px4)
    }

    /// The link the vehicle was heard on.
    pub fn link(&self) -> Option<u64> {
        self.snapshot.map(|s| s.link)
    }
}

/// The vehicle, while its heartbeats arrive.
pub fn live<'a>(cx: &setup_screen::Cx<'a>) -> Option<&'a VehicleState> {
    cx.vehicle.filter(|v| v.connected)
}

/// Work on a thread of its own, whose result a page takes when it is there.
pub struct Job<T>(Option<Receiver<Result<T, String>>>);

impl<T> Default for Job<T> {
    fn default() -> Self {
        Self(None)
    }
}

impl<T: Send + 'static> Job<T> {
    pub fn busy(&self) -> bool {
        self.0.is_some()
    }

    /// Replaces work still running: its result is never seen.
    pub fn start(&mut self, ctx: &Context, name: &str, work: impl FnOnce() -> Result<T, String> + Send + 'static) {
        let (tx, rx) = channel();
        let (ctx, failed) = (ctx.clone(), tx.clone());
        let spawned = std::thread::Builder::new().name(name.into()).spawn(move || {
            let _ = tx.send(work());
            // Gone before the UI looks: a thread that panicked is then told from one at work.
            drop(tx);
            ctx.request_repaint();
        });
        if let Err(e) = spawned {
            let _ = failed.send(Err(e.to_string()));
        }
        self.0 = Some(rx);
    }

    /// The result, once.
    pub fn take(&mut self) -> Option<Result<T, String>> {
        let r = match self.0.as_ref()?.try_recv() {
            Ok(r) => r,
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => Err("it stopped working: see the log".into()),
        };
        self.0 = None;
        Some(r)
    }

    /// Forget work still running.
    pub fn forget(&mut self) {
        self.0 = None;
    }
}

/// The page's row of buttons, a line below it.
pub fn toolbar<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let r = egui::Frame::new().inner_margin(Margin::symmetric(8, 6)).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.horizontal_wrapped(add).inner
    });
    let line = r.response.rect;
    ui.painter().hline(line.x_range(), line.bottom(), Stroke::new(1.0, theme::of(ui.ctx()).border));
    r.inner
}

/// The page below its toolbar: scrolls, sections 10 apart.
pub fn scroll<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let area = egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        let margin = Margin {
            left: 12,
            right: 12,
            top: 8,
            bottom: 16,
        };
        egui::Frame::new().inner_margin(margin).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 6.0;
            add(ui)
        })
    });
    area.inner.inner
}

/// A labeled group of fields; `aside` stands at the right of its title.
pub fn section<R>(ui: &mut Ui, title: &str, aside: impl FnOnce(&mut Ui), add: impl FnOnce(&mut Ui) -> R) -> R {
    let t = theme::of(ui.ctx());
    let frame = egui::Frame::new().fill(t.bg_panel).stroke(Stroke::new(1.0, t.border)).corner_radius(4.0);
    let r = frame
        .inner_margin(Margin {
            left: 12,
            right: 12,
            top: 8,
            bottom: 10,
        })
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new(title).font(theme::bold(13.0)));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), aside);
            });
            add(ui)
        });
    ui.add_space(4.0);
    r.inner
}

pub fn no_aside(_: &mut Ui) {}

pub fn help(ui: &mut Ui, text: &str) {
    ui.scope(|ui| {
        ui.set_max_width(ui.available_width().min(900.0));
        ui.add(egui::Label::new(RichText::new(text).weak()).wrap());
    });
}

/// A box across the page in `color`.
pub fn banner<R>(ui: &mut Ui, color: Color32, add: impl FnOnce(&mut Ui) -> R) -> R {
    let frame = egui::Frame::new().fill(color.gamma_multiply(0.13)).stroke(Stroke::new(1.0, color));
    let r = frame.corner_radius(4.0).inner_margin(Margin::symmetric(10, 6)).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.horizontal_wrapped(add).inner
    });
    r.inner
}

pub fn chip(ui: &mut Ui, text: &str, color: Option<Color32>) -> egui::Response {
    let t = theme::of(ui.ctx());
    let frame = egui::Frame::new().fill(t.bg_raised).stroke(Stroke::new(1.0, color.unwrap_or(t.border)));
    frame
        .corner_radius(10.0)
        .inner_margin(Margin::symmetric(8, 1))
        .show(ui, |ui| ui.label(RichText::new(text).size(12.0).color(color.unwrap_or(t.text))))
        .inner
}

/// A page (or part of one) with nothing to show but why.
pub fn empty(ui: &mut Ui, text: &str) {
    ui.centered_and_justified(|ui| ui.label(RichText::new(text).weak()));
}

#[derive(Clone, Copy, PartialEq)]
pub enum Look {
    Plain,
    Primary,
    Danger,
}

impl Look {
    pub fn colors(self, t: Theme) -> (Color32, Color32) {
        match self {
            Self::Plain => (t.bg_raised, t.border),
            Self::Primary => (t.accent_dim, t.accent),
            Self::Danger => (t.danger_dim, t.danger),
        }
    }
}

/// A button; `why_not`: disabled, and that is its hint.
pub fn button(ui: &mut Ui, text: &str, look: Look, why_not: Option<&str>, hint: &str) -> bool {
    let (fill, border) = look.colors(theme::of(ui.ctx()));
    let b = match look {
        Look::Plain => egui::Button::new(text),
        _ => theme::colored(text, fill, border),
    };
    let r = ui.add_enabled(why_not.is_none(), b);
    let r = match why_not {
        Some(why) if !why.is_empty() => r.on_disabled_hover_text(why),
        None if !hint.is_empty() => r.on_hover_text(hint),
        _ => r,
    };
    r.clicked()
}

/// A risky button that has no row on SETTINGS > Confirmations: click, then click again.
pub fn ask(ui: &mut Ui, id: impl egui::AsIdSalt, label: &str, question: &str, look: Look, why_not: Option<&str>, hint: &str) -> bool {
    ask_at(ui, "", id, label, question, look, why_not, hint).0
}

/// A risky button. `key`: its row on SETTINGS > Confirmations, which says how it asks. It has room
/// for its question from the start. `id`: what it does to what, so that an answer is never for
/// something else than was asked.
#[expect(clippy::too_many_arguments, reason = "as `ask`")]
pub fn ask_as(ui: &mut Ui, key: &'static str, id: impl egui::AsIdSalt, label: &str, question: &str, look: Look, why_not: Option<&str>, hint: &str) -> bool {
    ask_at(ui, key, id, label, question, look, why_not, hint).0
}

/// [`ask_as`], and where the button is.
#[expect(clippy::too_many_arguments, reason = "as `ask`")]
pub fn ask_at(
    ui: &mut Ui,
    key: &'static str,
    id: impl egui::AsIdSalt,
    label: &str,
    question: &str,
    look: Look,
    why_not: Option<&str>,
    hint: &str,
) -> (bool, egui::Rect) {
    let (fill, border) = look.colors(theme::of(ui.ctx()));
    let font = theme::bold(ui.style().text_styles[&egui::TextStyle::Button].size);
    let width = |ui: &Ui, s: &str| ui.painter().layout_no_wrap(s.to_owned(), font.clone(), Color32::WHITE).size().x;
    let w = width(ui, label).max(width(ui, question)).ceil() + 2.0 * ui.spacing().button_padding.x + 2.0;
    let size = vec2(w, ui.spacing().interact_size.y);
    let b = Confirm {
        id: Id::unique("setup confirm").with(id),
        label,
        question,
        how: How::As(key),
        fill,
        border,
        size,
    };
    wrap(ui, w);
    let r = ui.add_enabled_ui(why_not.is_none(), |ui| b.ui(ui, why_not.unwrap_or(hint)));
    (r.inner, r.response.rect)
}

/// In a row that wraps: go to the next line unless this much room is left (egui does it for
/// single widgets only).
pub fn wrap(ui: &mut Ui, width: f32) {
    if ui.layout().main_wrap() && ui.available_size_before_wrap().x < width {
        ui.end_row();
    }
}

/// These pages use the window's whole width, and have some air between their rows.
pub fn wide(ui: &mut Ui) {
    let room = ui.clip_rect().right() - ui.max_rect().left() - 20.0;
    ui.set_max_width(room.max(320.0));
    ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
}

/// A 0 / 1 parameter as a check box, written straight away.
pub fn param_check(ui: &mut Ui, cx: &setup_screen::Cx<'_>, name: &str, hint: &str) {
    let Some(v) = cx.p.value(name) else {
        ui.weak("–");
        return;
    };
    let mut on = v != 0.0;
    let r = ui.add_enabled(cx.p.editable(), egui::Checkbox::without_text(&mut on));
    if r.on_hover_text(hint).changed() {
        cx.params.write(name, on.into());
    }
}

/// Bytes as "512 B", "12.3 KB", "4.1 MB" (powers of 1024, as file managers show them).
pub fn size(bytes: f64) -> String {
    if bytes < 1024.0 {
        return format!("{bytes:.0} B");
    }
    let (mut v, mut unit) = (bytes / 1024.0, "KB");
    for next in ["MB", "GB"] {
        if v >= 1024.0 {
            (v, unit) = (v / 1024.0, next);
        }
    }
    if v < 10.0 { format!("{v:.1} {unit}") } else { format!("{v:.0} {unit}") }
}

/// Seconds as "0:42", "12:05", "1:02:03".
pub fn duration(s: f64) -> String {
    let s = s.max(0.0).round() as u64;
    let (h, m, s) = (s / 3600, s % 3600 / 60, s % 60);
    if h > 0 { format!("{h}:{m:02}:{s:02}") } else { format!("{m}:{s:02}") }
}

/// Speed and time left of a transfer, once it has run long enough to tell.
pub fn rate(done: u64, total: u64, started: Instant) -> Option<String> {
    let secs = started.elapsed().as_secs_f64();
    if secs < 1.0 || done == 0 {
        return None;
    }
    let rate = done as f64 / secs;
    let speed = format!("{}/s", size(rate));
    Some(if total <= done {
        speed
    } else {
        format!("{speed} · {} left", duration((total - done) as f64 / rate))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_and_times() {
        assert_eq!([size(512.0), size(12_600.0), size(4.1 * 1048576.0)], ["512 B", "12 KB", "4.1 MB"]);
        assert_eq!([duration(42.0), duration(725.0), duration(3723.0)], ["0:42", "12:05", "1:02:03"]);
    }

    #[test]
    fn a_job_that_panics_ends() {
        let ctx = Context::default();
        let mut j = Job::<()>::default();
        j.start(&ctx, "test", || panic!("on purpose"));
        let end = Instant::now() + std::time::Duration::from_secs(5);
        loop {
            if let Some(r) = j.take() {
                assert!(r.is_err());
                break;
            }
            assert!(Instant::now() < end);
            std::thread::yield_now();
        }
        assert!(!j.busy());
    }
}
