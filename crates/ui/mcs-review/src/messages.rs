//! The vehicle's texts (LogMessages in src/logReview/LogReview.tsx): filtered by level and words.
//! Pointing at one marks its moment in the other panels, a click keeps the mark there. The list
//! follows the moment pointed at elsewhere: its latest message lit, and scrolled to.

use mcs_ui::tr;
use std::path::{Path, PathBuf};

use egui::{self, CursorIcon, FontId, Margin, Rect, RichText, Sense, Stroke, Ui, pos2, vec2};
use mcs_dataflash::log::ReviewText;

use super::Review;
use super::state::{Level, Levels, bold, fmt_time, level_of, parts};
use super::summary::{LogFormat, file_name};
use mcs_platform::settings::Key;
use mcs_ui::draw::{Breaker, block, empty, line, line_count, line_height, search_box, span};
use mcs_ui::theme::{self, Theme};

const PAD: f32 = 8.0;
const TIME: f32 = 70.0;
const SEVERITY: f32 = 52.0;
const GAP: f32 = 6.0;
const TEXT: f32 = PAD + TIME + GAP + SEVERITY + GAP;
pub const SEVERITY_NAMES: [&str; 8] = ["EMERG", "ALERT", "CRIT", "ERROR", "WARN", "NOTICE", "INFO", "DEBUG"];

/// What the rows depend on, besides the width.
#[derive(PartialEq)]
struct Asked {
    log: u64,
    /// Its severities are the texts'.
    linked: Option<PathBuf>,
    /// In lower case.
    filter: String,
    levels: Levels,
}

struct Row {
    /// Of the log's texts.
    text: usize,
    time: f64,
    /// Broken into lines.
    broken: String,
    top: f32,
    height: f32,
}

#[derive(Default)]
pub struct MessagesPanel {
    filter: String,
    rows: Vec<Row>,
    rows_of: Option<(Asked, f32, f32)>,
    /// The row lit last: a new one is scrolled to.
    lit: Option<usize>,
}

impl MessagesPanel {
    /// `levels`: which this list shows.
    pub fn ui(&mut self, ui: &mut Ui, r: &mut Review, kept: &Key<Levels>) {
        let t = theme::of(ui.ctx());
        let Some(s) = r.summary() else { return };
        let of = |l| s.texts.iter().filter(|x| level_of(x.severity) == l).count();
        let counts = Level::ALL.map(|l| (l, of(l)));
        let unknown = s.format == LogFormat::Bin && r.link.linked.is_none() && s.texts.iter().any(|x| x.severity.is_none());
        let mut levels = kept.get();
        let whole = ui.available_rect_before_wrap();
        egui::Frame::new().inner_margin(Margin::symmetric(8, 6)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(12.0, 4.0);
                search_box(
                    ui,
                    &mut self.filter,
                    tr!("placeholder: filter messages by text" => "Filter"),
                    ui.available_width().min(170.0),
                );
                for (l, n) in counts {
                    let color = match l {
                        Level::Error => t.danger,
                        Level::Warn => t.warn,
                        Level::Info => t.text,
                    };
                    ui.checkbox(levels.of(l), RichText::new(format!("{} ({n})", l.name())).color(color));
                }
                link_control(ui, t, r);
            });
        });
        kept.set(&levels);
        if unknown {
            let note = tr!(
                "A .bin records how serious its errors (ERR) and events (EV) are, not its text messages: those count as Info until the .tlog of the same flight is linked."
            );
            let margin = Margin {
                left: 8,
                right: 8,
                top: 0,
                bottom: 6,
            };
            egui::Frame::new()
                .inner_margin(margin)
                .show(ui, |ui| ui.add(egui::Label::new(RichText::new(note).size(11.0).color(t.text_muted)).wrap()));
        }

        // Linking may have changed the texts.
        let below = egui::UiBuilder::new().max_rect(whole.with_min_y(ui.cursor().top()));
        ui.scope_builder(below, |ui| self.list(ui, t, r, levels));
    }

    fn list(&mut self, ui: &mut Ui, t: Theme, r: &mut Review, levels: Levels) {
        let Some(s) = r.summary() else { return };
        self.lay_out(ui, t, &s.texts, r, levels);
        if self.rows.is_empty() {
            empty(ui, t, tr!("No messages."));
            return;
        }
        let now = r.cursor.and_then(|at| self.rows.partition_point(|x| x.time <= at).checked_sub(1));
        let follow = (now != self.lit && !ui.rect_contains_pointer(ui.available_rect_before_wrap()))
            .then_some(now)
            .flatten();
        self.lit = now;
        let list = egui::ScrollArea::vertical().id_salt("log messages").auto_shrink(false);
        let list = list.show_viewport(ui, |ui, view| self.draw(ui, t, &s.texts, view, now, follow));
        if let Some((time, clicked)) = list.inner {
            if clicked {
                r.show_moment(time);
            } else {
                r.point_at(time);
            }
        }
    }

    fn lay_out(&mut self, ui: &Ui, t: Theme, texts: &[ReviewText], r: &Review, levels: Levels) {
        let asked = Asked {
            log: r.doc_id,
            linked: r.link.linked.as_ref().map(|l| l.0.clone()),
            filter: self.filter.trim().to_lowercase(),
            levels,
        };
        let width = ui.available_width();
        if self.rows_of.as_ref().is_some_and(|of| (&of.0, of.1, of.2) == (&asked, width, t.font_size)) {
            return;
        }
        let b = Breaker::new(ui, FontId::proportional(t.font_size));
        self.rows.clear();
        let mut top = 0.0;
        for (text, x) in texts.iter().enumerate() {
            let found = asked.filter.is_empty() || x.text.to_lowercase().contains(&asked.filter);
            if !found || !levels.has(level_of(x.severity)) {
                continue;
            }
            let broken = b.broken(&x.text, (width - TEXT - PAD).max(40.0));
            let height = line_count(&broken) as f32 * line_height(t.font_size) + 4.0;
            self.rows.push(Row {
                text,
                time: x.time,
                broken,
                top,
                height,
            });
            top += height;
        }
        self.rows_of = Some((asked, width, t.font_size));
    }

    /// The moment of the row pointed at, and whether it was clicked.
    fn draw(&self, ui: &mut Ui, t: Theme, texts: &[ReviewText], view: Rect, now: Option<usize>, follow: Option<usize>) -> Option<(f64, bool)> {
        ui.set_min_height(self.rows.last().map_or(0.0, |r| r.top + r.height));
        let (at, width) = (ui.max_rect().min, ui.max_rect().width());
        if let Some(row) = follow.and_then(|i| self.rows.get(i)) {
            ui.scroll_to_rect(span(at, width, row.top, row.height), None);
        }
        let from = self.rows.partition_point(|r| r.top + r.height < view.top());
        let mut pointed = None;
        for (i, row) in self.rows.iter().enumerate().skip(from) {
            if row.top > view.bottom() {
                break;
            }
            let Some(x) = texts.get(row.text) else { continue };
            let r = span(at, width, row.top, row.height);
            let response = ui.interact(r, ui.scope_id().with(i), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
            if response.hovered() || response.clicked() {
                pointed = Some((row.time, response.clicked()));
            }
            let p = ui.painter();
            if response.hovered() || now == Some(i) {
                p.rect_filled(r, 0.0, t.hover());
            }
            if now == Some(i) {
                p.rect_filled(r.with_max_x(r.left() + 3.0), 0.0, t.accent);
            }
            let font = FontId::proportional(t.font_size);
            // The time and level stand in the middle of a text of several lines.
            mcs_ui::draw::put(ui, r, r.left() + PAD, line(ui, &fmt_time(row.time, 1), font.clone(), t.text_muted, TIME));
            if let Some(severity) = x.severity {
                let name = SEVERITY_NAMES.get(usize::from(severity)).map_or_else(|| severity.to_string(), |n| (*n).into());
                let color = match level_of(x.severity) {
                    Level::Error => t.danger,
                    Level::Warn => t.warn,
                    Level::Info => t.text_muted,
                };
                let g = line(ui, &name, FontId::proportional(11.0), color, SEVERITY);
                mcs_ui::draw::put(ui, r, r.left() + PAD + TIME + GAP, g);
            }
            ui.painter()
                .galley(pos2(r.left() + TEXT, r.top() + 2.0), block(ui, &row.broken, font, t.text), t.text);
        }
        pointed
    }
}

/// A .bin's link to the .tlog of the same flight: the one found, another picked, or unlink.
fn link_control(ui: &mut Ui, t: Theme, r: &mut Review) {
    if r.summary().is_none_or(|s| s.format != LogFormat::Bin) {
        return;
    }
    let muted = |s: &str| RichText::new(s).color(t.text_muted);
    let bad = |s: String| RichText::new(s).color(t.danger);
    ui.spacing_mut().item_spacing.x = 6.0;
    if r.link.busy {
        ui.label(muted(tr!("Linking…")));
        return;
    }
    if let Some((path, matched, total)) = r.link.linked.clone() {
        let frame = egui::Frame::new().stroke(Stroke::new(1.0, t.accent_dim)).corner_radius(4.0);
        let margin = Margin {
            left: 8,
            right: 4,
            top: 1,
            bottom: 1,
        };
        let text = tr!(
            "Severities from {name} ({matched} of {total} messages)",
            name = bold(&file_name(&path)),
            matched,
            total
        );
        let warning = if matched * 2 < total { 100.0 } else { 0.0 };
        let needs = Breaker::new(ui, theme::bold(t.font_size)).width(&text) + warning + 80.0;
        if needs > ui.available_size_before_wrap().x {
            ui.end_row();
        }
        let shown = frame.inner_margin(margin).show(ui, |ui| {
            ui.set_max_width(needs.min(ui.available_size_before_wrap().x));
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                for (part, is_bold) in parts(&text) {
                    let part = RichText::new(part);
                    ui.label(if is_bold { part.font(theme::bold(t.font_size)) } else { part });
                }
                ui.add_space(6.0);
                // Matched by their texts only: few in common, likely another flight.
                if matched * 2 < total {
                    ui.label(bad(format!("⚠ {}", tr!("few matched"))))
                        .on_hover_text(tr!("Most of this log's messages aren't in that .tlog: it may be another flight"));
                    ui.add_space(6.0);
                }
                let unlink = ui.button(tr!("Unlink"));
                if unlink
                    .on_hover_text(tr!("Back to this log's own severities (its errors and events only)"))
                    .clicked()
                {
                    r.unlink_tlog();
                }
            });
        });
        shown.response.on_hover_text(tr!("Message severities from {path}", path = path.display()));
        return;
    }
    let best = r.link.found.as_ref().and_then(|f| f.first()).map(|b| (b.path.clone(), b.overlap));
    if let Some((path, overlap)) = &best {
        let text = tr!("Link {bestName}", bestName = file_name(Path::new(path)));
        let about = tr!(
            "Recording for {overlap} of this flight. Its messages' severities (error, warning, info) go on this log's messages.",
            overlap = fmt_time(*overlap, 0)
        );
        let about = format!("{path}\n{about}");
        if ui.add(theme::colored(&text, t.accent_dim, t.accent)).on_hover_text(about).clicked() {
            r.link_tlog(Path::new(path));
        }
    }
    let other = ui.button(if best.is_some() { tr!("Other .tlog…") } else { tr!("Link a .tlog…") });
    let about = tr!("Pick the telemetry log (.tlog) of the same flight: its messages' severities go on this log's messages");
    if other.on_hover_text(about).clicked() {
        r.pick_and_link();
    }
    if let Some(e) = &r.link.error {
        ui.label(bad(e.clone()));
        return;
    }
    let state = match r.link.found {
        None => tr!("Looking for this flight's .tlog…"),
        Some(_) if best.is_some() => tr!("A .tlog recorded during this flight"),
        Some(_) => tr!("No .tlog of this flight found"),
    };
    // On a line of its own when there is no room, not broken up.
    ui.add(egui::Label::new(muted(state)).extend());
}

#[cfg(test)]
mod tests {
    use egui::PointerButton::Primary;

    use super::super::state::LEVELS;
    use super::super::testing::open_log;
    use super::*;
    use mcs_ui::draw::testing::Hand;

    #[test]
    fn point_click_filter_and_follow() {
        let mut hand = Hand::new(900.0, 400.0);
        let mut r = open_log("messages", &hand.ctx);
        let texts = r.summary().unwrap().texts.clone();
        let armed = texts.iter().find(|x| x.text == "Throttle armed").unwrap().time;
        let mut messages = MessagesPanel::default();
        {
            let panel = &mut |ui: &mut Ui| {
                r.poll();
                messages.ui(ui, &mut r, &LEVELS);
            };
            hand.frame(Vec::new(), panel);
            assert!(hand.shows("Throttle armed") && hand.shows("Battery low"));
            hand.point("Throttle armed", panel);
        }
        assert_eq!(r.cursor, Some(armed));
        assert_eq!(r.kept_moment(), None, "only pointed at");
        {
            let panel = &mut |ui: &mut Ui| messages.ui(ui, &mut r, &LEVELS);
            hand.click("Throttle armed", Primary, panel);
        }
        assert_eq!(r.kept_moment(), Some(armed));
        {
            let panel = &mut |ui: &mut Ui| messages.ui(ui, &mut r, &LEVELS);
            hand.click("Filter", Primary, panel);
            hand.write("BATTERY", panel);
            assert!(hand.shows("Battery low") && !hand.shows("Throttle armed"));
            hand.click("✕", Primary, panel);
            let info = texts.iter().filter(|x| level_of(x.severity) == Level::Info).count();
            hand.click(&format!("Info ({info})"), Primary, panel);
            assert!(!hand.shows("Throttle armed"), "its level isn't shown");
            hand.click(&format!("Info ({info})"), Primary, panel);
            assert!(hand.shows("Throttle armed"));
            // Another level saved here would hide other tests' messages.
            assert_eq!(LEVELS.get(), Levels::default());
        }

        // Thousands: only what is in view is drawn, and the moment pointed at is scrolled to.
        if let Some(d) = &mut r.doc {
            let text = |i: u32| ReviewText {
                time: f64::from(i),
                text: format!("Message {i}"),
                severity: Some(4),
            };
            d.summary.texts = (0..20_000).map(text).collect();
        }
        r.doc_id += 1;
        let far = &mut |ui: &mut Ui| messages.ui(ui, &mut r, &LEVELS);
        // The pointer out of the list.
        hand.frame(vec![egui::Event::PointerGone], far);
        assert!(hand.shows("Message 1") && hand.count() < 150);
        r.show_moment(15_000.0);
        let far = &mut |ui: &mut Ui| messages.ui(ui, &mut r, &LEVELS);
        for _ in 0..20 {
            hand.frame(Vec::new(), far);
        }
        assert!(hand.shows("Message 15000") && hand.count() < 150);
    }
}
