//! Drawing the HUD (src/panels/hud/drawHud.ts, hudWidgets.ts): the horizon, the pitch ladder and
//! the aircraft are fixed; every other element is in its box, where the layout has it.

use mcs_ui::i18n::Msg;
use mcs_ui::{msg, tr};
use std::f32::consts::TAU;

use egui::emath::Rot2;
use egui::{Align, Color32, Mesh, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, TextureHandle, Vec2, pos2, vec2};
use mcs_vehicle::vehicle::{AirspeedSource, FlightPath, VehicleState};

use super::items::UserItem;
use super::layout::{self, Element, Kind, Layout, Widget};
use super::pen::{Pen, bold, font, hex};
use super::style::{self, Horizon, Zones};
use super::tapes::{self, AltSource, LimitSpeeds, Reading, SpeedBands, SpeedSource, Targets};
use mcs_ui::theme;
use mcs_ui::units::{Quantity, Units};

const GREEN: Color32 = hex(0x27a33a);
const YELLOW: Color32 = hex(0xd9a400);
const RED: Color32 = hex(0xc8221a);
const GRAY: Color32 = hex(0x5d6168);
/// A value shown but not used by the autopilot.
const DIMMED: Color32 = hex(0x8a9099);
/// The last one received, some time ago.
const STALE: Color32 = hex(0xf0c000);
const TARGET: Color32 = hex(0x30e060);
const WHITE: Color32 = Color32::WHITE;
const TAPE: Color32 = Color32::from_black_alpha(97);

/// How the user wants it, as saved.
pub struct Look {
    pub widgets: Vec<Widget>,
    pub layout: Layout,
    pub zones: Zones,
    pub bands: SpeedBands,
    pub targets: Targets,
    pub speed: SpeedSource,
    pub alt: AltSource,
    pub horizon: Horizon,
}

impl Look {
    /// Of this copy of the HUD.
    pub fn of(copy: &str) -> Self {
        Self {
            layout: crate::editor::presets::layout_of(copy),
            ..Self::saved()
        }
    }

    pub fn saved() -> Self {
        Self {
            widgets: layout::widgets(),
            layout: layout::LAYOUT.get(),
            zones: style::ZONES.get(),
            bands: tapes::BANDS.get(),
            targets: tapes::TARGETS.get(),
            speed: tapes::SPEED_SOURCE.get(),
            alt: tapes::ALT_SOURCE.get(),
            horizon: style::HORIZON.get(),
        }
    }
}

/// What it shows now.
pub struct Scene<'a> {
    pub v: Option<&'a VehicleState>,
    /// Roll, pitch, yaw as drawn, degrees.
    pub angles: [f32; 3],
    pub heading: f32,
    pub path: Option<FlightPath>,
    /// With its severity.
    pub message: Option<(&'a str, u8)>,
    /// The vehicle armed a moment ago.
    pub just_armed: bool,
    pub clock: String,
    pub units: Units,
    /// Logic functions' texts, their color and whether they are large.
    pub logic: Vec<(String, Color32, bool)>,
    pub limits: LimitSpeeds,
    pub picture: Option<TextureHandle>,
    /// There is a view behind it: no sky and ground.
    pub over: bool,
    /// Only the attitude is known (a log's vehicle on its map).
    pub attitude_only: bool,
    /// The view needs the vehicle's position.
    pub position_needed: bool,
    /// The side of a square kept free in the bottom left corner: the "i" of the pictures' credits.
    pub corner: f32,
    /// Every element shows, with an example where there is nothing to show.
    pub editing: bool,
    /// `v` is the editor's made-up vehicle.
    pub sample: bool,
}

/// Pixels in a degree of pitch: ±25° fill the height.
pub fn pixels_per_degree(height: f32) -> f32 {
    height / 50.0
}

/// Draw it all and give the boxes of the elements drawn, by their number in `look.widgets`. `u`:
/// the HUD's unit ([`layout::unit`]).
pub fn draw(p: &Painter, hud: Rect, u: f32, look: &Look, s: &Scene<'_>) -> Vec<(usize, Rect)> {
    let ppd = pixels_per_degree(hud.height());
    horizon(p, hud, s, u, ppd, &look.horizon);
    aircraft(p, hud.center(), u);
    let mut drawn = Vec::new();
    for (i, w) in look.widgets.iter().enumerate() {
        let place = look.layout.place(&w.id);
        if !place.visible {
            continue;
        }
        let r = clear_of_corner(w.rect(hud, u, &place), hud, s.corner);
        let b = Spot {
            pen: Pen {
                p,
                at: r.min,
                turn: Rot2::from_angle(0.0),
            },
            r,
            w: r.width(),
            h: r.height(),
            k: u * place.scale as f32,
        };
        let shown = match &w.kind {
            Kind::Item(item) => b.item(item, s),
            Kind::Own(Element::Roll | Element::Heading) => b.element(w, hud, ppd, look, s),
            Kind::Own(_) => !s.attitude_only && b.element(w, hud, ppd, look, s),
        };
        if shown {
            drawn.push((i, r));
        }
    }
    if !s.editing && !s.attitude_only {
        let is_armed = |i: usize| look.widgets.get(i).is_some_and(|w| matches!(w.kind, Kind::Own(Element::Armed)));
        let armed = drawn.iter().find(|(i, _)| is_armed(*i));
        notice(p, hud, u, armed.map(|a| a.1), s);
    }
    drawn
}

/// `r` right of the square of this size in the bottom left corner, if it would be over it.
fn clear_of_corner(r: Rect, hud: Rect, corner: f32) -> Rect {
    let taken = Rect::from_min_max(hud.left_bottom() - vec2(0.0, corner), hud.left_bottom() + vec2(corner, 0.0));
    let over = r.left() < taken.right() && r.bottom() > taken.top();
    // What is as wide as the HUD has nowhere to go.
    let room = hud.right() - r.right();
    if over {
        r.translate(vec2((taken.right() - r.left()).min(room.max(0.0)), 0.0))
    } else {
        r
    }
}

/// Connected but its position is lost: none reported yet, or the estimator says its absolute
/// horizontal position isn't good, or it is in constant position mode. (These bits are the same in
/// ArduPilot's EKF_STATUS_FLAGS and PX4's ESTIMATOR_STATUS_FLAGS.) Without an estimator report a
/// position reported counts.
pub fn no_position(v: &VehicleState) -> bool {
    const POS_HORIZ_ABS: u32 = 16;
    const CONST_POS_MODE: u32 = 128;
    let lost = |flags: u32| flags & POS_HORIZ_ABS == 0 || flags & CONST_POS_MODE != 0;
    !v.has_position || v.ekf.as_ref().is_some_and(|e| lost(e.flags.into()))
}

/// What is wrong, over everything.
fn notice(p: &Painter, hud: Rect, u: f32, armed: Option<Rect>, s: &Scene<'_>) {
    let write = |title: &str, sub: &str, color, at: Pos2, sizes: (f32, f32), down: f32| {
        let turn = Rot2::from_angle(0.0);
        let pen = Pen { p, at, turn };
        pen.text(title, 0.0, 0.0, Align::Center, bold(u, sizes.0), color);
        pen.text(sub, 0.0, down * u, Align::Center, font(u, sizes.1), hex(0xdddddd));
    };
    let whole = |title: &str, sub: &str, color| {
        p.rect_filled(hud, 0.0, Color32::from_black_alpha(115));
        write(title, sub, color, hud.center() - vec2(0.0, 12.0 * u), (44.0, 14.0), 38.0);
    };
    match s.v {
        None => {
            let how = match mcs_platform::edition() {
                mcs_platform::Edition::Desktop => tr!("Connect using the controls at the top right"),
                mcs_platform::Edition::Remote => tr!("MCS on the PC has none connected"),
                _ => tr!("Press Start on SIMULATE"),
            };
            whole(tr!("NO VEHICLE"), how, hex(0xe0e0e0));
        }
        Some(v) if !v.connected => {
            let since = tr!("No heartbeat for {seconds} s", seconds = (v.ms_since_heartbeat + 500) / 1000);
            whole(tr!("LINK LOST"), &since, hex(0xff4040));
        }
        // Not dimmed: the attitude under it is what is left to fly by.
        Some(v) if s.position_needed && no_position(v) => {
            let armed = armed.map(|r| r.translate(-hud.min.to_vec2()));
            let y = banner_y(hud.height(), u, armed, v.armed);
            let at = pos2(hud.center().x, hud.top() + y);
            write(tr!("NO POSITION"), tr!("Position lost: attitude only"), hex(0xffb020), at, (30.0, 13.0), 22.0);
        }
        Some(_) => {}
    }
}

/// Where the banner's title goes: 0.3 of the height, unless that is on DISARMED / ARMED, wherever
/// that is: then just above it, or just below when there is no room (the roll arc and heading).
/// It takes 15 units above its title's middle and 29 below.
fn banner_y(height: f32, u: f32, armed: Option<Rect>, is_armed: bool) -> f32 {
    let y = height * 0.3;
    let Some(r) = armed else { return y };
    let half = (if is_armed { 60.0 } else { 27.0 } / 2.0 + 2.0) * r.height() / 70.0;
    let (top, bottom) = (r.center().y - half, r.center().y + half);
    if y + 29.0 * u < top || y - 15.0 * u > bottom {
        return y;
    }
    let above = top - 33.0 * u;
    if above - 15.0 * u >= height * 0.12 { above } else { bottom + 19.0 * u }
}

fn horizon(p: &Painter, hud: Rect, s: &Scene<'_>, u: f32, ppd: f32, look: &Horizon) {
    let [roll, pitch, _] = s.angles;
    let (w, h) = (hud.width(), hud.height());
    let turn = Rot2::from_angle(-roll.to_radians());
    let pen = Pen {
        p,
        at: hud.center() + turn * vec2(0.0, pitch * ppd),
        turn,
    };
    // Far enough at any pitch.
    let big = w.hypot(h) * 2.0 + 90.0 * ppd;
    if !s.over {
        // Also what shows beyond a picture's edges.
        let (above, below) = ([look.sky_top, look.sky_bottom], [look.ground_top, look.ground_bottom]);
        let mut m = Mesh::default();
        for (y0, y1, [c0, c1]) in [(-big, -h, [above[0]; 2]), (-h, 0.0, above), (0.0, h, below), (h, big, [below[1]; 2])] {
            let i = m.vertices.len() as u32;
            for (x, y, c) in [(-big, y0, c0), (big, y0, c0), (big, y1, c1), (-big, y1, c1)] {
                m.colored_vertex(pen.to(x, y), c);
            }
            m.add_triangle(i, i + 1, i + 2);
            m.add_triangle(i, i + 2, i + 3);
        }
        p.add(m);
        if let Some(t) = &s.picture {
            // Its middle is the horizon; wide enough at any bank angle.
            let half = w.hypot(h) * 1.05 / 2.0;
            let tall = half / t.aspect_ratio();
            let mut m = Mesh::with_texture(t.id());
            for (x, y) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
                m.vertices.push(egui::epaint::Vertex {
                    pos: pen.to(x * half, y * tall),
                    uv: pos2((x + 1.0) / 2.0, (y + 1.0) / 2.0),
                    color: WHITE,
                });
            }
            m.add_triangle(0, 1, 2);
            m.add_triangle(0, 2, 3);
            p.add(m);
        }
    }
    if look.show_horizon_line {
        pen.line(&[(-big, 0.0), (big, 0.0)], 2.0, look.horizon_line);
    }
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

/// Tick marks of a scale from `from` to `to`.
fn ticks(from: f32, to: f32, step: f32) -> impl Iterator<Item = f32> {
    // Counted: at a huge value adding the step no longer changes it.
    let (first, n) = ((from / step).ceil(), ((to - from) / step).ceil() as usize + 1);
    (0..n).map(move |i| (first + i as f32) * step).filter(move |t| *t <= to)
}

/// Where the flight path marker is from the HUD's middle, against the horizon as drawn.
fn flight_path_offset(path: FlightPath, heading: f32, [roll, pitch, _]: [f32; 3], ppd: f32) -> Vec2 {
    let drift = (path.course - heading + 540.0).rem_euclid(360.0) - 180.0;
    let at = vec2(drift.clamp(-20.0, 20.0), (pitch - path.angle).clamp(-20.0, 20.0)) * ppd;
    Rot2::from_angle(-roll.to_radians()) * at
}

/// Worst of some, green, yellow or red.
fn level(worst: Option<f32>, caution: f32, bad: f32) -> (Color32, Color32) {
    match worst {
        None => (GRAY, hex(0xcfd3d8)),
        Some(x) if x < caution => (GREEN, WHITE),
        Some(x) if x < bad => (YELLOW, WHITE),
        // Also when it isn't a number.
        Some(_) => (RED, WHITE),
    }
}

/// An element's box.
struct Spot<'a> {
    pen: Pen<'a>,
    r: Rect,
    w: f32,
    h: f32,
    /// How large it is: the HUD's unit times its own scale.
    k: f32,
}

impl Spot<'_> {
    /// False: there is nothing to show.
    fn element(&self, w: &Widget, hud: Rect, ppd: f32, look: &Look, s: &Scene<'_>) -> bool {
        let Kind::Own(e) = w.kind else { return false };
        let (v, k) = (s.v, self.k);
        match e {
            Element::FlightPath => {
                // While editing at its box, where it is grabbed.
                let by = match s.path {
                    _ if s.editing => Vec2::ZERO,
                    Some(p) => flight_path_offset(p, s.heading, s.angles, ppd),
                    None => return false,
                };
                // All of it on the HUD.
                let keep = Vec2::splat(20.0 * k).min(hud.size() / 2.0);
                let at = (self.r.center() + by).clamp(hud.min + keep, hud.max - keep);
                flight_path(self.pen.p, at, k);
            }
            Element::Roll => self.roll(s.angles[0]),
            Element::Heading => self.heading(s.heading),
            Element::Speed => {
                let air = v.is_none_or(tapes::is_plane);
                let bands = if air { look.bands.segments(&s.limits) } else { Vec::new() };
                let reading = tapes::speed(v, look.speed);
                let target = look.targets.speed;
                self.tape(true, &reading, &bands, look.bands.width as f32, &target, "", &s.units);
            }
            Element::Alt => {
                let reading = tapes::altitude(v, look.alt);
                self.tape(false, &reading, &[], 0.0, &look.targets.alt, look.alt.tag(), &s.units);
            }
            Element::Climb => self.climb(v.map_or(0.0, |v| v.climb)),
            Element::Aoa => match v.and_then(|v| v.aoa).or(s.editing.then_some(4.5)) {
                Some(a) => self.aoa(a, &look.zones),
                None => return false,
            },
            Element::Armed => {
                let Some(v) = v else { return false };
                if !v.armed {
                    self.center(tr!("DISARMED"), bold(k, 27.0), hex(0xff2020));
                } else if s.just_armed || s.editing {
                    self.center(tr!("ARMED"), bold(k, 60.0), hex(0x30ff60));
                } else {
                    return false;
                }
            }
            Element::Message => {
                let example = s.editing.then_some((tr!("PreArm: example status message"), 4));
                let Some((text, severity)) = s.message.or(example) else { return false };
                let color = match severity {
                    0..=3 => hex(0xff5050),
                    4 => hex(0xffd040),
                    _ => WHITE,
                };
                self.center(text, font(k, 14.0), color);
            }
            Element::LogicText => {
                let example = [(tr!("Logic function text").to_string(), hex(0x30ff60), true)];
                let lines = if s.logic.is_empty() && s.editing { &example[..] } else { &s.logic };
                let mut y = 0.0;
                for (text, color, large) in lines {
                    let size = if *large { 34.0 } else { 20.0 };
                    let line = size * 1.25 * k;
                    self.pen.text(text, self.w / 2.0, y + line / 2.0, Align::Center, bold(k, size), *color);
                    y += line;
                }
                return !lines.is_empty();
            }
            Element::Speeds => {
                let (air, ground) = v.map_or((0.0, 0.0), |v| (v.airspeed, v.groundspeed));
                let unit = s.units.label(Quantity::Speed);
                for (name, speed, y) in [("AS", air, 0.25), ("GS", ground, 0.75)] {
                    let text = format!("{name} {}{unit}", s.units.number(Quantity::Speed, speed, 1));
                    self.pen.text(&text, 0.0, self.h * y, Align::Min, font(k, 13.0), WHITE);
                }
            }
            Element::Mode => {
                let name = match v {
                    Some(v) => v.mode_name.as_str(),
                    None if s.editing => "",
                    None => return false,
                };
                let (name, color) = if name.is_empty() {
                    (tr!("HUD: flight mode not known" => "Unknown"), hex(0xff3030))
                } else {
                    (name, WHITE)
                };
                self.right(name, bold(k, 17.0), color);
            }
            Element::Waypoint => {
                let (dist, wp) = v.map_or((0.0, 0), |v| (v.wp_dist, v.current_wp));
                let (n, unit) = (s.units.number(Quantity::Dist, dist, 0), s.units.label(Quantity::Dist));
                self.right(&format!("{n}{unit}>{wp}"), font(k, 13.0), WHITE);
            }
            Element::Link => self.link(v),
            Element::Clock => self.right(&s.clock, font(k, 13.0), WHITE),
            Element::Battery => self.battery(v),
            Element::Ekf => {
                let (bg, fg) = level(v.and_then(|v| v.ekf.as_ref()).map(|e| e.worst()), 0.5, 0.8);
                self.pill(tr!("EKF"), bg, fg);
            }
            Element::Vibe => {
                let (bg, fg) = level(v.and_then(|v| v.vibration).map(|s| s.x.max(s.y).max(s.z)), 30.0, 60.0);
                self.pill(tr!("VIBE"), bg, fg);
            }
            Element::Prearm => match v.filter(|v| !v.armed).and_then(|v| v.prearm_ok) {
                Some(true) => self.pill(tr!("Ready to Arm"), GREEN, WHITE),
                None if !s.editing => return false,
                _ => self.pill(tr!("Not Ready to Arm"), RED, WHITE),
            },
            Element::Gps => {
                let fix = v.map_or(0, |v| v.gps_fix);
                match v {
                    Some(v) if fix >= 3 => self.right(&format!("{} {}", fix_name(fix), v.gps_sats), font(k, 12.0), WHITE),
                    _ => self.pill(&fix_name(fix).to_uppercase(), RED, WHITE),
                }
            }
            Element::AirspeedSource => {
                let source = v.and_then(|v| v.airspeed_source).or(s.editing.then_some(AirspeedSource::Sensor));
                let (text, bg) = match source {
                    None => return false,
                    Some(AirspeedSource::Sensor) => ("AIR", GREEN),
                    // A sensor there is isn't used.
                    Some(AirspeedSource::Synthetic) if v.is_some_and(|v| v.airspeed_sensor_fitted) => ("SYN", YELLOW),
                    Some(AirspeedSource::Synthetic) => ("SYN", GREEN),
                    Some(AirspeedSource::None) => ("NO SRC", YELLOW),
                };
                self.pill(text, bg, WHITE);
            }
        }
        true
    }

    /// A longer or shorter text than usual grows from the side it is aligned to.
    fn item(&self, item: &UserItem, s: &Scene<'_>) -> bool {
        let mut text = item.line(s.v, &s.units, s.sample);
        if s.attitude_only || (text.is_empty() && !s.editing) {
            return false;
        }
        if text.is_empty() {
            text = tr!("New item").into();
        }
        let align = item.align.align();
        self.pen
            .text(&text, self.w * align.to_factor(), self.h / 2.0, align, font(self.k, 14.0), item.color32());
        true
    }

    fn center(&self, s: &str, font: egui::FontId, color: Color32) {
        self.pen.text(s, self.w / 2.0, self.h / 2.0, Align::Center, font, color);
    }

    fn right(&self, s: &str, font: egui::FontId, color: Color32) {
        self.pen.text(s, self.w, self.h / 2.0, Align::Max, font, color);
    }

    fn pill(&self, text: &str, bg: Color32, fg: Color32) {
        let line = Stroke::new(1.0, Color32::from_black_alpha(140));
        self.pen.p.rect(self.r, (4.0 * self.k).min(self.h / 2.0), bg, line, StrokeKind::Inside);
        // Other languages need more room for the same.
        let room = self.w - 8.0 * self.k;
        let wide = self.pen.p.layout_no_wrap(text.into(), bold(self.k, 12.0), fg).size().x;
        let size = 12.0 * (room / wide).min(1.0);
        self.pen.plain(text, self.w / 2.0, self.h / 2.0, Align::Center, bold(self.k, size), fg);
    }

    fn roll(&self, roll: f32) {
        let k = self.k;
        let r = (self.w - 36.0 * k) / 2.0 / 60f32.to_radians().sin();
        let top = pos2(self.r.center().x, self.r.top() + 24.0 * k);
        let pen = Pen {
            p: self.pen.p,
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
            let len = if a % 30 == 0 { 10.0 } else { 6.0 } * k;
            let f = a as f32;
            pen.line(&[at(f, r), at(f, r + len)], 2.0, WHITE);
            let (x, y) = at(f, r + 19.0 * k);
            pen.text(&a.abs().to_string(), x, y, Align::Center, font(k, 11.0), WHITE);
        }
        let points = [(0.0, 3.0), (7.0, 14.0), (-7.0, 14.0)].map(|(x, y)| top + vec2(x, y) * k);
        self.pen.p.add(Shape::convex_polygon(points.to_vec(), hex(0xff2a2a), Stroke::NONE));
    }

    fn heading(&self, heading: f32) {
        let (r, k, w) = (self.r, self.k, self.w);
        let strip = r.with_max_y(r.bottom() - 14.0 * k);
        let clipped = self.pen.p.with_clip_rect(strip.intersect(self.pen.p.clip_rect()));
        let pen = Pen { p: &clipped, ..self.pen };
        let h = strip.height();
        pen.fill(0.0, 0.0, w, h, TAPE);
        for a in ticks(heading - 40.0, heading + 40.0, 5.0) {
            let x = w / 2.0 + (a - heading) * w / 70.0;
            let n = (a.round() as i32).rem_euclid(360);
            let major = n % 15 == 0;
            pen.line(&[(x, h), (x, h - if major { 8.0 } else { 4.0 } * k)], 1.5, WHITE);
            if major {
                let name = POINTS.get(n as usize / 45).filter(|_| n % 45 == 0);
                let (text, color) = name.map_or_else(|| (n.to_string(), WHITE), |s| (s.tr().into(), hex(0xffd000)));
                pen.text(&text, x, h / 2.0 - 2.0 * k, Align::Center, font(k, 11.0), color);
            }
        }
        let pen = &self.pen;
        let (bw, bh) = (44.0 * k, 17.0 * k);
        let (x, y) = (w / 2.0 - bw / 2.0, self.h - bh);
        pen.fill(x, y, bw, bh, Color32::BLACK);
        pen.frame(x, y, bw, bh, 1.0, WHITE);
        let n = (heading.round() as i32).rem_euclid(360);
        pen.plain(&format!("{n:03}"), w / 2.0, y + bh / 2.0, Align::Center, bold(k, 12.0), WHITE);
    }

    /// `left`: the speed tape; else the altitude tape. Its ticks are toward the horizon, the
    /// bands (m/s) at that edge, the target at the other.
    #[expect(clippy::too_many_arguments, reason = "what it shows")]
    fn tape(&self, left: bool, now: &Reading, bands: &[(Color32, f64, f64)], band_width: f32, look: &tapes::Target, tag: &str, units: &Units) {
        let (k, w, h, cy) = (self.k, self.w, self.h, self.h / 2.0);
        let q = if left { Quantity::Speed } else { Quantity::Alt };
        let shown = |v: f32| units.convert(q, v) as f32;
        let (major, step) = if left { (5.0, 2.5) } else { (20.0, 5.0) };
        let range = major * 5.0;
        let known = now.value.filter(|v| v.is_finite());
        let value = shown(known.unwrap_or(now.near));
        let value = if value.is_finite() { value } else { 0.0 };
        let y_of = |v: f32| cy - (shown(v) - value) * h / range;
        let clipped = self.pen.p.with_clip_rect(self.r.intersect(self.pen.p.clip_rect()));
        let pen = Pen { p: &clipped, ..self.pen };
        pen.fill(0.0, 0.0, w, h, TAPE);
        // As on an airspeed indicator; the scale makes room for them.
        let band = if bands.is_empty() { 0.0 } else { band_width * k };
        for (color, from, to) in bands {
            let (top, bottom) = (y_of(*to as f32).clamp(0.0, h), y_of(*from as f32).clamp(0.0, h));
            pen.fill(w - band, top, band, bottom - top, *color);
        }
        let (edge, dir, align) = if left { (w - band, -1.0, Align::Max) } else { (0.0, 1.0, Align::Min) };
        for t in ticks(value - range / 2.0, value + range / 2.0, step) {
            let y = cy - (t - value) * h / range;
            let is_major = (t / major - (t / major).round()).abs() < 1e-3;
            let len = if is_major { 10.0 } else { 5.0 } * k;
            pen.line(&[(edge, y), (edge + dir * len, y)], 1.5, WHITE);
            if is_major {
                pen.text(&format!("{:.0}", t + 0.0), edge + dir * 13.0 * k, y, align, font(k, 11.0), WHITE);
            }
        }
        // To what the autopilot is flying to; off the tape it still shows which way.
        let target = now.target.filter(|t| t.is_finite()).map(y_of);
        if let Some(y) = target.filter(|_| look.show_bar) {
            let bw = look.width as f32 * k;
            let x = if left { 0.0 } else { w - bw };
            pen.fill(x, cy.min(y), bw, (y - cy).abs(), TARGET);
        }

        let pen = &self.pen;
        let bh = 22.0 * k;
        pen.fill(2.0, cy - bh / 2.0, w - 4.0, bh, Color32::BLACK);
        pen.frame(2.0, cy - bh / 2.0, w - 4.0, bh, 1.0, WHITE);
        // One size for every value: the widest fits.
        let chars = if left { 3 } else { 5 };
        let most = 10i32.pow(chars) - 1;
        let number = (value.round() as i32).clamp(-(most / 10), most);
        let text = known.map_or("---".into(), |_| number.to_string());
        let big = ((w - 4.0 - 6.0 * k) / (chars as f32 * 0.58)).min(bh * 0.85).floor().max(7.0);
        let color = if now.dim {
            DIMMED
        } else if now.stale {
            STALE
        } else {
            WHITE
        };
        pen.plain(&text, w / 2.0, cy, Align::Center, theme::bold(big), color);
        let unit = format!("{}{tag}", units.label(q));
        let g = pen.p.layout_no_wrap(unit.clone(), bold(k, 10.0), WHITE);
        let uw = g.size().x + 8.0 * k;
        let y = cy + bh / 2.0;
        pen.fill(w / 2.0 - uw / 2.0, y, uw, 13.0 * k, Color32::BLACK);
        pen.frame(w / 2.0 - uw / 2.0, y, uw, 13.0 * k, 1.0, WHITE);
        pen.plain(&unit, w / 2.0, y + 6.5 * k, Align::Center, bold(k, 10.0), WHITE);
        if let Some(y) = target.filter(|_| look.show_marker) {
            self.target(left, y, look);
        }
    }

    /// Over the value's box, so it shows when the vehicle is close to it; at the tape's end when
    /// off the scale.
    fn target(&self, left: bool, y: f32, look: &tapes::Target) {
        let chevron = look.shape == tapes::Shape::Chevron;
        let len = look.size as f32 * self.k;
        let half = len * if chevron { 0.54 } else { 0.125 };
        let y = y.clamp(half, (self.h - half).max(half));
        let x = |by: f32| if left { by * len } else { self.w - by * len };
        let dark = Color32::from_black_alpha(178);
        if !chevron {
            self.pen.fill(x(0.0).min(x(1.0)), y - half, len, 2.0 * half, TARGET);
            self.pen.frame(x(0.0).min(x(1.0)), y - half, len, 2.0 * half, 1.0, dark);
            return;
        }
        // In two halves: a filled shape must not be hollow.
        for up in [-half, half] {
            let points = [(x(0.0), y + up), (x(0.45), y + up), (x(1.0), y), (x(0.55), y)];
            self.pen.shape(&points, TARGET, Stroke::NONE);
        }
        let outline = [
            (x(0.0), y - half),
            (x(0.45), y - half),
            (x(1.0), y),
            (x(0.45), y + half),
            (x(0.0), y + half),
            (x(0.55), y),
            (x(0.0), y - half),
        ];
        self.pen.line(&outline, 1.0, dark);
    }

    fn climb(&self, climb: f32) {
        self.pen.fill(0.0, 0.0, self.w, self.h, TAPE);
        let half = self.h / 2.0;
        let len = climb.clamp(-5.0, 5.0) / 5.0 * half;
        let color = if climb >= 0.0 { hex(0x30ff60) } else { hex(0xff8030) };
        self.pen.fill(1.0, half.min(half - len), self.w - 2.0, len.abs(), color);
    }

    fn aoa(&self, aoa: f32, zones: &Zones) {
        let (pen, k, w, h) = (&self.pen, self.k, self.w, self.h);
        let share = |a: f64| zones.share(a);
        let bw = 22.0 * k;
        let (x, top, bh) = (w - bw - 1.0, bw / 2.0, h - 14.0 * k - bw);
        let y = |f: f32| top + bh * (1.0 - f);
        let stops = [0.0, share(zones.green), share(zones.yellow), share(zones.red), 1.0];
        for (&[from, to], color) in stops.array_windows().zip([0x0000ff, 0x008000, 0xffff00, 0xff0000]) {
            pen.fill(x, y(to), bw, y(from) - y(to), hex(color));
        }
        pen.frame(x, top, bw, bh, 1.0, WHITE);
        let (tip, at) = (x + bw / 5.0, y(share(aoa.into())));
        let pointer = [(tip, at), (tip - bw / 2.0, at + bw / 2.0), (tip - bw / 2.0, at - bw / 2.0)];
        pen.shape(&pointer, Color32::BLACK, Stroke::new(1.0, WHITE));
        let color = if f64::from(aoa) >= zones.red { hex(0xff5050) } else { WHITE };
        pen.text(&format!("AOA {aoa:.1}°"), w / 2.0, h - 7.0 * k, Align::Center, font(k, 10.0), color);
    }

    fn link(&self, v: Option<&VehicleState>) {
        let (a, w, k) = (&self.pen, self.w, self.k);
        let q = v.filter(|v| v.connected && v.link_quality > 0.0).map_or(0.0, |v| v.link_quality);
        let row = 18.0 * k;
        let (bw, gap) = (4.0 * k, 2.0 * k);
        let x = w - 46.0 * k - 4.0 * (bw + gap);
        let lit = [0.0, 20.0, 50.0, 80.0].iter().filter(|least| q > **least).count();
        for i in 0..4 {
            let h = (row - 4.0 * k) * (i + 1) as f32 / 4.0;
            let color = match lit {
                _ if i >= lit => Color32::from_white_alpha(90),
                1 => hex(0xff3030),
                2 => hex(0xffd040),
                _ => hex(0x30e060),
            };
            a.fill(x + i as f32 * (bw + gap), row - 2.0 * k - h, bw, h, color);
        }
        a.text(&format!("{q:.0}%"), w, row / 2.0, Align::Max, font(k, 13.0), WHITE);
        if q <= 0.0 {
            let x = x - 2.0 * k;
            a.line(&[(x, 1.0), (w, row - 1.0)], 2.0, hex(0xff2020));
            a.line(&[(x, row - 1.0), (w, 1.0)], 2.0, hex(0xff2020));
        }
        if let Some(r) = v.and_then(|v| v.radio.as_ref()) {
            let text = format!("RSSI {}/{}", r.rssi, r.remrssi);
            a.text(&text, w, row * 1.5, Align::Max, font(k, 11.0), WHITE);
        }
    }

    fn battery(&self, v: Option<&VehicleState>) {
        let (a, k) = (&self.pen, self.k);
        let percent = v.map(|v| v.battery_remaining).filter(|p| *p >= 0).map(f32::from);
        let low = percent.is_some_and(|p| p < 20.0);
        let color = if low || v.is_none() { hex(0xff3030) } else { WHITE };
        let (iw, ih, x, y) = (13.0 * k, self.h - 4.0 * k, 1.0, 3.0 * k);
        a.frame(x, y, iw, ih, (1.6 * k).max(1.5), color);
        a.fill(x + iw * 0.3, y - 2.5 * k, iw * 0.4, 2.5 * k, color);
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
        a.text(&text, iw + 8.0 * k, self.h / 2.0 + 1.0, Align::Min, font(k, 14.0), color);
    }
}

/// Where the vehicle is really going.
fn flight_path(p: &Painter, at: Pos2, k: f32) {
    let r = 8.0 * k;
    // A dark edge under the red, so it reads on sky and ground.
    for (color, width) in [(Color32::from_black_alpha(140), 4.0), (hex(0xff2020), 2.0)] {
        let line = Stroke::new(width * k.min(1.5), color);
        let ring = (0..=32).map(|i| at + r * Vec2::angled(i as f32 / 32.0 * TAU)).collect();
        p.add(Shape::line(ring, line));
        for (d, len) in [(vec2(-1.0, 0.0), 12.0), (vec2(1.0, 0.0), 12.0), (vec2(0.0, -1.0), 8.0)] {
            p.line_segment([at + d * r, at + d * (r + len * k)], line);
        }
    }
}

/// Every 45° from north.
const POINTS: [Msg; 8] = [
    msg!("compass point" => "N"),
    msg!("compass point" => "NE"),
    msg!("compass point" => "E"),
    msg!("compass point" => "SE"),
    msg!("compass point" => "S"),
    msg!("compass point" => "SW"),
    msg!("compass point" => "W"),
    msg!("compass point" => "NW"),
];

fn fix_name(fix: u8) -> &'static str {
    match fix {
        1 => tr!("GPS fix type" => "No Fix"),
        2 => tr!("GPS fix type" => "2D Fix"),
        3 => tr!("GPS fix type" => "3D Fix"),
        4 => tr!("GPS fix type" => "3D DGPS"),
        5 => tr!("GPS fix type" => "RTK Float"),
        6 => tr!("GPS fix type" => "RTK Fixed"),
        7 => tr!("GPS fix type" => "Static"),
        8 => "PPP",
        _ => tr!("GPS fix type" => "No GPS"),
    }
}

#[cfg(test)]
mod tests {
    use mcs_vehicle::vehicle::EkfStatus;

    use super::*;

    #[test]
    fn the_corner_is_kept_free() {
        let hud = Rect::from_min_size(pos2(10.0, 20.0), vec2(500.0, 400.0));
        let at = |x: f32, y: f32, w: f32| Rect::from_min_size(pos2(x, y), vec2(w, 30.0));
        assert_eq!(clear_of_corner(at(15.0, 385.0, 180.0), hud, 20.0), at(30.0, 385.0, 180.0));
        for r in [at(15.0, 300.0, 180.0), at(200.0, 385.0, 60.0), at(10.0, 385.0, 500.0)] {
            assert_eq!(clear_of_corner(r, hud, 20.0), r);
        }
        assert_eq!(clear_of_corner(at(10.0, 390.0, 180.0), hud, 0.0), at(10.0, 390.0, 180.0));
    }

    #[test]
    fn a_scale_has_its_ticks_at_any_value() {
        assert_eq!(ticks(-6.0, 6.0, 5.0).collect::<Vec<_>>(), [-5.0, 0.0, 5.0]);
        assert!(ticks(1e9 - 50.0, 1e9 + 50.0, 5.0).count() < 40);
    }

    #[test]
    fn the_flight_path_is_drawn_against_the_horizon() {
        let path = FlightPath { course: 5.0, angle: 2.0 };
        // Over north, 10° to the right; 1° above where the nose points.
        let at = flight_path_offset(path, 355.0, [0.0, 1.0, 0.0], 8.0);
        assert!((at - vec2(80.0, -8.0)).length() < 1e-3, "{at}");
        // Banked right the horizon turns left, and with it the marker.
        let at = flight_path_offset(path, 355.0, [90.0, 1.0, 0.0], 8.0);
        assert!((at - vec2(-8.0, -80.0)).length() < 1e-3, "{at}");
        assert_eq!(flight_path_offset(path, 200.0, [0.0; 3], 1.0).x, 20.0f32.copysign(5.0 - 200.0 + 360.0));
    }

    #[test]
    fn a_position_is_lost_when_the_estimator_says_so() {
        let mut v = VehicleState::new(1, 1);
        assert!(no_position(&v), "none reported yet");
        v.has_position = true;
        assert!(!no_position(&v), "no estimator report");
        for (flags, lost) in [(0, true), (16, false), (16 | 128, true)] {
            v.ekf = Some(EkfStatus { flags, ..Default::default() });
            assert_eq!(no_position(&v), lost, "{flags}");
        }
    }

    #[test]
    fn the_banner_is_clear_of_the_armed_state() {
        let armed = |y: f32| Some(Rect::from_center_size(pos2(280.0, y), vec2(230.0, 70.0)));
        let usual = banner_y(420.0, 1.0, None, false);
        assert!((usual - 126.0).abs() < 1e-3);
        assert_eq!(banner_y(420.0, 1.0, armed(300.0), false), usual);
        // The usual place, 149: above DISARMED.
        let y = banner_y(420.0, 1.0, armed(149.0), false);
        assert!(y + 29.0 < 149.0 - 13.5 && y >= 420.0 * 0.12, "{y}");
        // No room above.
        assert!(banner_y(420.0, 1.0, armed(100.0), true) > 130.0);
    }
}
