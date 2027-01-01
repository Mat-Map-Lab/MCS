//! Loading map tiles off the UI thread: read (or downloaded, by `mcs-map`), decoded, handed over
//! as RGBA. Each frame replaces the list of wanted tiles, so what was panned past is never loaded.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex, PoisonError, RwLock};
use std::time::Duration;

use mcs_map::frame_loop::{LoopSource, LoopSpec, LoopStatus, TimeFormat, split_frame};
use mcs_map::radar;
use mcs_map::terrain_heatmap::{self, TerrainHeatmap, TerrainRange};
use mcs_map::terrain_source::TerrainSources;
use mcs_map::tiles::{ChartStatus, TileStore};

use crate::heights::FakeHeights;

pub const TILE: u32 = 256;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TileKey {
    /// Its layer's number ([`MapLayer::number`]).
    pub layer: u16,
    pub z: u8,
    pub x: u32,
    pub y: u32,
}

/// A piece of a credit line, and the page it links to ("" for none).
pub type Part = (Cow<'static, str>, &'static str);

/// One layer of tiles.
#[derive(Debug, Clone, PartialEq)]
pub struct MapLayer {
    /// Its name in `mcs_map::tiles::LAYERS`, a user's server's, or a loop frame's.
    pub name: Cow<'static, str>,
    /// Nothing is there further out.
    pub min_zoom: u8,
    pub max_zoom: u8,
    pub attribution: Cow<'static, [Part]>,
}

/// A layer as a map shows it.
#[derive(Debug, Clone, PartialEq)]
pub struct Shown {
    pub number: u16,
    pub layer: MapLayer,
    /// 0: not shown, only loaded.
    pub opacity: f32,
    /// How many layers like it are loaded at once (a loop's frames).
    pub of: usize,
}

impl Shown {
    pub fn new(layer: MapLayer, opacity: f32) -> Self {
        Self {
            number: layer.number(),
            layer,
            opacity,
            of: 1,
        }
    }

    /// The level that shows best at `z`; None: nothing is there this far out.
    pub fn level(&self, z: u8) -> Option<u8> {
        (z >= self.layer.min_zoom).then(|| z.min(self.layer.max_zoom))
    }

    /// As [`Self::level`], where `tiles` of level `z` cover the view: coarser when all the layers
    /// like this one would not fit on the GPU beside the rest.
    pub fn level_for(&self, z: u8, tiles: f64) -> Option<u8> {
        const MOST: f64 = 450.0;
        let mut level = self.level(z)?;
        while level > self.layer.min_zoom && self.of > 1 && self.of as f64 * tiles * f64::exp2(2.0 * (f64::from(level) - f64::from(z))) > MOST {
            level -= 1;
        }
        Some(level)
    }
}

/// Every layer used so far, by its number: maps of several types share one tile store. The
/// terrain's heights, which have a store of their own, are number 0.
static NUMBERED: RwLock<Vec<MapLayer>> = RwLock::new(Vec::new());

impl MapLayer {
    pub fn number(&self) -> u16 {
        let of = |all: &[MapLayer]| all.iter().position(|l| l.name == self.name).map(|i| i as u16);
        if let Some(n) = of(&NUMBERED.read().unwrap_or_else(PoisonError::into_inner)) {
            return n;
        }
        let mut all = NUMBERED.write().unwrap_or_else(PoisonError::into_inner);
        if all.is_empty() {
            all.extend_from_slice(crate::heights::LAYERS);
        }
        of(&all).unwrap_or_else(|| {
            all.push(self.clone());
            (all.len() - 1) as u16
        })
    }

    fn numbered(n: u16) -> Option<Self> {
        NUMBERED.read().unwrap_or_else(PoisonError::into_inner).get(usize::from(n)).cloned()
    }
}

/// Where tiles come from: an encoded image, or None when there is none.
pub trait TileSource: Send + Sync + 'static {
    fn load(&self, layer: &str, z: u32, x: u32, y: u32) -> Option<Vec<u8>>;

    /// The same, decoded: premultiplied RGBA of [`TILE`] px.
    fn picture(&self, layer: &str, z: u32, x: u32, y: u32) -> Option<Vec<u8>> {
        decode(&self.load(layer, z, x, y)?)
    }

    /// Whether a tile asked for on this thread since the last call failed to load and may come on
    /// a later try (no answer, the server held back), rather than there being none.
    fn take_failed(&self) -> bool {
        false
    }

    /// A layer whose tiles load only so many at once: the name the limit goes by (layers that share
    /// a server share it) and the most. None: as many as there are workers.
    fn at_once(&self, _layer: &str) -> Option<(&'static str, usize)> {
        None
    }

    /// The frames of a loop there are now. Like the rest here it may wait for a server: not for
    /// the UI thread.
    fn loop_status(&self, _of: &LoopSource) -> LoopStatus {
        LoopStatus {
            latest_ms: None,
            frames_ms: Vec::new(),
            refused_until_ms: None,
        }
    }

    /// How old the FAA chart's tiles are.
    fn chart_status(&self) -> Option<ChartStatus> {
        None
    }

    /// The lowest and highest ground in an area (west, south, east, north) as the Terrain overlay
    /// shows it at a level.
    fn terrain_range(&self, _area: [f64; 4], _level: u32) -> Option<TerrainRange> {
        None
    }
}

/// The app's tiles: the pictures, and the heights the Terrain overlay is colored from.
pub struct MapTiles {
    store: Arc<TileStore>,
    heights: TerrainHeatmap,
    /// Taken while one of NOAA's pictures loads: four tiles are cut from it, which are asked for
    /// at the same time.
    loading: [Mutex<()>; 16],
}

impl MapTiles {
    pub fn new(store: Arc<TileStore>, terrain: Arc<TerrainSources>) -> Self {
        Self {
            store,
            heights: TerrainHeatmap::new(terrain),
            loading: Default::default(),
        }
    }
}

impl TileSource for MapTiles {
    fn load(&self, layer: &str, z: u32, x: u32, y: u32) -> Option<Vec<u8>> {
        if layer == terrain_heatmap::LAYER {
            return self.heights.tile(z, x, y);
        }
        self.store.get(layer, z, x, y).map(|t| t.bytes)
    }

    fn take_failed(&self) -> bool {
        mcs_map::tiles::take_download_failed()
    }

    fn at_once(&self, layer: &str) -> Option<(&'static str, usize)> {
        split_frame(layer)
            .filter(|(base, _)| *base == radar::IEM_BASE)
            .map(|_| (radar::IEM_BASE, radar::IEM_AT_ONCE))
    }

    fn picture(&self, layer: &str, z: u32, x: u32, y: u32) -> Option<Vec<u8>> {
        if split_frame(layer).is_none_or(|(base, _)| base != radar::NOAA_BASE) {
            return decode(&self.load(layer, z, x, y)?);
        }
        // Drawn by the service at 512 px: the tile above in twice the detail.
        let (up, px, py) = (z.checked_sub(1)?, x / 2, y / 2);
        let bytes = {
            let of = self.loading.get((px as usize * 5 + py as usize) % self.loading.len());
            let _one = of.map(|l| l.lock().unwrap_or_else(PoisonError::into_inner));
            self.load(layer, up, px, py)?
        };
        let img = image::load_from_memory(&bytes).ok()?;
        let half = img.width() / 2;
        rgba(img.crop_imm(x % 2 * half, y % 2 * half, half, half))
    }

    fn loop_status(&self, of: &LoopSource) -> LoopStatus {
        self.store.loop_status(of)
    }

    fn chart_status(&self) -> Option<ChartStatus> {
        Some(self.store.chart_status())
    }

    fn terrain_range(&self, [west, south, east, north]: [f64; 4], level: u32) -> Option<TerrainRange> {
        Some(self.heights.range(west, south, east, north, level))
    }
}

/// Made-up JPEG tiles for the benchmark: real decoding, no network and nobody's tile cache.
pub struct FakeTiles {
    jpegs: Vec<Vec<u8>>,
    delay: Duration,
}

impl FakeTiles {
    pub fn new(delay: Duration) -> Self {
        let jpegs = (0..16u32)
            .map(|n| {
                let img = image::RgbImage::from_fn(TILE, TILE, |x, y| {
                    let hash = (x.wrapping_mul(374_761_393) ^ y.wrapping_mul(668_265_263) ^ n.wrapping_mul(97_531)).wrapping_mul(1_274_126_177);
                    let grain = (hash >> 27) as u8;
                    let edge = if x == 0 || y == 0 { 60 } else { 0 };
                    image::Rgb([
                        40 + (n * 5) as u8 + grain + edge,
                        70 + (x / 8) as u8 + grain + edge,
                        50 + (y / 8) as u8 + grain + edge,
                    ])
                });
                let mut out = Vec::new();
                if let Err(e) = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 85).encode_image(&img) {
                    log::warn!("a made-up tile could not be encoded: {e}");
                }
                out
            })
            .collect();
        Self { jpegs, delay }
    }
}

impl TileSource for FakeTiles {
    fn load(&self, layer: &str, z: u32, x: u32, y: u32) -> Option<Vec<u8>> {
        std::thread::sleep(self.delay);
        if layer == terrain_heatmap::LAYER {
            return FakeHeights.load(layer, z, x, y);
        }
        if layer == "FaaVfrSectional" || layer.contains('@') {
            return fake_overlay(layer, z, x, y);
        }
        let n = ((x * 7 + y * 13 + z * 3) as usize).checked_rem(self.jpegs.len())?;
        self.jpegs.get(n).cloned()
    }

    fn loop_status(&self, of: &LoopSource) -> LoopStatus {
        let spec = LoopSpec {
            time_format: TimeFormat::Iso,
            step_minutes: 5,
            frames: 13,
            // One an old radar, to see its caution.
            delay_minutes: if *of == LoopSource::Noaa { 20 } else { 0 },
        };
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
        let frames = spec.frames_at(now.map_or(0, |d| d.as_millis() as i64));
        LoopStatus {
            latest_ms: frames.last().copied(),
            frames_ms: frames,
            refused_until_ms: None,
        }
    }

    fn chart_status(&self) -> Option<ChartStatus> {
        let today = mcs_map::tiles::unix_day(std::time::SystemTime::now());
        let edition = mcs_map::tiles::chart_edition_start(today);
        Some(ChartStatus {
            oldest_tile_day: Some(edition),
            service_edition_day: Some(edition),
            current_edition_day: edition,
            cycle_days: mcs_map::tiles::CHART_CYCLE_DAYS,
            today,
        })
    }

    fn terrain_range(&self, _area: [f64; 4], _level: u32) -> Option<TerrainRange> {
        Some(TerrainRange {
            min: Some(0.0),
            max: Some(1800.0),
            known: 1.0,
            downloading: false,
            generation: 0,
        })
    }
}

/// A chart (lines on pale yellow), or a shower that moves with the frame's time.
fn fake_overlay(layer: &str, z: u32, x: u32, y: u32) -> Option<Vec<u8>> {
    let n = f64::from(1u32 << z) * f64::from(TILE);
    let frame = split_frame(layer).map(|(_, t)| (t / 300 % 13) as f64);
    let img = image::RgbaImage::from_fn(TILE, TILE, |px, py| {
        // ~km
        let at = |t: u32, p: u32| f64::from(t * TILE + p) / n * 40_000.0;
        let (wx, wy) = (at(x, px), at(y, py));
        let Some(t) = frame else {
            let line = (wx * 0.4).fract() < 0.04 || (wy * 0.4).fract() < 0.04;
            return image::Rgba(if line { [40, 60, 140, 255] } else { [246, 240, 200, 255] });
        };
        let d = ((wx / 60.0 - t / 13.0).fract() - 0.5).hypot((wy / 60.0).fract() - 0.5);
        match d {
            ..0.12 => image::Rgba([220, 40, 30, 255]),
            ..0.2 => image::Rgba([240, 210, 40, 255]),
            ..0.32 => image::Rgba([40, 180, 60, 255]),
            _ => image::Rgba([0; 4]),
        }
    });
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png).ok()?;
    Some(out.into_inner())
}

/// A finished tile: its pixels (premultiplied RGBA), or None when there is no such tile.
pub struct LoadedTile {
    pub generation: u64,
    pub key: TileKey,
    pub rgba: Option<Vec<u8>>,
    /// None because it failed to load ([`TileSource::take_failed`]): to be tried again soon.
    pub failed: bool,
}

#[derive(Default)]
struct Queue {
    /// Most wanted last.
    wanted: Vec<TileKey>,
    /// Being loaded, or loaded and not yet taken by the map.
    busy: HashSet<TileKey>,
    /// Goes up when the source has other tiles to give: earlier ones are thrown away.
    generation: u64,
    closed: bool,
    /// Tiles being loaded now of each limited group ([`TileSource::at_once`]), whatever their
    /// generation.
    limited: HashMap<&'static str, usize>,
}

struct Shared {
    queue: Mutex<Queue>,
    work: Condvar,
}

pub struct Loader {
    shared: Arc<Shared>,
    #[cfg(target_arch = "wasm32")]
    worker: mcs_platform::Worker,
    done: Receiver<LoadedTile>,
}

/// As many tiles at once as MapLibre asks for.
pub const WORKERS: usize = 16;

impl Loader {
    /// `on_loaded` runs on a worker for every tile (to wake the UI).
    pub fn new(source: Arc<dyn TileSource>, workers: usize, on_loaded: impl Fn() + Send + Sync + 'static) -> Self {
        let shared = Arc::new(Shared {
            queue: Mutex::default(),
            work: Condvar::new(),
        });
        let (tx, done) = channel();
        let on_loaded: Arc<dyn Fn() + Send + Sync> = Arc::new(on_loaded);
        #[cfg(target_arch = "wasm32")]
        let worker = mcs_platform::Worker::start("tiles", in_page(shared.clone(), source, workers, tx, on_loaded));
        #[cfg(not(target_arch = "wasm32"))]
        for i in 0..workers {
            let (shared, source, tx, on_loaded) = (shared.clone(), source.clone(), tx.clone(), on_loaded.clone());
            let spawned = std::thread::Builder::new()
                .name(format!("tile-{i}"))
                .spawn(move || work(&shared, &*source, &tx, &*on_loaded));
            if let Err(e) = spawned {
                log::error!("tile worker {i} could not start: {e}");
            }
        }
        Self {
            shared,
            #[cfg(target_arch = "wasm32")]
            worker,
            done,
        }
    }

    pub fn start_over(&self) -> u64 {
        let mut q = self.shared.queue.lock().unwrap_or_else(PoisonError::into_inner);
        q.generation += 1;
        q.wanted.clear();
        q.busy.clear();
        q.generation
    }

    /// The tiles missing now, most wanted last. Replaces the earlier list.
    pub fn want(&self, keys: &mut Vec<TileKey>) {
        let mut q = self.shared.queue.lock().unwrap_or_else(PoisonError::into_inner);
        keys.retain(|k| !q.busy.contains(k));
        std::mem::swap(&mut q.wanted, keys);
        let n = q.wanted.len();
        drop(q);
        if n > 0 {
            #[cfg(target_arch = "wasm32")]
            self.worker.wake();
            self.shared.work.notify_all();
        }
    }

    /// The next finished tile, if any.
    pub fn take(&self) -> Option<LoadedTile> {
        let t = self.done.try_recv().ok()?;
        let mut q = self.shared.queue.lock().unwrap_or_else(PoisonError::into_inner);
        if t.generation == q.generation {
            q.busy.remove(&t.key);
        }
        Some(t)
    }

    /// Tiles queued or being loaded.
    pub fn pending(&self) -> usize {
        let q = self.shared.queue.lock().unwrap_or_else(PoisonError::into_inner);
        q.wanted.len() + q.busy.len()
    }
}

impl Drop for Loader {
    fn drop(&mut self) {
        self.shared.queue.lock().unwrap_or_else(PoisonError::into_inner).closed = true;
        self.shared.work.notify_all();
    }
}

/// A tile to load now: its key, its layer's name, the generation, and the group it counts in.
type Job = (TileKey, Cow<'static, str>, u64, Option<&'static str>);

impl Queue {
    /// The most wanted tile whose group has room: to be loaded now. Those of a full group stay
    /// wanted, in their places.
    fn next(&mut self, source: &dyn TileSource) -> Option<Job> {
        let mut i = self.wanted.len();
        while i > 0 {
            i -= 1;
            let Some(&k) = self.wanted.get(i) else { break };
            // Two maps can want the same one.
            if self.busy.contains(&k) {
                self.wanted.remove(i);
                continue;
            }
            let layer = MapLayer::numbered(k.layer).map_or(Cow::Borrowed(""), |l| l.name);
            let group = source.at_once(&layer);
            if let Some((g, most)) = group {
                let n = self.limited.entry(g).or_default();
                if *n >= most {
                    continue;
                }
                *n += 1;
            }
            self.wanted.remove(i);
            self.busy.insert(k);
            return Some((k, layer, self.generation, group.map(|g| g.0)));
        }
        None
    }

    /// A tile of `group` has loaded: another may start.
    fn finished(&mut self, group: Option<&'static str>) {
        if let Some(n) = group.and_then(|g| self.limited.get_mut(g)) {
            *n = n.saturating_sub(1);
        }
    }
}

/// [`work`] in a page, a tile a step. What the source has only asked its server for is asked again
/// until it is there, `most` tiles at once.
#[cfg(target_arch = "wasm32")]
fn in_page(
    shared: Arc<Shared>,
    source: Arc<dyn TileSource>,
    most: usize,
    tx: Sender<LoadedTile>,
    on_loaded: Arc<dyn Fn() + Send + Sync>,
) -> impl FnMut() -> mcs_platform::Next + Send + 'static {
    use mcs_platform::Next;
    const AGAIN: Duration = Duration::from_millis(20);
    let mut waiting = std::collections::VecDeque::new();
    let mut looked_at = 0;
    move || {
        let mut q = shared.queue.lock().unwrap_or_else(PoisonError::into_inner);
        if q.closed {
            return Next::Stop;
        }
        waiting.retain(|(_, _, generation, group)| {
            let keep = *generation == q.generation;
            if !keep {
                q.finished(*group);
            }
            keep
        });
        let mut one = if waiting.len() < most { q.next(&*source) } else { None };
        drop(q);
        if one.is_none() && looked_at < waiting.len() {
            looked_at += 1;
            one = waiting.pop_front();
        }
        let Some((key, layer, generation, group)) = one else {
            looked_at = 0;
            return if waiting.is_empty() {
                Next::Idle
            } else {
                Next::At(std::time::Instant::now() + AGAIN)
            };
        };
        mcs_net::take_under_way();
        source.take_failed();
        let rgba = source.picture(&layer, u32::from(key.z), key.x, key.y);
        let failed = source.take_failed() && rgba.is_none();
        if mcs_net::take_under_way() {
            waiting.push_back((key, layer, generation, group));
            return Next::Again;
        }
        shared.queue.lock().unwrap_or_else(PoisonError::into_inner).finished(group);
        if tx.send(LoadedTile { generation, key, rgba, failed }).is_err() {
            return Next::Stop;
        } else {
            on_loaded();
        }
        Next::Again
    }
}

#[cfg_attr(target_arch = "wasm32", expect(dead_code))]
fn work(shared: &Shared, source: &dyn TileSource, tx: &Sender<LoadedTile>, on_loaded: &(dyn Fn() + Send + Sync)) {
    loop {
        let (key, layer, generation, group) = {
            let mut q = shared.queue.lock().unwrap_or_else(PoisonError::into_inner);
            loop {
                if q.closed {
                    return;
                }
                if let Some(next) = q.next(source) {
                    break next;
                }
                q = shared.work.wait(q).unwrap_or_else(PoisonError::into_inner);
            }
        };
        source.take_failed();
        // A broken tile must not take a worker down.
        let rgba = catch_unwind(AssertUnwindSafe(|| source.picture(&layer, u32::from(key.z), key.x, key.y))).unwrap_or(None);
        let failed = source.take_failed() && rgba.is_none();
        if group.is_some() {
            shared.queue.lock().unwrap_or_else(PoisonError::into_inner).finished(group);
            // Workers waiting while only that group's tiles were wanted.
            shared.work.notify_all();
        }
        if tx.send(LoadedTile { generation, key, rgba, failed }).is_err() {
            return;
        }
        on_loaded();
    }
}

fn decode(bytes: &[u8]) -> Option<Vec<u8>> {
    rgba(image::load_from_memory(bytes).ok()?)
}

fn rgba(img: image::DynamicImage) -> Option<Vec<u8>> {
    let img = if img.width() == TILE && img.height() == TILE {
        img
    } else {
        img.resize_exact(TILE, TILE, image::imageops::FilterType::Triangle)
    };
    let opaque = !img.color().has_alpha();
    let mut rgba = img.into_rgba8().into_raw();
    if !opaque {
        for p in rgba.as_chunks_mut::<4>().0 {
            let a = u16::from(p[3]);
            for c in &mut p[..3] {
                *c = (u16::from(*c) * a / 255) as u8;
            }
        }
    }
    Some(rgba)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_what_is_wanted() {
        let loader = Loader::new(Arc::new(FakeTiles::new(Duration::ZERO)), 2, || {});
        let generation = loader.start_over();
        let layer = crate::heights::LAYERS[0].number();
        let key = TileKey { layer, z: 3, x: 1, y: 2 };
        loader.want(&mut vec![key]);
        let t = loader.done.recv_timeout(Duration::from_secs(20)).expect("a tile");
        assert_eq!((t.key, t.generation), (key, generation));
        assert_eq!(t.rgba.unwrap().len(), (TILE * TILE * 4) as usize);
    }

    #[test]
    fn a_limited_group_loads_only_so_many_at_once() {
        struct Limited;
        impl TileSource for Limited {
            fn load(&self, _: &str, _: u32, _: u32, _: u32) -> Option<Vec<u8>> {
                None
            }
            fn at_once(&self, layer: &str) -> Option<(&'static str, usize)> {
                layer.starts_with("Limited@").then_some(("Limited", 2))
            }
        }
        let layer = |name: &'static str| {
            MapLayer {
                name: name.into(),
                min_zoom: 0,
                max_zoom: 9,
                attribution: Cow::Borrowed(&[]),
            }
            .number()
        };
        let (limited, other) = (layer("Limited@1796442000"), layer("queue-test-other"));
        let key = |layer, x| TileKey { layer, z: 5, x, y: 1 };
        let mut q = Queue {
            // Most wanted last: three limited ones, then one of another layer.
            wanted: vec![key(other, 9), key(limited, 3), key(limited, 2), key(limited, 1)],
            ..Queue::default()
        };
        let mut next = || q.next(&Limited).map(|j| (j.0.x, j.3));
        assert_eq!(next(), Some((1, Some("Limited"))));
        assert_eq!(next(), Some((2, Some("Limited"))));
        assert_eq!(next(), Some((9, None)), "the group is full: the next layer's goes first");
        assert_eq!(next(), None);
        q.finished(Some("Limited"));
        assert_eq!(q.next(&Limited).map(|j| j.0.x), Some(3), "it waited in its place");
    }
}
