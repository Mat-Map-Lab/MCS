//! Where vehicles were sent with Fly To Here (src/panels/map/guidedTarget.ts, guidedOverlay.ts): a
//! green pin, and the circle a plane or rover flies around it, while the vehicle stays in Guided.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use eframe::egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, pos2, vec2};
use mcs_vehicle::hub::Snapshot;

use super::{geo, icons};
use crate::params::View as Params;

/// As the mission's current waypoint.
pub const GREEN: Color32 = Color32::from_rgb(0x30, 0xd1, 0x58);
const DARK: Color32 = Color32::from_rgb(0x0b, 0x2e, 0x14);
/// A state can show the old mode for a moment after the point was accepted.
const GRACE: Duration = Duration::from_secs(5);
const RADIUS: [&str; 2] = ["WP_LOITER_RAD", "LOIT_RADIUS"];

#[derive(Clone, Copy, Debug)]
pub struct Target {
    pub lat: f64,
    pub lon: f64,
    /// Meters in `frame`.
    pub alt: f32,
    pub frame: u8,
    /// The vehicle's Guided mode number.
    pub mode: u32,
    pub sent: Instant,
    /// It has been seen in Guided since.
    pub seen: bool,
}

/// By system id. Shared with the threads that send vehicles there.
#[derive(Clone, Default)]
pub struct Targets(Arc<Mutex<BTreeMap<u8, Target>>>);

impl Targets {
    pub fn set(&self, sysid: u8, t: Target) {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).insert(sysid, t);
    }

    pub fn list(&self) -> Vec<(u8, Target)> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).iter().map(|(k, v)| (*k, *v)).collect()
    }

    /// Forget those whose vehicle left Guided, or is gone.
    pub fn follow(&self, s: &Snapshot) {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).retain(|id, t| {
            let Some(v) = s.vehicles.iter().find(|v| v.sysid == *id && v.connected) else {
                return false;
            };
            t.keep(v.mode_num, Instant::now())
        });
    }
}

impl Target {
    fn keep(&mut self, mode: u32, now: Instant) -> bool {
        if mode == self.mode {
            self.seen = true;
            return true;
        }
        !self.seen && now.saturating_duration_since(self.sent) <= GRACE
    }
}

/// The circle flown around the target: its radius, and which way (None: it holds inside it).
/// Not known without the parameters; a copter has none.
pub fn loiter(p: &Params) -> Option<(f64, Option<bool>)> {
    let found = RADIUS.iter().find_map(|n| Some((*n, p.get(n)?)))?;
    let r = found.1.abs();
    (r > 0.0 && r.is_finite()).then_some((r, (found.0 == RADIUS[0]).then_some(found.1 > 0.0)))
}

/// `at`: where a point is on the screen.
pub fn paint(p: &Painter, t: &Target, circle: Option<(f64, Option<bool>)>, at: impl Fn(f64, f64) -> Option<Pos2>) {
    if let Some((radius, way)) = circle {
        let ring: Vec<Pos2> = geo::ring((t.lat, t.lon), radius, way.unwrap_or(true))
            .into_iter()
            .filter_map(|(lat, lon)| at(lat, lon))
            .collect();
        dashed_ring(p, &ring, GREEN, way.is_some());
    }
    if let Some(at) = at(t.lat, t.lon).filter(|at| p.clip_rect().expand(40.0).contains(*at)) {
        pin(p, at, 26.0, GREEN, DARK);
    }
}

/// A dashed circle, with chevrons along it the way its points go.
pub fn dashed_ring(p: &Painter, ring: &[Pos2], color: Color32, chevrons: bool) {
    let seen = p.clip_rect().expand(20.0);
    if !Rect::from_points(ring).intersects(seen) {
        return;
    }
    let stroke = Stroke::new(2.0, color.gamma_multiply(0.95));
    let mut to_next = 45.0;
    let mut run = Vec::new();
    for s in ring.windows(2) {
        // Zoomed far in, only the part in view is cut into dashes.
        if !Rect::from_two_pos(s[0], s[1]).intersects(seen) {
            p.extend(Shape::dashed_line(&std::mem::take(&mut run), stroke, 6.0, 4.0));
            continue;
        }
        if run.is_empty() {
            run.push(s[0]);
        }
        run.push(s[1]);
        let along = s[1] - s[0];
        let length = along.length();
        while chevrons && to_next < length {
            chevron(p, s[0] + along * (to_next / length), along / length, color);
            to_next += 90.0;
        }
        to_next -= length;
    }
    p.extend(Shape::dashed_line(&run, stroke, 6.0, 4.0));
}

fn chevron(p: &Painter, at: Pos2, ahead: eframe::egui::Vec2, color: Color32) {
    let side = vec2(-ahead.y, ahead.x);
    let points = vec![at - ahead * 2.4 - side * 4.2, at + ahead * 2.4, at - ahead * 2.4 + side * 4.2];
    p.add(Shape::line(points.clone(), Stroke::new(4.5, Color32::from_black_alpha(166))));
    p.add(Shape::line(points, Stroke::new(2.5, color)));
}

/// A map pin with its point at `at`.
pub fn pin(p: &Painter, at: Pos2, width: f32, fill: Color32, dark: Color32) {
    const PIN: &str = "M13 1C6.4 1 1 6.3 1 12.8 1 21.6 13 35 13 35s12-13.4 12-22.2C25 6.3 19.6 1 13 1z";
    let k = width / 26.0;
    let place = |q: Pos2| at + (q - pos2(13.0, 36.0)) * k;
    for o in icons::path(PIN).iter() {
        p.add(icons::filled(o, place, fill));
        p.add(Shape::closed_line(o.points.iter().map(|q| place(*q)).collect(), Stroke::new(1.5 * k, dark)));
    }
    p.circle_filled(place(pos2(13.0, 13.0)), 4.5 * k, dark);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_target_lives_while_the_vehicle_is_in_guided() {
        let now = Instant::now();
        let mut t = Target {
            lat: 1.0,
            lon: 2.0,
            alt: 50.0,
            frame: 3,
            mode: 15,
            sent: now,
            seen: false,
        };
        assert!(t.keep(10, now + Duration::from_secs(1)), "the old mode, still");
        assert!(!t.keep(10, now + Duration::from_secs(6)));
        assert!(t.keep(15, now + Duration::from_secs(1)));
        assert!(!t.keep(10, now + Duration::from_secs(2)), "it left Guided");
    }
}
