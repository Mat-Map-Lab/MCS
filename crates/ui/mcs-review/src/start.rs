//! A log page with no log open (src/logReview/LogStart.tsx) and the top bar's log menu
//! (src/shell/LogChip.tsx).

use mcs_ui::tr;
use std::path::Path;

use egui::text::{LayoutJob, TextFormat};
use egui::{self, Align, Button, FontId, Frame, Label, Layout, Popup, PopupCloseBehavior, Rect, RichText, ScrollArea, Sense, Stroke, Ui, vec2};
use mcs_util::local_time::from_unix_local;

use super::Review;
use super::state::{RECENT, bold, count, fmt_time, parts};
use super::summary::{LogFormat, Summary, file_name};
use mcs_pages::tlog;
use mcs_platform::reveal;
use mcs_setup::setup::logs;
use mcs_ui::draw::{line, put};
use mcs_ui::theme::{self, Theme};
use mcs_ui::toast;

const WIDTH: f32 = 640.0;
/// As the network status over it.
const CHIP: egui::Vec2 = vec2(132.0, 25.0);
/// A log cut off at its end (the board lost power) skips a message or two: only more is damage.
const SKIPPED_WARN: u64 = 4096;

/// The start page. `play`: a log opened here plays at once (Log Playback's).
pub fn page(ui: &mut Ui, r: &mut Review, play: bool) {
    let t = theme::of(ui.ctx());
    Frame::new().inner_margin(8.0).show(ui, |ui| {
        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            // In the middle, by the height it had when last drawn.
            let id = ui.scope_id().with("height");
            let height = ui.data(|d| d.get_temp::<f32>(id));
            ui.add_space(((ui.available_height() - height.unwrap_or(300.0)) / 2.0).max(0.0));
            let width = ui.available_width().min(WIDTH);
            let left = (ui.available_width() - width) / 2.0;
            let top = ui.cursor().min;
            let column = Rect::from_min_size(top + vec2(left, 0.0), vec2(width, 0.0));
            let column = egui::UiBuilder::new().max_rect(column).layout(Layout::top_down(Align::Center));
            let now = ui
                .scope_builder(column, |ui| {
                    ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                    column_ui(ui, t, r, play);
                })
                .response
                .rect
                .height();
            if height != Some(now) {
                ui.data_mut(|d| d.insert_temp(id, now));
                ui.ctx().request_repaint();
            }
        });
    });
}

fn column_ui(ui: &mut Ui, t: Theme, r: &mut Review, play: bool) {
    let muted = |s: &str, size: f32| Label::new(RichText::new(s).size(size).color(t.text_muted)).wrap();
    ui.add(muted(
        tr!("Open a flight log to graph it, play it back, and see its flight path, parameters and messages. The HUD, maps and other panels show the flight as it was; nothing is sent to any vehicle."),
        t.font_size,
    ));
    ui.with_layout(Layout::top_down(Align::Min), |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        let (plain, strong) = (FontId::proportional(t.font_size), theme::bold(t.font_size));
        let kind = |ui: &mut Ui, text: &str| {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                ui.allocate_ui(vec2(20.0, 0.0), |ui| {
                    ui.set_width(20.0);
                    ui.label(RichText::new("  •").color(t.text_muted));
                });
                let mut job = LayoutJob::default();
                for (s, b) in parts(text) {
                    let format = TextFormat {
                        line_height: Some(t.font_size * 1.5),
                        ..TextFormat::simple(if b { strong.clone() } else { plain.clone() }, t.text_muted)
                    };
                    job.append(s, 0.0, format);
                }
                ui.add(Label::new(job).wrap());
            });
        };
        let onboard = tr!(
            "{bin} (ArduPilot) or {ulg} (PX4): the onboard log the vehicle writes to its SD card (get it with Download via MAVLink), or from a simulator. Every field, at full rate.",
            bin = bold(".bin"),
            ulg = bold(".ulg")
        );
        kind(ui, &onboard);
        let telemetry = tr!(
            "{tlog}: the telemetry log MCS records of every connection, in {dir}. What the ground station received, with each message's severity.",
            tlog = bold(".tlog"),
            dir = tlog::folder().display()
        );
        kind(ui, &telemetry);
    });
    ui.add(muted(
        tr!("Opened a .bin? Link the .tlog of the same flight to give its messages their severities: MCS looks for it."),
        12.0,
    ));
    let link = r.hub.link_status();
    if link.connected && !link.playback {
        ui.add(muted(
            tr!("Connected to a vehicle: a log opens to graph, and plays back once you disconnect."),
            12.0,
        ));
    }
    // In the middle, by the width it had when last drawn.
    let id = ui.scope_id().with("tools");
    let width = ui.data(|d| d.get_temp::<f32>(id));
    ui.horizontal(|ui| {
        ui.add_space(((ui.available_width() - width.unwrap_or(180.0)) / 2.0).max(0.0));
        let now = ui.horizontal(|ui| tools(ui, r, play)).response.rect.width();
        if width != Some(now) {
            ui.data_mut(|d| d.insert_temp(id, now));
            ui.ctx().request_repaint();
        }
    });
    recording(ui, r);
    recent(ui, t, r, play);
}

/// The other log panels, with none open.
pub fn no_log(ui: &mut Ui, r: &mut Review) {
    let t = theme::of(ui.ctx());
    Frame::new().inner_margin(16.0).show(ui, |ui| {
        ui.vertical_centered(|ui| {
            ui.spacing_mut().item_spacing.y = 8.0;
            let text = opening(r).unwrap_or_else(|| tr!("No log open.").into());
            ui.add(Label::new(RichText::new(text).color(t.text_muted)).truncate());
            if ui.add_enabled(r.opening.is_none(), Button::new(tr!("Open log…"))).clicked() {
                r.pick(false);
            }
        });
    });
}

fn opening(r: &Review) -> Option<String> {
    r.opening.as_ref().map(|p| tr!("Opening {opening}…", opening = file_name(p)))
}

/// "Open log…", "Download via MAVLink…" and "Logs folder", on the start page and above the player.
pub fn tools(ui: &mut Ui, r: &mut Review, play: bool) {
    let t = theme::of(ui.ctx());
    let text = if r.opening.is_some() { tr!("Reading…") } else { tr!("Open log…") };
    // One size for both.
    let open = theme::colored(text, t.accent_dim, t.accent).min_size(vec2(84.0, 24.0));
    let hint = tr!(
        "Open a .bin or .ulg (the onboard log) or a .tlog (the telemetry log MCS or Mission Planner recorded): graph it and play it back; every panel shows the recorded flight"
    );
    if ui.add_enabled(r.opening.is_none(), open).on_hover_text(hint).clicked() {
        r.pick(play);
    }
    logs::button(ui);
    let dir = tlog::folder();
    let folder = ui.add(Button::new(tr!("Logs folder")).min_size(vec2(0.0, 24.0)));
    if folder.on_hover_text(tr!("Show the logs folder: {dir}", dir = dir.display())).clicked() {
        let (target, ctx) = (r.hub.recording().unwrap_or(dir), r.ctx.clone());
        r.away("logs-folder", move || {
            if let Err(e) = reveal(&target) {
                log::warn!("the logs folder didn't open: {e}");
                toast::bad(&ctx, tr!("Could not open the logs folder (no log recorded there yet?)"));
            }
            |_: &mut Review| {}
        });
    }
}

/// What is being recorded now, or why nothing is.
pub fn recording(ui: &mut Ui, r: &Review) {
    let t = theme::of(ui.ctx());
    let format = |c| TextFormat::simple(FontId::proportional(11.0), c);
    let mut job = LayoutJob::default();
    let now = r.hub.recording();
    let link = r.hub.link_status();
    let text = match &now {
        Some(path) => {
            job.append("● ", 0.0, format(t.danger));
            tr!("Recording {name}", name = file_name(path))
        }
        None if r.hub.log_dir().is_none() => tr!("Not recording logs (SETTINGS > General)").into(),
        None if link.connected && !link.playback => tr!("Not recording this connection").into(),
        None => tr!("A log is recorded while a vehicle is connected").into(),
    };
    job.append(&text, 0.0, format(t.text_muted));
    let shown = ui.add(Label::new(job).truncate());
    if let Some(path) = now {
        shown.on_hover_text(path.display().to_string());
    }
}

/// The logs opened last, to open again.
fn recent(ui: &mut Ui, t: Theme, r: &mut Review, play: bool) {
    let all = RECENT.get();
    if all.is_empty() {
        return;
    }
    ui.add_space(4.0);
    ui.with_layout(Layout::top_down(Align::Min), |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        ui.spacing_mut().button_padding = vec2(0.0, 0.0);
        ui.label(
            RichText::new(tr!("recently opened logs" => "Recent"))
                .font(theme::bold(12.0))
                .color(t.text_muted),
        );
        ui.add_space(4.0);
        for path in &all {
            let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::hover());
            let (open, x) = row.split_left_right_at_x(row.right() - 22.0);
            let sense = if r.opening.is_some() { Sense::hover() } else { Sense::click() };
            let b = ui.interact(open, ui.scope_id().with(("recent", path)), sense);
            b.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, r.opening.is_none(), path));
            if b.hovered() || b.has_focus() {
                ui.painter().rect_filled(open, 3.0, t.hover());
            }
            let file = Path::new(path);
            let kind = file.extension().map(|e| e.to_string_lossy().to_lowercase());
            let kind = kind.filter(|k| k == "tlog" || k == "ulg").unwrap_or_else(|| "bin".into());
            let from = open.left() + 9.0;
            let end = open.right() - 9.0;
            put(
                ui,
                open,
                from,
                line(ui, &format!(".{kind}"), FontId::proportional(t.font_size), t.text_muted, 38.0),
            );
            let name = line(ui, &file_name(file), theme::bold(t.font_size), t.text, end - from - 46.0);
            let after = from + 46.0 + name.size().x + 8.0;
            put(ui, open, from + 46.0, name);
            if end > after {
                let dir = file.parent().map(|p| p.display().to_string()).unwrap_or_default();
                put(ui, open, after, line(ui, &dir, FontId::proportional(11.0), t.text_muted, end - after));
            }
            let x = Rect::from_center_size(x.center(), vec2(22.0, 20.0));
            let x = ui.put(x, Button::new(RichText::new("✕").size(11.0)));
            if x.on_hover_text(tr!("Take it off this list (the file stays)")).clicked() {
                r.forget_recent(path);
            }
            if b.on_hover_text(path).clicked() {
                if play { r.play_and_open(file) } else { r.open_for_both(file) }
            }
        }
    });
}

/// The log open, in the top bar: one size whatever it says.
pub fn chip(ui: &mut Ui, r: &mut Review) {
    let t = theme::of(ui.ctx());
    let path = r.path().map(String::from);
    let name = opening(r)
        .or_else(|| Some(file_name(Path::new(path.as_ref()?))))
        .unwrap_or_else(|| tr!("No log").into());
    let (rect, b) = ui.allocate_exact_size(CHIP, Sense::click());
    b.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tr!("Flight log")));
    let hot = b.hovered() || b.has_focus();
    let border = if r.error.is_some() {
        t.danger
    } else if path.is_some() || hot {
        t.accent
    } else {
        t.border
    };
    ui.painter().rect(rect, 3.0, t.bg_raised, Stroke::new(1.0, border), egui::StrokeKind::Inside);
    let kind = line(ui, tr!("top bar: the flight log open" => "LOG"), theme::bold(9.0), t.text_muted, 30.0);
    let arrow = line(ui, "▾", FontId::proportional(11.0), t.text, 14.0);
    let from = rect.left() + 6.0 + kind.size().x + 5.0;
    let to = rect.right() - 6.0 - arrow.size().x;
    put(ui, rect, rect.left() + 6.0, kind);
    put(ui, rect, from, line(ui, &name, FontId::proportional(11.0), t.text, to - 5.0 - from));
    put(ui, rect, to, arrow);
    let popup = Popup::menu(&b).width(300.0).close_behavior(PopupCloseBehavior::CloseOnClickOutside);
    popup.show(|ui| {
        ui.set_width(300.0);
        Frame::new().inner_margin(4.0).show(ui, |ui| menu(ui, t, r));
    });
    b.on_hover_text(match path {
        Some(p) => format!("{p}\n{}", tr!("The log every log panel shows: open another, or close it")),
        None => tr!("Open a flight log (.bin, .ulg or .tlog) for the log panels").into(),
    });
}

fn menu(ui: &mut Ui, t: Theme, r: &mut Review) {
    ui.spacing_mut().item_spacing.y = 4.0;
    if let (Some(s), None) = (r.summary(), &r.opening) {
        info(ui, t, s);
        ui.separator();
    }
    if let Some(text) = opening(r) {
        ui.add(Label::new(RichText::new(text).color(t.text_muted)).wrap());
    }
    if let Some(e) = &r.error {
        ui.add(Label::new(RichText::new(e).color(t.danger)).wrap());
    }
    let idle = r.opening.is_none();
    let open = ui.add_enabled(idle, Button::new(tr!("Open log…")));
    let hint = tr!("Open a .bin or .ulg (the onboard log) or a .tlog (the telemetry log MCS recorded)");
    if open.on_hover_text(hint).clicked() {
        r.pick(false);
        ui.close();
    }
    if logs::button(ui) {
        ui.close();
    }
    let all = RECENT.get();
    if !all.is_empty() {
        ui.label(
            RichText::new(tr!("recently opened logs" => "Recent").to_uppercase())
                .font(theme::bold(11.0))
                .color(t.text_muted),
        );
    }
    for path in &all {
        let b = ui.add_enabled(idle, Button::new(file_name(Path::new(path))).truncate());
        if b.on_hover_text(path).clicked() {
            r.open_for_both(Path::new(path));
            ui.close();
        }
    }
    ui.separator();
    if ui
        .add_enabled(r.doc.is_some(), Button::new(tr!("Close log")))
        .on_hover_text(tr!("Close the log (every log panel shows the one open)"))
        .clicked()
    {
        r.close();
        ui.close();
    }
}

fn info(ui: &mut Ui, t: Theme, s: &Summary) {
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        let add = |ui: &mut Ui, text: RichText| ui.add(Label::new(text).wrap());
        let muted = |s: String| RichText::new(s).color(t.text_muted);
        let name = RichText::new(file_name(Path::new(&s.path))).font(theme::bold(t.font_size)).color(t.text);
        add(ui, name).on_hover_text(&s.path);
        add(ui, muted(format!("{:.1} MB", s.bytes as f64 / 1e6)));
        add(ui, muted(fmt_time(s.duration, 0)));
        if let Some(ms) = s.start_utc_ms {
            add(ui, muted(date_time(ms as u64))).on_hover_text(tr!("When the log started (from GPS time), this PC's time zone"));
        }
        add(
            ui,
            muted(
                match s.format {
                    LogFormat::Bin => tr!("DataFlash log"),
                    LogFormat::Ulg => tr!("PX4 log"),
                    LogFormat::Tlog => tr!("Telemetry log"),
                }
                .into(),
            ),
        );
        if let Some(b) = &s.banner {
            add(ui, muted(b.clone()));
        }
        if s.skipped_bytes > SKIPPED_WARN {
            let text = format!("⚠ {}", tr!("{skipped} bytes skipped", skipped = count(s.skipped_bytes)));
            add(ui, RichText::new(text).color(t.warn)).on_hover_text(tr!("Damaged or cut-off data in the file was skipped"));
        }
    });
}

/// "12/8/2026, 2:03:22 PM", this PC's time zone.
pub fn date_time(unix_ms: u64) -> String {
    let t = from_unix_local(unix_ms / 1000);
    let half = if t.hour < 12 { "AM" } else { "PM" };
    let hour = (t.hour + 11) % 12 + 1;
    format!("{}/{}/{}, {hour}:{:02}:{:02} {half}", t.month, t.day, t.year, t.minute, t.second)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_as_the_app_writes_them() {
        let s = date_time(1_796_310_309_007);
        assert!(s.contains("/2026, ") && (s.ends_with(" AM") || s.ends_with(" PM")), "{s}");
        assert!(!s.contains(", 0:"), "midnight is 12: {s}");
    }
}
