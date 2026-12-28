//! The Link Stats panel (src/panels/linkStats/LinkStatsPanel.tsx): how well the telemetry link is
//! doing. The Hub counts (mcs-vehicle link_stats.rs); this looks once a second while it shows.

use mcs_ui::i18n::Msg;
use mcs_ui::{msg, tr};
use std::time::{Duration, Instant};

use egui::{self, Align, Align2, Color32, FontId, Layout, Rect, RichText, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use mcs_vehicle::hub::Hub;
use mcs_vehicle::link_stats::{LinkSecond, LinkStatsSnapshot, RadioLevels};

use crate::plots::{line_color, nice_ticks};
use mcs_platform::settings::Key;
use mcs_ui::fit;
use mcs_ui::theme::{self, Theme};

const EVERY: Duration = Duration::from_secs(1);
/// No packet for this long, ms: the link reads as silent.
const SILENT: u64 = 3000;
const SPANS: [usize; 3] = [60, 300, 600];

/// "full" or "compact"
const VIEW: Key<String> = Key::new("linkStats.view", || "full".into());
/// One of [`TREND_IDS`].
const TREND: Key<String> = Key::new("linkStats.trend", || "quality".into());
const SPAN: Key<usize> = Key::new("linkStats.span", || 300);
const TREND_IDS: [&str; 4] = ["quality", "throughput", "gaps", "signal"];

/// What each copy of the panel keeps.
struct Kept {
    compact: bool,
    /// Its number in [`TRENDS`].
    trend: usize,
    span: usize,
}

fn thousands(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

const TRENDS: [(Msg, Msg); 4] = [
    (
        msg!("link quality" => "Quality"),
        msg!("Percent of packets received each second, and packets lost (red)"),
    ),
    (msg!("Throughput"), msg!("Bytes per second received and sent")),
    (msg!("Gaps"), msg!("The longest wait for a packet each second: dropouts show as spikes")),
    (
        msg!("radio signal" => "Signal"),
        msg!("Telemetry radio signal over noise, dB, at the ground and at the vehicle (RADIO_STATUS)"),
    ),
];

fn bytes(n: f64) -> String {
    if n < 1000.0 {
        format!("{n:.0} B")
    } else if n < 1e6 {
        format!("{:.*} kB", if n < 1e4 { 2 } else { 1 }, n / 1e3)
    } else {
        format!("{:.*} MB", if n < 1e7 { 2 } else { 1 }, n / 1e6)
    }
}

fn percent(p: Option<f32>) -> String {
    match p {
        None => "–".into(),
        Some(p) if p >= 99.95 => "100%".into(),
        Some(p) => format!("{p:.1}%"),
    }
}

fn duration(ms: u64) -> String {
    let s = ms / 1000;
    match (s / 3600, s % 3600 / 60, s % 60) {
        (0, 0, s) => format!("{s} s"),
        (0, m, s) => format!("{m} min {s} s"),
        (h, m, _) => format!("{h} h {m} min"),
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Level {
    Good,
    Fair,
    Poor,
    None,
}

/// How the link reads now.
fn health(s: &LinkStatsSnapshot) -> (Level, String) {
    if s.closed {
        return (Level::None, tr!("Link closed").into());
    }
    if s.rx_packets == 0 {
        return (Level::None, tr!("Waiting for packets").into());
    }
    if let Some(ms) = s.silence_ms.filter(|ms| *ms >= SILENT) {
        return (Level::Poor, tr!("No packets for {secs} s", secs = format!("{:.1}", ms as f64 / 1000.0)));
    }
    let (level, text) = match s.quality.unwrap_or(100.0) {
        q if q >= 95.0 => (Level::Good, tr!("Good link")),
        q if q >= 80.0 => (Level::Fair, tr!("Losing some packets")),
        _ => (Level::Poor, tr!("Losing many packets")),
    };
    (level, text.into())
}

impl Level {
    fn color(self, t: Theme) -> Color32 {
        match self {
            Self::Good => t.accent,
            Self::Fair => t.warn,
            Self::Poor => t.danger,
            // The app's --led-off.
            Self::None if t.light => Color32::from_rgb(0x7a, 0x7a, 0x7a),
            Self::None => Color32::from_rgb(0x4a, 0x4f, 0x56),
        }
    }
}

struct Series {
    label: &'static str,
    color: Color32,
    values: Vec<Option<f64>>,
    /// Drawn as bars from 0 instead of a line.
    bars: bool,
    show: fn(f64) -> String,
}

/// Signal over noise in dB (SiK radios: about 1.9 units per dB).
fn snr(signal: u8, noise: u8) -> f64 {
    (f64::from(signal) - f64::from(noise)) / 1.9
}

/// What a trend draws of the history.
fn series(trend: usize, history: &[LinkSecond], t: Theme) -> Vec<Series> {
    let of = |label, color, bars, show, value: &dyn Fn(&LinkSecond) -> Option<f64>| Series {
        label,
        color,
        values: history.iter().map(value).collect(),
        bars,
        show,
    };
    let [first, second, fourth] = [0, 1, 3].map(|i| line_color(t, i));
    let per_second: fn(f64) -> String = |v| format!("{}/s", bytes(v));
    let db: fn(f64) -> String = |v| format!("{v:.0} dB");
    match trend {
        1 => vec![
            of(tr!("Received"), first, false, per_second, &|h| Some(h.rx_bytes.into())),
            of(tr!("Sent"), second, false, per_second, &|h| Some(h.tx_bytes.into())),
        ],
        2 => vec![of(tr!("Longest gap"), fourth, true, |v| format!("{v:.0} ms"), &|h| {
            h.max_gap_ms.map(f64::from).or((h.rx_packets > 0).then_some(0.0))
        })],
        3 if history.iter().all(|h| h.radio.is_none()) => Vec::new(),
        3 => vec![
            of(tr!("the ground radio" => "Ground"), first, false, db, &|h| {
                h.radio.map(|r| snr(r.rssi, r.noise))
            }),
            of(tr!("the vehicle's radio" => "Vehicle"), second, false, db, &|h| {
                h.radio.map(|r| snr(r.remrssi, r.remnoise))
            }),
        ],
        _ => vec![
            of(tr!("packets lost" => "Lost"), t.danger, true, |v| format!("{v:.0}"), &|h| Some(h.lost.into())),
            of(tr!("Received"), first, false, |v| format!("{v:.1}%"), &|h| {
                let all = h.rx_packets + h.lost;
                (all > 0).then(|| 100.0 * f64::from(h.rx_packets) / f64::from(all))
            }),
        ],
    }
}

#[derive(Default)]
pub struct LinkStats {
    shown: LinkStatsSnapshot,
    read: Option<Instant>,
}

struct Stat {
    label: &'static str,
    value: String,
    hint: &'static str,
    warn: bool,
}

fn stat(label: &'static str, value: String, hint: &'static str, warn: bool) -> Stat {
    Stat { label, value, hint, warn }
}

const QUALITY_HINT: Msg = msg!("Packets received out of those sent, over the last 3 s");
const GAP_HINT: Msg = msg!("The longest wait between two packets since counting started");
const BUFFER_HINT: Msg = msg!("Free space in the radio's transmit buffer: low means the air rate is too slow for what is sent");

fn last_packet(s: &LinkStatsSnapshot) -> Stat {
    let text = s.silence_ms.map_or("–".into(), |ms| tr!("{ms} ms ago", ms));
    stat(tr!("Last packet"), text, "", s.silence_ms.unwrap_or(0) >= SILENT)
}

/// The radio's fade margin and transmit buffer.
fn radio_main(r: &mcs_vehicle::link_stats::LinkRadio) -> [Stat; 2] {
    let margin = format!("{:.0} / {:.0} dB", r.local_snr_db, r.remote_snr_db);
    [
        stat(
            tr!("Fade margin"),
            margin,
            tr!("Signal over noise at the ground / at the vehicle"),
            r.local_snr_db.min(r.remote_snr_db) < 10.0,
        ),
        stat(tr!("TX buffer"), format!("{}%", r.txbuf), BUFFER_HINT.tr(), r.txbuf < 50),
    ]
}

/// The groups of numbers: their names, what they are, and the numbers.
fn groups(s: &LinkStatsSnapshot, compact: bool) -> Vec<(String, String, Vec<Stat>)> {
    let lost_hint = if compact {
        tr!("Missed packets since counting started: gaps in each sender's MAVLink sequence numbers")
    } else {
        tr!("Missed packets: gaps in each sender's MAVLink sequence numbers")
    };
    let mut down = vec![
        stat(
            tr!("Bytes"),
            bytes(s.rx_bytes as f64),
            tr!("Received, as MAVLink 2 frames (signatures not counted)"),
            false,
        ),
        stat(tr!("Bytes/s"), bytes(s.rx_bytes_per_sec.into()), "", false),
        stat(tr!("Packets"), thousands(s.rx_packets), "", false),
        stat(tr!("Packets/s"), format!("{:.0}", s.rx_packets_per_sec), "", false),
        stat(tr!("packets lost" => "Lost"), thousands(s.lost), lost_hint, s.lost > 0),
        stat(tr!("link quality" => "Quality"), percent(s.quality), QUALITY_HINT.tr(), false),
        stat(tr!("Max gap"), format!("{} ms", s.max_gap_ms), GAP_HINT.tr(), false),
        last_packet(s),
    ];
    let mut up = vec![
        stat(tr!("Bytes"), bytes(s.tx_bytes as f64), tr!("Sent by MCS, as MAVLink 2 frames"), false),
        stat(tr!("Bytes/s"), bytes(s.tx_bytes_per_sec.into()), "", false),
        stat(tr!("Packets"), thousands(s.tx_packets), "", false),
        stat(tr!("Packets/s"), format!("{:.1}", s.tx_packets_per_sec), "", false),
    ];
    if compact {
        let totals = [tr!("Bytes"), tr!("Packets")];
        for list in [&mut down, &mut up] {
            list.retain(|s| !totals.contains(&s.label));
        }
    }
    let mut out = vec![
        (tr!("Download").to_uppercase(), String::new(), down),
        (tr!("Upload").to_uppercase(), String::new(), up),
    ];
    if let Some(r) = &s.radio {
        let mut list = Vec::new();
        if !compact {
            let RadioLevels {
                rssi,
                remrssi,
                noise,
                remnoise,
            } = r.levels;
            let ground = tr!("{rssi} / noise {noise}", rssi, noise);
            let vehicle = tr!("{rssi} / noise {noise}", rssi = remrssi, noise = remnoise);
            list.push(stat(
                tr!("Signal, ground"),
                ground,
                tr!("The ground radio's RSSI and noise, raw 0-255 units"),
                false,
            ));
            list.push(stat(
                tr!("Signal, vehicle"),
                vehicle,
                tr!("The vehicle radio's RSSI and noise, raw 0-255 units"),
                false,
            ));
        }
        list.extend(radio_main(r));
        if !compact {
            list.push(stat(tr!("RX errors"), thousands(r.rxerrors.into()), "", false));
            list.push(stat(
                tr!("Corrected"),
                thousands(r.fixed.into()),
                tr!("Packets the radio's error correction repaired"),
                false,
            ));
        }
        let hint = tr!(
            "RADIO_STATUS from the telemetry radio, {secs} s ago",
            secs = format!("{:.0}", r.age_ms as f64 / 1000.0)
        );
        out.push((tr!("Radio").to_uppercase(), hint, list));
    }
    out
}

fn stat_row(ui: &mut Ui, s: &Stat, rect: Rect) {
    let t = theme::of(ui.ctx());
    let p = ui.painter_at(rect);
    let font = FontId::proportional(t.font_size);
    p.text(rect.left_center(), Align2::LEFT_CENTER, s.label, font.clone(), t.text_muted);
    let color = if s.warn { t.warn } else { t.text };
    p.text(rect.right_center(), Align2::RIGHT_CENTER, &s.value, font, color);
    if !s.hint.is_empty() {
        ui.interact(rect, ui.scope_id().with((s.label, rect.min.x as i32, rect.min.y as i32)), Sense::hover())
            .on_hover_text(s.hint);
    }
}

impl LinkStats {
    pub fn ui(&mut self, ui: &mut Ui, hub: &Hub, copy: &str) {
        let trend = TREND.get_at(copy);
        let mut kept = Kept {
            compact: VIEW.get_at(copy) == "compact",
            trend: TREND_IDS.iter().position(|t| *t == trend).unwrap_or(0),
            span: SPAN.get_at(copy),
        };
        let was = (kept.compact, kept.trend, kept.span);
        self.draw(ui, hub, &mut kept);
        if kept.compact != was.0 {
            VIEW.at(copy).set(&if kept.compact { "compact" } else { "full" }.into());
        }
        if let Some(id) = TREND_IDS.get(kept.trend).filter(|_| kept.trend != was.1) {
            TREND.at(copy).set(&(*id).into());
        }
        if kept.span != was.2 {
            SPAN.at(copy).set(&kept.span);
        }
    }

    fn draw(&mut self, ui: &mut Ui, hub: &Hub, kept: &mut Kept) {
        if self.read.is_none_or(|r| r.elapsed() >= EVERY) {
            (self.shown, self.read) = (hub.link_stats(), Some(Instant::now()));
        }
        // Nothing counts while no link is open; opening one draws anew.
        if hub.is_connected() {
            ui.ctx().request_repaint_after(EVERY);
        } else if !self.shown.closed && self.shown.rx_packets > 0 {
            self.read = None;
        }
        let compact = kept.compact;
        let shown = egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = if kept.compact { 6.0 } else { 8.0 };
            if self.health_bar(ui, kept) {
                // The counting shown: one that a new link replaced meanwhile isn't cleared.
                hub.reset_link_stats(self.shown.epoch);
                self.read = None;
                ui.ctx().request_repaint();
            }
            if kept.compact {
                self.compact(ui);
            } else {
                self.cards(ui);
                self.trend(ui, kept);
                self.senders(ui);
            }
        });
        // Wide enough for two columns, three with a radio's.
        let width = match (compact, self.shown.radio.is_some()) {
            (true, _) => 380.0,
            (false, false) => 460.0,
            (false, true) => 540.0,
        };
        let short = vec2(width, shown.content_size.y) - shown.inner_rect.size();
        fit::tell(ui, short, u8::from(compact));
    }

    /// The link's health in a word, the layout switch and Reset (clicked: true).
    fn health_bar(&self, ui: &mut Ui, kept: &mut Kept) -> bool {
        let t = theme::of(ui.ctx());
        let s = &self.shown;
        let (level, word) = health(s);
        let ring = if kept.compact { 36.0 } else { 52.0 };
        let height = ring + if kept.compact { 6.0 } else { 12.0 };
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
        let p = ui.painter_at(rect);
        p.rect_filled(rect, 6.0, level.color(t));
        let body = rect.with_min_x(rect.left() + 4.0);
        p.rect_filled(body, 4.0, t.bg_raised);
        p.rect_stroke(rect, 6.0, Stroke::new(1.0, t.border), StrokeKind::Inside);
        let quality = s.quality.filter(|_| level != Level::None);
        draw_ring(&p, pos2(rect.left() + 10.0 + ring / 2.0, rect.center().y), ring, quality, level, t);

        let mut reset = false;
        let inside = body.with_min_x(rect.left() + ring + 22.0).with_max_x(rect.right() - 8.0);
        let builder = egui::UiBuilder::new().max_rect(inside).layout(Layout::right_to_left(Align::Center));
        ui.scope_builder(builder, |ui| {
            let hint = tr!("Start counting again (totals, longest gap and the graphs)");
            reset = ui.button(tr!("start counting again" => "Reset")).on_hover_text(hint).clicked();
            // One switch of two halves.
            let (switch, _) = ui.allocate_exact_size(vec2(122.0, 24.0), Sense::hover());
            let (full, compact) = switch.split_left_right_at_x(switch.left() + 48.0);
            for (rect, is, text, hint) in [
                (
                    full,
                    false,
                    tr!("Link Stats layout" => "Full"),
                    tr!("Every total, the radio's report, trends and each sender"),
                ),
                (
                    compact,
                    true,
                    tr!("Link Stats layout" => "Compact"),
                    tr!("The main numbers only (as Mission Planner's Link Stats), for a small window"),
                ),
            ] {
                let r = ui.interact(rect, ui.scope_id().with(text), Sense::click()).on_hover_text(hint);
                let on = kept.compact == is;
                let (font, color) = if on {
                    (theme::bold(t.font_size), if t.light { Color32::WHITE } else { Color32::BLACK })
                } else {
                    (FontId::proportional(t.font_size), t.text)
                };
                if on {
                    ui.painter().rect_filled(rect, 3.0, t.accent);
                }
                ui.painter().text(rect.center(), Align2::CENTER_CENTER, text, font, color);
                if r.clicked() {
                    kept.compact = is;
                }
            }
            ui.painter().rect_stroke(switch, 4.0, Stroke::new(1.0, t.border), StrokeKind::Inside);

            let counted = if s.rx_packets > 0 {
                tr!(
                    "{total} received over {duration}",
                    total = percent(s.quality_total),
                    duration = duration(s.counted_ms)
                )
            } else {
                tr!("Counting starts with the first packet").into()
            };
            let room = ui.available_rect_before_wrap();
            let lines = Rect::from_center_size(room.center(), vec2(room.width(), if kept.compact { 32.0 } else { 38.0 }));
            ui.scope_builder(egui::UiBuilder::new().max_rect(lines).layout(Layout::top_down(Align::Min)), |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                let size = t.font_size * if kept.compact { 1.0 } else { 1.15 };
                ui.add(egui::Label::new(RichText::new(word).font(theme::semibold(size))).truncate());
                ui.add(egui::Label::new(RichText::new(&counted).small().weak()).truncate())
                    .on_hover_text(&counted);
            });
        });
        reset
    }

    /// Two or more to a row where there is room.
    fn compact(&self, ui: &mut Ui) {
        const GAP: f32 = 16.0;
        let t = theme::of(ui.ctx());
        let width = ui.available_width();
        let columns = (((width + GAP) / (140.0 + GAP)) as usize).max(1);
        let cell = (width - GAP * (columns - 1) as f32) / columns as f32;
        ui.spacing_mut().item_spacing.y = 0.0;
        for (title, hint, stats) in groups(&self.shown, true) {
            ui.add_space(4.0);
            let r = ui.label(RichText::new(title).font(theme::bold(t.font_size * 0.8)).color(t.text_muted));
            if !hint.is_empty() {
                r.on_hover_text(hint);
            }
            let line = ui.allocate_exact_size(vec2(width, 3.0), Sense::hover()).0;
            ui.painter().hline(line.x_range(), line.top() + 1.0, Stroke::new(1.0, t.row_line));
            for row in stats.chunks(columns) {
                let (rect, _) = ui.allocate_exact_size(vec2(width, 20.0), Sense::hover());
                for (i, s) in row.iter().enumerate() {
                    let at = pos2(rect.left() + i as f32 * (cell + GAP), rect.top());
                    stat_row(ui, s, Rect::from_min_size(at, vec2(cell, 20.0)));
                }
            }
        }
    }

    fn cards(&self, ui: &mut Ui) {
        const GAP: f32 = 8.0;
        const ROW: f32 = 20.0;
        let t = theme::of(ui.ctx());
        let groups = groups(&self.shown, false);
        let width = ui.available_width();
        let columns = (((width + GAP) / (170.0 + GAP)) as usize).clamp(1, groups.len());
        let cell = (width - GAP * (columns - 1) as f32) / columns as f32;
        for row in groups.chunks(columns) {
            let most = row.iter().map(|g| g.2.len()).max().unwrap_or(0);
            let (rect, _) = ui.allocate_exact_size(vec2(width, 30.0 + most as f32 * ROW), Sense::hover());
            for (i, (title, hint, stats)) in row.iter().enumerate() {
                let at = pos2(rect.left() + i as f32 * (cell + GAP), rect.top());
                let card = Rect::from_min_size(at, vec2(cell, rect.height()));
                ui.painter().rect_stroke(card, 6.0, Stroke::new(1.0, t.border), StrokeKind::Inside);
                let inner = card.shrink2(vec2(9.0, 5.0));
                let font = theme::bold(t.font_size * 0.85);
                let head = ui.painter().text(inner.min, Align2::LEFT_TOP, title, font, t.text_muted);
                if !hint.is_empty() {
                    ui.interact(head, ui.scope_id().with(title), Sense::hover()).on_hover_text(hint);
                }
                for (k, s) in stats.iter().enumerate() {
                    let min = pos2(inner.left(), inner.top() + 18.0 + k as f32 * ROW);
                    stat_row(ui, s, Rect::from_min_size(min, vec2(inner.width(), ROW)));
                }
            }
        }
    }

    fn trend(&self, ui: &mut Ui, kept: &mut Kept) {
        if kept.trend >= TRENDS.len() {
            kept.trend = 0;
        }
        if !SPANS.contains(&kept.span) {
            kept.span = 300;
        }
        let t = theme::of(ui.ctx());
        let button = |ui: &mut Ui, text: &str, on: bool| {
            let mut b = egui::Button::new(text);
            if on {
                b = b.fill(t.accent_dim).stroke(Stroke::new(1.0, t.accent));
            }
            ui.add(b)
        };
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            for (i, (name, hint)) in TRENDS.into_iter().enumerate() {
                if button(ui, name.tr(), kept.trend == i).on_hover_text(hint.tr()).clicked() {
                    kept.trend = i;
                }
            }
            // At the right where they fit, else on the next line.
            const SPANS_WIDTH: f32 = 176.0;
            let left = ui.available_size_before_wrap().x;
            ui.add_space((left - SPANS_WIDTH).max(0.0));
            for s in SPANS {
                if button(ui, &format!("{} min", s / 60), kept.span == s).clicked() {
                    kept.span = s;
                }
            }
        });
        let history = &self.shown.history;
        let history = history.get(history.len().saturating_sub(kept.span)..).unwrap_or_default();
        let frame = egui::Frame::new().stroke(Stroke::new(1.0, t.border)).corner_radius(6).inner_margin(6);
        frame.show(ui, |ui| chart(ui, kept.trend, history, kept.span));
    }

    fn senders(&self, ui: &mut Ui) {
        if self.shown.senders.is_empty() {
            return;
        }
        let t = theme::of(ui.ctx());
        ui.spacing_mut().item_spacing.y = 0.0;
        let mut row = |cells: [(String, Color32); 6], font: FontId, line: Color32| {
            let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 21.0), Sense::hover());
            // The type is the long one.
            for ((text, color), at) in cells.into_iter().zip([0.0, 0.14, 0.46, 0.62, 0.74, 0.88]) {
                let at = pos2(rect.left() + 6.0 + at * rect.width(), rect.center().y);
                ui.painter_at(rect).text(at, Align2::LEFT_CENTER, text, font.clone(), color);
            }
            ui.painter().hline(rect.x_range(), rect.bottom() - 0.5, Stroke::new(1.0, line));
            r
        };
        let head = [
            tr!("Sender"),
            tr!("Type"),
            tr!("Packets"),
            tr!("packets lost" => "Lost"),
            tr!("link quality" => "Quality"),
            tr!("Pkt/s"),
        ]
        .map(|s| (s.to_string(), t.text_muted));
        row(head, theme::semibold(t.font_size), t.border).on_hover_text(tr!("Each system / component on the link, with its own sequence numbers"));
        for s in &self.shown.senders {
            let cells = [
                (format!("{}/{}", s.sysid, s.compid), t.text),
                (s.mav_type.clone().unwrap_or("–".into()), t.text_muted),
                (thousands(s.packets), t.text),
                (thousands(s.lost), if s.lost > 0 { t.warn } else { t.text }),
                (percent(s.quality), t.text),
                (format!("{:.1}", s.packets_per_sec), t.text),
            ];
            row(cells, FontId::proportional(t.font_size), t.row_line);
        }
    }
}

fn draw_ring(p: &egui::Painter, center: egui::Pos2, size: f32, value: Option<f32>, level: Level, t: Theme) {
    // Drawn as the app's 56-unit picture.
    let unit = size / 56.0;
    let radius = 22.0 * unit;
    // The app's --chip.
    let track = if t.light {
        Color32::from_rgb(0xc8, 0xc8, 0xc8)
    } else {
        Color32::from_rgb(0x34, 0x38, 0x3e)
    };
    p.circle_stroke(center, radius, Stroke::new(6.0 * unit, track));
    let part = value.unwrap_or(0.0).clamp(0.0, 100.0) / 100.0;
    let steps = (part * 64.0).ceil() as usize;
    if steps > 0 {
        let points = (0..=steps).map(|i| {
            let a = std::f32::consts::TAU * (part * i as f32 / steps as f32 - 0.25);
            center + radius * vec2(a.cos(), a.sin())
        });
        p.add(egui::Shape::line(points.collect(), Stroke::new(6.0 * unit, level.color(t))));
    }
    let text = value.map_or("–".into(), |v| format!("{v:.0}%"));
    p.text(center, Align2::CENTER_CENTER, text, theme::semibold((13.0 * unit).max(9.0)), t.text);
}

fn chart(ui: &mut Ui, trend: usize, history: &[LinkSecond], span: usize) {
    let t = theme::of(ui.ctx());
    let series = series(trend, history, t);
    let small = FontId::proportional(t.font_size - 2.0);
    let width = ui.available_width();
    ui.spacing_mut().item_spacing.y = 2.0;
    let (legend, _) = ui.allocate_exact_size(vec2(width, 18.0), Sense::hover());
    let (rect, r) = ui.allocate_exact_size(vec2(width, 140.0), Sense::hover());
    let p = ui.painter_at(rect.union(legend));
    let plot = Rect::from_min_max(rect.min + vec2(40.0, 6.0), rect.max - vec2(6.0, 16.0));
    let second = plot.width() / span as f32;
    // The newest second at the right edge; a short history starts part way along.
    let x = |i: usize| plot.left() + ((span - history.len() + i) as f32 + 0.5) * second;
    let hover = r.hovered().then(|| ui.input(|i| i.pointer.latest_pos())).flatten().and_then(|at| {
        let i = ((at.x - plot.left()) / second - 0.5).round() as i64 - (span - history.len()) as i64;
        usize::try_from(i).ok().filter(|i| *i < history.len())
    });

    let mut at = legend.left();
    for s in &series {
        let i = hover.or(history.len().checked_sub(1));
        let value = i.and_then(|i| *s.values.get(i)?).map_or("–".into(), s.show);
        let mid = |x: f32| pos2(x, legend.center().y);
        p.rect_filled(Rect::from_center_size(mid(at + 5.0), vec2(10.0, 3.0)), 1.0, s.color);
        let name = p.text(mid(at + 15.0), Align2::LEFT_CENTER, s.label, small.clone(), t.text);
        let value = p.text(mid(name.right() + 4.0), Align2::LEFT_CENTER, value, theme::semibold(small.size), t.text);
        at = value.right() + 12.0;
    }
    let when = hover.map_or(tr!("graph's right edge: the present" => "now").into(), |i| {
        tr!("{secs} s ago", secs = history.len() - i)
    });
    p.text(legend.right_center(), Align2::RIGHT_CENTER, when, small.clone(), t.text_muted);
    if series.is_empty() {
        let text = tr!("No telemetry radio report (RADIO_STATUS) in this time");
        p.text(rect.center(), Align2::CENTER_CENTER, text, FontId::proportional(t.font_size), t.text_muted);
        return;
    }

    let values = |bars: bool| series.iter().filter(move |s| s.bars == bars).flat_map(|s| s.values.iter().flatten().copied());
    let (mut lo, mut hi) = (0.0, 100.0);
    if trend != 0 {
        let all = || values(true).chain(values(false));
        // Signal under the noise is below 0 dB.
        lo = all().fold(0.0, f64::min);
        hi = all().fold(1.0, f64::max) * 1.1;
    }
    let ticks = nice_ticks(lo, hi, 4);
    hi = ticks.last().copied().unwrap_or(hi).max(hi);
    let y = |v: f64| plot.bottom() - ((v - lo) / (hi - lo)) as f32 * plot.height();
    let tick_font = FontId::proportional(10.0);
    for tick in &ticks {
        p.hline(plot.x_range(), y(*tick), Stroke::new(1.0, t.row_line));
        let text = if trend == 1 {
            bytes(*tick)
        } else {
            ((tick * 1000.0).round() / 1000.0).to_string()
        };
        p.text(pos2(plot.left() - 4.0, y(*tick)), Align2::RIGHT_CENTER, text, tick_font.clone(), t.text_muted);
    }
    let bottom = rect.bottom() - 1.0;
    p.text(
        pos2(plot.left(), bottom),
        Align2::LEFT_BOTTOM,
        format!("−{} min", span / 60),
        tick_font.clone(),
        t.text_muted,
    );
    p.text(
        pos2(plot.right(), bottom),
        Align2::RIGHT_BOTTOM,
        tr!("graph's right edge: the present" => "now"),
        tick_font,
        t.text_muted,
    );

    // Lost packets: their own scale, on the bottom quarter, so a few stand out against 100%.
    let most = values(true).fold(1.0, f64::max);
    let bar = (second - 0.5).max(1.0);
    for s in &series {
        if s.bars {
            for (i, v) in s.values.iter().enumerate() {
                let Some(v) = v.filter(|v| *v > 0.0) else { continue };
                let top = if trend == 0 {
                    plot.bottom() - (v / most) as f32 * plot.height() * 0.25
                } else {
                    y(v)
                };
                let min = pos2(x(i) - bar / 2.0, top);
                p.rect_filled(Rect::from_min_max(min, pos2(min.x + bar, plot.bottom())), 0.0, s.color);
            }
            continue;
        }
        // A missing value breaks the line.
        for (from, run) in runs(&s.values) {
            let points = run.iter().enumerate().map(|(i, v)| pos2(x(from + i), y(v.unwrap_or(0.0)))).collect();
            p.add(egui::Shape::line(points, Stroke::new(1.6, s.color)));
        }
    }
    if let Some(i) = hover {
        let ends = [pos2(x(i), plot.top()), pos2(x(i), plot.bottom())];
        p.extend(egui::Shape::dashed_line(&ends, Stroke::new(1.0, t.text_muted), 3.0, 3.0));
    }
}

/// The stretches without a missing value, and where each starts.
fn runs(values: &[Option<f64>]) -> impl Iterator<Item = (usize, &[Option<f64>])> {
    let mut at = 0;
    values.split(Option::is_none).filter_map(move |run| {
        let from = at;
        at += run.len() + 1;
        (!run.is_empty()).then_some((from, run))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texts() {
        assert_eq!(
            [999.0, 1500.0, 25_000.0, 2.5e6, 2.5e7].map(bytes),
            ["999 B", "1.50 kB", "25.0 kB", "2.50 MB", "25.0 MB"]
        );
        assert_eq!([999, 1000, 1_234_567].map(thousands), ["999", "1,000", "1,234,567"]);
        assert_eq!([None, Some(99.96), Some(99.9)].map(percent), ["–", "100%", "99.9%"]);
        assert_eq!([59_000, 61_000, 3_720_000].map(duration), ["59 s", "1 min 1 s", "1 h 2 min"]);
    }

    #[test]
    fn health_in_a_word() {
        let mut s = LinkStatsSnapshot::default();
        assert_eq!(health(&s).0, Level::None);
        (s.rx_packets, s.quality, s.silence_ms) = (10, Some(96.0), Some(100));
        assert_eq!(health(&s).0, Level::Good);
        s.quality = Some(80.0);
        assert_eq!(health(&s).0, Level::Fair);
        s.silence_ms = Some(3100);
        assert_eq!(health(&s), (Level::Poor, "No packets for 3.1 s".into()));
        s.closed = true;
        assert_eq!(health(&s).1, "Link closed");
    }

    #[test]
    fn trends_break_where_nothing_was_heard() {
        let heard = LinkSecond {
            rx_packets: 9,
            lost: 1,
            ..Default::default()
        };
        let history = [heard, LinkSecond::default(), heard, heard];
        let s = series(0, &history, theme::DEFAULT);
        assert_eq!(s[1].values, [Some(90.0), None, Some(90.0), Some(90.0)]);
        assert_eq!(runs(&s[1].values).map(|(at, r)| (at, r.len())).collect::<Vec<_>>(), [(0, 1), (2, 2)]);
        assert!(series(3, &history, theme::DEFAULT).is_empty(), "no radio");
    }
}
