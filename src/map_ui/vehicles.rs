//! Vehicles on the 2D map: the icon of their class, turned to the heading, with the heading and
//! target-bearing lines, and their homes (src/panels/map/FlightMode.tsx, vehicleIcon.ts, motion.ts).

use std::time::Instant;

use eframe::egui::{self, Color32, Painter, Pos2, Stroke, Vec2, pos2, vec2};
use mcs_vehicle::vehicle::VehicleClass;

use super::geo::{M_PER_DEG, wrap180};
use super::icons;
use crate::motion::Pose;

pub const PLANE: &str = "M16 2 L18 12 L30 18 L30 20 L18 17 L17.5 25 L21 28 L21 30 L16 28.5 L11 30 L11 28 L14.5 25 L14 17 L2 20 L2 18 L14 12 Z";
pub const ARROW: &str = "M16 2 L27 29 L16 23 L5 29 Z";
/// The icons' picture is 32 wide, drawn this large (points).
pub const SIZE: f32 = 40.0;
const LINE: f32 = 200.0;
pub const TRACK: Color32 = Color32::from_rgb(0xa9, 0x70, 0xff);
pub const HEADING: Color32 = Color32::from_rgb(0xff, 0x20, 0x20);
pub const BEARING: Color32 = Color32::from_rgb(0xff, 0x9a, 0x00);

/// Not the theme's: read over any map.
pub fn color(connected: bool, selected: bool) -> Color32 {
    match (connected, selected) {
        (false, _) => Color32::from_rgb(0x88, 0x88, 0x88),
        (true, true) => HEADING,
        (true, false) => Color32::from_rgb(0xff, 0xd0, 0x00),
    }
}

/// `yaw`: degrees clockwise from the top of the screen.
pub fn icon(p: &Painter, at: Pos2, yaw: f32, class: VehicleClass, color: Color32) {
    let k = SIZE / 32.0;
    let turn = egui::emath::Rot2::from_angle(yaw.to_radians());
    let place = |q: Pos2| at + turn * ((q - pos2(16.0, 16.0)) * k);
    let edge = Stroke::new(1.2 * k, Color32::BLACK);
    let shape = |d: &'static str, color| {
        for o in icons::path(d).iter() {
            p.add(icons::filled(o, place, color));
            p.add(egui::Shape::closed_line(o.points.iter().map(|q| place(*q)).collect(), edge));
        }
    };
    match class {
        VehicleClass::Plane | VehicleClass::Vtol => shape(PLANE, color),
        VehicleClass::Copter | VehicleClass::Heli => {
            for (a, b) in [((8.0, 8.0), (24.0, 24.0)), ((24.0, 8.0), (8.0, 24.0))] {
                p.line_segment([place(a.into()), place(b.into())], Stroke::new(3.0 * k, color));
            }
            for c in [(7.0, 7.0), (25.0, 7.0), (7.0, 25.0), (25.0, 25.0)] {
                p.circle(place(c.into()), 5.0 * k, color, edge);
            }
            shape("M16 5 L21 15 L11 15 Z", Color32::from_rgb(0xff, 0x30, 0x30));
        }
        _ => shape(ARROW, color),
    }
}

/// A line from the vehicle along a bearing.
pub fn nav_line(p: &Painter, at: Pos2, bearing: f32, color: Color32) {
    let (s, c) = bearing.to_radians().sin_cos();
    p.line_segment([at, at + vec2(s, -c) * LINE], Stroke::new(2.0, color));
}

/// Where the vehicle set its home.
pub fn home(p: &Painter, at: Pos2) {
    let red = Color32::from_rgb(0xcc, 0, 0);
    p.circle(at, 10.0, Color32::WHITE, Stroke::new(2.0, red));
    p.text(at, egui::Align2::CENTER_CENTER, "H", crate::theme::bold(12.0), red);
}

/// Text on the map, readable over any picture.
pub fn label(p: &Painter, center_top: Pos2, text: &str, size: f32) {
    let g = p.layout_no_wrap(text.into(), crate::theme::semibold(size), Color32::WHITE);
    let r = egui::Rect::from_min_size(center_top - vec2(g.size().x / 2.0, 0.0), g.size());
    p.rect_filled(r.expand2(Vec2::new(3.0, 0.0)), 3.0, Color32::from_black_alpha(140));
    p.galley(r.min, g, Color32::WHITE);
}

/// What a vehicle says of where it is going.
#[derive(Clone, Copy, Default, PartialEq)]
pub struct Nav {
    pub target_bearing: f64,
    pub wp_dist: f64,
    pub current_wp: u16,
    pub groundspeed: f64,
}

/// Nearer the target than this (meters, or seconds at the ground speed) the reported bearing is
/// drawn as it is: the smoothed position could pass the point and turn the line around.
const NEAR_M: f64 = 10.0;
const NEAR_S: f64 = 1.0;
/// The point worked out moving more than this is a new target, shown at once; less is the error of
/// working it out, faded.
const MOVED_M: f64 = 15.0;
const MOVED_S: f64 = 1.0;
const MOVED_DEG: f64 = 2.0;
const BLEND_S: f64 = 0.3;

struct Seen {
    nav: Nav,
    target: (f64, f64),
    /// Degrees still to fade out, since then.
    error: (Instant, f64),
}

/// The bearing to the vehicle's target, turning smoothly between messages: the point the bearing
/// and distance give is kept, and seen from where the vehicle is drawn.
#[derive(Default)]
pub struct TargetBearing(Option<Seen>);

impl TargetBearing {
    /// Feed every state, with the position drawn now.
    pub fn update(&mut self, nav: Nav, at: (f64, f64), pose: Option<&Pose>, now: Instant) {
        if self
            .0
            .as_ref()
            .is_some_and(|s| (s.nav.target_bearing, s.nav.wp_dist, s.nav.current_wp) == (nav.target_bearing, nav.wp_dist, nav.current_wp))
        {
            return;
        }
        let was = pose.and_then(|p| self.at(p, now));
        let target = super::geo::offset(at, nav.target_bearing, nav.wp_dist);
        let same = self.0.as_ref().is_some_and(|s| {
            let cos = at.0.to_radians().cos();
            let moved = ((target.0 - s.target.0) * M_PER_DEG).hypot(wrap180(target.1 - s.target.1) * M_PER_DEG * cos);
            let most = MOVED_M.max(nav.groundspeed * MOVED_S) + nav.wp_dist * MOVED_DEG.to_radians();
            s.nav.current_wp == nav.current_wp && moved <= most
        });
        self.0 = Some(Seen {
            nav,
            target,
            error: (now, 0.0),
        });
        if let (true, Some(was), Some(is)) = (same, was, pose.and_then(|p| self.at(p, now)))
            && let Some(s) = &mut self.0
        {
            s.error.1 = wrap180(was - is);
        }
    }

    /// Degrees clockwise from north; None before the first message.
    pub fn at(&self, pose: &Pose, now: Instant) -> Option<f64> {
        let s = self.0.as_ref()?;
        if !crate::motion::SMOOTHING.get() {
            return Some(s.nav.target_bearing.rem_euclid(360.0));
        }
        let north = (s.target.0 - pose.lat) * M_PER_DEG;
        let east = wrap180(s.target.1 - pose.lon) * M_PER_DEG * pose.lat.to_radians().cos();
        let near = north.hypot(east) < NEAR_M.max(s.nav.groundspeed * NEAR_S);
        let raw = if near { s.nav.target_bearing } else { east.atan2(north).to_degrees() };
        let x = (now.saturating_duration_since(s.error.0).as_secs_f64() / BLEND_S).min(1.0);
        Some((raw + s.error.1 * (1.0 - x * x * (3.0 - 2.0 * x))).rem_euclid(360.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn the_target_bearing_turns_smoothly() {
        let t0 = Instant::now();
        let pose = |lat, lon| Pose {
            lat,
            lon,
            alt: 0.0,
            angles: [0.0; 3],
        };
        let nav = |b, d, wp| Nav {
            target_bearing: b,
            wp_dist: d,
            current_wp: wp,
            groundspeed: 5.0,
        };
        let mut b = TargetBearing::default();
        let here = pose(41.0, -87.0);
        assert_eq!(b.at(&here, t0), None);
        b.update(nav(90.0, 1000.0, 1), (41.0, -87.0), Some(&here), t0);
        assert!((b.at(&here, t0).unwrap() - 90.0).abs() < 0.01);
        // Seen from further north the target is south of east.
        let north = pose(41.0 + 500.0 / M_PER_DEG, -87.0);
        assert!((b.at(&north, t0).unwrap() - 116.6).abs() < 0.2);
        // A degree of rounding fades, a new waypoint shows at once.
        b.update(nav(91.0, 1000.0, 1), (41.0, -87.0), Some(&here), t0);
        assert!((b.at(&here, t0).unwrap() - 90.0).abs() < 0.01);
        assert!((b.at(&here, t0 + Duration::from_secs(1)).unwrap() - 91.0).abs() < 0.01);
        b.update(nav(180.0, 1000.0, 2), (41.0, -87.0), Some(&here), t0);
        assert!((b.at(&here, t0).unwrap() - 180.0).abs() < 0.01);
    }
}
