//! The 3D view: an orbiting camera, and which pieces of terrain to draw at which detail. Its GPU
//! side is `terrain_gpu.rs`; nothing here runs for the 2D map.
//!
//! The ground is drawn in meters around the camera's pivot (x east, y north, z up), on web
//! mercator scaled to the pivot's latitude, so f32 is exact to millimeters where it matters.

use std::sync::Arc;

use egui_wgpu::RenderState;

use mcs_geo::EQUATOR_M_PER_DEG as M_PER_DEG;
use mcs_geo::mercator::AROUND_M;

use crate::cache::{Part, TileCache};
use crate::camera::{Camera, lat_lon};
use crate::gpu::TileAtlas;
use crate::heights::{self, HeightSource, Heights};
use crate::terrain_gpu::{Chunk, IMAGES, TerrainGpu};
use crate::tiles::{Shown, TileKey};

/// Vertical field of view, degrees.
const FOV: f64 = 50.0;
/// From this share of the terrain's radius on, the ground goes over into the sky; at the radius
/// nothing of it is left, and nothing is drawn past it.
const HAZE_FROM: f64 = 0.75;
/// A piece is split while its tile would show larger than this many pixels.
const SPLIT_PX: f64 = 400.0;
/// Pieces are split further than the map's own tiles, for the shape of the ground close up.
const MAX_CHUNK_Z: u8 = 17;
/// A piece's grid is 64 cells: a height tile two levels up gives it one height per corner.
const HEIGHTS_UP: u8 = 2;
const HEIGHT_SLOTS: u32 = 256;
/// How far the camera stays above the ground, m; out of the vehicle, which stands on it.
const CLEARANCE_M: f64 = 5.0;
const COCKPIT_CLEARANCE_M: f64 = 3.0;
/// Chase: the camera is this far behind and above the vehicle, m.
const CHASE: [f64; 2] = [150.0, 45.0];
/// Half the cockpit's view as a tangent: a degree is as high in its middle as on the HUD's ladder.
const COCKPIT_HALF: f64 = 25.0 * std::f64::consts::PI / 180.0;
pub const MIN_TILT: f64 = 3.0;
pub const MAX_TILT: f64 = 90.0;
pub const MIN_DIST: f64 = 30.0;
pub const MAX_DIST: f64 = 80_000.0;

pub type Mat4 = [[f32; 4]; 4];

/// The camera, around a point on (or over) the ground.
#[derive(Clone, Copy, Debug)]
pub struct Orbit {
    /// World coordinates.
    pub pivot: [f64; 2],
    /// m MSL.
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
            globe: false,
        }
    }

    /// Where to look, and from how far (m), to see all these from any side.
    pub fn to_fit(&self, points: &[[f64; 2]], size_px: [f64; 2]) -> ([f64; 2], f64) {
        const LEAST_M: f64 = 100.0;
        const ROOM: f64 = 1.1;
        // Near the first point's longitude, over the antimeridian too.
        let Some(&[x0, _]) = points.first() else { return (self.pivot, self.dist) };
        let near = |p: &[f64; 2]| [x0 + (p[0] - x0) - (p[0] - x0).round(), p[1]];
        let mid = |of: fn([f64; 2]) -> f64| {
            let ends = points
                .iter()
                .map(|p| of(near(p)))
                .fold([f64::MAX, f64::MIN], |[lo, hi], v| [lo.min(v), hi.max(v)]);
            f64::midpoint(ends[0], ends[1])
        };
        let to = [mid(|p| p[0]), mid(|p| p[1])];
        let far = points.iter().map(near).map(|p| (p[0] - to[0]).hypot(p[1] - to[1])).fold(0.0, f64::max);
        let half = half_fov().tan();
        let narrow = (half * (size_px[0] / size_px[1].max(1.0)).min(1.0)).atan();
        let dist = (far * meters_per_world(to)).max(LEAST_M) * ROOM / narrow.sin();
        ([to[0].rem_euclid(1.0), to[1]], dist.clamp(MIN_DIST, MAX_DIST))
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
    pub fn eye(&self) -> [f64; 3] {
        let ((sb, cb), (st, ct)) = (self.bearing.to_radians().sin_cos(), self.tilt.to_radians().sin_cos());
        [-self.dist * ct * sb, -self.dist * ct * cb, self.dist * st]
    }
}

fn half_fov() -> f64 {
    (FOV / 2.0).to_radians()
}

/// Meters on the ground per world unit at a world point.
pub fn meters_per_world(p: [f64; 2]) -> f64 {
    AROUND_M * lat_lon(p).0.to_radians().cos()
}

/// Where the camera is.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub enum Place {
    #[default]
    Orbit,
    /// Behind the vehicle, which is at the pivot and flies this way.
    Chase { yaw: f64 },
    /// At the pivot, turned as the vehicle: roll, pitch, yaw.
    Cockpit([f64; 3]),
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
    /// 1 / tan(half the vertical field of view).
    focal: f64,
    pub size_px: [f64; 2],
}

impl Frame {
    /// 1 / tan(half the vertical field of view).
    pub fn view_proj_focal(&self) -> f32 {
        self.focal as f32
    }

    /// The horizon on the screen: how far it is turned (radians), and how far above the middle, in
    /// half heights.
    pub fn horizon(&self) -> [f64; 2] {
        let back = cross(self.right, self.up);
        let steep = self.right[2].hypot(self.up[2]).max(1e-6);
        [self.right[2].atan2(self.up[2]), (back[2] * self.focal / steep).clamp(-50.0, 50.0)]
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
    /// down). `height`: the terrain there, m MSL. None: the sky.
    pub fn ground_at(&self, px: [f64; 2], height: impl Fn([f64; 2]) -> f64) -> Option<[f64; 2]> {
        self.ground_away(px, height).map(|s| self.along(px, s).0)
    }

    /// The point seen at `px`, `away` from the eye: world, m MSL.
    pub fn point_at(&self, px: [f64; 2], away: f64) -> ([f64; 2], f64) {
        let (w, z) = self.along(px, away);
        (w, (z + self.z0) / self.exaggeration)
    }

    /// The same with its drawn height.
    fn along(&self, px: [f64; 2], away: f64) -> ([f64; 2], f64) {
        let p = each(self.eye, self.ray(px), |eye, dir| eye + dir * away);
        ([self.origin[0] + p[0] / self.meters, self.origin[1] - p[1] / self.meters], p[2])
    }

    /// How far from the eye that ground is, in drawing coordinates.
    pub fn ground_away(&self, px: [f64; 2], height: impl Fn([f64; 2]) -> f64) -> Option<f64> {
        let above = |s: f64| {
            let (w, z) = self.along(px, s);
            z - (height(w) * self.exaggeration - self.z0)
        };
        let (mut a, mut step) = (1.0, 5.0);
        if above(a) <= 0.0 {
            return None;
        }
        while a < Self::FAR {
            let b = a + step;
            if above(b) <= 0.0 {
                let (mut a, mut b) = (a, b);
                for _ in 0..40 {
                    let m = (a + b) / 2.0;
                    if above(m) > 0.0 { a = m } else { b = m }
                }
                return Some(b);
            }
            // As far as it is above the ground here, a slope under 45° isn't reached yet.
            step = (above(b) * 0.5).max(b * 0.01).max(2.0);
            a = b;
        }
        None
    }

    /// The world point `alt` m MSL high that is seen at `px`, over whatever ground, also from
    /// below. None: that height is never reached there.
    pub fn level_at(&self, px: [f64; 2], alt: f64) -> Option<[f64; 2]> {
        let dir = self.ray(px);
        let s = (alt * self.exaggeration - self.z0 - self.eye[2]) / dir[2];
        let p = each(self.eye, dir, |eye, dir| eye + dir * s);
        (s > 0.0 && s < Self::FAR).then(|| [self.origin[0] + p[0] / self.meters, self.origin[1] - p[1] / self.meters])
    }

    /// Drawing coordinates; further is the sky.
    const FAR: f64 = 400_000.0;

    /// Which way `px` is seen from the eye.
    fn ray(&self, px: [f64; 2]) -> [f64; 3] {
        let back = cross(self.right, self.up);
        let k = 2.0 / self.size_px[1] / f64::from(self.view_proj_focal());
        let across = each(self.right, self.up, |right, up| right * px[0] * k - up * px[1] * k);
        unit(each(across, back, |across, back| across - back))
    }
}

fn clip(m: &Mat4, p: [f64; 3]) -> [f64; 4] {
    let mut out = [0.0; 4];
    for (column, p) in m.iter().zip(p.into_iter().chain([1.0])) {
        for (out, v) in out.iter_mut().zip(column) {
            *out += f64::from(*v) * p;
        }
    }
    out
}

/// `f` of the two on each axis.
fn each([a, b, c]: [f64; 3], [x, y, z]: [f64; 3], f: impl Fn(f64, f64) -> f64) -> [f64; 3] {
    [f(a, x), f(b, y), f(c, z)]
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
/// the view from `eye` toward `target`, `turn`ed (bearing, roll); also the camera's right and up.
fn look(eye: [f64; 3], target: [f64; 3], [bearing, roll]: [f64; 2], aspect: f64, f: f64) -> (Mat4, [f64; 3], [f64; 3]) {
    const NEAR: f64 = 0.1;
    let back = unit([eye[0] - target[0], eye[1] - target[1], eye[2] - target[2]]);
    // From the bearing, not "up": right stays right looking straight down.
    let (s, c) = bearing.to_radians().sin_cos();
    let right = [c, -s, 0.0];
    let up = cross(back, right);
    // Rolling right lowers the right side.
    let (s, c) = roll.to_radians().sin_cos();
    let (right, up) = (each(right, up, |right, up| right * c - up * s), each(right, up, |right, up| up * c + right * s));
    let rows = [
        (right.map(|v| v * f / aspect), -dot(right, eye) * f / aspect),
        (up.map(|v| v * f), -dot(up, eye) * f),
        ([0.0; 3], NEAR),
        (back.map(|v| -v), dot(back, eye)),
    ];
    let m = [
        rows.map(|r| r.0[0] as f32),
        rows.map(|r| r.0[1] as f32),
        rows.map(|r| r.0[2] as f32),
        rows.map(|r| r.1 as f32),
    ];
    (m, right, up)
}

/// How the terrain is drawn (the Layers panel's Terrain section).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Look {
    pub exaggeration: f64,
    pub grid: bool,
    pub contours: bool,
    /// Colors by height in place of the map.
    pub elevation: bool,
    /// The unit contours are round in: this many to a meter.
    pub alt_unit: f64,
}

impl Default for Look {
    fn default() -> Self {
        Self {
            exaggeration: 1.0,
            grid: false,
            contours: false,
            elevation: false,
            alt_unit: 1.0,
        }
    }
}

/// Every this many m a grid line; each 5th is a major one.
const GRID_M: f64 = 200.0;
const MAJOR_EVERY: f64 = 5.0;

/// Where the grid's major lines are, for the shader: how far the pivot is past one (east, north; in
/// major cells), cells per meter east, tan(latitude). The lines are at whole steps from the
/// equator and the prime meridian (the step east at the whole degree of latitude), so they stay
/// where they are as the pivot moves.
fn grid(pivot: [f64; 2]) -> [f32; 4] {
    let (lat, lon) = lat_lon(pivot);
    let cell = GRID_M * MAJOR_EVERY;
    let per_deg = M_PER_DEG * lat.round().to_radians().cos() / cell;
    let north = lat * M_PER_DEG / cell;
    [
        (lon * per_deg).rem_euclid(1.0) as f32,
        north.rem_euclid(1.0) as f32,
        (360.0 / meters_per_world(pivot) * per_deg) as f32,
        lat.to_radians().tan() as f32,
    ]
}

/// The contour interval, m, for ground from `min` to `max` m: the smallest round number (1, 2, 2.5
/// or 5 x a power of ten) in the altitude unit (`unit` to a meter) that gives at most 25 levels
/// and isn't under 10 m, where the lines would follow the noise in the heights.
fn contour_interval((min, max): (f64, f64), unit: f64) -> f64 {
    const FINEST_M: f64 = 10.0;
    const LEVELS: f64 = 25.0;
    let want = ((max - min) / LEVELS).max(FINEST_M) * unit;
    let power = 10f64.powf(want.log10().floor());
    let round = [1.0, 2.0, 2.5, 5.0, 10.0].into_iter().find(|m| m * power >= want * (1.0 - 1e-9));
    round.unwrap_or(10.0) * power / unit
}

/// The lowest and highest ground around the pivot, looked up again when it moved or more of the
/// ground is known.
#[derive(Default)]
struct Range {
    /// Of which pivot, radius and ground.
    of: Option<([f64; 2], f64, u64)>,
    at: Option<std::time::Instant>,
    found: Option<(f64, f64)>,
}

impl Range {
    /// True: to be called again soon.
    fn update(&mut self, heights: &Heights, pivot: [f64; 2], radius: f64) -> bool {
        const SIDE: i32 = 48;
        const EVERY: std::time::Duration = std::time::Duration::from_millis(500);
        let k = meters_per_world(pivot);
        let near = |p: [f64; 2]| (p[0] - pivot[0]).hypot(p[1] - pivot[1]) * k < radius / 20.0;
        if self.of.is_some_and(|(p, r, n)| near(p) && r == radius && n == heights.revision()) {
            return false;
        }
        // (With none found yet the ground is gray: look with every tile that comes.)
        if self.found.is_some() && self.at.is_some_and(|t| t.elapsed() < EVERY) {
            return true;
        }
        let step = 2.0 / f64::from(SIDE);
        let offset = |i: i32| (f64::from(i) + 0.5) * step - 1.0;
        let points = (0..SIDE * SIDE)
            .map(|i| (offset(i % SIDE), offset(i / SIDE)))
            .filter(|(x, y)| x.hypot(*y) < 1.0);
        let known = points.filter_map(|(x, y)| heights.ground([pivot[0] + x * radius / k, pivot[1] + y * radius / k]));
        let (lo, hi) = known.fold((f32::MAX, f32::MIN), |(lo, hi), h| (lo.min(h), hi.max(h)));
        self.found = (lo <= hi).then_some((f64::from(lo), f64::from(hi)));
        self.of = Some((pivot, radius, heights.revision()));
        self.at = Some(std::time::Instant::now());
        false
    }
}

pub struct Terrain3d {
    pub orbit: Orbit,
    pub place: Place,
    pub look: Look,
    range: Range,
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
            place: Place::default(),
            look: Look::default(),
            range: Range::default(),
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
    /// `radius_m`: how far around it terrain is shown.
    /// Returns the frame and whether another is needed soon.
    pub fn lay_out(&mut self, images: &mut TileCache, layers: &[Shown], size_px: [f64; 2], followed: Option<f64>, radius_m: f64, dt: f64) -> (Frame, bool) {
        let (lat, lon) = lat_lon(self.orbit.pivot);
        self.radius_m = radius_m;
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

        more |= self.range.update(&self.heights, self.orbit.pivot, self.radius_m);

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
        let layers = if self.look.elevation { &[] } else { layers };
        self.split_from_roots(&frame, images, layers, &mut wanted);
        images.want(&mut in_order(wanted.images));
        self.heights_gpu.want(&mut in_order(wanted.heights));
        self.heights_gpu.load_wanted();
        (frame, more)
    }

    fn frame(&self, size_px: [f64; 2]) -> Frame {
        let o = &self.orbit;
        let meters = meters_per_world(o.pivot);
        let z0 = o.alt * self.look.exaggeration;
        let (mut eye, mut target) = (o.eye(), [0.0; 3]);
        let (mut turn, mut focal, mut clear) = ([o.bearing, 0.0], 1.0 / half_fov().tan(), CLEARANCE_M);
        match self.place {
            Place::Orbit => {}
            Place::Chase { yaw } => {
                let (s, c) = yaw.to_radians().sin_cos();
                eye = [-CHASE[0] * s, -CHASE[0] * c, CHASE[1]];
                turn[0] = yaw;
            }
            Place::Cockpit([roll, pitch, yaw]) => {
                // Straight up or down has no bearing.
                let ((sy, cy), (sp, cp)) = (yaw.to_radians().sin_cos(), pitch.clamp(-89.9, 89.9).to_radians().sin_cos());
                (eye, target) = ([0.0; 3], [sy * cp, cy * cp, sp]);
                (turn, focal, clear) = ([yaw, roll], 1.0 / COCKPIT_HALF, COCKPIT_CLEARANCE_M);
            }
        }
        // Never under the ground.
        let under = [o.pivot[0] + eye[0] / meters, o.pivot[1] - eye[1] / meters];
        if let Some(g) = self.heights.ground_between(under).or_else(|| self.heights.ground(under).map(f64::from)) {
            let least = g * self.look.exaggeration - z0 + clear;
            if eye[2] < least {
                if matches!(self.place, Place::Cockpit(_)) {
                    target[2] += least - eye[2];
                }
                eye[2] = least;
            }
        }
        let (view_proj, right, up) = look(eye, target, turn, size_px[0] / size_px[1].max(1.0), focal);
        Frame {
            origin: o.pivot,
            meters,
            exaggeration: self.look.exaggeration,
            z0,
            view_proj,
            eye,
            right,
            up,
            focal,
            size_px,
        }
    }

    /// The way the camera looks, degrees from north.
    pub fn bearing(&self) -> f64 {
        match self.place {
            Place::Orbit => self.orbit.bearing,
            Place::Chase { yaw } | Place::Cockpit([_, _, yaw]) => yaw,
        }
    }

    /// The contours' interval, m; None: no ground known yet.
    pub fn contours(&self) -> Option<f64> {
        self.range.found.map(|r| contour_interval(r, self.look.alt_unit))
    }

    /// For the shader: (unused, grid, contour interval, colors by height) and (lowest, highest ground),
    /// and the grid's place.
    pub fn looks(&self) -> [[f32; 4]; 3] {
        let on = |b: bool| f32::from(u8::from(b));
        let l = &self.look;
        let interval = self.contours().filter(|_| l.contours).unwrap_or(0.0);
        let (lo, hi) = self.range.found.unwrap_or_default();
        [
            [0.0, on(l.grid), interval as f32, on(l.elevation && self.range.found.is_some())],
            [lo as f32, hi.max(lo + 1.0) as f32, 0.0, 0.0],
            grid(self.orbit.pivot),
        ]
    }

    /// Plane and edge for the shader: (plane height, radius, its fade, where the haze begins).
    pub fn edge(&self) -> [f32; 4] {
        let fade = mcs_map::terrain_heatmap::Radius3d::new(self.radius_m).fade();
        [
            self.plane.unwrap_or(0.0) as f32,
            self.radius_m as f32,
            fade as f32,
            (self.radius_m * HAZE_FROM) as f32,
        ]
    }

    fn split_from_roots(&mut self, f: &Frame, images: &mut TileCache, layers: &[Shown], wanted: &mut Wanted) {
        // Tiles about as large as the view reaches: at most 3 x 3 of them.
        let z = ((f.meters / self.radius_m).log2().floor() as u8).clamp(1, 7);
        let n = i64::from(1u32 << z);
        let reach = self.radius_m / f.meters;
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

    fn split(&mut self, f: &Frame, key: TileKey, images: &mut TileCache, layers: &[Shown], wanted: &mut Wanted) {
        let n = f64::from(1u32 << key.z);
        let [cx, cy, _] = f.local([(f64::from(key.x) + 0.5) / n, (f64::from(key.y) + 0.5) / n], 0.0);
        let half = f.meters / n / 2.0;
        let outside = |c: f64| (c.abs() - half).max(0.0);
        let from_pivot = outside(cx).hypot(outside(cy));
        if from_pivot > self.radius_m {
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
        let px = 2.0 * half / dist * f.size_px[1] / 2.0 * f.focal;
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

        let mut image = [None; IMAGES];
        let mut cover = [0.0; IMAGES];
        let mut slots = image.iter_mut().zip(&mut cover).enumerate();
        // (The Terrain overlay colors the ground there is.)
        for l in layers.iter().filter(|l| l.layer.name != mcs_map::terrain_heatmap::LAYER) {
            let Some(z) = l.level(key.z) else { continue };
            let k = TileKey {
                layer: l.number,
                ..key.parent(key.z - z)
            };
            let load = images.should_load(&k);
            if l.opacity == 0.0 {
                // Kept for the loop, and loaded after all that shows.
                images.show(k);
                if load {
                    wanted.images.push((dist + 1e9, k));
                }
                continue;
            }
            let Some((i, (image, cover))) = slots.next() else { break };
            if load {
                wanted.images.push((dist, k));
            }
            *cover = l.opacity;
            // As in 2D: an upper layer without a tile shows the one below, not a blurred parent.
            if i == 0 || !images.is_missing(&k) {
                *image = images.nearest(k, 0).map(|p| within(p, key, k));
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
            images: image.map(part),
            cover,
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

    #[test]
    fn rolled_right_the_horizon_drops_on_the_left() {
        let ahead = [0.0, 1.0, 0.0];
        let (_, right, up) = look([0.0; 3], ahead, [0.0, 30.0], 1.0, 2.0);
        let f = Frame {
            right,
            up,
            focal: 2.0,
            ..frame(&Orbit::from_2d(&Camera::at(41.0, -87.0, 14.0), 900.0))
        };
        let [turned, high] = f.horizon();
        assert!((turned + 30f64.to_radians()).abs() < 1e-9 && high.abs() < 1e-9, "{turned} {high}");
        // Looking up 10 degrees it is below the middle.
        let (s, c) = 10f64.to_radians().sin_cos();
        let (_, right, up) = look([0.0; 3], [0.0, c, s], [0.0; 2], 1.0, 2.0);
        let [_, high] = Frame { right, up, ..f }.horizon();
        assert!((high + 2.0 * 10f64.to_radians().tan()).abs() < 1e-9, "{high}");
    }

    #[test]
    fn all_of_a_plan_fits() {
        let o = Orbit::from_2d(&Camera::at(41.0, -87.0, 14.0), 900.0);
        let k = 1.0 / meters_per_world(o.pivot);
        let points = [[o.pivot[0], o.pivot[1]], [o.pivot[0] + 4000.0 * k, o.pivot[1]]];
        let (to, dist) = o.to_fit(&points, [1600.0, 900.0]);
        assert!((to[0] - o.pivot[0] - 2000.0 * k).abs() < 1e-9);
        for bearing in [0.0, 45.0, 90.0] {
            let f = frame(&Orbit {
                pivot: to,
                bearing,
                tilt: 30.0,
                dist,
                ..o
            });
            for p in points {
                let (px, _) = f.project(f.local(p, o.alt)).unwrap();
                assert!(px[0].abs() < 800.0 && px[1].abs() < 450.0, "{px:?}");
            }
        }
        assert!(o.to_fit(&points[..1], [1600.0, 900.0]).1 > 100.0);
    }

    /// What is dragged at a height of its own stays under the mouse.
    #[test]
    fn a_point_at_a_height_is_found_where_it_is_seen() {
        let f = Frame {
            exaggeration: 3.0,
            ..frame(&Orbit {
                bearing: 30.0,
                tilt: 60.0,
                ..Orbit::from_2d(&Camera::at(41.0, -87.0, 14.0), 900.0)
            })
        };
        for (px, alt) in [([0.0, 0.0], 0.0), ([300.0, 200.0], 150.0), ([-400.0, 100.0], -40.0)] {
            let (seen, _) = f.project(f.local(f.level_at(px, alt).unwrap(), alt)).unwrap();
            assert!((seen[0] - px[0]).hypot(seen[1] - px[1]) < 0.01, "{px:?} {seen:?}");
        }
        assert!(f.level_at([0.0, -100_000.0], 0.0).is_none(), "the sky");
    }

    #[test]
    fn the_ground_is_as_far_away_as_it_is_said_to_be() {
        let f = Frame {
            exaggeration: 3.0,
            z0: 600.0,
            ..frame(&orbit(40.0, 30.0))
        };
        let px = [120.0, 80.0];
        let away = f.ground_away(px, |_| 50.0).unwrap();
        let (at, alt) = f.point_at(px, away);
        assert!((alt - 50.0).abs() < 0.01, "{alt}");
        assert_eq!(f.ground_at(px, |_| 50.0), Some(at));
        let (seen, _) = f.project(f.local(at, alt)).unwrap();
        assert!((seen[0] - px[0]).hypot(seen[1] - px[1]) < 0.01, "{seen:?}");
    }

    fn frame(o: &Orbit) -> Frame {
        let size_px = [1600.0, 900.0];
        let focal = 1.0 / half_fov().tan();
        let (view_proj, right, up) = look(o.eye(), [0.0; 3], [o.bearing, 0.0], 16.0 / 9.0, focal);
        Frame {
            origin: o.pivot,
            meters: meters_per_world(o.pivot),
            exaggeration: 1.0,
            z0: o.alt,
            view_proj,
            eye: o.eye(),
            right,
            up,
            focal,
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

    /// The ground stayed gray for half a second after its shape showed.
    #[test]
    fn colors_come_with_the_first_heights() {
        let (mut range, mut heights, at) = (Range::default(), Heights::default(), world(36.1, -112.1));
        range.update(&heights, at, 30_000.0);
        assert_eq!(range.found, None);
        let n = f64::from(1u32 << heights::MIN_Z);
        let key = TileKey {
            layer: 0,
            z: heights::MIN_Z,
            x: (at[0] * n) as u32,
            y: (at[1] * n) as u32,
        };
        heights.insert(key, [130, 0, 0, 255].repeat(256 * 256));
        range.update(&heights, at, 30_000.0);
        assert_eq!(range.found, Some((512.0, 512.0)));
    }

    #[test]
    fn contours_are_round_in_the_users_unit() {
        const FT: f64 = 1.0 / 0.3048;
        let near = |a: f64, b: f64| assert!((a - b).abs() < 1e-6, "{a} {b}");
        near(contour_interval((0.0, 50.0), 1.0), 10.0);
        near(contour_interval((100.0, 1100.0), 1.0), 50.0);
        near(contour_interval((0.0, 600.0), 1.0), 25.0);
        near(contour_interval((0.0, 50.0), FT) * FT, 50.0);
        near(contour_interval((0.0, 700.0), FT) * FT, 100.0);
        near(contour_interval((0.0, 2000.0), FT) * FT, 500.0);
    }

    /// The same lines wherever they are looked at from.
    #[test]
    fn the_grid_stays_as_the_pivot_moves() {
        let line = |pivot: [f64; 2], p: [f64; 2]| {
            let g = grid(pivot).map(f64::from);
            let k = meters_per_world(pivot);
            let (east, north) = ((p[0] - pivot[0]) * k, (pivot[1] - p[1]) * k);
            // As the shader does.
            let y = north / 6_378_137.0;
            let lat = y - 0.5 * g[3] * y * y;
            [g[0] + east * g[2], g[1] + lat * 6_378.166]
        };
        let p = world(36.2, -112.3);
        let (a, b) = (line(world(36.1, -112.1), p), line(world(36.25, -112.35), p));
        for (a, b) in a.into_iter().zip(b) {
            let d = (a - b).rem_euclid(1.0);
            assert!(d.min(1.0 - d) < 0.01, "{a} {b}");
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
