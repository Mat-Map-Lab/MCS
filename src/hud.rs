//! The HUD: the app's widgets at their default places (src/panels/hud/). The attitude is carried
//! on between messages, so the horizon turns smoothly at any rate they come in.

use std::f32::consts::TAU;
use std::time::{Duration, Instant};

use eframe::egui::emath::Rot2;
use eframe::egui::epaint::TextShape;
use eframe::egui::{self, Align, Color32, Mesh, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, Vec2, pos2, vec2};
use mcs_vehicle::vehicle::{AirspeedSource, VehicleClass, VehicleState};

use crate::messages::Message;
use crate::motion::{self, Attitude, Fix, Motion};
use crate::theme;
use crate::units::{self, Quantity, Units};

const fn hex(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

const GREEN: Color32 = hex(0x27a33a);
const YELLOW: Color32 = hex(0xd9a400);
const RED: Color32 = hex(0xc8221a);
const GRAY: Color32 = hex(0x5d6168);
/// A value shown but not used by the autopilot.
const DIMMED: Color32 = hex(0x8a9099);
const TARGET: Color32 = hex(0x30e060);
const WHITE: Color32 = Color32::WHITE;

/// How long the vehicle's last message shows, and ARMED after arming.
pub const MESSAGE: Duration = Duration::from_secs(8);
const ARMED: Duration = Duration::from_secs(5);

#[derive(Default)]
pub struct Hud {
    of: Option<u8>,
    motion: Motion,
    armed: Option<Instant>,
}

/// Draws in a box of its own, turned about its origin.
struct Pen<'a> {
    p: &'a Painter,
    at: Pos2,
    turn: Rot2,
}

impl Pen<'_> {
    fn to(&self, x: f32, y: f32) -> Pos2 {
        self.at + self.turn * vec2(x, y)
    }

    fn line(&self, points: &[(f32, f32)], width: f32, color: Color32) {
        let points = points.iter().map(|(x, y)| self.to(*x, *y)).collect();
        self.p.add(Shape::line(points, Stroke::new(width, color)));
    }

    /// Boxes are never turned.
    fn fill(&self, x: f32, y: f32, w: f32, h: f32, color: Color32) {
        self.p.rect_filled(Rect::from_min_size(self.at + vec2(x, y), vec2(w, h)), 0.0, color);
    }

    fn frame(&self, x: f32, y: f32, w: f32, h: f32, width: f32, color: Color32) {
        let r = Rect::from_min_size(self.at + vec2(x, y), vec2(w, h));
        self.p.rect_stroke(r, 0.0, Stroke::new(width, color), StrokeKind::Middle);
    }

    fn shape(&self, points: &[(f32, f32)], fill: Color32, line: Stroke) {
        let points = points.iter().map(|(x, y)| self.to(*x, *y)).collect();
        self.p.add(Shape::convex_polygon(points, fill, line));
    }

    fn plain(&self, s: &str, x: f32, y: f32, align: Align, font: egui::FontId, color: Color32) {
        self.write(s, x, y, align, font, color, false);
    }

    /// With a dark edge, so it reads on sky and ground.
    fn text(&self, s: &str, x: f32, y: f32, align: Align, font: egui::FontId, color: Color32) {
        self.write(s, x, y, align, font, color, true);
    }

    #[expect(clippy::too_many_arguments, reason = "a text and how it looks")]
    fn write(&self, s: &str, x: f32, y: f32, align: Align, font: egui::FontId, color: Color32, edge: bool) {
        let g = self.p.layout_no_wrap(s.to_owned(), font, Color32::PLACEHOLDER);
        let left = g.size().x * align.to_factor();
        let at = self.to(x, y) - self.turn * vec2(left, g.size().y / 2.0);
        let draw = |by: Vec2, color| {
            let mut t = TextShape::new(at + by, g.clone(), color);
            t.angle = self.turn.angle();
            self.p.add(t);
        };
        if edge {
            let dark = Color32::from_black_alpha(120);
            for (dx, dy) in [
                (1.2, 0.0),
                (-1.2, 0.0),
                (0.0, 1.2),
                (0.0, -1.2),
                (0.9, 0.9),
                (-0.9, 0.9),
                (0.9, -0.9),
                (-0.9, -0.9),
            ] {
                draw(vec2(dx, dy), dark);
            }
        }
        draw(Vec2::ZERO, color);
    }
}

fn size(k: f32, px: f32) -> f32 {
    (px * k).round().max(7.0)
}

fn font(k: f32, px: f32) -> egui::FontId {
    theme::semibold(size(k, px))
}

fn bold(k: f32, px: f32) -> egui::FontId {
    theme::bold(size(k, px))
}

/// A widget's box: its center as a share of the HUD, all of it on the HUD.
fn placed(hud: Rect, x: f32, y: f32, w: f32, h: f32) -> Rect {
    let place = |share: f32, whole: f32, own: f32| (share * whole - own / 2.0).min(whole - own).max(0.0);
    Rect::from_min_size(hud.min + vec2(place(x, hud.width(), w), place(y, hud.height(), h)), vec2(w, h))
}

/// Tick marks of a scale from `from` to `to`.
fn ticks(from: f32, to: f32, step: f32) -> impl Iterator<Item = f32> {
    // Counted: at a huge value adding the step no longer changes it.
    let (first, n) = ((from / step).ceil(), ((to - from) / step).ceil() as usize + 1);
    (0..n).map(move |i| (first + i as f32) * step).filter(move |t| *t <= to)
}

fn flight_path_offset(v: &VehicleState, [roll, pitch, _]: [f32; 3], ppd: f32) -> Option<Vec2> {
    let fp = v.flight_path.as_ref()?;
    let drift = (fp.course - v.heading + 540.0).rem_euclid(360.0) - 180.0;
    let at = vec2(drift.clamp(-20.0, 20.0), (pitch - fp.angle).clamp(-20.0, 20.0)) * ppd;
    Some(Rot2::from_angle(-roll.to_radians()) * at)
}

impl Hud {
    /// The selected vehicle's state (every one, whether or not the panel shows).
    pub fn update(&mut self, v: Option<&VehicleState>, at: Instant) {
        let sysid = v.map(|v| v.sysid);
        if sysid != self.of {
            *self = Self {
                of: sysid,
                ..Default::default()
            };
        }
        let Some(v) = v else { return };
        let nowhere = Fix {
            lat: 0.0,
            lon: 0.0,
            alt: 0.0,
            velocity: [0.0; 3],
        };
        let attitude = Attitude {
            angles: [v.roll, v.pitch, v.yaw].map(f64::from),
            rates: [v.roll_rate, v.pitch_rate, v.yaw_rate].map(f64::from),
        };
        self.motion.update(nowhere, attitude, at);
        self.armed = if v.armed { self.armed.or(Some(at)) } else { None };
    }

    pub fn ui(&self, ui: &mut egui::Ui, v: Option<&VehicleState>, message: Option<&Message>) {
        let (rect, _) = ui.allocate_exact_size(ui.available_size(), egui::Sense::hover());
        let p = ui.painter_at(rect);
        let now = Instant::now();
        let smooth = motion::hud_smoothing();
        let angles = self.motion.shown_smooth(now, smooth).map_or([0.0; 3], |p| p.angles.map(|a| a as f32));
        self.draw(&p, rect, v, angles, message, now, &units::of(ui.ctx()), true);
        if smooth && self.motion.changing(now) {
            ui.ctx().request_repaint();
        }
        // The clock, and what goes away after a while.
        ui.ctx().request_repaint_after(Duration::from_secs(1));
    }

    /// Over the 3D view out of the vehicle, turned as that is.
    pub fn over(&self, ui: &egui::Ui, rect: Rect, v: Option<&VehicleState>, message: Option<&Message>, angles: [f64; 3]) {
        let p = ui.painter_at(rect);
        let angles = angles.map(|a| a as f32);
        self.draw(&p, rect, v, angles, message, Instant::now(), &units::of(ui.ctx()), false);
        ui.ctx().request_repaint_after(Duration::from_secs(1));
    }

    #[expect(clippy::too_many_arguments, reason = "what it shows")]
    fn draw(&self, p: &Painter, rect: Rect, v: Option<&VehicleState>, angles: [f32; 3], message: Option<&Message>, now: Instant, units: &Units, sky: bool) {
        let (w, h) = (rect.width(), rect.height());
        let u = (w / 560.0).min(h / 420.0).clamp(0.6, 2.2);
        let ppd = h / 50.0;
        horizon(p, rect, angles, u, ppd, sky);
        aircraft(p, rect.center(), u);
        // In the app's order: later ones on top.
        let pen = |x: f32, y: f32, w: f32, h: f32| {
            let r = placed(rect, x, y, w * u, h * u);
            let turn = Rot2::from_angle(0.0);
            (Pen { p, at: r.min, turn }, r.size())
        };
        roll_arc(p, rect, angles[0], u);
        let r = placed(rect, 0.5, 0.04, w * 0.7, 32.0 * u);
        let level = if sky { 0.0 } else { angles[2].rem_euclid(360.0) };
        heading(p, r, v.map_or(level, |v| v.heading), u);
        if !sky && v.is_none() {
            return;
        }
        for tape in [speed(v), altitude(v)] {
            let r = placed(rect, if tape.left { 0.055 } else { 0.945 }, 0.5, 62.0 * u, h * 0.62);
            tape.draw(p, r, u, units);
        }
        climb(p, placed(rect, 0.876, 0.5, 8.0 * u, h * 0.5), v.map_or(0.0, |v| v.climb));
        if let Some(a) = v.and_then(|v| v.aoa) {
            let (pen, size) = pen(0.83, 0.66, 48.0, 120.0);
            aoa(&pen, size, a, u);
        }
        if let Some(by) = v.and_then(|v| flight_path_offset(v, angles, ppd)) {
            // All of it on the HUD.
            let keep = Vec2::splat(20.0 * u).min(rect.size() / 2.0);
            let at = (rect.center() + by).clamp(rect.min + keep, rect.max - keep);
            flight_path(p, at, u);
        }

        let (left, center, right) = (Align::Min, Align::Center, Align::Max);
        let (a, s) = pen(0.105, 0.865, 116.0, 36.0);
        let (air, ground) = v.map_or((0.0, 0.0), |v| (v.airspeed, v.groundspeed));
        let speed = units.label(Quantity::Speed);
        a.text(
            &format!("AS {}{speed}", units.number(Quantity::Speed, air, 1)),
            0.0,
            s.y * 0.25,
            left,
            font(u, 13.0),
            WHITE,
        );
        a.text(
            &format!("GS {}{speed}", units.number(Quantity::Speed, ground, 1)),
            0.0,
            s.y * 0.75,
            left,
            font(u, 13.0),
            WHITE,
        );
        if let Some(v) = v {
            let (a, s) = pen(0.885, 0.855, 130.0, 24.0);
            let (name, color) = if v.mode_name.is_empty() {
                ("Unknown", hex(0xff3030))
            } else {
                (v.mode_name.as_str(), WHITE)
            };
            a.text(name, s.x, s.y / 2.0, right, bold(u, 17.0), color);
        }
        let (a, s) = pen(0.9, 0.9, 110.0, 18.0);
        let (dist, wp) = v.map_or((0.0, 0), |v| (v.wp_dist, v.current_wp));
        a.text(
            &format!("{}{}>{wp}", units.number(Quantity::Dist, dist, 0), units.label(Quantity::Dist)),
            s.x,
            s.y / 2.0,
            right,
            font(u, 13.0),
            WHITE,
        );
        let (a, s) = pen(0.9, 0.11, 112.0, 36.0);
        link(&a, s, v, u);
        let (a, s) = pen(0.925, 0.165, 70.0, 18.0);
        let t = mcs_util::local_time::now();
        let time = format!("{:02}:{:02}:{:02}", t.hour, t.minute, t.second);
        a.text(&time, s.x, s.y / 2.0, right, font(u, 13.0), WHITE);
        let (a, s) = pen(0.2, 0.955, 200.0, 30.0);
        battery(&a, s, v, u);

        let level = |worst: Option<f32>, caution: f32, bad: f32| match worst {
            None => (GRAY, hex(0xcfd3d8)),
            Some(x) if x < caution => (GREEN, WHITE),
            Some(x) if x < bad => (YELLOW, WHITE),
            // Also when it isn't a number.
            Some(_) => (RED, WHITE),
        };
        let ekf = level(v.and_then(|v| v.ekf.as_ref()).map(|e| e.worst()), 0.5, 0.8);
        let shake = level(v.and_then(|v| v.vibration).map(|s| s.x.max(s.y).max(s.z)), 30.0, 60.0);
        for (x, text, (bg, fg)) in [(0.44, "EKF", ekf), (0.56, "VIBE", shake)] {
            let (a, s) = pen(x, 0.962, 64.0, 20.0);
            pill(&a, s, u, text, bg, fg);
        }
        let ready = v.filter(|v| !v.armed).and_then(|v| v.prearm_ok);
        if let Some(ready) = ready {
            let (a, s) = pen(0.5, 0.905, 134.0, 22.0);
            let (text, bg) = if ready { ("Ready to Arm", GREEN) } else { ("Not Ready to Arm", RED) };
            pill(&a, s, u, text, bg, WHITE);
        }
        let (a, s) = pen(0.93, 0.962, 76.0, 22.0);
        let fix = v.map_or(0, |v| v.gps_fix);
        match v {
            Some(v) if fix >= 3 => a.text(&format!("{} {}", fix_name(fix), v.gps_sats), s.x, s.y / 2.0, right, font(u, 12.0), WHITE),
            _ => pill(&a, s, u, &fix_name(fix).to_uppercase(), RED, WHITE),
        }
        if let Some(source) = v.and_then(|v| v.airspeed_source) {
            let (a, s) = pen(0.055, 0.155, 58.0, 18.0);
            let (text, bg) = match source {
                AirspeedSource::Sensor => ("AIR", GREEN),
                AirspeedSource::Synthetic if v.is_some_and(|v| v.airspeed_sensor_fitted) => ("SYN", YELLOW),
                AirspeedSource::Synthetic => ("SYN", GREEN),
                AirspeedSource::None => ("NO SRC", YELLOW),
            };
            pill(&a, s, u, text, bg, WHITE);
        }
        if let Some(v) = v {
            let (a, s) = pen(0.5, 0.355, 230.0, 70.0);
            if !v.armed {
                a.text("DISARMED", s.x / 2.0, s.y / 2.0, center, bold(u, 27.0), hex(0xff2020));
            } else if self.armed.is_some_and(|at| now.saturating_duration_since(at) < ARMED) {
                a.text("ARMED", s.x / 2.0, s.y / 2.0, center, bold(u, 60.0), hex(0x30ff60));
            }
        }
        if let Some(m) = message {
            let r = placed(rect, 0.5, 0.8, w * 0.6, 22.0 * u);
            let color = match m.severity {
                0..=3 => hex(0xff5050),
                4 => hex(0xffd040),
                _ => WHITE,
            };
            let a = Pen {
                p,
                at: r.min,
                turn: Rot2::from_angle(0.0),
            };
            a.text(&m.text, r.width() / 2.0, r.height() / 2.0, center, font(u, 14.0), color);
        }

        let lost;
        let (title, sub, color) = match v {
            None => ("NO VEHICLE", "Connect using the controls at the top right", hex(0xe0e0e0)),
            Some(v) if !v.connected => {
                lost = format!("No heartbeat for {} s", v.ms_since_heartbeat / 1000);
                ("LINK LOST", lost.as_str(), hex(0xff4040))
            }
            _ => return,
        };
        p.rect_filled(rect, 0.0, Color32::from_black_alpha(115));
        let a = Pen {
            p,
            at: rect.center(),
            turn: Rot2::from_angle(0.0),
        };
        a.text(title, 0.0, -12.0 * u, center, bold(u, 44.0), color);
        a.text(sub, 0.0, 26.0 * u, center, font(u, 14.0), hex(0xdddddd));
    }
}

/// `sky`: with the sky and the ground.
fn horizon(p: &Painter, rect: Rect, [roll, pitch, _]: [f32; 3], u: f32, ppd: f32, sky: bool) {
    let (w, h) = (rect.width(), rect.height());
    let turn = Rot2::from_angle(-roll.to_radians());
    let pen = Pen {
        p,
        at: rect.center() + turn * vec2(0.0, pitch * ppd),
        turn,
    };
    // Far enough at any pitch.
    let big = w.hypot(h) * 2.0 + 90.0 * ppd;
    let (above, ground) = ([hex(0x0f4fa8), hex(0x5aa0f0)], [hex(0x9a6a33), hex(0x4a3014)]);
    let mut m = Mesh::default();
    for (y0, y1, [c0, c1]) in [(-big, -h, [above[0]; 2]), (-h, 0.0, above), (0.0, h, ground), (h, big, [ground[1]; 2])] {
        let i = m.vertices.len() as u32;
        for (x, y, c) in [(-big, y0, c0), (big, y0, c0), (big, y1, c1), (-big, y1, c1)] {
            m.colored_vertex(pen.to(x, y), c);
        }
        m.add_triangle(i, i + 1, i + 2);
        m.add_triangle(i, i + 2, i + 3);
    }
    if sky {
        p.add(m);
    }
    pen.line(&[(-big, 0.0), (big, 0.0)], 2.0, WHITE);
    for a in (-90..=90).step_by(5).filter(|a| *a != 0) {
        // Clear of the roll arc's labels.
        if (a as f32 - pitch).abs() > 17.0 {
            continue;
        }
        let y = -(a as f32) * ppd;
        let half = if a % 10 == 0 { w * 0.09 } else { w * 0.04 };
        pen.line(&[(-half, y), (half, y)], 1.5, Color32::from_white_alpha(230));
        if a % 10 == 0 {
            pen.text(&a.to_string(), -half - 4.0, y, Align::Max, font(u, 11.0), WHITE);
            pen.text(&a.to_string(), half + 4.0, y, Align::Min, font(u, 11.0), WHITE);
        }
    }
}

fn aircraft(p: &Painter, at: Pos2, u: f32) {
    let w = 67.0 * u;
    let points = [(-1.0, 0.0), (-0.35, 0.0), (-0.17, 0.18), (0.0, 0.0), (0.17, 0.18), (0.35, 0.0), (1.0, 0.0)];
    let points = points.iter().map(|(x, y)| at + vec2(x * w, y * w)).collect();
    p.add(Shape::line(points, Stroke::new(4.0 * u.min(1.5), hex(0xff2020))));
}

fn roll_arc(p: &Painter, hud: Rect, roll: f32, u: f32) {
    let r = hud.width().min(hud.height()) * 0.42;
    let half = 60f32.to_radians();
    let b = placed(hud, 0.5, 0.25, 2.0 * r * half.sin() + 36.0 * u, r * (1.0 - half.cos()) + 34.0 * u);
    let top = pos2(b.center().x, b.top() + 24.0 * u);
    let pen = Pen {
        p,
        at: top + vec2(0.0, r),
        turn: Rot2::from_angle(-roll.to_radians()),
    };
    let at = |a: f32, r: f32| {
        let (s, c) = a.to_radians().sin_cos();
        (s * r, -c * r)
    };
    let arc: Vec<_> = (-30..=30).map(|i| at(i as f32 * 2.0, r)).collect();
    pen.line(&arc, 2.0, WHITE);
    for a in [-60i32, -45, -30, -20, -10, 0, 10, 20, 30, 45, 60] {
        let len = if a % 30 == 0 { 10.0 } else { 6.0 } * u;
        let f = a as f32;
        pen.line(&[at(f, r), at(f, r + len)], 2.0, WHITE);
        let (x, y) = at(f, r + 19.0 * u);
        pen.text(&a.abs().to_string(), x, y, Align::Center, font(u, 11.0), WHITE);
    }
    let points = [(0.0, 3.0), (7.0, 14.0), (-7.0, 14.0)].map(|(x, y)| top + vec2(x, y) * u);
    p.add(Shape::convex_polygon(points.to_vec(), hex(0xff2a2a), Stroke::NONE));
}

fn heading(p: &Painter, r: Rect, heading: f32, u: f32) {
    let strip = r.with_max_y(r.bottom() - 14.0 * u);
    let clipped = p.with_clip_rect(strip.intersect(p.clip_rect()));
    let turn = Rot2::from_angle(0.0);
    let pen = Pen { p: &clipped, at: r.min, turn };
    let (w, h) = (strip.width(), strip.height());
    pen.fill(0.0, 0.0, w, h, Color32::from_black_alpha(97));
    for a in ticks(heading - 40.0, heading + 40.0, 5.0) {
        let x = w / 2.0 + (a - heading) * w / 70.0;
        let n = (a.round() as i32).rem_euclid(360);
        let major = n % 15 == 0;
        pen.line(&[(x, h), (x, h - if major { 8.0 } else { 4.0 } * u)], 1.5, WHITE);
        if major {
            let name = ["N", "NE", "E", "SE", "S", "SW", "W", "NW"].get(n as usize / 45).filter(|_| n % 45 == 0);
            let (text, color) = name.map_or_else(|| (n.to_string(), WHITE), |s| ((*s).into(), hex(0xffd000)));
            pen.text(&text, x, h / 2.0 - 2.0 * u, Align::Center, font(u, 11.0), color);
        }
    }
    let pen = Pen { p, at: r.min, turn };
    let (bw, bh) = (44.0 * u, 17.0 * u);
    let (x, y) = (w / 2.0 - bw / 2.0, r.height() - bh);
    pen.fill(x, y, bw, bh, Color32::BLACK);
    pen.frame(x, y, bw, bh, 1.0, WHITE);
    let n = (heading.round() as i32).rem_euclid(360);
    pen.plain(&format!("{n:03}"), w / 2.0, y + bh / 2.0, Align::Center, bold(u, 12.0), WHITE);
}

struct Tape {
    /// The speed tape, left; else the altitude tape, right.
    left: bool,
    /// None: not known.
    value: Option<f32>,
    color: Color32,
    target: Option<f32>,
}

fn speed(v: Option<&VehicleState>) -> Tape {
    let air = v.is_none_or(|v| matches!(v.vehicle_class, VehicleClass::Plane | VehicleClass::Vtol));
    let (value, used) = match v {
        None => (0.0, true),
        Some(v) if !air => (v.groundspeed, true),
        // The airspeed the autopilot flies on; dimmed when it flies on another than the one shown.
        Some(v) => match v.tecs_airspeed {
            Some(s) => (s, true),
            None => (v.airspeed, v.airspeed_source.is_none()),
        },
    };
    Tape {
        left: true,
        value: Some(value).filter(|v| v.is_finite()),
        color: if used { WHITE } else { DIMMED },
        target: v.filter(|_| air).and_then(|v| v.target_airspeed),
    }
}

fn altitude(v: Option<&VehicleState>) -> Tape {
    Tape {
        left: false,
        value: Some(v.map_or(0.0, |v| v.alt_rel)).filter(|v| v.is_finite()),
        color: WHITE,
        target: v.and_then(|v| v.target_alt_rel),
    }
}

impl Tape {
    fn draw(&self, p: &Painter, r: Rect, u: f32, units: &Units) {
        let q = if self.left { Quantity::Speed } else { Quantity::Alt };
        let shown = |v: f32| units.convert(q, v) as f32;
        let (w, h, cy) = (r.width(), r.height(), r.height() / 2.0);
        let (major, step) = if self.left { (5.0, 2.5) } else { (20.0, 5.0) };
        let range = major * 5.0;
        let value = shown(self.value.unwrap_or(0.0));
        let turn = Rot2::from_angle(0.0);
        let clipped = p.with_clip_rect(r.intersect(p.clip_rect()));
        let pen = Pen { p: &clipped, at: r.min, turn };
        pen.fill(0.0, 0.0, w, h, Color32::from_black_alpha(97));
        // Ticks on the inside edge.
        let (edge, dir, align) = if self.left { (w, -1.0, Align::Max) } else { (0.0, 1.0, Align::Min) };
        for t in ticks(value - range / 2.0, value + range / 2.0, step) {
            let y = cy - (t - value) * h / range;
            let is_major = (t / major - (t / major).round()).abs() < 1e-3;
            let len = if is_major { 10.0 } else { 5.0 } * u;
            pen.line(&[(edge, y), (edge + dir * len, y)], 1.5, WHITE);
            if is_major {
                pen.text(&format!("{:.0}", t + 0.0), edge + dir * 13.0 * u, y, align, font(u, 11.0), WHITE);
            }
        }
        // To what the autopilot is flying to, along the outside edge.
        let target = self.target.filter(|t| t.is_finite() && self.value.is_some());
        let target = target.map(|t| cy - (shown(t) - value) * h / range);
        if let Some(y) = target {
            let bw = 5.0 * u;
            let x = if self.left { 0.0 } else { w - bw };
            pen.fill(x, cy.min(y), bw, (y - cy).abs(), TARGET);
        }

        let pen = Pen { p, at: r.min, turn };
        let bh = 22.0 * u;
        pen.fill(2.0, cy - bh / 2.0, w - 4.0, bh, Color32::BLACK);
        pen.frame(2.0, cy - bh / 2.0, w - 4.0, bh, 1.0, WHITE);
        // One size for every value: the widest fits.
        let chars = if self.left { 3 } else { 5 };
        let most = 10i32.pow(chars) - 1;
        let shown = (value.round() as i32).clamp(-(most / 10), most);
        let text = self.value.map_or("---".into(), |_| shown.to_string());
        let big = ((w - 4.0 - 6.0 * u) / (chars as f32 * 0.58)).min(bh * 0.85).floor().max(7.0);
        pen.plain(&text, w / 2.0, cy, Align::Center, theme::bold(big), self.color);
        let unit = units.label(q);
        let g = p.layout_no_wrap(unit.into(), bold(u, 10.0), WHITE);
        let uw = g.size().x + 8.0 * u;
        let y = cy + bh / 2.0;
        pen.fill(w / 2.0 - uw / 2.0, y, uw, 13.0 * u, Color32::BLACK);
        pen.frame(w / 2.0 - uw / 2.0, y, uw, 13.0 * u, 1.0, WHITE);
        pen.plain(unit, w / 2.0, y + 6.5 * u, Align::Center, bold(u, 10.0), WHITE);
        if let Some(y) = target {
            // Held at the tape's end when off the scale.
            let (len, half) = (12.0 * u, 1.5 * u);
            let y = y.clamp(half, (h - half).max(half));
            let x = if self.left { 0.0 } else { w - len };
            pen.fill(x, y - half, len, 2.0 * half, TARGET);
            pen.frame(x, y - half, len, 2.0 * half, 1.0, Color32::from_black_alpha(178));
        }
    }
}

fn climb(p: &Painter, r: Rect, climb: f32) {
    p.rect_filled(r, 0.0, Color32::from_black_alpha(97));
    let to = r.center().y - climb.clamp(-5.0, 5.0) / 5.0 * r.height() / 2.0;
    let color = if climb >= 0.0 { hex(0x30ff60) } else { hex(0xff8030) };
    let bar = Rect::from_two_pos(pos2(r.left() + 1.0, r.center().y), pos2(r.right() - 1.0, to));
    p.rect_filled(bar, 0.0, color);
}

fn aoa(pen: &Pen<'_>, s: Vec2, aoa: f32, u: f32) {
    // Mission Planner's zones: their angles, and a margin of an eighth at the ends.
    const ZONES: [f32; 3] = [0.0, 15.6, 25.0];
    let margin = (ZONES[2] - ZONES[0]) / 8.0;
    let share = |a: f32| ((a - ZONES[0] + margin) / (ZONES[2] - ZONES[0] + 2.0 * margin)).clamp(0.0, 1.0);
    let bw = 22.0 * u;
    let (x, top, bh) = (s.x - bw - 1.0, bw / 2.0, s.y - 14.0 * u - bw);
    let y = |f: f32| top + bh * (1.0 - f);
    let stops = [0.0, share(ZONES[0]), share(ZONES[1]), share(ZONES[2]), 1.0];
    for (i, color) in [0x0000ff, 0x008000, 0xffff00, 0xff0000].into_iter().enumerate() {
        pen.fill(x, y(stops[i + 1]), bw, y(stops[i]) - y(stops[i + 1]), hex(color));
    }
    pen.frame(x, top, bw, bh, 1.0, WHITE);
    let (tip, at) = (x + bw / 5.0, y(share(aoa)));
    let pointer = [(tip, at), (tip - bw / 2.0, at + bw / 2.0), (tip - bw / 2.0, at - bw / 2.0)];
    pen.shape(&pointer, Color32::BLACK, Stroke::new(1.0, WHITE));
    let color = if aoa >= ZONES[2] { hex(0xff5050) } else { WHITE };
    pen.text(&format!("AOA {aoa:.1}°"), s.x / 2.0, s.y - 7.0 * u, Align::Center, font(u, 10.0), color);
}

/// Where the vehicle is really going.
fn flight_path(p: &Painter, at: Pos2, u: f32) {
    let r = 8.0 * u;
    // A dark edge under the red, so it reads on sky and ground.
    for (color, width) in [(Color32::from_black_alpha(140), 4.0), (hex(0xff2020), 2.0)] {
        let line = Stroke::new(width * u.min(1.5), color);
        let ring = (0..=32).map(|i| at + r * Vec2::angled(i as f32 / 32.0 * TAU)).collect();
        p.add(Shape::line(ring, line));
        for (d, len) in [(vec2(-1.0, 0.0), 12.0), (vec2(1.0, 0.0), 12.0), (vec2(0.0, -1.0), 8.0)] {
            p.line_segment([at + d * r, at + d * (r + len * u)], line);
        }
    }
}

fn pill(a: &Pen<'_>, s: Vec2, u: f32, text: &str, bg: Color32, fg: Color32) {
    let r = Rect::from_min_size(a.at, s);
    let line = Stroke::new(1.0, Color32::from_black_alpha(140));
    a.p.rect(r, (4.0 * u).min(s.y / 2.0), bg, line, StrokeKind::Inside);
    a.plain(text, s.x / 2.0, s.y / 2.0, Align::Center, bold(u, 12.0), fg);
}

fn link(a: &Pen<'_>, s: Vec2, v: Option<&VehicleState>, u: f32) {
    let q = v.filter(|v| v.connected && v.link_quality > 0.0).map_or(0.0, |v| v.link_quality);
    let row = 18.0 * u;
    let (bw, gap) = (4.0 * u, 2.0 * u);
    let x = s.x - 46.0 * u - 4.0 * (bw + gap);
    let lit = [0.0, 20.0, 50.0, 80.0].iter().filter(|least| q > **least).count();
    for i in 0..4 {
        let h = (row - 4.0 * u) * (i + 1) as f32 / 4.0;
        let color = match lit {
            _ if i >= lit => Color32::from_white_alpha(90),
            1 => hex(0xff3030),
            2 => hex(0xffd040),
            _ => hex(0x30e060),
        };
        a.fill(x + i as f32 * (bw + gap), row - 2.0 * u - h, bw, h, color);
    }
    a.text(&format!("{q:.0}%"), s.x, row / 2.0, Align::Max, font(u, 13.0), WHITE);
    if q <= 0.0 {
        let x = x - 2.0 * u;
        a.line(&[(x, 1.0), (s.x, row - 1.0)], 2.0, hex(0xff2020));
        a.line(&[(x, row - 1.0), (s.x, 1.0)], 2.0, hex(0xff2020));
    }
    if let Some(r) = v.and_then(|v| v.radio.as_ref()) {
        let text = format!("RSSI {}/{}", r.rssi, r.remrssi);
        a.text(&text, s.x, row * 1.5, Align::Max, font(u, 11.0), WHITE);
    }
}

fn battery(a: &Pen<'_>, s: Vec2, v: Option<&VehicleState>, u: f32) {
    let percent = v.map(|v| v.battery_remaining).filter(|p| *p >= 0).map(f32::from);
    let low = percent.is_some_and(|p| p < 20.0);
    let alarm = low || v.is_none();
    let color = if alarm { hex(0xff3030) } else { WHITE };
    let (iw, ih, x, y) = (13.0 * u, s.y - 4.0 * u, 1.0, 3.0 * u);
    a.frame(x, y, iw, ih, (1.6 * u).max(1.5), color);
    a.fill(x + iw * 0.3, y - 2.5 * u, iw * 0.4, 2.5 * u, color);
    if let Some(p) = percent {
        let h = (ih - 4.0) * p.min(100.0) / 100.0;
        let fill = if low {
            hex(0xff3030)
        } else if p < 40.0 {
            hex(0xffd040)
        } else {
            hex(0x30e060)
        };
        a.fill(x + 2.0, y + ih - 2.0 - h, iw - 4.0, h, fill);
    }
    let (volts, amps) = v.map_or((0.0, 0.0), |v| (v.battery_voltage, v.battery_current.max(0.0)));
    let text = format!("{volts:.2}v {amps:.1} A {:.0}%", percent.unwrap_or(0.0));
    a.text(&text, iw + 8.0 * u, s.y / 2.0 + 1.0, Align::Min, font(u, 14.0), color);
}

fn fix_name(fix: u8) -> &'static str {
    match fix {
        1 => "No Fix",
        2 => "2D Fix",
        3 => "3D Fix",
        4 => "3D DGPS",
        5 => "RTK Float",
        6 => "RTK Fixed",
        7 => "Static",
        8 => "PPP",
        _ => "No GPS",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_scale_has_its_ticks_at_any_value() {
        assert_eq!(ticks(-6.0, 6.0, 5.0).collect::<Vec<_>>(), [-5.0, 0.0, 5.0]);
        assert!(ticks(1e9 - 50.0, 1e9 + 50.0, 5.0).count() < 40);
    }

    #[test]
    fn widgets_stay_on_the_hud() {
        let hud = Rect::from_min_size(pos2(10.0, 20.0), vec2(200.0, 100.0));
        assert!(hud.contains_rect(placed(hud, 0.97, 0.02, 60.0, 20.0)));
        // Wider than the HUD: from its left edge.
        assert_eq!(placed(hud, 0.5, 0.5, 300.0, 20.0).left(), 10.0);
    }
}
