//! The GPS at a glance (src/system/GpsPlot.tsx, BasePlot.tsx): a precision scatter (recent
//! positions around their average, rings at round distances, colored by fix type: the cloud
//! shrinks to a dot when RTK Fixed takes hold) beside the fix type and satellite count over time.

use mcs_ui::tr;
use std::f64::consts::TAU;

use egui::{self, Align2, Color32, FontId, Id, LayerId, Order, Pos2, Rect, Response, RichText, Sense, Shape, Stroke, StrokeKind, Ui, pos2, vec2};

use super::super::widgets;
use super::track::{self, FixClass, GpsSample, HISTORY_S, LEGEND, LocalPoint, SAMPLE_HZ, fix_class};
use super::{RtkInject, page, show};
use crate::Env;
use mcs_ui::theme::{self, Theme};

const TICK: FontId = FontId::proportional(10.0);

fn color(t: &Theme, c: FixClass) -> Color32 {
    match c {
        FixClass::Rtk => t.accent,
        // The app's --mcs-accent (src/core/theme.ts).
        FixClass::Float if t.light => Color32::from_rgb(0x00, 0x52, 0x9b),
        FixClass::Float => Color32::from_rgb(0x5f, 0xb0, 0xf0),
        FixClass::Dgps => t.text_muted,
        FixClass::ThreeD => t.warn,
        FixClass::None => t.danger,
    }
}

impl RtkInject {
    pub(super) fn vehicle_gps(&mut self, ui: &mut Ui, env: Env<'_>) {
        widgets::heading(ui, tr!("Vehicle GPS"));
        let t = theme::of(ui.ctx());
        let Some((snapshot, v)) = env.snapshot.zip(env.v).filter(|(_, v)| v.connected) else {
            widgets::muted(ui, tr!("No vehicle connected."));
            return;
        };
        let of = (snapshot.link, v.sysid);
        let any = !self.vehicle.of(of).is_empty();
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 16.0;
            let (class, label) = fix_class(v.gps_fix);
            chip(ui, color(&t, class), label);
            let value = |ui: &mut Ui, name: &str, value: String| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    ui.colored_label(t.text_muted, name);
                    ui.label(value);
                });
            };
            value(ui, tr!("Satellites"), satellites(v.gps_sats));
            value(ui, "HDOP", hdop(v.gps_hdop));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let clear = ui.add_enabled(any, egui::Button::new(tr!("button: start the plots over" => "Clear")));
                if clear.on_hover_text(tr!("Start the plots over (after moving the vehicle, say)")).clicked() {
                    self.vehicle.clear();
                }
                ui.add_space(12.0);
                let hint = tr!("Every position of the last minute" | "Every position of the last {n} minutes" % MINUTES);
                if page::toggle(ui, tr!("scatter plot: every position kept" => "All"), self.all)
                    .on_hover_text(hint)
                    .clicked()
                {
                    self.all = true;
                }
                let hint = tr!("The positions since the fix type last changed");
                if page::toggle(ui, tr!("This fix"), !self.all).on_hover_text(hint).clicked() {
                    self.all = false;
                }
            });
        });
        ui.add_space(6.0);
        let samples = self.vehicle.of(of);
        if samples.is_empty() {
            widgets::muted(ui, tr!("Waiting for a position…"));
        } else {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 20.0;
                scatter(ui, "vehicle", if self.all { samples } else { track::current_run(samples) });
                timeline(ui, samples);
            });
        }
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 5.0;
            for (class, label) in LEGEND {
                dot(ui, color(&t, class));
                ui.label(RichText::new(label.tr()).size(12.0).color(t.text_muted));
                ui.add_space(9.0);
            }
        });
    }

    /// The fixes the base's survey-in averages.
    pub(super) fn base_plot(&self, ui: &mut Ui) {
        if !self.status.can_configure {
            return;
        }
        let text = match &self.status.base_fix {
            Some(f) => tr!(
                "Base fixes: {satellites} satellites, horizontal accuracy ±{accuracy}",
                satellites = f.satellites,
                accuracy = show::short(f.h_acc_m, 2)
            ),
            None => tr!("No fixes from the base yet.").into(),
        };
        ui.add_space(4.0);
        ui.label(RichText::new(text).size(12.0).color(theme::of(ui.ctx()).text_muted));
        scatter(ui, "base", self.base.of(&self.status));
    }
}

fn satellites(n: u8) -> String {
    if n == 255 { "–".into() } else { n.to_string() }
}

fn hdop(h: f32) -> String {
    if h >= 99.0 { "–".into() } else { format!("{h:.2}") }
}

fn dot(ui: &mut Ui, color: Color32) {
    let (r, _) = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
    ui.painter().circle_filled(r.center(), 5.0, color);
}

fn chip(ui: &mut Ui, color: Color32, label: &str) {
    let frame = egui::Frame::new().stroke(Stroke::new(1.0, color)).corner_radius(10.0);
    frame.inner_margin(egui::Margin::symmetric(10, 2)).show(ui, |ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        dot(ui, color);
        ui.label(RichText::new(label).font(theme::semibold(13.0)).color(color));
    });
}

/// What is under the pointer, above the point itself.
fn tip(ui: &Ui, at: Pos2, title: &str, line: &str, ago: &str) {
    let t = theme::of(ui.ctx());
    let painter = ui.ctx().layer_painter(LayerId::new(Order::Tooltip, Id::unique("rtk plot tip")));
    let text = [
        painter.layout_no_wrap(title.into(), theme::bold(12.0), t.text),
        painter.layout_no_wrap(line.into(), FontId::proportional(12.0), t.text),
        painter.layout_no_wrap(ago.into(), FontId::proportional(12.0), t.text_muted),
    ];
    let width = text.iter().map(|g| g.size().x).fold(0.0, f32::max);
    let height = text.iter().map(|g| g.size().y + 2.0).sum::<f32>() - 2.0;
    let size = vec2(width + 16.0, height + 8.0);
    let rect = Rect::from_min_size(pos2(at.x - size.x / 2.0, at.y - 10.0 - size.y), size);
    let screen = ui.ctx().content_rect();
    let rect = rect.translate(vec2((screen.left() - rect.left()).max(0.0), (screen.top() - rect.top()).max(0.0)));
    painter.rect(rect, 4.0, t.bg_raised, Stroke::new(1.0, t.border), StrokeKind::Inside);
    let mut y = rect.top() + 4.0;
    for g in text {
        let h = g.size().y;
        painter.galley(pos2(rect.left() + 8.0, y), g, t.text);
        y += h + 2.0;
    }
}

/// The part of a plot nearest the pointer: the item with the least `far`, if within `reach`.
fn nearest<'a, T>(r: &Response, items: &'a [T], reach: f32, far: impl Fn(&T, Pos2) -> f32) -> Option<&'a T> {
    let at = r.hover_pos()?;
    let best = items.iter().map(|i| (far(i, at), i)).min_by(|a, b| a.0.total_cmp(&b.0))?;
    (best.0 <= reach).then_some(best.1)
}

const SIZE: f32 = 240.0;

/// `HISTORY_S` in minutes.
const MINUTES: u64 = (HISTORY_S / 60.0) as u64;

fn scatter(ui: &mut Ui, tag: &str, samples: &[GpsSample]) {
    let Some(s) = track::spread(samples) else { return };
    let (Some(oldest), Some((newest, older))) = (samples.first(), s.points.split_last()) else {
        return;
    };
    let t = theme::of(ui.ctx());
    let (extent, rings) = track::rings(s.max);
    let dist = |m: f64| show::short(m, track::ring_decimals(extent / 10.0));
    ui.vertical(|ui| {
        ui.set_width(SIZE);
        let (rect, _) = ui.allocate_exact_size(vec2(SIZE, SIZE), Sense::hover());
        let r = ui.interact(rect, Id::unique(("rtk scatter", tag)), Sense::hover());
        let p = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
        p.rect(rect, 6.0, t.bg_input, Stroke::new(1.0, t.border), StrokeKind::Inside);
        let c = rect.center();
        let px = f64::from(SIZE / 2.0 - 14.0) / extent;
        let at = |e: f64, n: f64| c + vec2((e * px) as f32, (-n * px) as f32);
        let axis = Stroke::new(1.0, t.row_line);
        p.vline(c.x, rect.shrink(6.0).y_range(), axis);
        p.hline(rect.shrink(6.0).x_range(), c.y, axis);
        p.text(
            pos2(c.x + 4.0, rect.top() + 14.0),
            Align2::LEFT_BOTTOM,
            tr!("compass point" => "N"),
            TICK,
            t.text_muted,
        );
        for ring in rings {
            let circle: Vec<Pos2> = (0..=90)
                .map(|i| f64::from(i) / 90.0 * TAU)
                .map(|a| at(ring * a.cos(), ring * a.sin()))
                .collect();
            p.extend(Shape::dashed_line(&circle, Stroke::new(1.0, t.border), 3.0, 3.0));
            let r = (ring * px) as f32;
            if r >= 28.0 {
                let label = show::short(ring, track::ring_decimals(ring));
                p.text(c + vec2(r * 0.707 + 3.0, -r * 0.707 - 3.0), Align2::LEFT_BOTTOM, label, TICK, t.text_muted);
            }
        }
        p.circle_filled(c, (s.cep50 * px) as f32, t.accent.gamma_multiply(0.18));
        // Older ones fainter.
        let (t0, span) = (oldest.t, (newest.sample.t - oldest.t).max(0.001));
        for q in older {
            let fresh = 0.25 + 0.75 * ((q.sample.t - t0) / span) as f32;
            p.circle_filled(at(q.e, q.n), 2.5, color(&t, fix_class(q.sample.fix).0).gamma_multiply(fresh));
        }
        let c = color(&t, fix_class(newest.sample.fix).0);
        p.circle(at(newest.e, newest.n), 5.0, c, Stroke::new(2.0, t.bg_input));
        if let Some(h) = nearest(&r, &s.points, 12.0, |q: &LocalPoint, m| at(q.e, q.n).distance(m)) {
            let on = at(h.e, h.n);
            p.circle_stroke(on, 7.0, Stroke::new(2.0, t.text));
            let ew = if h.e >= 0.0 {
                tr!("compass point" => "E")
            } else {
                tr!("compass point" => "W")
            };
            let ns = if h.n >= 0.0 {
                tr!("compass point" => "N")
            } else {
                tr!("compass point" => "S")
            };
            let offset = format!("{} {ew}, {} {ns}", dist(h.e.abs()), dist(h.n.abs()));
            tip(ui, on, fix_class(h.sample.fix).1, &offset, &show::ago(track::now() - h.sample.t));
        }
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let small = |ui: &mut Ui, text: &str, color| ui.label(RichText::new(text).size(12.0).color(color));
            for (name, m) in [(tr!("Half within"), s.cep50), (tr!("95% within"), s.r95)] {
                small(ui, name, t.text_muted);
                small(ui, &dist(m), t.text);
                ui.add_space(6.0);
            }
        });
        let n = samples.len() as u64;
        let count = tr!("{n} position" | "{n} positions" % n);
        ui.label(RichText::new(show::count(n, &count)).size(12.0).color(t.text_muted));
    });
}

const WIDTH: f32 = 340.0;
const GUTTER: f32 = 22.0;
const BAND: f32 = 12.0;
const SATS: f32 = 80.0;

/// Samples further apart than this are a gap, not a line.
const GAP: f64 = 3.0 / SAMPLE_HZ;

/// The fix band: a run of one class is one piece; a gap in the samples breaks it.
fn band(samples: &[GpsSample]) -> Vec<(f64, f64, FixClass)> {
    let mut runs: Vec<(f64, f64, FixClass)> = Vec::new();
    let mut last = f64::NEG_INFINITY;
    for (i, s) in samples.iter().enumerate() {
        let class = fix_class(s.fix).0;
        let to = samples.get(i + 1).map_or(s.t + 1.0 / SAMPLE_HZ, |n| n.t).min(s.t + GAP);
        match runs.last_mut() {
            Some(run) if run.2 == class && s.t - last <= GAP => run.1 = to,
            _ => runs.push((s.t, to, class)),
        }
        last = s.t;
    }
    runs
}

fn timeline(ui: &mut Ui, samples: &[GpsSample]) {
    let Some(newest) = samples.last() else { return };
    let t = theme::of(ui.ctx());
    // The right edge is "now": the newest sample is drawn as old as it is.
    let end = track::now().max(newest.t);
    ui.vertical(|ui| {
        ui.set_width(WIDTH);
        let label = tr!("Fix type, satellites: last minute" | "Fix type, satellites: last {n} minutes" % MINUTES);
        ui.label(RichText::new(label).size(12.0).color(t.text_muted));
        ui.add_space(4.0);
        let (rect, r) = ui.allocate_exact_size(vec2(WIDTH, BAND + SATS + 24.0), Sense::hover());
        let p = ui.painter();
        let left = rect.left() + GUTTER;
        let x = |at: f64| rect.right() - ((end - at) / HISTORY_S) as f32 * (WIDTH - GUTTER);
        let known = samples.iter().map(|s| s.sats).filter(|n| *n != 255).max().unwrap_or(0);
        let top = f32::from(known.max(12)).div_euclid(5.0) * 5.0;
        let top = if top < f32::from(known.max(12)) { top + 5.0 } else { top };
        let y = |n: f32| rect.top() + BAND + 10.0 + (1.0 - n / top) * (SATS - 4.0);
        for (from, to, class) in band(samples) {
            let (a, b) = (x(from).max(left), x(to).min(rect.right()));
            let piece = Rect::from_min_size(pos2(a, rect.top()), vec2((b - a - 1.0).max(1.0), BAND));
            p.rect_filled(piece, 3.0, color(&t, class));
        }
        for n in [0.0, top / 2.0, top] {
            p.hline(left..=rect.right(), y(n), Stroke::new(1.0, t.row_line));
            p.text(pos2(left - 4.0, y(n)), Align2::RIGHT_CENTER, n, TICK, t.text_muted);
        }
        let line = Stroke::new(2.0, t.text);
        // A gap, or a count not known, breaks it.
        for run in samples.chunk_by(|a, b| a.sats != 255 && b.sats != 255 && b.t - a.t <= GAP) {
            let points = run.iter().map(|s| pos2(x(s.t).max(left), y(s.sats.into()))).collect();
            p.add(Shape::line(points, line));
        }
        p.text(
            pos2(left, rect.bottom()),
            Align2::LEFT_BOTTOM,
            tr!("−{minutes} min", minutes = MINUTES),
            TICK,
            t.text_muted,
        );
        p.text(
            rect.right_bottom(),
            Align2::RIGHT_BOTTOM,
            tr!("graph's right edge: the present" => "now"),
            TICK,
            t.text_muted,
        );
        let reach = (GAP / HISTORY_S) as f32 * (WIDTH - GUTTER);
        if let Some(h) = nearest(&r, samples, reach, |s, m| (x(s.t) - m.x).abs()) {
            let at = x(h.t);
            p.vline(at, rect.top()..=rect.top() + BAND + SATS + 10.0, Stroke::new(1.0, t.text_muted));
            if h.sats != 255 {
                p.circle_stroke(pos2(at, y(h.sats.into())), 4.0, line);
            }
            let line = tr!("{sats} satellites, HDOP {hdop}", sats = satellites(h.sats), hdop = hdop(h.hdop));
            tip(ui, pos2(at, rect.top()), fix_class(h.fix).1, &line, &show::ago(end - h.t));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_band_piece_per_run() {
        let s = |t, fix| GpsSample {
            t,
            lat: 0.0,
            lon: 0.0,
            fix,
            sats: 10,
            hdop: 1.0,
        };
        let runs = band(&[s(0.0, 3), s(0.5, 2), s(1.0, 6), s(1.5, 6), s(10.0, 6)]);
        assert_eq!(runs, [(0.0, 1.0, FixClass::ThreeD), (1.0, 3.0, FixClass::Rtk), (10.0, 10.5, FixClass::Rtk)]);
    }
}
