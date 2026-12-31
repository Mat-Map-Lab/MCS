//! In the map's place on the recovery page: the vehicle around home, north up, with its track since
//! the page opened and range rings. No map: maps are what most likely failed.

use eframe::egui::{Align2, Color32, FontId, Pos2, Shape, Stroke, Ui, pos2, vec2};
use mcs_geo::{LatLon, M_PER_DEG, wrap180};
use mcs_ui::units::{self, Quantity};
use mcs_ui::{theme, tr};
use mcs_vehicle::vehicle::VehicleState;

/// Track points kept, and the least distance between two, m.
const MOST: usize = 600;
const STEP: f64 = 3.0;

/// Dark in every theme, as the marks on it expect.
const GROUND: Color32 = Color32::from_rgb(0x14, 0x20, 0x2b);
const RING: Color32 = Color32::from_rgb(0x3d, 0x53, 0x66);
const TEXT: Color32 = Color32::from_rgb(0x9f, 0xb2, 0xc2);
const TRACK: Color32 = Color32::from_rgb(0xc0, 0x84, 0xfc);
const HOME: Color32 = Color32::from_rgb(0xc0, 0x20, 0x20);

/// Meters east and north of `o` (flat: good enough to see where it is).
fn offset(o: LatLon, p: LatLon) -> [f64; 2] {
    [wrap180(p.1 - o.1) * M_PER_DEG * o.0.to_radians().cos(), (p.0 - o.0) * M_PER_DEG]
}

fn far([e, n]: [f64; 2]) -> f64 {
    e.hypot(n)
}

/// The outer ring's distance: 1, 2 or 5 × 10ⁿ m, at least `m` and 100 m.
fn ring_for(m: f64) -> f64 {
    if !m.is_finite() || m <= 100.0 {
        return 100.0;
    }
    let ten = 10f64.powf(m.log10().floor());
    [1.0, 2.0, 5.0].map(|k| k * ten).into_iter().find(|r| *r >= m).unwrap_or(10.0 * ten)
}

#[derive(Default)]
pub struct Plot {
    /// The vehicle the track is of.
    of: Option<u8>,
    track: Vec<LatLon>,
}

impl Plot {
    /// Each frame, whether or not it is drawn.
    pub fn follow(&mut self, v: Option<&VehicleState>) {
        let Some(v) = v.filter(|v| v.has_position) else { return };
        if self.of != Some(v.sysid) {
            (self.of, self.track) = (Some(v.sysid), Vec::new());
        }
        let here = (v.lat, v.lon);
        if self.track.last().is_none_or(|last| far(offset(*last, here)) >= STEP) {
            self.track.push(here);
            let over = self.track.len().saturating_sub(MOST);
            self.track.drain(..over);
        }
    }

    pub fn ui(&self, ui: &mut Ui, v: Option<&VehicleState>) {
        let rect = ui.available_rect_before_wrap();
        let p = ui.painter_at(rect);
        p.rect_filled(rect, 0.0, GROUND);
        let Some(v) = v.filter(|v| v.has_position) else {
            p.text(rect.center(), Align2::CENTER_CENTER, tr!("No position yet."), FontId::proportional(14.0), TEXT);
            return;
        };
        let here = (v.lat, v.lon);
        let home = v.home.map(|h| (h.lat, h.lon));
        let center = home.or(self.track.first().copied()).unwrap_or(here);
        let ring = ring_for(far(offset(center, here)));
        let (middle, r) = (rect.center(), (rect.width().min(rect.height()) / 2.0 - 24.0).max(20.0));
        let at = |place: LatLon| -> Pos2 {
            let [e, n] = offset(center, place).map(|m| (m / ring) as f32 * r);
            middle + vec2(e, -n)
        };
        let line = Stroke::new(1.0, RING);
        let u = units::of(ui.ctx());
        for k in [1.0, 0.5] {
            p.circle_stroke(middle, r * k, line);
            let text = u.format(Quantity::Dist, ring * f64::from(k), 0);
            p.text(middle + vec2(0.0, r * k - 3.0), Align2::CENTER_BOTTOM, text, FontId::proportional(12.0), TEXT);
        }
        p.hline(middle.x - r..=middle.x + r, middle.y, line);
        p.vline(middle.x, middle.y - r..=middle.y + r, line);
        p.text(middle - vec2(0.0, r + 2.0), Align2::CENTER_BOTTOM, "N", theme::bold(15.0), Color32::WHITE);
        p.add(Shape::line(self.track.iter().copied().chain([here]).map(at).collect(), Stroke::new(2.0, TRACK)));
        if home.is_some() {
            p.circle(middle, 9.0, Color32::WHITE, Stroke::new(2.0, HOME));
            p.text(middle, Align2::CENTER_CENTER, "H", theme::bold(12.0), HOME);
        }
        let (sin, cos) = v.heading.to_radians().sin_cos();
        let turned = |x: f32, y: f32| at(here) + vec2(x * cos - y * sin, x * sin + y * cos) * 2.0;
        // In halves: the arrow isn't convex.
        for side in [-1.0, 1.0] {
            let half = vec![turned(0.0, -6.0), turned(4.5 * side, 5.0), turned(0.0, 2.5)];
            p.add(Shape::convex_polygon(
                half,
                Color32::from_rgb(0xff, 0x20, 0x20),
                Stroke::new(1.0, Color32::BLACK),
            ));
        }
        let text = p.layout_no_wrap(u.position(v.lat, v.lon, 6), FontId::proportional(13.0), Color32::WHITE);
        let place = Align2::LEFT_BOTTOM.anchor_size(pos2(rect.left() + 8.0, rect.bottom() - 6.0), text.size() + vec2(12.0, 2.0));
        p.rect_filled(place, 0.0, Color32::from_black_alpha(153));
        p.galley(place.min + vec2(6.0, 1.0), text, Color32::WHITE);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ring_is_rounded_up_to_1_2_or_5() {
        let rings = [0.0, f64::NAN, 100.0, 101.0, 200.0, 201.0, 501.0, 1200.0, 60_000.0].map(ring_for);
        assert_eq!(rings, [100.0, 100.0, 100.0, 200.0, 200.0, 500.0, 1000.0, 2000.0, 100_000.0]);
    }

    #[test]
    fn a_track_is_one_vehicles_and_ends() {
        let mut p = Plot::default();
        let mut v = VehicleState::new(1, 1);
        (v.has_position, v.lat, v.lon) = (true, 47.0, 179.999_99);
        p.follow(Some(&v));
        v.lon = 179.999_991; // less than 3 m
        p.follow(Some(&v));
        assert_eq!(p.track.len(), 1);
        v.lon = -179.999_9; // over the date line: some 8 m, not around the world
        assert!(far(offset(p.track[0], (v.lat, v.lon))) < 20.0);
        for i in 0..700 {
            v.lat = 47.0 + f64::from(i) * 1e-4;
            p.follow(Some(&v));
        }
        assert_eq!(p.track.len(), MOST);
        v.sysid = 2;
        p.follow(Some(&v));
        assert_eq!(p.track.len(), 1);
    }
}
