//! Ground heights for the 3D view: Terrarium tiles from `mcs-map` (its 3D layer), loaded like map
//! tiles, with a copy kept on the CPU to place the camera and pick the level of detail.

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::{Duration, Instant};

use mcs_map::srtm::Terrain;
use mcs_map::terrain_heatmap::{FADE_3D_M, MAX_LEVEL, MAX_RADIUS_3D_M, MIN_LEVEL_3D, Radius3d, TerrainHeatmap};
use mcs_map::terrain_source::{TerrainDataset, TerrainSources, TerrainUse};

use crate::camera::world;
use crate::data_dir;
use crate::platform::{Next, Worker};
use crate::tiles::{MapLayer, TILE, TileKey, TileSource};

pub const MIN_Z: u8 = MIN_LEVEL_3D as u8;
pub const MAX_Z: u8 = MAX_LEVEL as u8;
/// The one layer height tiles are loaded as; its number is 0.
pub const LAYERS: &[MapLayer] = &[MapLayer {
    name: Cow::Borrowed(mcs_map::terrain_heatmap::LAYER_3D),
    min_zoom: MIN_Z,
    max_zoom: MAX_Z,
    attribution: Cow::Borrowed(&[]),
}];
/// Below this a pixel means "not known" (`terrain_heatmap::NO_DATA`).
const KNOWN_ABOVE: f32 = -11_000.0;

pub trait HeightSource: TileSource {
    /// Where the view is (degrees) and how much ground it shows; never waits.
    fn look_at(&self, lat: f64, lon: f64, radius_m: f64);
    /// Goes up when tiles would now come out different (a download arrived).
    fn revision(&self) -> u64;
    /// The ground at one point, for the mission; a missing square is downloaded. Reads files: not
    /// for the UI thread.
    fn lookup(&self, lat: f64, lon: f64) -> Terrain;
    /// What `lookup` reads, in order.
    fn datasets(&self) -> (TerrainDataset, Option<TerrainDataset>) {
        (TerrainDataset::Srtm, None)
    }
    /// As `lookup`, for the simulator's start.
    fn at_home(&self, lat: f64, lon: f64) -> Terrain {
        self.lookup(lat, lon)
    }
    /// The ground under the mouse, as chosen for the maps; `fetch`: a missing square is downloaded.
    /// Reads files: not for the UI thread.
    fn ground(&self, lat: f64, lon: f64, fetch: bool) -> Terrain;
    /// The same terrain looked at from another place, by another view.
    fn another(self: Arc<Self>) -> Arc<dyn HeightSource>;
    /// This source as a tile source (for the loader).
    fn as_tiles(self: Arc<Self>) -> Arc<dyn TileSource>;
}

struct Looking {
    /// The point tiles are cut around. They reach much further than any view shows, and the view
    /// eases into its own edge in the shader, so this moves (and tiles reload) only rarely.
    cut: (f64, f64),
    view: (f64, f64),
    radius_m: f64,
}

/// The app's terrain: SRTM or the AWS Terrain Tiles.
pub struct MapHeights {
    sources: Arc<TerrainSources>,
    heatmap: TerrainHeatmap,
    looking: Mutex<Option<Looking>>,
    revision: AtomicU64,
    watcher: OnceLock<()>,
    this: Weak<MapHeights>,
}

impl MapHeights {
    pub fn new(sources: Arc<TerrainSources>) -> Arc<Self> {
        Arc::new_cyclic(|this| Self {
            heatmap: TerrainHeatmap::new(sources.clone()),
            sources,
            looking: Mutex::new(None),
            revision: AtomicU64::new(0),
            watcher: OnceLock::new(),
            this: this.clone(),
        })
    }
}

/// Whether tiles cut around `cut` no longer do for a view of `radius_m` around `at`: they start over
/// then. A view as wide as they reach still has to move first, by as much as it blurs at its edge:
/// else they would start over in every frame and none would ever be shown.
fn outgrown(cut: (f64, f64), at: (f64, f64), radius_m: f64) -> bool {
    let east = (at.1 - cut.1 + 540.0).rem_euclid(360.0) - 180.0;
    let moved = (at.0 - cut.0).hypot(east * at.0.to_radians().cos()) * 111_320.0;
    moved > (MAX_RADIUS_3D_M * 0.9 - radius_m).max(FADE_3D_M)
}

/// Ask for the missing squares around the view, and notice when one has arrived.
fn watch(heights: Weak<MapHeights>) -> impl FnMut() -> Next + Send + 'static {
    let mut generation = None;
    move || {
        let Some(h) = heights.upgrade() else { return Next::Stop };
        let looking = h.looking.lock().unwrap().as_ref().map(|l| (l.view, l.radius_m));
        if let Some(((lat, lon), radius)) = looking {
            let r = h.heatmap.range_around(lat, lon, Radius3d::new(radius), MIN_LEVEL_3D);
            if generation.replace(r.generation).is_some_and(|g| g != r.generation) {
                h.revision.fetch_add(1, Ordering::Relaxed);
            }
        }
        Next::At(Instant::now() + Duration::from_secs(2))
    }
}

impl TileSource for MapHeights {
    fn load(&self, _layer: &str, z: u32, x: u32, y: u32) -> Option<Vec<u8>> {
        let cut = self.looking.lock().unwrap().as_ref()?.cut;
        self.heatmap.tile_3d(cut, Radius3d::new(MAX_RADIUS_3D_M), z, x, y)
    }
}

impl HeightSource for MapHeights {
    fn look_at(&self, lat: f64, lon: f64, radius_m: f64) {
        let mut g = self.looking.lock().unwrap();
        let far = g.as_ref().is_none_or(|l| outgrown(l.cut, (lat, lon), radius_m));
        let cut = match (&*g, far) {
            (Some(l), false) => l.cut,
            _ => {
                self.revision.fetch_add(1, Ordering::Relaxed);
                (lat, lon)
            }
        };
        *g = Some(Looking {
            cut,
            view: (lat, lon),
            radius_m,
        });
        drop(g);
        self.watcher.get_or_init(|| {
            let this = self.this.clone();
            Worker::start("terrain-watch", watch(this)).detach();
        });
    }

    fn revision(&self) -> u64 {
        self.revision.load(Ordering::Relaxed) + data_dir::terrain_changes()
    }

    fn lookup(&self, lat: f64, lon: f64) -> Terrain {
        self.sources.lookup(TerrainUse::Mission, lat, lon, true).terrain
    }

    fn datasets(&self) -> (TerrainDataset, Option<TerrainDataset>) {
        self.sources.settings().order(TerrainUse::Mission)
    }

    fn at_home(&self, lat: f64, lon: f64) -> Terrain {
        self.sources.lookup(TerrainUse::Sitl, lat, lon, true).terrain
    }

    fn ground(&self, lat: f64, lon: f64, fetch: bool) -> Terrain {
        self.sources.lookup(TerrainUse::Maps, lat, lon, fetch).terrain
    }

    fn another(self: Arc<Self>) -> Arc<dyn HeightSource> {
        Self::new(self.sources.clone())
    }

    fn as_tiles(self: Arc<Self>) -> Arc<dyn TileSource> {
        self
    }
}

/// Made-up mountains for the benchmark, as Terrarium PNGs.
pub struct FakeHeights;

/// What it answers for any one point of the mission's.
pub const FAKE_GROUND: f64 = 900.0;

/// Their height at a world point.
fn mountains([x, y]: [f64; 2]) -> f64 {
    let (wx, wy) = (x * 40_000.0, y * 40_000.0); // ~km
    let mut h = FAKE_GROUND;
    let (mut f, mut a) = (0.35, 600.0);
    for i in 0..7 {
        h += a * ((wx * f + f64::from(i)).sin() * (wy * f * 1.1 - f64::from(i)).cos());
        (f, a) = (f * 2.1, a * 0.45);
    }
    h
}

impl TileSource for FakeHeights {
    fn load(&self, _layer: &str, z: u32, x: u32, y: u32) -> Option<Vec<u8>> {
        let n = f64::from(1u32 << z) * f64::from(TILE);
        let img = image::RgbImage::from_fn(TILE, TILE, |px, py| {
            let v = mountains([(f64::from(x * TILE + px) + 0.5) / n, (f64::from(y * TILE + py) + 0.5) / n]) + 32_768.0;
            image::Rgb([(v / 256.0) as u8, (v % 256.0) as u8, (v.fract() * 256.0) as u8])
        });
        let mut out = std::io::Cursor::new(Vec::new());
        img.write_to(&mut out, image::ImageFormat::Png).ok()?;
        Some(out.into_inner())
    }
}

impl HeightSource for FakeHeights {
    fn look_at(&self, _lat: f64, _lon: f64, _radius_m: f64) {}
    fn revision(&self) -> u64 {
        0
    }
    fn lookup(&self, _lat: f64, _lon: f64) -> Terrain {
        Terrain::Height(FAKE_GROUND)
    }
    /// As the maps draw it.
    fn ground(&self, lat: f64, lon: f64, _fetch: bool) -> Terrain {
        Terrain::Height(mountains(world(lat, lon)))
    }
    fn another(self: Arc<Self>) -> Arc<dyn HeightSource> {
        self
    }
    fn as_tiles(self: Arc<Self>) -> Arc<dyn TileSource> {
        self
    }
}

struct Grid {
    rgba: Vec<u8>,
    min: f32,
    max: f32,
}

fn height(p: &[u8]) -> Option<f32> {
    let h = f32::from(p[0]) * 256.0 + f32::from(p[1]) + f32::from(p[2]) / 256.0 - 32_768.0;
    (h > KNOWN_ABOVE).then_some(h)
}

/// The height tiles held, readable by the CPU.
#[derive(Default)]
pub struct Heights {
    grids: HashMap<TileKey, Grid>,
    revision: u64,
    /// The finest zoom ever held, not to look for finer ones each time.
    finest: u8,
}

impl Heights {
    pub fn insert(&mut self, key: TileKey, rgba: Vec<u8>) {
        let known = rgba.as_chunks::<4>().0.iter().filter_map(|p| height(p));
        let (min, max) = known.fold((f32::MAX, f32::MIN), |(lo, hi), h| (lo.min(h), hi.max(h)));
        self.finest = self.finest.max(key.z);
        self.grids.insert(key, Grid { rgba, min, max });
        self.revision += 1;
    }

    /// Another one: more ground is known.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Forget the tiles `held` says the GPU no longer has.
    pub fn trim(&mut self, max: usize, held: impl Fn(&TileKey) -> bool) {
        if self.grids.len() > max {
            self.grids.retain(|k, _| held(k));
        }
    }

    /// No ground held is higher; None: none is known.
    pub fn highest(&self) -> Option<f32> {
        self.grids.values().filter(|g| g.min <= g.max).map(|g| g.max).reduce(f32::max)
    }

    /// Lowest and highest ground on `key`, from the nearest tile held at or above it.
    pub fn range(&self, key: TileKey) -> Option<(f32, f32)> {
        (0..=key.z.saturating_sub(MIN_Z))
            .find_map(|up| self.grids.get(&key.parent(up)))
            .filter(|g| g.min <= g.max)
            .map(|g| (g.min, g.max))
    }

    /// Ground at a world point from the finest tile held (its nearest pixel).
    pub fn ground(&self, [wx, wy]: [f64; 2]) -> Option<f32> {
        (MIN_Z..=self.finest).rev().find_map(|z| {
            let n = f64::from(1u32 << z);
            let (tx, ty) = (wx.rem_euclid(1.0) * n, wy.clamp(0.0, 1.0 - 1e-12) * n);
            let g = self.grids.get(&TileKey {
                layer: 0,
                z,
                x: tx as u32,
                y: ty as u32,
            })?;
            let (px, py) = ((tx.fract() * f64::from(TILE)) as usize, (ty.fract() * f64::from(TILE)) as usize);
            let i = (py * TILE as usize + px) * 4;
            height(&g.rgba[i..i + 4])
        })
    }

    /// As it is drawn: between the four pixels around the point.
    pub fn ground_between(&self, [wx, wy]: [f64; 2]) -> Option<f64> {
        let z = (MIN_Z..=self.finest).rev().find(|z| {
            let n = f64::from(1u32 << z);
            let (x, y) = ((wx.rem_euclid(1.0) * n) as u32, (wy.clamp(0.0, 1.0 - 1e-12) * n) as u32);
            self.grids.contains_key(&TileKey { layer: 0, z: *z, x, y })
        })?;
        let n = f64::from(1u32 << z) * f64::from(TILE);
        let (x, y) = (wx * n - 0.5, wy * n - 0.5);
        let at = |dx: f64, dy: f64| self.ground([(x.floor() + dx + 0.5) / n, (y.floor() + dy + 0.5) / n]).map(f64::from);
        let across = |dy| Some(at(0.0, dy)? + (at(1.0, dy)? - at(0.0, dy)?) * (x - x.floor()));
        let (top, bottom) = (across(0.0)?, across(1.0)?);
        Some(top + (bottom - top) * (y - y.floor()))
    }

    pub fn ground_at(&self, lat: f64, lon: f64) -> Option<f32> {
        self.ground(world(lat, lon))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// At the widest radius tiles started over in every frame, and no terrain was ever shown.
    #[test]
    fn a_view_at_rest_keeps_its_tiles_at_any_radius() {
        let at = (36.0, -112.0);
        for radius in [5_000.0, 30_000.0, 85_000.0, 90_000.0, MAX_RADIUS_3D_M] {
            assert!(!outgrown(at, at, radius), "{radius}");
            assert!(!outgrown(at, (36.02, -112.02), radius), "{radius}");
            assert!(outgrown(at, (37.0, -112.0), radius), "{radius}");
        }
        assert!(!outgrown((0.0, 179.99), (0.0, -179.99), MAX_RADIUS_3D_M), "over the date line");
    }

    #[test]
    fn reads_heights_back() {
        let mut h = Heights::default();
        let key = TileKey { layer: 0, z: 10, x: 5, y: 6 };
        // 1234.5 m everywhere but one pixel, which is not known.
        let v = 1234.5f32 + 32_768.0;
        let mut rgba = [(v / 256.0) as u8, (v % 256.0) as u8, 128, 255].repeat((TILE * TILE) as usize);
        rgba[..4].copy_from_slice(&[0, 0, 0, 255]);
        h.insert(key, rgba);
        let at = |px: f64| [(5.0 + px / 256.0) / 1024.0, (6.0 + 0.5 / 256.0) / 1024.0];
        assert_eq!(h.ground(at(10.5)), Some(1234.5));
        assert_eq!(h.ground(at(0.5)), None);
        let inside = [(5.0 + 10.7 / 256.0) / 1024.0, (6.0 + 10.2 / 256.0) / 1024.0];
        assert_eq!(h.ground_between(inside), Some(1234.5));
        assert_eq!(h.ground_between(at(0.7)), None);
        assert_eq!(h.highest(), Some(1234.5));
        assert_eq!(h.range(TileKey { layer: 0, z: 12, x: 21, y: 26 }), Some((1234.5, 1234.5)));
    }
}
