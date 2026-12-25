//! Live graphs: the vehicle's values over the last seconds (src/panels/tuning/). The Hub records
//! the samples from the first time they are asked for; a graph fetches the new ones while it is
//! drawn, so a hidden tab costs nothing and still has its past when it shows again.

pub mod imu;
pub mod picker;
pub mod tuning;

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::{Duration, Instant};

use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, RichText, Sense, Shape, Stroke, Ui, pos2, vec2};
use mcs_vehicle::graphs::{GraphRequest, GraphSamples};
use mcs_vehicle::hub::Hub;

use crate::registry::Panel;
use crate::theme::{self, Theme};

/// How often new samples are fetched and drawn.
const EVERY: Duration = Duration::from_millis(50);
/// The numbers beside a graph change this often: more can't be read.
const NUMBERS: Duration = Duration::from_millis(200);
/// The Hub forgets a value nobody asked for in 10 minutes.
const KEEP_ASKING: Duration = Duration::from_secs(60);
/// As far back as the Hub keeps samples, ms.
const HISTORY: f64 = 600_000.0;
/// No sample for this long, ms: the line breaks, and the value is not known.
pub const GAP: f64 = 3000.0;
/// Samples summed up together, so a long line is not gone through one by one in every frame.
const BLOCK: usize = 8;

/// Line colors for dark and light themes, told apart with any color vision in this order. A line
/// keeps its number, whatever else is shown.
const DARK: [u32; 8] = [0x338ced, 0xe76624, 0x00a888, 0xd28e05, 0xe24d8b, 0x0aac23, 0x9887ef, 0xeb6263];
const LIGHT: [u32; 8] = [0x257de0, 0xf47230, 0x00b894, 0xf2a600, 0xee7fac, 0x008a17, 0x6a4ce2, 0xec4647];

pub fn line_color(t: Theme, i: usize) -> Color32 {
    let [_, r, g, b] = (if t.light { LIGHT } else { DARK })[i % 8].to_be_bytes();
    Color32::from_rgb(r, g, b)
}

/// One value's samples, the oldest first.
#[derive(Default, Clone)]
pub struct Buffer {
    /// ms on the samples' clock.
    pub t: Vec<f64>,
    /// SI, or the value's fixed unit.
    pub v: Vec<f64>,
    /// Where each whole [`BLOCK`] has its lowest and highest value.
    blocks: Vec<(u8, u8)>,
}

impl Buffer {
    pub fn push(&mut self, t: f64, v: f64) {
        if !v.is_finite() {
            return;
        }
        self.t.push(t);
        self.v.push(v);
        if self.v.len().is_multiple_of(BLOCK) {
            let block = &self.v[self.v.len() - BLOCK..];
            let (mut low, mut high) = (0, 0);
            for (i, v) in block.iter().enumerate() {
                if *v < block[low] {
                    low = i;
                }
                if *v > block[high] {
                    high = i;
                }
            }
            self.blocks.push((low as u8, high as u8));
        }
    }

    pub fn is_empty(&self) -> bool {
        self.t.is_empty()
    }

    /// The first index whose time is after `t`.
    pub fn after(&self, t: f64) -> usize {
        self.t.partition_point(|x| *x <= t)
    }

    /// Forget what is older than `t`: whole blocks, now and then.
    fn trim(&mut self, t: f64) {
        let blocks = self.after(t) / BLOCK;
        if blocks * BLOCK > 1000 {
            self.t.drain(..blocks * BLOCK);
            self.v.drain(..blocks * BLOCK);
            self.blocks.drain(..blocks);
        }
    }

    /// Forget what is newer than `t`.
    fn cut_after(&mut self, t: f64) {
        let len = self.after(t);
        self.t.truncate(len);
        self.v.truncate(len);
        self.blocks.truncate(len / BLOCK);
    }

    /// The value as it was known at `t`; None when nothing came shortly before.
    pub fn at(&self, t: f64) -> Option<f64> {
        let i = self.after(t).checked_sub(1)?;
        (t - self.t[i] <= GAP).then(|| self.v[i])
    }

    /// The average of the `ms` before `t`.
    pub fn mean(&self, t: f64, ms: f64) -> Option<f64> {
        let v = &self.v[self.after(t - ms)..self.after(t)];
        (!v.is_empty()).then(|| v.iter().sum::<f64>() / v.len() as f64)
    }

    /// The index of the sample nearest `t`, searched from `from` on.
    fn nearest(&self, t: f64, from: usize) -> usize {
        let mut i = from;
        while i + 1 < self.t.len() && (self.t[i + 1] - t).abs() <= (self.t[i] - t).abs() {
            i += 1;
        }
        i
    }
}

/// The graph panels: each copy has its own samples and pause.
#[derive(Default)]
pub struct Panels {
    data: BTreeMap<String, tuning::Tuning>,
    pub imu: imu::Imu,
    links: BTreeMap<String, crate::link_stats::LinkStats>,
}

impl Panels {
    pub fn data(&mut self, copy: &str) -> &mut tuning::Tuning {
        self.data.entry(copy.into()).or_default()
    }

    pub fn link(&mut self, copy: &str) -> &mut crate::link_stats::LinkStats {
        self.links.entry(copy.into()).or_default()
    }

    /// Closed, not only hidden: nothing is recorded for them any more.
    pub fn keep(&mut self, is_open: impl Fn(Panel, &str) -> bool) {
        self.data.retain(|copy, _| is_open(Panel::DataGraph, copy));
        self.links.retain(|copy, _| is_open(Panel::LinkStats, copy));
        if !is_open(Panel::Imu, "") {
            self.imu.close();
        }
    }
}

/// The values a hidden graph goes on having recorded.
type Wanted = Option<(u8, Vec<String>)>;

/// One graph panel's samples, by value id.
#[derive(Default)]
pub struct Feed {
    pub buffers: HashMap<String, Buffer>,
    /// The samples' clock at the last fetch.
    pub now: f64,
    /// Another one: the clock started over (another link, a jump in a played log).
    pub epoch: Option<u32>,
    next: u64,
    of: Wanted,
    read: Option<Instant>,
    wanted: Arc<Mutex<Wanted>>,
    asking: bool,
}

impl Feed {
    /// Fetch what is new, when it is time. `hz`: how often the vehicle is asked to send the values
    /// (0: as it does already).
    pub fn read(&mut self, ctx: &egui::Context, hub: &Arc<Hub>, sysid: Option<u8>, ids: &[String], hz: u16) {
        let of = sysid.filter(|_| !ids.is_empty()).map(|id| (id, ids.to_vec()));
        if of != self.of {
            self.buffers.clear();
            (self.next, self.read) = (0, None);
            self.of = of.clone();
            *self.wanted.lock().unwrap_or_else(PoisonError::into_inner) = of.clone();
        }
        let Some((sysid, ids)) = of else { return };
        self.keep_asking(hub);
        if let Some(left) = self.read.and_then(|r| EVERY.checked_sub(r.elapsed())).filter(|l| !l.is_zero()) {
            ctx.request_repaint_after(left);
            return;
        }
        self.read = Some(Instant::now());
        let before = self.now;
        let request = GraphRequest {
            sysid,
            ids,
            after: self.next,
            hz: (hz > 0 && hub.playback().is_none()).then_some(hz),
        };
        self.take(&request.ids, hub.graph_samples(&request));
        // A paused log stands still: nothing to draw until something wakes the window.
        if self.now != before {
            ctx.request_repaint_after(EVERY);
        }
    }

    fn take(&mut self, ids: &[String], s: GraphSamples) {
        if self.epoch != Some(s.epoch) {
            self.buffers.clear();
        }
        (self.epoch, self.now, self.next) = (Some(s.epoch), s.now, s.next);
        for (id, new) in ids.iter().zip(s.series) {
            if new.t.is_empty() {
                continue;
            }
            let b = self.buffers.entry(id.clone()).or_default();
            new.t.into_iter().zip(new.v).for_each(|(t, v)| b.push(t, v));
            b.trim(s.now - HISTORY);
        }
    }

    /// While the tab is hidden or the window minimized nothing is drawn: a thread keeps the Hub
    /// recording, without fetching anything.
    fn keep_asking(&mut self, hub: &Arc<Hub>) {
        if std::mem::replace(&mut self.asking, true) {
            return;
        }
        let (wanted, hub) = (Arc::downgrade(&self.wanted), Arc::downgrade(hub));
        let spawned = std::thread::Builder::new().name("graphs".into()).spawn(move || {
            loop {
                std::thread::sleep(KEEP_ASKING);
                let (Some(wanted), Some(hub)) = (Weak::upgrade(&wanted), Weak::upgrade(&hub)) else {
                    return;
                };
                let of = wanted.lock().unwrap_or_else(PoisonError::into_inner).clone();
                if let Some((sysid, ids)) = of {
                    let after = u64::MAX;
                    hub.graph_samples(&GraphRequest { sysid, ids, after, hz: None });
                }
            }
        });
        if let Err(e) = spawned {
            log::error!("graphs thread could not start: {e}");
        }
    }

    /// The panel was closed: nothing is recorded for it any more.
    pub fn close(&mut self) {
        if self.of.is_some() {
            self.of = None;
            self.buffers.clear();
            *self.wanted.lock().unwrap_or_else(PoisonError::into_inner) = None;
        }
    }

    pub fn get(&self, id: &str) -> Option<&Buffer> {
        self.buffers.get(id).filter(|b| !b.is_empty())
    }
}

/// What a panel's graphs show: one moment and one pointer for all of them.
#[derive(Default)]
pub struct View {
    pub seconds: f64,
    /// The moment it was paused at, on the samples' clock.
    paused: Option<f64>,
    /// Where the pointer is, as a fraction of the time shown (0 the oldest, 1 now).
    pub cursor: Option<f64>,
    /// Found while drawing, for the next frame's graphs.
    pointed: Option<f64>,
    now: f64,
    epoch: Option<u32>,
    /// The moment the numbers are of, while nothing is pointed at, and since when.
    held: Option<(f64, Instant)>,
}

impl View {
    /// Before a frame's graphs.
    pub fn begin(&mut self, feed: &Feed, seconds: u32) {
        self.seconds = f64::from(seconds);
        self.now = feed.now;
        self.pointed = None;
        if self.epoch != feed.epoch {
            // The moment held was of another link, or of another part of a played log.
            (self.epoch, self.paused, self.held) = (feed.epoch, None, None);
        }
        if self.held.is_none_or(|(_, at)| at.elapsed() >= NUMBERS) {
            self.held = Some((self.now, Instant::now()));
        }
    }

    /// After them.
    pub fn end(&mut self, ctx: &egui::Context) {
        if self.cursor != self.pointed {
            self.cursor = self.pointed;
            ctx.request_repaint();
        }
    }

    fn right(&self) -> f64 {
        self.paused.unwrap_or(self.now)
    }

    /// The moment whose numbers are shown: under the pointer, else the newest.
    pub fn moment(&self) -> f64 {
        match (self.cursor, self.paused, self.held) {
            (Some(at), ..) => self.right() - (1.0 - at) * self.seconds * 1000.0,
            (None, None, Some((held, _))) => held,
            _ => self.right(),
        }
    }
}

const WINDOWS: [u32; 6] = [10, 30, 60, 120, 300, 600];
/// Messages a second asked of the vehicle; 0: as it sends them already.
const RATES: [u16; 5] = [0, 5, 10, 25, 50];

/// The choices the graph panels' toolbars share: how much time is shown, how often the vehicle
/// sends the values, pause.
pub fn controls(ui: &mut Ui, seconds: &mut u32, rate: &mut u16, playback: bool, view: &mut View) {
    if !WINDOWS.contains(seconds) {
        *seconds = 30;
    }
    if !RATES.contains(rate) {
        *rate = 0;
    }
    let name = |s: u32| if s < 120 { format!("{s} s") } else { format!("{} min", s / 60) };
    let list = egui::ComboBox::from_id_salt("time").width(70.0).selected_text(name(*seconds));
    let r = list.show_ui(ui, |ui| {
        for s in WINDOWS {
            ui.selectable_value(seconds, s, name(s));
        }
    });
    r.response.on_hover_text("How much time the graph shows. The last 10 minutes are kept");
    let name = |hz: u16| if hz == 0 { "Vehicle's rate".into() } else { format!("{hz} Hz") };
    ui.add_enabled_ui(!playback, |ui| {
        let list = egui::ComboBox::from_id_salt("rate").width(112.0).selected_text(name(*rate));
        let r = list.show_ui(ui, |ui| {
            for hz in RATES {
                ui.selectable_value(rate, hz, name(hz));
            }
        });
        r.response.on_hover_text("How often the vehicle is asked to send the values shown here. Its own rates are slow (2 to 10 a second): for tuning over USB or Wi-Fi pick 25 or 50 Hz. A vehicle that refuses the rate (ArduPlane allows 25 Hz unless SCHED_LOOP_RATE is raised) is asked for half of it. A slow telemetry radio may not keep up. The vehicle's own rate comes back when the graph is hidden or closed.");
    });
    let t = theme::of(ui.ctx());
    let (text, hint) = match view.paused {
        Some(_) => ("▶ Resume", "Go on with the live values"),
        None => ("⏸ Pause", "Hold the graph still to look at it (recording goes on)"),
    };
    let mut b = egui::Button::new(text).min_size(vec2(84.0, 0.0));
    if view.paused.is_some() {
        b = b.fill(t.accent_dim).stroke(Stroke::new(1.0, t.accent));
    }
    if ui.add(b).on_hover_text(hint).clicked() {
        view.paused = if view.paused.is_some() { None } else { Some(view.now) };
    }
}

pub fn nice_ticks(lo: f64, hi: f64, target: usize) -> Vec<f64> {
    if hi <= lo || !(hi - lo).is_finite() {
        return vec![lo];
    }
    let raw = (hi - lo) / target.max(1) as f64;
    let mag = 10f64.powf(raw.log10().floor());
    let steps = [0.5, 1.0, 2.0, 5.0, 10.0].map(|m| m * mag);
    let mut n = steps.iter().position(|s| *s >= raw).unwrap_or(steps.len() - 1);
    // Rounding the step up can leave a single tick: at least two (one step) across the range.
    while n > 0 && (hi - lo) / steps[n] < 2.0 {
        n -= 1;
    }
    let step = steps[n];
    let first = (lo / step).ceil();
    (0..100)
        .map(|i| (first + f64::from(i)) * step)
        .take_while(|v| *v <= hi + step * 1e-9)
        .map(|v| if v.abs() < step * 1e-9 { 0.0 } else { v })
        .collect()
}

struct Axis {
    lo: f64,
    hi: f64,
    ticks: Vec<f64>,
}

/// An axis round the values drawn, at least `least` long, its ends on half steps so it doesn't
/// creep with every sample.
fn axis(min: f64, max: f64, least: f64, target: usize) -> Axis {
    let grow = (least - (max - min)).max(0.0) / 2.0;
    let (min, max) = (min - grow, max + grow);
    let step = match nice_ticks(min, max, target)[..] {
        [a, b, ..] => b - a,
        _ if max > min => max - min,
        _ => 1.0,
    };
    let half = step / 2.0;
    let (lo, hi) = ((min / half).floor() * half, (max / half).ceil() * half);
    // One value over and over, on a half step.
    let hi = if hi > lo { hi } else { lo + half };
    Axis {
        lo,
        hi,
        ticks: nice_ticks(lo, hi, target),
    }
}

/// "−30 s", "−2 min", "now".
fn time_label(s: f64) -> String {
    if s == 0.0 {
        "now".into()
    } else if s >= 120.0 && s % 60.0 == 0.0 {
        format!("−{} min", s / 60.0)
    } else {
        format!("−{s} s")
    }
}

/// A sample drawn; `starts`: nothing came for a while before it, so the line starts anew.
struct Point {
    t: f64,
    v: f64,
    starts: bool,
}

/// The samples `from..to` as drawn on columns `column` ms wide: with more than a few per column,
/// the lowest and highest of each, in their order.
fn thin(b: &Buffer, from: usize, to: usize, column: f64, out: &mut Vec<Point>) {
    out.clear();
    let first = b.t.get(from).copied().unwrap_or(0.0);
    let all = b.t[from..to].last().is_none_or(|last| (to - from) as f64 * column <= 2.0 * (last - first));
    // Columns of the clock, not of the window: they hold the same samples while it moves on.
    let of = |i: usize| (b.t[i] / column).floor();
    let mut last = f64::NEG_INFINITY;
    let mut i = from;
    while i < to {
        let (mut low, mut high, mut next) = (i, i, i + 1);
        if !all {
            next = i;
            let here = of(i);
            while next < to && of(next) == here {
                let whole = next.is_multiple_of(BLOCK) && next + BLOCK <= to && b.t[next + BLOCK - 1] - b.t[next] <= column.min(GAP);
                let (l, h, n) = match b.blocks.get(next / BLOCK) {
                    Some(&(l, h)) if whole => (next + usize::from(l), next + usize::from(h), BLOCK),
                    _ => (next, next, 1),
                };
                if b.v[l] < b.v[low] {
                    low = l;
                }
                if b.v[h] > b.v[high] {
                    high = h;
                }
                next += n;
            }
        }
        let both = [low.min(high), low.max(high)];
        for &k in &both[usize::from(low == high)..] {
            out.push(Point {
                t: b.t[k],
                v: b.v[k],
                starts: b.t[k] - last > GAP,
            });
            last = b.t[k];
        }
        last = b.t[next - 1];
        i = next;
    }
}

pub struct Line<'a> {
    pub samples: Option<&'a Buffer>,
    pub color: Color32,
    /// What is shown is the sample times this (display units).
    pub factor: f64,
}

const LEFT: f32 = 46.0;
const RIGHT: f32 = 8.0;
const TOP: f32 = 6.0;
const BOTTOM: f32 = 4.0;
const TIMES: f32 = 14.0;
const TIME_STEPS: [f64; 8] = [1.0, 2.0, 5.0, 10.0, 15.0, 30.0, 60.0, 120.0];

/// Lines over the last seconds, filling the room there is. Time runs to the right edge: now, or
/// the moment it was paused. `least`: the smallest range the axis spans, so noise in the last
/// digit isn't blown up. `times`: with the time axis' labels.
pub fn plot(ui: &mut Ui, view: &mut View, lines: &[Line], least: f64, times: bool) {
    let (rect, response) = ui.allocate_exact_size(ui.available_size().max(vec2(60.0, 30.0)), Sense::hover());
    if !ui.is_rect_visible(rect) {
        return;
    }
    let t = theme::of(ui.ctx());
    let inner = Rect::from_min_max(rect.min + vec2(LEFT, TOP), rect.max - vec2(RIGHT, BOTTOM + if times { TIMES } else { 0.0 }));
    let inner = inner
        .with_max_x(inner.right().max(inner.left() + 1.0))
        .with_max_y(inner.bottom().max(inner.top() + 1.0));
    if let Some(p) = response.hovered().then(|| ui.input(|i| i.pointer.latest_pos())).flatten() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
        view.pointed = Some(f64::from((p.x - inner.left()) / inner.width()).clamp(0.0, 1.0));
    }
    let p = ui.painter_at(rect);
    let end = view.right();
    let span = view.seconds * 1000.0;
    let start = end - span;

    let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
    let mut drawn = Vec::with_capacity(lines.len());
    for l in lines {
        let Some(b) = l.samples else { continue };
        // With one before them, so the line comes in from the edge.
        let (from, to) = (b.after(start).saturating_sub(1), b.after(end));
        if to <= from {
            continue;
        }
        let mut points = Vec::new();
        thin(b, from, to, span / f64::from(inner.width()), &mut points);
        for q in points.iter().filter(|q| q.t >= start) {
            lo = lo.min(q.v * l.factor);
            hi = hi.max(q.v * l.factor);
        }
        drawn.push((l, b, points));
    }
    let axis = if lo > hi {
        axis(0.0, 1.0, 0.0, 2)
    } else {
        axis(lo, hi, least, ((inner.height() / 32.0) as usize).max(2))
    };
    let x = |at: f64| inner.left() + ((at - start) / span) as f32 * inner.width();
    let y = |v: f64| inner.bottom() - ((v - axis.lo) / (axis.hi - axis.lo)) as f32 * inner.height();

    let grid = Stroke::new(1.0, t.row_line);
    let font = FontId::proportional(11.0);
    let step = if let [a, b, ..] = axis.ticks[..] { b - a } else { 1.0 };
    let places = (-(step.log10() + 1e-9).floor()).clamp(0.0, 6.0) as usize;
    for tick in &axis.ticks {
        let at = y(*tick).round() + 0.5;
        p.hline(inner.x_range(), at, grid);
        if !drawn.is_empty() {
            p.text(
                pos2(inner.left() - 5.0, at),
                Align2::RIGHT_CENTER,
                format!("{tick:.places$}"),
                font.clone(),
                t.text_muted,
            );
        }
    }
    let most = f64::from(inner.width() / 70.0).max(2.0);
    let every = TIME_STEPS.into_iter().find(|s| view.seconds / s <= most).unwrap_or(120.0);
    let mut s = 0.0;
    while s <= view.seconds {
        let at = x(end - s * 1000.0).round() + 0.5;
        p.vline(at, inner.y_range(), grid);
        if times {
            let anchor = if s == 0.0 {
                Align2::RIGHT_BOTTOM
            } else if s >= view.seconds {
                Align2::LEFT_BOTTOM
            } else {
                Align2::CENTER_BOTTOM
            };
            let text = if s == 0.0 && view.paused.is_some() { "paused".into() } else { time_label(s) };
            p.text(pos2(at, rect.bottom() - 1.0), anchor, text, font.clone(), t.text_muted);
        }
        s += every;
    }

    let clip = p.with_clip_rect(inner.expand2(vec2(0.0, 2.0)).intersect(p.clip_rect()));
    for (l, _, points) in &drawn {
        let stroke = Stroke::new(2.0, l.color);
        let mut run: Vec<Pos2> = Vec::with_capacity(points.len());
        for q in points {
            if q.starts && !run.is_empty() {
                clip.add(line(std::mem::take(&mut run), stroke));
            }
            run.push(pos2(x(q.t), y(q.v * l.factor)));
        }
        clip.add(line(run, stroke));
    }

    let Some(at) = view.cursor else { return };
    let moment = start + at * span;
    p.vline(x(moment), inner.y_range(), Stroke::new(1.0, t.text_muted));
    for (l, b, _) in &drawn {
        if let Some(v) = b.at(moment) {
            p.circle(pos2(x(moment), y(v * l.factor)), 4.0, l.color, Stroke::new(2.0, t.bg_panel));
        }
    }
}

/// A single sample shows as a dot.
fn line(points: Vec<Pos2>, stroke: Stroke) -> Shape {
    match points[..] {
        [p] => Shape::circle_filled(p, stroke.width / 2.0, stroke.color),
        _ => Shape::line(points, stroke),
    }
}

/// A line's entry over its graph: its color, its name and its value.
pub fn key(ui: &mut Ui, color: Color32, name: &str, value: &str, unit: &str) -> egui::Response {
    let t = theme::of(ui.ctx());
    let format = |font, c| egui::TextFormat::simple(font, c);
    let (normal, bold) = (FontId::proportional(t.font_size), theme::bold(t.font_size));
    let mut job = egui::text::LayoutJob::default();
    job.append(name, 14.0, format(normal.clone(), t.text));
    // Room for the usual values, so the ones after it don't shift with every digit.
    job.append(&format!("{value:\u{2007}>5}"), 4.0, format(bold, t.text));
    if !unit.is_empty() {
        job.append(unit, 4.0, format(normal, t.text_muted));
    }
    let r = ui.add(egui::Label::new(job).extend());
    let swatch = Rect::from_center_size(pos2(r.rect.left() + 5.0, r.rect.center().y), vec2(10.0, 3.0));
    ui.painter().rect_filled(swatch, 1.0, color);
    r
}

/// The line under the graphs. Its room is always there, so nothing moves.
pub fn note(ui: &mut Ui, rect: Rect, text: &str) {
    let builder = egui::UiBuilder::new().max_rect(rect.shrink2(vec2(2.0, 0.0)));
    ui.scope_builder(builder.layout(egui::Layout::left_to_right(egui::Align::Center)), |ui| {
        let size = theme::of(ui.ctx()).font_size * 0.85;
        let r = ui.add(egui::Label::new(RichText::new(text).size(size).weak()).truncate());
        if !text.is_empty() {
            r.on_hover_text(text);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    pub fn steady(v: f64, from: i32, to: i32, every: usize) -> Buffer {
        let mut b = Buffer::default();
        (from..=to).step_by(every).for_each(|t| b.push(t.into(), v));
        b
    }

    fn answer(epoch: u32, now: f64, t: &[f64], v: &[f64]) -> GraphSamples {
        GraphSamples {
            epoch,
            now,
            next: 1,
            series: vec![mcs_vehicle::graphs::GraphSeries { t: t.to_vec(), v: v.to_vec() }],
        }
    }

    #[test]
    fn a_feed_adds_what_is_new_and_starts_over_on_another_epoch() {
        let (mut f, ids) = (Feed::default(), ["a".to_string()]);
        f.take(&ids, answer(1, 200.0, &[100.0, 200.0], &[1.0, f64::NAN]));
        f.take(&ids, answer(1, 300.0, &[300.0], &[3.0]));
        assert_eq!(f.get("a").unwrap().t, [100.0, 300.0]);
        let long = steady(5.0, 1000, 120_000, 50);
        f.take(&ids, answer(1, 120_000.0, &long.t, &long.v));
        f.take(&ids, answer(1, 700_000.0, &[700_000.0], &[6.0]));
        let b = f.get("a").unwrap();
        assert!(b.t[0] > 99_000.0 && b.blocks.len() == b.t.len() / BLOCK);
        f.take(&ids, answer(2, 50.0, &[50.0], &[9.0]));
        assert_eq!(f.get("a").unwrap().v, [9.0]);
    }

    #[test]
    fn a_value_is_the_last_one_before_and_unknown_after_a_gap() {
        let mut b = Buffer::default();
        b.push(1000.0, 1.0);
        b.push(2000.0, 2.0);
        assert_eq!([999.0, 1999.0, 2500.0, 6000.0].map(|t| b.at(t)), [None, Some(1.0), Some(2.0), None]);
        assert_eq!(
            [(2500.0, 5000.0), (2500.0, 1000.0), (9000.0, 1000.0)].map(|(t, ms)| b.mean(t, ms)),
            [Some(1.5), Some(2.0), None]
        );
    }

    /// Every column's extremes, and so every spike, are drawn; the blocks change nothing.
    #[test]
    fn thinning_keeps_the_extremes_and_the_gaps() {
        let mut b = Buffer::default();
        for i in 0..20_000_u32 {
            let t = f64::from(i) * 20.0 + if i >= 9_000 { 10_000.0 } else { 0.0 };
            let v = f64::from(i.wrapping_mul(2_654_435_761) >> 20);
            b.push(t, if i == 7_777 { 1e6 } else { v });
        }
        let column = 700.0;
        let mut points = Vec::new();
        thin(&b, 3, 19_990, column, &mut points);
        assert!(points.len() < 1300, "{}", points.len());
        assert!(points.iter().any(|p| p.v == 1e6) && points.is_sorted_by(|a, b| a.t < b.t));
        assert_eq!(points.iter().filter(|p| p.starts).count(), 2);
        let mut sums: std::collections::BTreeMap<i64, (f64, f64)> = Default::default();
        for i in 3..19_990 {
            let c = sums.entry((b.t[i] / column) as i64).or_insert((f64::MAX, f64::MIN));
            *c = (c.0.min(b.v[i]), c.1.max(b.v[i]));
        }
        let lows: f64 = points.iter().map(|p| p.v).fold(f64::MAX, f64::min);
        assert_eq!(lows, sums.values().map(|c| c.0).fold(f64::MAX, f64::min));
        thin(&b, 0, 5, 10.0, &mut points);
        assert_eq!(points.len(), 5);
    }

    #[test]
    fn axes_have_room_and_even_ticks() {
        let a = axis(1.0, 1.01, 1.0, 3);
        assert!(a.lo <= 0.51 && a.hi >= 1.5 && a.ticks.len() >= 2);
        let a = axis(3.0, 3.0, 0.0, 4);
        assert!(a.hi > a.lo);
        assert_eq!(nice_ticks(0.0, 100.0, 4), [0.0, 50.0, 100.0]);
        assert_eq!([0.0, 30.0, 120.0, 90.0, 1.5].map(time_label), ["now", "−30 s", "−2 min", "−90 s", "−1.5 s"]);
    }
}
