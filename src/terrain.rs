//! The 3D view: an orbiting camera, and which pieces of terrain to draw at which detail. Its GPU
//! side is `terrain_gpu.rs`; nothing here runs for the 2D map.
//!
//! The ground is drawn in meters around the camera's pivot (x east, y north, z up), on web
//! mercator scaled to the pivot's latitude, so f32 is exact to millimeters where it matters.

use std::sync::Arc;

use eframe::egui_wgpu::RenderState;

use crate::cache::{Part, TileCache};
use crate::camera::{Camera, lat_lon};
use crate::gpu::TileAtlas;
use crate::heights::{self, HeightSource, Heights};
use crate::terrain_gpu::{Chunk, TerrainGpu};
use crate::tiles::{MapLayer, TileKey};

const EARTH_M: f64 = 40_075_016.686;
/// Vertical field of view, degrees.
const FOV: f64 = 50.0;
/// The map (flat past the terrain's radius) is drawn this far.
const FAR_M: f64 = 120_000.0;
/// A piece is split while its tile would show larger than this many pixels.
const SPLIT_PX: f64 = 400.0;
/// Pieces are split further than the map's own tiles, for the shape of the ground close up.
const MAX_CHUNK_Z: u8 = 17;
/// A piece's grid is 64 cells: a height tile two levels up gives it one height per corner.
const HEIGHTS_UP: u8 = 2;
const HEIGHT_SLOTS: u32 = 256;
/// How far the camera stays above the ground, m.
const CLEARANCE_M: f64 = 5.0;
pub const MIN_DIST: f64 = 30.0;
pub const MAX_DIST: f64 = 80_000.0;

pub type Mat4 = [[f32; 4]; 4];

/// The camera, around a point on (or over) the ground.
#[derive(Clone, Copy, Debug)]
pub struct Orbit {
    /// World coordinates.
    pub pivot: [f64; 2],
    /// m AMSL.
    pub alt: f64,
    /// The way the camera looks, degrees clockwise from north.
    pub bearing: f64,
    /// Degrees down from the horizon.
    pub tilt: f64,
    pub dist: f64,
}

impl Orbit {
    /// The view of a 2D camera, tilted: as much ground in the middle.
    pub fn from_2d(c: &Camera, height_px: f64) -> Self {
        let m_per_px = meters_per_world([c.x, c.y]) / c.scale();
        Self {
            pivot: [c.x, c.y],
            alt: 0.0,
            bearing: 0.0,
            tilt: 45.0,
            dist: (height_px / 2.0 * m_per_px / half_fov().tan()).clamp(MIN_DIST, MAX_DIST),
        }
    }

    pub fn to_2d(self, height_px: f64) -> Camera {
        let m_per_px = self.dist * half_fov().tan() / (height_px / 2.0).max(1.0);
        let zoom = (meters_per_world(self.pivot) / m_per_px / crate::camera::TILE_PX).log2();
        Camera {
            x: self.pivot[0],
            y: self.pivot[1],
            zoom: zoom.clamp(crate::camera::MIN_ZOOM, crate::camera::MAX_ZOOM),
        }
    }

    /// Move the pivot so the ground follows a drag of `dx`, `dy` physical px.
    pub fn pan_px(&mut self, dx: f64, dy: f64, height_px: f64) {
        let m_per_px = self.dist * half_fov().tan() / (height_px / 2.0).max(1.0);
        // A pixel up or down covers more ground the flatter the view.
        let (right, ahead) = (-dx * m_per_px, dy * m_per_px / self.tilt.to_radians().sin().max(0.2));
        let (s, c) = self.bearing.to_radians().sin_cos();
        let k = meters_per_world(self.pivot);
        self.pivot[0] = (self.pivot[0] + (right * c + ahead * s) / k).rem_euclid(1.0);
        self.pivot[1] = (self.pivot[1] - (ahead * c - right * s) / k).clamp(0.0, 1.0);
    }

    /// The camera's place from the pivot, m (east, north, up).
    fn eye(&self) -> [f64; 3] {
        let ((sb, cb), (st, ct)) = (self.bearing.to_radians().sin_cos(), self.tilt.to_radians().sin_cos());
        [-self.dist * ct * sb, -self.dist * ct * cb, self.dist * st]
    }
}

fn half_fov() -> f64 {
    (FOV / 2.0).to_radians()
}

/// Meters on the ground per world unit at a world point.
pub fn meters_per_world(p: [f64; 2]) -> f64 {
    EARTH_M * lat_lon(p).0.to_radians().cos()
}

/// Where everything is drawn from in one frame.
#[derive(Clone, Copy)]
pub struct Frame {
    pub origin: [f64; 2],
    pub meters: f64,
    /// Drawn height of a point: `alt * exaggeration - z0`.
    pub exaggeration: f64,
    pub z0: f64,
    pub view_proj: Mat4,
    /// Drawing coordinates of the camera, and its axes.
    pub eye: [f64; 3],
    pub right: [f64; 3],
    pub up: [f64; 3],
    pub size_px: [f64; 2],
}

impl Frame {
    /// 1 / tan(half the vertical field of view).
    pub fn view_proj_focal(&self) -> f32 {
        (1.0 / half_fov().tan()) as f32
    }

    /// A world point at an altitude, in drawing coordinates.
    pub fn local(&self, [x, y]: [f64; 2], alt: f64) -> [f64; 3] {
        let dx = x - self.origin[0];
        [
            (dx - dx.round()) * self.meters,
            (self.origin[1] - y) * self.meters,
            alt * self.exaggeration - self.z0,
        ]
    }

    /// Physical px from the view's center (y down) and the distance ahead; None behind the camera.
    pub fn project(&self, p: [f64; 3]) -> Option<([f64; 2], f64)> {
        let c = clip(&self.view_proj, p);
        (c[3] > 0.5).then(|| ([c[0] / c[3] * self.size_px[0] / 2.0, -c[1] / c[3] * self.size_px[1] / 2.0], c[3]))
    }
}

impl Frame {
    /// The world point where the ground is seen at `px` (physical, from the view's center, y
    /// down). `height`: the terrain there, m AMSL. None: the sky.
    pub fn ground_at(&self, px: [f64; 2], height: impl Fn([f64; 2]) -> f64) -> Option<[f64; 2]> {
        /// Drawing coordinates; further is the haze.
        const FAR: f64 = 400_000.0;
        let back = cross(self.right, self.up);
        let k = 2.0 / self.size_px[1] / f64::from(self.view_proj_focal());
        let dir = unit(std::array::from_fn(|i| self.right[i] * px[0] * k - self.up[i] * px[1] * k - back[i]));
        let at = |s: f64| {
            let p: [f64; 3] = std::array::from_fn(|i| self.eye[i] + dir[i] * s);
            ([self.origin[0] + p[0] / self.meters, self.origin[1] - p[1] / self.meters], p[2])
        };
        let above = |s: f64| {
            let (w, z) = at(s);
            z - (height(w) * self.exaggeration - self.z0)
        };
        let (mut a, mut step) = (1.0, 5.0);
        if above(a) <= 0.0 {
            return None;
        }
        while a < FAR {
            let b = a + step;
            if above(b) <= 0.0 {
                let (mut a, mut b) = (a, b);
                for _ in 0..40 {
                    let m = (a + b) / 2.0;
                    if above(m) > 0.0 { a = m } else { b = m }
                }
                return Some(at(b).0);
            }
            // As far as it is above the ground here, a slope under 45° isn't reached yet.
            step = (above(b) * 0.5).max(b * 0.01).max(2.0);
            a = b;
        }
        None
    }
}

fn clip(m: &Mat4, p: [f64; 3]) -> [f64; 4] {
    std::array::from_fn(|r| (0..3).map(|c| f64::from(m[c][r]) * p[c]).sum::<f64>() + f64::from(m[3][r]))
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn unit(a: [f64; 3]) -> [f64; 3] {
    let l = dot(a, a).sqrt().max(1e-9);
    a.map(|c| c / l)
}

/// Perspective with reversed, endless depth (1 near, 0 far: no fighting surfaces far away) times
/// the view from `eye` toward `target`; also the camera's right and up.
fn look(eye: [f64; 3], target: [f64; 3], bearing: f64, aspect: f64) -> (Mat4, [f64; 3], [f64; 3]) {
    const NEAR: f64 = 1.0;
    let back = unit([eye[0] - target[0], eye[1] - target[1], eye[2] - target[2]]);
    // From the bearing, not "up": right stays right looking straight down.
    let (s, c) = bearing.to_radians().sin_cos();
    let right = [c, -s, 0.0];
    let up = cross(back, right);
    let f = 1.0 / half_fov().tan();
    let rows = [
        (right.map(|v| v * f / aspect), -dot(right, eye) * f / aspect),
        (up.map(|v| v * f), -dot(up, eye) * f),
        ([0.0; 3], NEAR),
        (back.map(|v| -v), dot(back, eye)),
    ];
    let m = std::array::from_fn(|col| std::array::from_fn(|row| if col < 3 { rows[row].0[col] as f32 } else { rows[row].1 as f32 }));
    (m, right, up)
}

pub struct Terrain3d {
    pub orbit: Orbit,
    pub exaggeration: f64,
    /// Terrain is drawn this far around the pivot, m; a plane beyond.
    pub radius_m: f64,
    source: Arc<dyn HeightSource>,
    revision: u64,
    heights_gpu: TileCache,
    pub heights: Heights,
    pub gpu: TerrainGpu,
    pub chunks: Vec<Chunk>,
    /// The plane's height, following the ground at the pivot slowly.
    plane: Option<f64>,
    /// The pivot's ground was known (else the camera jumps there when it is).
    grounded: bool,
    /// As last drawn.
    pub frame: Option<Frame>,
}

/// What is wanted this frame: images and heights, with how urgent (nearest first).
#[derive(Default)]
struct Wanted {
    images: Vec<(f64, TileKey)>,
    heights: Vec<(f64, TileKey)>,
}

impl Terrain3d {
    pub fn new(rs: &RenderState, images: &TileAtlas, source: Arc<dyn HeightSource>, orbit: Orbit, wake: impl Fn() + Send + Sync + 'static) -> Self {
        let atlas = TileAtlas::new(rs, HEIGHT_SLOTS);
        let gpu = TerrainGpu::new(rs, images, &atlas);
        let heights_gpu = TileCache::new(atlas, source.clone().as_tiles(), 4, wake);
        Self {
            orbit,
            exaggeration: 1.0,
            radius_m: mcs_map::terrain_heatmap::RADIUS_3D_M,
            revision: source.revision(),
            source,
            heights_gpu,
            heights: Heights::default(),
            gpu,
            chunks: Vec::new(),
            plane: None,
            grounded: false,
            frame: None,
        }
    }

    pub fn tiles_pending(&self) -> usize {
        self.heights_gpu.loader.pending()
    }

    /// Lay out one frame. `followed`: the altitude to orbit (a vehicle's), else the ground's.
    /// Returns the frame and whether another is needed soon.
    pub fn lay_out(&mut self, images: &mut TileCache, layers: &[(u16, MapLayer)], size_px: [f64; 2], followed: Option<f64>, dt: f64) -> (Frame, bool) {
        let (lat, lon) = lat_lon(self.orbit.pivot);
        self.radius_m = crate::data_dir::radius_3d();
        self.source.look_at(lat, lon, self.radius_m);
        let revision = self.source.revision();
        if revision != self.revision {
            self.revision = revision;
            self.heights_gpu.refresh();
        }
        let heights = &mut self.heights;
        let mut more = self.heights_gpu.take_loaded(|k, rgba| heights.insert(k, rgba));
        let held = &self.heights_gpu;
        self.heights.trim(HEIGHT_SLOTS as usize * 5 / 4, |k| held.holds(k));

        let ground = self.heights.ground(self.orbit.pivot).map(f64::from);
        let ease = |from: f64, to: f64, seconds: f64| {
            let next = from + (to - from) * (1.0 - (-dt / seconds).exp());
            if (next - to).abs() < 0.05 { to } else { next }
        };
        if let Some(g) = ground {
            let plane = self.plane.map_or(g, |p| ease(p, g, 1.0));
            more |= plane != g;
            self.plane = Some(plane);
        }
        if let Some(alt) = followed {
            self.orbit.alt = alt;
        } else if let Some(g) = ground {
            self.orbit.alt = if self.grounded { ease(self.orbit.alt, g, 0.15) } else { g };
            more |= self.orbit.alt != g;
            self.grounded = true;
        }

        let frame = self.frame(size_px);
        self.chunks.clear();
        let mut wanted = Wanted::default();
        self.split_from_roots(&frame, images, layers, &mut wanted);
        images.want(&mut in_order(wanted.images));
        self.heights_gpu.want(&mut in_order(wanted.heights));
        self.heights_gpu.load_wanted();
        (frame, more)
    }

    fn frame(&self, size_px: [f64; 2]) -> Frame {
        let o = &self.orbit;
        let meters = meters_per_world(o.pivot);
        let z0 = o.alt * self.exaggeration;
        let mut eye = o.eye();
        // Never under the ground.
        let under = [o.pivot[0] + eye[0] / meters, o.pivot[1] - eye[1] / meters];
        if let Some(g) = self.heights.ground(under) {
            eye[2] = eye[2].max(f64::from(g) * self.exaggeration - z0 + CLEARANCE_M);
        }
        let (view_proj, right, up) = look(eye, [0.0; 3], o.bearing, size_px[0] / size_px[1].max(1.0));
        Frame {
            origin: o.pivot,
            meters,
            exaggeration: self.exaggeration,
            z0,
            view_proj,
            eye,
            right,
            up,
            size_px,
        }
    }

    /// Fog, plane and edge for the shader: (plane height, radius, its fade, far).
    pub fn edge(&self) -> [f32; 4] {
        let fade = mcs_map::terrain_heatmap::Radius3d::new(self.radius_m).fade();
        [self.plane.unwrap_or(0.0) as f32, self.radius_m as f32, fade as f32, FAR_M as f32]
    }

    fn split_from_roots(&mut self, f: &Frame, images: &mut TileCache, layers: &[(u16, MapLayer)], wanted: &mut Wanted) {
        // Tiles about as large as the view reaches: at most 3 x 3 of them.
        let z = ((f.meters / FAR_M).log2().floor() as u8).clamp(1, 7);
        let n = i64::from(1u32 << z);
        let reach = FAR_M / f.meters;
        let range = |c: f64| (((c - reach) * n as f64).floor() as i64, ((c + reach) * n as f64).floor() as i64);
        let ((x0, x1), (y0, y1)) = (range(f.origin[0]), range(f.origin[1]));
        for y in y0.max(0)..=y1.min(n - 1) {
            for x in x0..=x1 {
                let key = TileKey {
                    layer: 0,
                    z,
                    x: x.rem_euclid(n) as u32,
                    y: y as u32,
                };
                self.split(f, key, images, layers, wanted);
            }
        }
    }

    fn split(&mut self, f: &Frame, key: TileKey, images: &mut TileCache, layers: &[(u16, MapLayer)], wanted: &mut Wanted) {
        let n = f64::from(1u32 << key.z);
        let [cx, cy, _] = f.local([(f64::from(key.x) + 0.5) / n, (f64::from(key.y) + 0.5) / n], 0.0);
        let half = f.meters / n / 2.0;
        let outside = |c: f64| (c.abs() - half).max(0.0);
        let from_pivot = outside(cx).hypot(outside(cy));
        if from_pivot > FAR_M {
            return;
        }
        // The heights it spans: its own, and the plane's where it eases into that.
        let plane = self.plane.unwrap_or(0.0);
        let (mut low, mut high) = (plane, plane);
        if from_pivot < self.radius_m {
            let (lo, hi) = self.heights.range(key).unwrap_or((plane as f32 - 500.0, plane as f32 + 1500.0));
            (low, high) = (low.min(f64::from(lo)), high.max(f64::from(hi)));
        }
        let (bottom, top) = (low * f.exaggeration - f.z0, high * f.exaggeration - f.z0);
        if out_of_view(&f.view_proj, [cx - half, cy - half, bottom], [cx + half, cy + half, top]) {
            return;
        }
        let away = |c: f64, e: f64| ((c - e).abs() - half).max(0.0);
        let dz = (bottom - f.eye[2]).max(f.eye[2] - top).max(0.0);
        let dist = away(cx, f.eye[0]).hypot(away(cy, f.eye[1])).hypot(dz).max(1.0);
        let px = 2.0 * half / dist * f.size_px[1] / 2.0 / half_fov().tan();
        if px > SPLIT_PX && key.z < MAX_CHUNK_Z {
            for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let child = TileKey {
                    z: key.z + 1,
                    x: key.x * 2 + dx,
                    y: key.y * 2 + dy,
                    ..key
                };
                self.split(f, child, images, layers, wanted);
            }
            return;
        }

        let mut image = [None; 2];
        for (i, (number, layer)) in layers.iter().enumerate().take(2) {
            let k = TileKey {
                layer: *number,
                ..key.parent(key.z - key.z.min(layer.max_zoom))
            };
            if images.should_load(&k) {
                wanted.images.push((dist, k));
            }
            // As in 2D: an upper layer without a tile shows the one below, not a blurred parent.
            if i == 0 || !images.is_missing(&k) {
                image[i] = images.nearest(k, 0).map(|p| within(p, key, k));
            }
        }
        let mut height = None;
        if from_pivot < self.radius_m {
            let z = key.z.saturating_sub(HEIGHTS_UP).clamp(heights::MIN_Z, heights::MAX_Z);
            if key.z >= z {
                let k = key.parent(key.z - z);
                if self.heights_gpu.should_load(&k) {
                    wanted.heights.push((dist, k));
                }
                height = self.heights_gpu.nearest(k, heights::MIN_Z).map(|p| within(p, key, k));
            }
        }
        let part = |p: Option<Part>| p.map_or([0.0, 0.0, 0.0, -1.0], |p| [p.u, p.v, p.size, p.slot as f32]);
        self.chunks.push(Chunk {
            rect: [cx - half, cy + half, cx + half, cy - half].map(|v| v as f32),
            image0: part(image[0]),
            image1: part(image[1]),
            height: part(height),
        });
    }
}

/// `p` covers tile `outer`; the part of it that covers `inner`, a tile at or below `outer`.
fn within(p: Part, inner: TileKey, outer: TileKey) -> Part {
    let up = inner.z - outer.z;
    let size = p.size / (1u32 << up) as f32;
    let mask = (1u32 << up) - 1;
    Part {
        slot: p.slot,
        u: p.u + (inner.x & mask) as f32 * size,
        v: p.v + (inner.y & mask) as f32 * size,
        size,
    }
}

/// Most wanted last: the nearest. Several pieces may share a tile.
fn in_order(mut wanted: Vec<(f64, TileKey)>) -> Vec<TileKey> {
    wanted.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut seen = std::collections::HashSet::new();
    let mut keys: Vec<TileKey> = wanted.iter().rev().map(|w| w.1).filter(|k| seen.insert(*k)).collect();
    keys.reverse();
    keys
}

/// Whether a box is wholly outside one side of the view.
fn out_of_view(m: &Mat4, lo: [f64; 3], hi: [f64; 3]) -> bool {
    let corners: [[f64; 4]; 8] = std::array::from_fn(|i| {
        clip(
            m,
            [
                if i & 1 == 0 { lo[0] } else { hi[0] },
                if i & 2 == 0 { lo[1] } else { hi[1] },
                if i & 4 == 0 { lo[2] } else { hi[2] },
            ],
        )
    });
    let all = |f: fn(&[f64; 4]) -> bool| corners.iter().all(f);
    all(|c| c[0] < -c[3]) || all(|c| c[0] > c[3]) || all(|c| c[1] < -c[3]) || all(|c| c[1] > c[3]) || all(|c| c[3] < 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::world;

    fn frame(o: &Orbit) -> Frame {
        let size_px = [1600.0, 900.0];
        let (view_proj, right, up) = look(o.eye(), [0.0; 3], o.bearing, 16.0 / 9.0);
        Frame {
            origin: o.pivot,
            meters: meters_per_world(o.pivot),
            exaggeration: 1.0,
            z0: o.alt,
            view_proj,
            eye: o.eye(),
            right,
            up,
            size_px,
        }
    }

    fn orbit(bearing: f64, tilt: f64) -> Orbit {
        Orbit {
            pivot: world(36.1, -112.1),
            alt: 700.0,
            bearing,
            tilt,
            dist: 5000.0,
        }
    }

    #[test]
    fn looks_the_right_way() {
        // Looking east: the pivot in the middle, north on the left, higher is further up.
        let f = frame(&orbit(90.0, 30.0));
        let (c, d) = f.project([0.0; 3]).unwrap();
        assert!(c[0].abs() < 1e-2 && c[1].abs() < 1e-2 && (d - 5000.0).abs() < 1.0, "{c:?} {d}");
        assert!(f.project([0.0, 500.0, 0.0]).unwrap().0[0] < -10.0);
        assert!(f.project([0.0, 0.0, 500.0]).unwrap().0[1] < -10.0);
        assert!(f.project([-20_000.0, 0.0, 0.0]).is_none(), "behind the camera");
        // Straight down, north up.
        let f = frame(&orbit(0.0, 90.0));
        assert!(f.project([0.0, 500.0, 0.0]).unwrap().0[1] < -10.0);
        assert!(f.project([500.0, 0.0, 0.0]).unwrap().0[0] > 10.0);
    }

    #[test]
    fn same_ground_in_2d_and_back() {
        let c = Camera::at(36.1, -112.1, 13.3);
        let back = Orbit::from_2d(&c, 900.0).to_2d(900.0);
        assert!((back.zoom - c.zoom).abs() < 1e-9);
    }

    #[test]
    fn culls_what_is_outside() {
        let f = frame(&orbit(0.0, 20.0));
        let around = |x: f64, y: f64| out_of_view(&f.view_proj, [x - 50.0, y - 50.0, -50.0], [x + 50.0, y + 50.0, 50.0]);
        assert!(!around(0.0, 0.0));
        assert!(around(0.0, -20_000.0) && around(30_000.0, 0.0));
    }

    #[test]
    fn a_part_of_a_part() {
        let outer = TileKey { layer: 0, z: 10, x: 4, y: 4 };
        let inner = TileKey { layer: 0, z: 12, x: 19, y: 16 };
        let p = within(
            Part {
                slot: 7,
                u: 0.5,
                v: 0.0,
                size: 0.5,
            },
            inner,
            outer,
        );
        assert_eq!((p.u, p.v, p.size, p.slot), (0.875, 0.0, 0.125, 7));
    }
}
