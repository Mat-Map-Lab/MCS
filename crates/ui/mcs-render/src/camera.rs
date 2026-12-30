//! Where the map looks. World coordinates are web mercator, 0-1 across the whole world, in f64;
//! only offsets from the view's center reach the GPU, so f32 stays exact at any zoom.

use mcs_geo::mercator::MAX_LAT;
pub use mcs_geo::mercator::{clamp_past, lat_lon, world, world_past};

/// Tiles are 256 px; at zoom `z` the world is `256 * 2^z` physical pixels wide.
pub const TILE_PX: f64 = 256.0;
pub const MIN_ZOOM: f64 = 2.0;
pub const MAX_ZOOM: f64 = 22.0;

/// On a globe: from this zoom (at the equator) on it is drawn flat. A screen is so small a piece of
/// it by then that the two are a pixel or so apart, and the flat map costs less.
const FLAT_FROM: f64 = 14.0;
/// A drag holds the ground under the mouse up to this far from the globe's middle (of its radius);
/// further out it would spin away.
const HOLD: f64 = 0.85;
/// Close to a pole the ground under the mouse is let go rather than spun with it: a globe never
/// turns further round its axis than one radian in this many px of a drag, or in this share of its
/// radius where that is less, unless its middle still goes no further than 1 / `SPIN` of the drag.
const SPIN_PX: f64 = 120.0;
const SPIN: f64 = 0.3;
/// Nor does it tilt further than this many times what the same drag does in its middle.
const TILT: f64 = 2.0;
/// The mouse's way over a globe is followed in steps of this much of its radius.
const STEP: f64 = 0.004;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Camera {
    pub x: f64,
    pub y: f64,
    /// Of the middle of the view.
    pub zoom: f64,
    /// Zoomed out the Earth is a ball, seen from far away, north up ([`Self::round`]).
    pub globe: bool,
}

/// What the shaders need of a globe (globe.wgsl).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Globe {
    /// Physical pixels.
    pub radius: f64,
    /// The view's center: its height on the map as an angle (0 at the equator), and its latitude's
    /// sine and cosine.
    pub psi: f64,
    pub sin: f64,
    pub cos: f64,
}

/// How often a flat map repeats the world on either side of the copy in its middle: `world` wide, in a
/// view this wide.
pub fn repeats(world: f64, view: f64) -> i32 {
    /// Of the widest screens at the lowest zoom.
    const MOST: f64 = 16.0;
    (view / world / 2.0 - 0.5).ceil().clamp(0.0, MOST) as i32
}

/// The cosine of the latitude at a height on the map.
fn cos_lat(y: f64) -> f64 {
    1.0 / (std::f64::consts::PI * (1.0 - 2.0 * y)).cosh()
}

impl Globe {
    /// A point so far east (world units) at this height on the map: how far east, north and toward
    /// the eye it is from the globe's center, in its radius. From differences, so it is exact close
    /// to the middle too.
    pub fn toward(&self, dx: f64, y: f64) -> [f64; 3] {
        let psi = std::f64::consts::PI * (1.0 - 2.0 * y);
        let (d, cos) = (psi - self.psi, 1.0 / psi.cosh());
        let half = (dx * std::f64::consts::PI).sin();
        let round = 2.0 * cos * half * half;
        let north = 2.0 * ((psi + self.psi) / 2.0).cosh() * (d / 2.0).sinh() * cos * self.cos;
        let down = 2.0 * (d / 2.0).sinh().powi(2) * cos * self.cos;
        [
            cos * (dx * std::f64::consts::TAU).sin(),
            north + self.sin * round,
            1.0 - down - self.cos * round,
        ]
    }
}

impl Camera {
    pub fn at(lat: f64, lon: f64, zoom: f64) -> Self {
        let [x, y] = world(lat, lon);
        Self { x, y, zoom, globe: false }
    }

    /// The globe as it is drawn; None: a flat map, or near enough for one.
    pub fn round(&self) -> Option<Globe> {
        use std::f64::consts::{PI, TAU};
        // Asked for every point: a flat map pays nothing for it.
        if !self.globe {
            return None;
        }
        let psi = PI * (1.0 - 2.0 * self.y);
        let cos = 1.0 / psi.cosh();
        (self.zoom - cos.log2() < FLAT_FROM).then(|| Globe {
            radius: self.scale() / TAU / cos,
            psi,
            sin: psi.tanh(),
            cos,
        })
    }

    /// Whether the map is a globe, zoomed out. A flat one can't be zoomed out as far near a pole.
    pub fn set_globe(&mut self, on: bool) {
        self.globe = on;
        self.zoom = self.zoom.max(self.least_zoom());
    }

    /// The same size of globe from everywhere: near a pole the map's zoom is lower.
    fn least_zoom(&self) -> f64 {
        if self.globe { MIN_ZOOM + cos_lat(self.y).log2() } else { MIN_ZOOM }
    }

    /// The zoom at the place in view where the map is drawn largest.
    pub fn most_zoom(&self) -> f64 {
        self.round().map_or(self.zoom, |g| self.zoom - g.cos.log2())
    }

    /// Whether the globe's edge can be seen in a map of this many px.
    pub fn sees_edge(&self, size_px: [f64; 2]) -> bool {
        self.round().is_some_and(|g| g.radius < size_px[0].hypot(size_px[1]) / 2.0)
    }

    /// Physical pixels per world unit.
    pub fn scale(&self) -> f64 {
        TILE_PX * self.zoom.exp2()
    }

    /// Physical pixels from the view's center, the short way round the antimeridian. On the far
    /// side of a globe: where it would be seen through it ([`Self::sees`]).
    pub fn to_px(&self, [x, y]: [f64; 2]) -> [f64; 2] {
        let dx = x - self.x;
        match self.round() {
            None => [(dx - dx.round()) * self.scale(), (y - self.y) * self.scale()],
            Some(g) => {
                let [east, north, _] = g.toward(dx, y);
                [east * g.radius, -north * g.radius]
            }
        }
    }

    /// How far to the side (px) the world is seen again in a view this wide, beside where
    /// [`Self::to_px`] has it.
    pub fn copies(&self, width_px: f64) -> impl Iterator<Item = f64> + use<> {
        let scale = self.scale();
        let n = if self.round().is_some() { 0 } else { repeats(scale, width_px) };
        (-n..=n).filter(|k| *k != 0).map(move |k| f64::from(k) * scale)
    }

    /// Whether a point is on this side of the globe; on a flat map all are.
    pub fn sees(&self, [x, y]: [f64; 2]) -> bool {
        self.round().is_none_or(|g| g.toward(x - self.x, y)[2] > 0.0)
    }

    /// Which way north is at a point as it is drawn, degrees clockwise from up: on a globe only
    /// in the middle straight up.
    pub fn north(&self, [x, y]: [f64; 2]) -> f64 {
        const NEAR: f64 = 1e-6;
        if self.round().is_none() {
            return 0.0;
        }
        let ([ax, ay], [bx, by]) = (self.to_px([x, y]), self.to_px([x, y - NEAR]));
        (bx - ax).atan2(ay - by).to_degrees()
    }

    /// The point there; None: beside the globe.
    pub fn ground(&self, [px, py]: [f64; 2]) -> Option<[f64; 2]> {
        let Some(g) = self.round() else {
            return Some([self.x + px / self.scale(), self.y + py / self.scale()]);
        };
        let (east, north) = (px / g.radius, -py / g.radius);
        let up = 1.0 - east * east - north * north;
        if up < 0.0 {
            return None;
        }
        let up = up.sqrt();
        let (sin, out) = (north * g.cos + up * g.sin, up * g.cos - north * g.sin);
        let y = 0.5 - sin.clamp(-1.0, 1.0).atanh() / std::f64::consts::TAU;
        Some([self.x + east.atan2(out) / std::f64::consts::TAU, clamp_past(y)])
    }

    /// The point there; beside the globe the nearest on its edge.
    pub fn from_px(&self, px: [f64; 2]) -> [f64; 2] {
        self.ground(px).unwrap_or_else(|| {
            let k = self.round().map_or(0.0, |g| g.radius * 0.999_999 / px[0].hypot(px[1]));
            self.ground(px.map(|v| v * k)).unwrap_or([self.x, self.y])
        })
    }

    /// West, south, east, north (degrees) of a map of this many px.
    pub fn bounds(&self, size_px: [f64; 2]) -> [f64; 4] {
        const STEPS: i32 = 8;
        let half = size_px.map(|s| s / 2.0);
        let (mut lo, mut hi) = ([self.x, self.y], [self.x, self.y]);
        let whole = self.sees_edge(size_px);
        for i in -STEPS..=STEPS {
            let t = f64::from(i) / f64::from(STEPS);
            let edges = [[t, -1.0], [t, 1.0], [-1.0, t], [1.0, t]];
            for [x, y] in edges.into_iter().filter_map(|e| self.ground([e[0] * half[0], e[1] * half[1]])) {
                (lo, hi) = ([lo[0].min(x), lo[1].min(y)], [hi[0].max(x), hi[1].max(y)]);
            }
        }
        // A pole in view has every longitude round it.
        let pole = |y: f64| self.globe && self.sees([self.x, y]) && self.to_px([self.x, y])[1].abs() < half[1];
        let (north, south) = (pole(0.0), pole(1.0));
        if whole || north || south {
            (lo[0], hi[0]) = (self.x - 0.5, self.x + 0.5);
        }
        if whole || north {
            lo[1] = 0.0;
        }
        if whole || south {
            hi[1] = 1.0;
        }
        let ((north, west), (south, east)) = (lat_lon([lo[0], lo[1].max(0.0)]), lat_lon([hi[0], hi[1].min(1.0)]));
        [west, south, east, north]
    }

    /// Show all these points (world coordinates) in a map of this many px, with room around them.
    pub fn fit(&mut self, points: impl IntoIterator<Item = [f64; 2]>, size_px: [f64; 2]) {
        let all: Vec<[f64; 2]> = points.into_iter().collect();
        let mut points = all.iter().copied();
        let Some(first) = points.next() else { return };
        let (mut lo, mut hi) = (first, first);
        for p in points {
            // The short way round from the first, across the antimeridian too.
            let dx = p[0] - first[0];
            let p = [first[0] + dx - dx.round(), p[1]];
            for ((lo, hi), p) in lo.iter_mut().zip(&mut hi).zip(p) {
                (*lo, *hi) = (lo.min(p), hi.max(p));
            }
        }
        let zoom = |px: f64, size: f64| (px * 0.8 / size.max(1e-9) / TILE_PX).log2();
        // One point, or a few close ones: not nearer than a field.
        let zoom = zoom(size_px[0], hi[0] - lo[0]).min(zoom(size_px[1], hi[1] - lo[1]));
        self.zoom = zoom.clamp(MIN_ZOOM, 17.0);
        self.x = ((lo[0] + hi[0]) / 2.0).rem_euclid(1.0);
        self.y = ((lo[1] + hi[1]) / 2.0).clamp(0.0, 1.0);
        // On a globe what is far from the middle is nearer to it, or further away.
        if let Some(g) = self.round() {
            let mut most: f64 = 1e-9;
            for p in all {
                let [x, y] = if self.sees(p) { self.to_px(p) } else { [g.radius; 2] };
                most = most.max(x.abs() / size_px[0]).max(y.abs() / size_px[1]);
            }
            self.zoom = (self.zoom + (0.4 / most).log2()).clamp(self.least_zoom(), 17.0);
        }
    }

    /// Dragged from one place on the screen (px from the center) to another: the ground follows.
    pub fn drag(&mut self, from: [f64; 2], to: [f64; 2]) {
        if let Some(g) = self.round() {
            self.follow(&g, g.radius, from.map(|v| v / g.radius), to.map(|v| v / g.radius));
        } else {
            self.pan_px(to[0] - from[0], to[1] - from[1]);
        }
    }

    /// Turn the globe, north up, with the mouse going from one place to another (from the center, in
    /// its radius). The ground under the mouse stays there wherever that takes no more than a calm
    /// turn; how fast it turns never jumps from one place to the next. `size`: its radius meanwhile, px.
    fn follow(&mut self, g: &Globe, size: f64, from: [f64; 2], to: [f64; 2]) {
        let way = [to[0] - from[0], to[1] - from[1]];
        let steps = (way[0].hypot(way[1]) / STEP).ceil().clamp(1.0, 500.0);
        let step = way.map(|v| v / steps);
        let least = (SPIN_PX / size).min(SPIN);
        let most = MAX_LAT.to_radians();
        let (mut lon, mut lat) = (0.0, g.psi.sinh().atan());
        for i in 0..steps as u32 {
            let at = |t: f64| [from[0] + step[0] * (f64::from(i) + t), from[1] + step[1] * (f64::from(i) + t)];
            // As it turns halfway through the step: next to no drift.
            let half = Self::turn(lat, at(0.0), step, least)[1] / 2.0;
            let [east, north] = Self::turn((lat + half).clamp(-most, most), at(0.5), step, least);
            lon += east;
            lat = (lat + north).clamp(-most, most);
        }
        self.turn_to(self.x + lon / std::f64::consts::TAU, lat, g.radius);
    }

    /// How far east and north (radians) the view goes from this latitude as the mouse, there, moves
    /// by a small `step` (right and down, in the globe's radius).
    fn turn(lat: f64, at: [f64; 2], step: [f64; 2], least: f64) -> [f64; 2] {
        // Out at the edge and beside the globe it turns more and more as in its middle.
        let away = at[0].hypot(at[1]);
        let k = if away > HOLD { (2.0 * HOLD - away).max(0.0) / away } else { 1.0 };
        let (east, north) = (at[0] * k, -at[1] * k);
        let up = (1.0 - east * east - north * north).sqrt();
        let (sin, cos) = lat.sin_cos();
        // How far a turn round the axis moves the ground there to the side: nothing at a pole, and
        // the other way beyond it.
        let out = up * cos - north * sin;
        let least = least.max(SPIN * cos);
        let spin = -step[0] * out / (out * out).max(least * least);
        let most = TILT * step[0].hypot(step[1]);
        let tilt = ((step[1] - sin * east * spin) / up).clamp(-most, most);
        [spin, tilt]
    }

    /// The globe as large as it was, seen from over there.
    fn turn_to(&mut self, x: f64, lat: f64, radius: f64) {
        self.x = x.rem_euclid(1.0);
        self.y = world(lat.to_degrees(), 0.0)[1].clamp(0.0, 1.0);
        self.zoom = (radius * std::f64::consts::TAU * cos_lat(self.y) / TILE_PX).log2();
    }

    pub fn pan_px(&mut self, dx: f64, dy: f64) {
        if let Some(g) = self.round() {
            // Near a pole it doesn't spin faster and faster.
            let x = self.x - dx / g.radius / g.cos.max(0.2) / std::f64::consts::TAU;
            return self.turn_to(x, g.sin.asin() + dy / g.radius, g.radius);
        }
        let [x, y] = self.from_px([-dx, -dy]);
        self.x = x.rem_euclid(1.0);
        self.y = y.clamp(0.0, 1.0);
    }

    /// Zoom by `delta` levels; what is under `px` (from the center) stays there. On a globe: as long
    /// as that isn't out at its edge or at a pole.
    pub fn zoom_at(&mut self, delta: f64, px: [f64; 2]) {
        let (before, was) = (self.ground(px), self.zoom);
        self.zoom = (self.zoom + delta).clamp(self.least_zoom(), MAX_ZOOM);
        if let Some(g) = self.round() {
            // The mouse is nearer to the middle of a larger globe: as if dragged there.
            let on = |radius: f64| {
                let k = 1.0 / radius.max(px[0].hypot(px[1]) / HOLD);
                px.map(|v| v * k)
            };
            let before = g.radius * (was - self.zoom).exp2();
            let (from, to) = (on(before), on(g.radius));
            if from != to {
                // Between the two: zooming out again goes the same way back.
                self.follow(&g, (before * g.radius).sqrt(), from, to);
            }
            return;
        }
        let Some(before) = before else { return };
        let after = self.from_px(px);
        self.x = (self.x + before[0] - after[0]).rem_euclid(1.0);
        self.y = (self.y + before[1] - after[1]).clamp(0.0, 1.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The ground beyond the map's tiles is there on a globe: a click near the pole is of that place.
    #[test]
    fn a_globe_has_places_up_to_the_pole() {
        let mut c = Camera::at(84.0, 0.0, 2.0);
        c.set_globe(true);
        for (lat, lon) in [(88.0, 30.0), (89.5, -120.0), (86.0, 179.0)] {
            let (a, b) = lat_lon(c.from_px(c.to_px(world_past(lat, lon))));
            let b = (b + 540.0).rem_euclid(360.0) - 180.0;
            assert!((a - lat).abs() < 1e-6 && (b - lon).abs() < 1e-5, "{a} {b}");
        }
    }

    #[test]
    fn fits_points_across_the_antimeridian() {
        let mut c = Camera::at(0.0, 0.0, 3.0);
        let ends = [world(10.0, 179.0), world(12.0, -179.0)];
        c.fit(ends, [1000.0, 800.0]);
        for p in ends {
            let [x, y] = c.to_px(p);
            assert!(x.abs() <= 401.0 && y.abs() <= 321.0, "{x} {y}");
        }
        // Taller than wide here: the height decides.
        assert!(c.to_px(ends[0])[1] > 319.0, "as large as it goes");
        c.fit([world(10.0, 20.0)], [1000.0, 800.0]);
        assert!((c.zoom, c.x) == (17.0, world(10.0, 20.0)[0]));
    }

    #[test]
    fn world_and_back() {
        for (lat, lon) in [(41.85943, -87.608687), (-33.9, 151.2), (0.0, 0.0), (84.0, 179.9)] {
            let (la, lo) = lat_lon(world(lat, lon));
            assert!((la - lat).abs() < 1e-9 && (lo - lon).abs() < 1e-9, "{lat},{lon} -> {la},{lo}");
        }
    }

    #[test]
    fn zooming_keeps_the_point_under_the_cursor() {
        let mut c = Camera::at(41.86, -87.6, 14.0);
        let px = [310.0, -120.0];
        let before = c.from_px(px);
        c.zoom_at(1.7, px);
        let after = c.to_px(before);
        assert!((after[0] - px[0]).abs() < 1e-3 && (after[1] - px[1]).abs() < 1e-3, "{after:?}");
    }

    #[test]
    fn across_the_antimeridian() {
        let c = Camera::at(0.0, 179.99, 10.0);
        assert!(c.to_px(world(0.0, -179.99))[0].abs() < 100.0);
    }

    #[test]
    fn a_wide_view_sees_the_world_again() {
        let c = Camera::at(0.0, 0.0, 2.0);
        let copies = |width| c.copies(width).collect::<Vec<_>>();
        assert_eq!(copies(1024.0), [0.0; 0], "all of it, once");
        assert_eq!(copies(1970.0), [-1024.0, 1024.0]);
        assert_eq!(copies(3840.0), [-2048.0, -1024.0, 1024.0, 2048.0]);
        assert_eq!(globe(0.0, 0.0, 2.0).copies(3840.0).count(), 0);
    }

    fn globe(lat: f64, lon: f64, zoom: f64) -> Camera {
        Camera {
            globe: true,
            ..Camera::at(lat, lon, zoom)
        }
    }

    #[test]
    fn a_globe_and_back() {
        for (lat, lon, zoom) in [(41.0, -87.0, 3.0), (-70.0, 179.0, 2.5), (0.0, 0.0, 9.0), (84.0, 10.0, 6.0)] {
            let c = globe(lat, lon, zoom);
            let r = c.round().unwrap().radius;
            assert!(c.to_px([c.x, c.y])[0].abs() < 1e-9);
            for (px, py) in [(0.5, 0.0), (-0.3, 0.6), (0.0, -0.2), (0.6, 0.6)] {
                let px = [px * r, py * r];
                let w = c.ground(px).unwrap();
                // The map ends short of the poles.
                if w[1] <= 0.0 || w[1] >= 1.0 {
                    continue;
                }
                let back = c.to_px(w);
                assert!((back[0] - px[0]).abs() < 1e-5 * r && (back[1] - px[1]).abs() < 1e-5 * r, "{px:?} {back:?}");
                assert!(c.sees(w) && !c.sees([w[0] + 0.5, 1.0 - w[1]]));
            }
            assert_eq!(c.ground([r, r]), None);
        }
    }

    #[test]
    fn a_globe_goes_over_into_the_flat_map() {
        let (at, px) = (Camera::at(41.0, -87.0, 0.0), [800.0, -500.0]);
        let zoom = FLAT_FROM + cos_lat(at.y).log2();
        let (round, flat) = (
            Camera {
                zoom: zoom - 1e-6,
                globe: true,
                ..at
            },
            Camera { zoom, globe: true, ..at },
        );
        assert!(round.round().is_some() && flat.round().is_none());
        let there = flat.to_px(round.from_px(px));
        assert!((there[0] - px[0]).hypot(there[1] - px[1]) < 1.5, "{there:?}");
    }

    #[test]
    fn a_globe_follows_the_mouse_and_stays_as_large() {
        for (lat, from, to) in [
            (41.0, [100.0, 50.0], [-60.0, 90.0]),
            (80.0, [0.0, -100.0], [30.0, -50.0]),
            (-60.0, [5.0, 5.0], [90.0, 0.0]),
        ] {
            let mut c = globe(lat, 179.0, 3.0);
            let (held, r) = (c.from_px(from), c.round().unwrap().radius);
            c.drag(from, to);
            let now = c.to_px(held);
            assert!((now[0] - to[0]).hypot(now[1] - to[1]) < 0.01, "{lat}: {now:?}");
            assert!((c.round().unwrap().radius - r).abs() < 1e-6 * r);
            c.zoom_at(0.5, to);
            let now = c.to_px(held);
            assert!((now[0] - to[0]).hypot(now[1] - to[1]) < 0.01, "{lat}: {now:?}");
        }
        // Beside it, and over the pole: it stays a view of the map.
        let mut c = globe(41.0, 0.0, 2.0);
        for _ in 0..50 {
            c.drag([900.0, 0.0], [900.0, 300.0]);
            c.zoom_at(-1.0, [900.0, 0.0]);
        }
        assert!(c.zoom.is_finite() && (0.0..=1.0).contains(&c.y) && (c.most_zoom() - MIN_ZOOM).abs() < 1e-6);
        c.set_globe(false);
        assert_eq!(c.zoom, MIN_ZOOM);
    }

    /// How far the middle of the view went over the ground, and round the axis, radians.
    fn turned(a: &Camera, b: &Camera) -> [f64; 2] {
        let [x, y, z] = Camera { zoom: 2.0, ..*a }.round().unwrap().toward(b.x - a.x, b.y);
        let round = b.x - a.x;
        [x.hypot(y).atan2(z), (round - round.round()).abs() * std::f64::consts::TAU]
    }

    #[test]
    fn a_globe_never_jumps() {
        for lat in [-85.0, -60.0, 0.0, 41.0, 75.0, 84.0, 85.0] {
            for size in [2.0, 3.0, 4.5] {
                let start = globe(lat, 20.0, size + cos_lat(world(lat, 0.0)[1]).log2());
                let r = start.round().unwrap().radius;
                for (i, j) in (-30..=30).flat_map(|i| (-30..=30).map(move |j| (i, j))) {
                    let from = [f64::from(i) / 20.0 * r, f64::from(j) / 20.0 * r];
                    for way in [[3.0, 0.0], [0.0, 3.0], [-2.0, 2.0], [0.0, -3.0]] {
                        let mut c = start;
                        c.drag(from, [from[0] + way[0], from[1] + way[1]]);
                        let [far, round] = turned(&start, &c);
                        let px = 3.0 / r;
                        assert!(
                            far < 4.0 * px && round < px / SPIN.min(SPIN_PX / r) * 1.01,
                            "{lat} {size} {from:?} {way:?}: {far} {round}"
                        );
                    }
                    // A little wheel, in and back out: a little turn, and none is left over.
                    let mut c = start;
                    c.zoom_at(0.05, from);
                    let [far, round] = turned(&start, &c);
                    assert!(far < 0.13 && round < 0.13 / SPIN.min(SPIN_PX / r), "{lat} {size} {from:?}: {far} {round}");
                    c.zoom_at(-0.05, from);
                    let back = turned(&start, &c);
                    assert!(lat.abs() > 80.0 || back[0] < 1e-3, "{lat} {size} {from:?}: {back:?}");
                }
            }
        }
    }

    #[test]
    fn a_globe_shows_the_points_it_is_to_fit() {
        let size = [1000.0, 700.0];
        for ends in [[(60.0, -120.0), (10.0, -30.0)], [(-50.0, 170.0), (-10.0, -160.0)], [(0.0, 0.0), (0.0, 170.0)]] {
            let mut c = globe(0.0, 0.0, 5.0);
            c.fit(ends.map(|p| world(p.0, p.1)), size);
            for p in ends {
                let [x, y] = c.to_px(world(p.0, p.1));
                assert!(x.abs() <= 401.0 && y.abs() <= 281.0, "{x} {y}");
            }
        }
    }

    #[test]
    fn what_a_map_shows() {
        let size = [1000.0, 800.0];
        let flat = Camera::at(41.0, -87.0, 8.0).bounds(size);
        let near = globe(41.0, -87.0, 8.0).bounds(size);
        assert!(flat.iter().zip(near).all(|(a, b)| (a - b).abs() < 0.2), "{flat:?} {near:?}");
        let all = globe(41.0, -87.0, 2.0).bounds(size);
        assert!(all[2] - all[0] > 359.9 && all[1] < -85.0 && all[3] > 85.0, "{all:?}");
        let pole = globe(84.0, 0.0, 4.0).bounds(size);
        assert!(pole[2] - pole[0] > 359.9 && pole[3] > 85.0 && pole[1] > 0.0, "{pole:?}");
    }
}
