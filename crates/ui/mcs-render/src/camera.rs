//! Where the map looks. World coordinates are web mercator, 0-1 across the whole world, in f64;
//! only offsets from the view's center reach the GPU, so f32 stays exact at any zoom.

/// Tiles are 256 px; at zoom `z` the world is `256 * 2^z` physical pixels wide.
pub const TILE_PX: f64 = 256.0;
pub const MIN_ZOOM: f64 = 2.0;
pub const MAX_ZOOM: f64 = 22.0;
const MAX_LAT: f64 = 85.051_128_779_806_6;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Camera {
    pub x: f64,
    pub y: f64,
    pub zoom: f64,
}

pub fn world(lat: f64, lon: f64) -> [f64; 2] {
    let s = lat.clamp(-MAX_LAT, MAX_LAT).to_radians().sin();
    [lon / 360.0 + 0.5, 0.5 - ((1.0 + s) / (1.0 - s)).ln() / (4.0 * std::f64::consts::PI)]
}

pub fn lat_lon([x, y]: [f64; 2]) -> (f64, f64) {
    let lat = (std::f64::consts::PI * (1.0 - 2.0 * y)).sinh().atan().to_degrees();
    (lat, (x - 0.5) * 360.0)
}

impl Camera {
    pub fn at(lat: f64, lon: f64, zoom: f64) -> Self {
        let [x, y] = world(lat, lon);
        Self { x, y, zoom }
    }

    /// Physical pixels per world unit.
    pub fn scale(&self) -> f64 {
        TILE_PX * self.zoom.exp2()
    }

    /// Physical pixels from the view's center, the short way round the antimeridian.
    pub fn to_px(&self, [x, y]: [f64; 2]) -> [f64; 2] {
        let dx = x - self.x;
        [(dx - dx.round()) * self.scale(), (y - self.y) * self.scale()]
    }

    pub fn from_px(&self, [px, py]: [f64; 2]) -> [f64; 2] {
        [self.x + px / self.scale(), self.y + py / self.scale()]
    }

    /// Show all these points (world coordinates) in a map of this many px, with room around them.
    pub fn fit(&mut self, points: impl IntoIterator<Item = [f64; 2]>, size_px: [f64; 2]) {
        let mut points = points.into_iter();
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
        self.y = (lo[1] + hi[1]) / 2.0;
    }

    pub fn pan_px(&mut self, dx: f64, dy: f64) {
        let [x, y] = self.from_px([-dx, -dy]);
        self.x = x.rem_euclid(1.0);
        self.y = y.clamp(0.0, 1.0);
    }

    /// Zoom by `delta` levels; what is under `px` (from the center) stays there.
    pub fn zoom_at(&mut self, delta: f64, px: [f64; 2]) {
        let before = self.from_px(px);
        self.zoom = (self.zoom + delta).clamp(MIN_ZOOM, MAX_ZOOM);
        let after = self.from_px(px);
        self.x = (self.x + before[0] - after[0]).rem_euclid(1.0);
        self.y = (self.y + before[1] - after[1]).clamp(0.0, 1.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
