//! Loading map tiles off the UI thread: read (or downloaded, by `mcs-map`), decoded, handed over
//! as RGBA. Each frame replaces the list of wanted tiles, so what was panned past is never loaded.

use std::collections::HashSet;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex, PoisonError, RwLock};
use std::time::Duration;

use mcs_map::tiles::TileStore;

pub const TILE: u32 = 256;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TileKey {
    /// Its layer's number ([`MapLayer::number`]).
    pub layer: u16,
    pub z: u8,
    pub x: u32,
    pub y: u32,
}

/// One tile layer of a map type.
#[derive(Debug, Clone, Copy)]
pub struct MapLayer {
    /// Its name in `mcs_map::tiles::LAYERS`.
    pub name: &'static str,
    pub max_zoom: u8,
    pub attribution: &'static str,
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
            all.extend(crate::heights::LAYERS);
        }
        of(&all).unwrap_or_else(|| {
            all.push(*self);
            (all.len() - 1) as u16
        })
    }

    fn numbered(n: u16) -> Option<Self> {
        NUMBERED.read().unwrap_or_else(PoisonError::into_inner).get(usize::from(n)).copied()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MapType {
    Satellite,
    Street,
    Topo,
}

impl MapType {
    pub const ALL: [MapType; 3] = [Self::Satellite, Self::Street, Self::Topo];

    pub fn name(self) -> &'static str {
        match self {
            Self::Satellite => "Satellite",
            Self::Street => "Street",
            Self::Topo => "Topo",
        }
    }

    /// As settings name it (the app's, src/panels/map/mapTypes.ts).
    pub fn id(self) -> &'static str {
        match self {
            Self::Satellite => "open-sat",
            Self::Street => "osm",
            Self::Topo => "usgs-topo",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|t| t.id() == id)
    }

    /// Bottom first. Attributions as in src/panels/map/mapTypes.ts.
    pub fn layers(self) -> &'static [MapLayer] {
        const EOX: MapLayer = MapLayer {
            name: "EoxS2Cloudless",
            max_zoom: 15,
            attribution: "EOxCloudless https://cloudless.eox.at by EOX IT Services GmbH (Contains modified Copernicus Sentinel data 2016), CC BY 4.0",
        };
        const USGS: MapLayer = MapLayer {
            name: "UsgsImagery",
            max_zoom: 16,
            attribution: "USDA, USGS The National Map: Orthoimagery",
        };
        const OSM: MapLayer = MapLayer {
            name: "OpenStreetMap",
            max_zoom: 19,
            attribution: "© OpenStreetMap contributors",
        };
        const TOPO: MapLayer = MapLayer {
            name: "UsgsTopo",
            max_zoom: 16,
            attribution: "USGS The National Map",
        };
        match self {
            Self::Satellite => &[EOX, USGS],
            Self::Street => &[OSM],
            Self::Topo => &[TOPO],
        }
    }
}

/// Where tiles come from: an encoded image, or None when there is none.
pub trait TileSource: Send + Sync + 'static {
    fn load(&self, layer: &str, z: u32, x: u32, y: u32) -> Option<Vec<u8>>;
}

impl TileSource for TileStore {
    fn load(&self, layer: &str, z: u32, x: u32, y: u32) -> Option<Vec<u8>> {
        self.get(layer, z, x, y).map(|t| t.bytes)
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
                image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 85)
                    .encode_image(&img)
                    .expect("encoding to memory");
                out
            })
            .collect();
        Self { jpegs, delay }
    }
}

impl TileSource for FakeTiles {
    fn load(&self, _layer: &str, z: u32, x: u32, y: u32) -> Option<Vec<u8>> {
        std::thread::sleep(self.delay);
        Some(self.jpegs[((x * 7 + y * 13 + z * 3) as usize) % self.jpegs.len()].clone())
    }
}

/// A finished tile: its pixels (premultiplied RGBA), or None when there is no such tile.
pub struct LoadedTile {
    pub generation: u64,
    pub key: TileKey,
    pub rgba: Option<Vec<u8>>,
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
}

struct Shared {
    queue: Mutex<Queue>,
    work: Condvar,
}

pub struct Loader {
    shared: Arc<Shared>,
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
        for i in 0..workers {
            let (shared, source, tx, on_loaded) = (shared.clone(), source.clone(), tx.clone(), on_loaded.clone());
            let spawned = std::thread::Builder::new()
                .name(format!("tile-{i}"))
                .spawn(move || work(&shared, &*source, &tx, &*on_loaded));
            if let Err(e) = spawned {
                log::error!("tile worker {i} could not start: {e}");
            }
        }
        Self { shared, done }
    }

    pub fn start_over(&self) -> u64 {
        let mut q = self.shared.queue.lock().unwrap();
        q.generation += 1;
        q.wanted.clear();
        q.busy.clear();
        q.generation
    }

    /// The tiles missing now, most wanted last. Replaces the earlier list.
    pub fn want(&self, keys: &mut Vec<TileKey>) {
        let mut q = self.shared.queue.lock().unwrap();
        keys.retain(|k| !q.busy.contains(k));
        std::mem::swap(&mut q.wanted, keys);
        let n = q.wanted.len();
        drop(q);
        if n > 0 {
            self.shared.work.notify_all();
        }
    }

    /// The next finished tile, if any.
    pub fn take(&self) -> Option<LoadedTile> {
        let t = self.done.try_recv().ok()?;
        let mut q = self.shared.queue.lock().unwrap();
        if t.generation == q.generation {
            q.busy.remove(&t.key);
        }
        Some(t)
    }

    /// Tiles queued or being loaded.
    pub fn pending(&self) -> usize {
        let q = self.shared.queue.lock().unwrap();
        q.wanted.len() + q.busy.len()
    }
}

impl Drop for Loader {
    fn drop(&mut self) {
        self.shared.queue.lock().unwrap().closed = true;
        self.shared.work.notify_all();
    }
}

fn work(shared: &Shared, source: &dyn TileSource, tx: &Sender<LoadedTile>, on_loaded: &(dyn Fn() + Send + Sync)) {
    loop {
        let (key, layer, generation) = {
            let mut q = shared.queue.lock().unwrap();
            loop {
                if q.closed {
                    return;
                }
                if let Some(k) = q.wanted.pop() {
                    // Two maps can want the same one.
                    if !q.busy.insert(k) {
                        continue;
                    }
                    break (k, MapLayer::numbered(k.layer).map_or("", |l| l.name), q.generation);
                }
                q = shared.work.wait(q).unwrap();
            }
        };
        // A broken tile must not take a worker down.
        let rgba = catch_unwind(AssertUnwindSafe(|| source.load(layer, u32::from(key.z), key.x, key.y).and_then(|b| decode(&b)))).unwrap_or(None);
        if tx.send(LoadedTile { generation, key, rgba }).is_err() {
            return;
        }
        on_loaded();
    }
}

fn decode(bytes: &[u8]) -> Option<Vec<u8>> {
    let img = image::load_from_memory(bytes).ok()?;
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
    fn layers_are_mcs_maps_and_open() {
        for l in MapType::ALL.iter().flat_map(|t| t.layers()) {
            let known = mcs_map::tiles::layer(l.name).unwrap_or_else(|| panic!("{} is not a layer of mcs-map", l.name));
            assert!(!known.commercial && !l.attribution.is_empty());
        }
    }

    #[test]
    fn loads_what_is_wanted() {
        let loader = Loader::new(Arc::new(FakeTiles::new(Duration::ZERO)), 2, || {});
        let generation = loader.start_over();
        let layer = MapType::Street.layers()[0].number();
        let key = TileKey { layer, z: 3, x: 1, y: 2 };
        loader.want(&mut vec![key]);
        let t = loader.done.recv_timeout(Duration::from_secs(20)).expect("a tile");
        assert_eq!((t.key, t.generation), (key, generation));
        assert_eq!(t.rgba.unwrap().len(), (TILE * TILE * 4) as usize);
    }
}
