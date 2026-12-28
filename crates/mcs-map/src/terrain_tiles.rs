//! Terrain elevation from the AWS Open Data "Terrain Tiles" (Mapzen's Terrarium PNGs): the other
//! terrain source next to SRTM ([`crate::srtm`]), chosen on SETTINGS > General
//! ([`crate::terrain_source`]).
//!
//! The tiles are 256 px Web Mercator PNGs, elevation in m = R·256 + G + B/256 − 32768 (Terrarium,
//! tilezen/joerd docs/formats.md), sea floor included. They mix SRTM with other national
//! elevation models (USGS 3DEP in the US: bare ground, ~10 m). Point lookups read level
//! [`LOOKUP_LEVEL`] (~38 m pixels at the equator); the Terrain overlay reads
//! the level it draws, pixel for pixel.
//!
//! Tiles are downloaded only when a lookup asks for it (`fetch`), a few at a time, and kept in the
//! data folder (`<data>\terrarium\<z>\<x>\<y>.png`, [`dir_in`]) so they work offline later. Never
//! bundled. After a network failure the gate's back-off pauses downloads; offline
//! ([`TerrainTiles::set_online`]) none start.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::{Duration, Instant};

use crate::srtm::Terrain;

const URL: &str = "https://elevation-tiles-prod.s3.amazonaws.com/terrarium";
/// Tile level point lookups read.
pub const LOOKUP_LEVEL: u32 = 12;
/// The deepest level the service has.
pub const MAX_LEVEL: u32 = 15;
pub const TILE_PX: usize = 256;
/// Below this it is sea, not land (the lowest land, the Dead Sea shore, is about −430 m):
/// answered as SRTM answers the ocean (sea level).
pub const SEA_BELOW: f32 = -500.0;
/// Decoded tiles kept in memory (256 KB each).
const KEEP: usize = 128;
/// Downloads at once.
#[cfg_attr(target_arch = "wasm32", expect(dead_code))]
const WORKERS: usize = 4;
/// A tile the server answered with an error (not a missing file), or one that came back as no
/// Terrarium PNG or could not be saved, is not asked for again this long.
const RETRY_AFTER: Duration = Duration::from_secs(60);
/// A Terrarium PNG is ~100 KB; anything this big is not one.
const MAX_BYTES: u64 = 4 << 20;

/// A tile: level, column, row.
pub type TileKey = (u32, u32, u32);

/// A tile's heights, m AMSL, [`TILE_PX`]² rows north → south (sea floor as negative heights).
pub struct Heights {
    data: Vec<f32>,
}

impl Heights {
    /// The height of pixel (`row`, `col`), past the edge the edge's; None never in a whole tile.
    pub fn at(&self, row: usize, col: usize) -> Option<f32> {
        self.data.get(row.min(TILE_PX - 1) * TILE_PX + col.min(TILE_PX - 1)).copied()
    }
}

/// What asking for a tile found.
#[derive(Clone)]
pub enum TileAnswer {
    Ready(Arc<Heights>),
    /// Being downloaded (or waits its turn): ask again shortly.
    Downloading,
    /// Not in the folder and not fetched (not asked to, the server has none, or a bad file).
    Missing,
    /// Not in the folder, and downloads are off or the network just failed.
    Offline,
}

pub struct TerrainTiles {
    inner: Mutex<Inner>,
    fetch: Arc<Fetcher>,
}

struct Inner {
    dir: PathBuf,
    cache: HashMap<TileKey, (Arc<Heights>, u64)>,
    tick: u64,
    /// Files in the folder that are not Terrarium PNGs.
    bad: HashSet<TileKey>,
}

#[cfg_attr(target_arch = "wasm32", expect(dead_code))] // no threads to wake
struct Fetcher {
    state: Mutex<FetchState>,
    wake: Condvar,
    base: String,
    /// Goes up each time a download finishes (the overlay draws its tiles again).
    arrived: AtomicU64,
}

#[cfg_attr(target_arch = "wasm32", expect(dead_code))]
struct FetchState {
    dir: PathBuf,
    queue: VecDeque<TileKey>,
    /// Being downloaded now.
    active: HashSet<TileKey>,
    /// The server has no such tile (404): not asked for again this session.
    absent: HashSet<TileKey>,
    /// The server answered with an error, or the tile could not be used or saved: not asked for
    /// again until then (or until the folder changes).
    failed: HashMap<TileKey, Instant>,
    enabled: bool,
    workers: usize,
    /// Goes up when the folder or the server's address changes: what a download started before
    /// found no longer counts.
    generation: u64,
}

impl TerrainTiles {
    pub fn new(dir: PathBuf) -> Self {
        Self::with_server(dir, URL)
    }

    fn with_server(dir: PathBuf, base: &str) -> Self {
        Self {
            inner: Mutex::new(Inner {
                dir: dir.clone(),
                cache: HashMap::new(),
                tick: 0,
                bad: HashSet::new(),
            }),
            fetch: Arc::new(Fetcher {
                state: Mutex::new(FetchState {
                    dir,
                    queue: VecDeque::new(),
                    active: HashSet::new(),
                    absent: HashSet::new(),
                    failed: HashMap::new(),
                    enabled: true,
                    workers: 0,
                    generation: 0,
                }),
                wake: Condvar::new(),
                base: base.trim_end_matches('/').to_string(),
                arrived: AtomicU64::new(0),
            }),
        }
    }

    /// In the default data folder ([`crate::tiles::default_data_dir`]): `<data>\terrarium`.
    pub fn at_default_dir() -> Self {
        Self::new(dir_in(&crate::tiles::default_data_dir()))
    }

    pub fn dir(&self) -> PathBuf {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner).dir.clone()
    }

    /// Read tiles from `dir` from now on (tiles loaded from the old one are dropped, downloads
    /// still waiting for it are canceled, and tiles that could not be saved there may be tried
    /// again at once).
    pub fn set_dir(&self, dir: PathBuf) {
        let mut inner = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        if inner.dir != dir {
            inner.dir = dir.clone();
            inner.cache.clear();
            inner.bad.clear();
            let mut f = self.fetch.state.lock().unwrap_or_else(PoisonError::into_inner);
            f.dir = dir;
            f.queue.clear();
            f.failed.clear();
            f.generation += 1;
        }
    }

    /// Allow downloading missing tiles (MCS is online). Turning it on also ends the pause after
    /// a network failure.
    pub fn set_online(&self, enabled: bool) {
        let mut f = self.fetch.state.lock().unwrap_or_else(PoisonError::into_inner);
        f.enabled = enabled;
        if enabled {
            mcs_net::clear_no_connection(&[mcs_net::Service::TerrainTiles]);
            f.failed.clear();
        } else {
            f.queue.clear();
        }
    }

    /// Ask the server again for tiles it didn't have or wouldn't give (its address changed: a
    /// mirror was set or removed).
    pub fn forget_misses(&self) {
        let mut f = self.fetch.state.lock().unwrap_or_else(PoisonError::into_inner);
        f.absent.clear();
        f.failed.clear();
        f.generation += 1;
    }

    /// Drop the downloads waiting their turn (the terrain setting changed: the use that asked
    /// for one may no longer allow Terrain Tiles; a use that still does asks again).
    pub fn cancel_waiting(&self) {
        self.fetch.state.lock().unwrap_or_else(PoisonError::into_inner).queue.clear();
    }

    /// Tests: tile `key` reads as being downloaded, with no network.
    #[cfg(test)]
    pub(crate) fn pretend_downloading(&self, key: TileKey) {
        self.fetch.state.lock().unwrap_or_else(PoisonError::into_inner).active.insert(key);
    }

    /// Tests: tile `key` waits its turn to be downloaded (no worker takes it).
    #[cfg(test)]
    pub(crate) fn pretend_waiting(&self, key: TileKey) {
        self.fetch.state.lock().unwrap_or_else(PoisonError::into_inner).queue.push_back(key);
    }

    /// Tests: downloads waiting their turn.
    #[cfg(test)]
    pub(crate) fn waiting(&self) -> usize {
        self.fetch.state.lock().unwrap_or_else(PoisonError::into_inner).queue.len()
    }

    /// Goes up each time a downloaded tile has arrived.
    pub fn arrived(&self) -> u64 {
        self.fetch.arrived.load(Ordering::Relaxed)
    }

    /// Ground elevation at a point from level [`LOOKUP_LEVEL`] ([`TerrainTiles::lookup_at`]).
    pub fn lookup(&self, lat: f64, lon: f64, fetch: bool) -> Terrain {
        self.lookup_at(LOOKUP_LEVEL, lat, lon, fetch)
    }

    /// Ground elevation at a point from the tile of level `z` under it, bilinearly between the
    /// pixels around it (within that tile). Below [`SEA_BELOW`]: [`Terrain::Ocean`]. A tile not
    /// in the folder is downloaded when `fetch`; never waits for the network.
    pub fn lookup_at(&self, z: u32, lat: f64, lon: f64, fetch: bool) -> Terrain {
        let Some(p) = pixel_of(z.min(MAX_LEVEL), lat, lon) else {
            return Terrain::Missing;
        };
        match self.tile(p.key, fetch) {
            TileAnswer::Ready(h) => {
                // Pixel centers are at +0.5.
                let (fx, fy) = ((p.x - 0.5).max(0.0), (p.y - 0.5).max(0.0));
                let (c0, r0) = (fx.floor() as usize, fy.floor() as usize);
                let (dc, dr) = (fx - c0 as f64, fy - r0 as f64);
                let v = |r: usize, c: usize| h.at(r, c).map(f64::from);
                let around = (v(r0, c0), v(r0, c0 + 1), v(r0 + 1, c0), v(r0 + 1, c0 + 1));
                let (Some(nw), Some(ne), Some(sw), Some(se)) = around else {
                    return Terrain::Missing;
                };
                let top = nw * (1.0 - dc) + ne * dc;
                let bottom = sw * (1.0 - dc) + se * dc;
                let height = top * (1.0 - dr) + bottom * dr;
                if height < f64::from(SEA_BELOW) {
                    Terrain::Ocean
                } else {
                    Terrain::Height(height)
                }
            }
            TileAnswer::Downloading => Terrain::Downloading,
            TileAnswer::Missing => Terrain::Missing,
            TileAnswer::Offline => Terrain::Offline,
        }
    }

    /// Tile `key` from memory or the folder; one not there is downloaded when `fetch`.
    pub fn tile(&self, key: TileKey, fetch: bool) -> TileAnswer {
        let (z, x, y) = key;
        if z > MAX_LEVEL || x >= 1 << z || y >= 1 << z {
            return TileAnswer::Missing;
        }
        let dir = {
            let mut inner = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
            inner.tick += 1;
            let tick = inner.tick;
            if let Some((h, used)) = inner.cache.get_mut(&key) {
                *used = tick;
                return TileAnswer::Ready(h.clone());
            }
            if inner.bad.contains(&key) {
                return TileAnswer::Missing;
            }
            inner.dir.clone()
        };
        // Read outside the lock: other lookups go on meanwhile.
        if let Ok(bytes) = std::fs::read(tile_path(&dir, key)) {
            let mut inner = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
            if inner.dir != dir {
                return TileAnswer::Missing; // the folder changed meanwhile
            }
            let Some(h) = decode(&bytes) else {
                inner.bad.insert(key);
                return TileAnswer::Missing;
            };
            let h = Arc::new(h);
            inner.tick += 1;
            let tick = inner.tick;
            inner.cache.insert(key, (h.clone(), tick));
            if inner.cache.len() > KEEP
                && let Some(oldest) = inner.cache.iter().min_by_key(|(_, (_, used))| *used).map(|(k, _)| *k)
            {
                inner.cache.remove(&oldest);
            }
            return TileAnswer::Ready(h);
        }
        let f = self.fetch.state.lock().unwrap_or_else(PoisonError::into_inner);
        if f.queue.contains(&key) || f.active.contains(&key) {
            return TileAnswer::Downloading;
        }
        if !fetch || f.absent.contains(&key) {
            return TileAnswer::Missing;
        }
        if f.failed.get(&key).is_some_and(|t| t.elapsed() < RETRY_AFTER) {
            return TileAnswer::Missing;
        }
        // Offline, paused after a network failure, or the server refused requests: the gate.
        if !f.enabled || mcs_net::check(mcs_net::Service::TerrainTiles, &self.fetch.url(key)).is_err() {
            return TileAnswer::Offline;
        }
        self.download(f, key, &dir)
    }

    /// In a page the asking call does it all: a later one gets the answer.
    #[cfg(target_arch = "wasm32")]
    fn download(&self, mut f: std::sync::MutexGuard<'_, FetchState>, key: TileKey, dir: &Path) -> TileAnswer {
        f.active.insert(key);
        let generation = f.generation;
        drop(f);
        if self.fetch.one(key, dir, generation) {
            self.tile(key, false)
        } else {
            TileAnswer::Downloading
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn download(&self, mut f: std::sync::MutexGuard<'_, FetchState>, key: TileKey, _: &Path) -> TileAnswer {
        f.queue.push_back(key);
        if f.workers < WORKERS {
            let fetcher = self.fetch.clone();
            if std::thread::Builder::new()
                .name("terrain-tiles-download".into())
                .spawn(move || fetcher.run())
                .is_ok()
            {
                f.workers += 1;
            } else if f.workers == 0 {
                f.queue.clear();
                return TileAnswer::Offline;
            }
        }
        self.fetch.wake.notify_one();
        TileAnswer::Downloading
    }
}

impl Fetcher {
    fn url(&self, (z, x, y): TileKey) -> String {
        format!("{}/{z}/{x}/{y}.png", self.base)
    }

    /// A download thread: the newest request first (the view the user looks at now).
    #[cfg_attr(target_arch = "wasm32", expect(dead_code))]
    fn run(&self) {
        loop {
            let (key, dir, generation) = {
                let mut f = self.state.lock().unwrap_or_else(PoisonError::into_inner);
                let key = loop {
                    if let Some(key) = f.queue.pop_back() {
                        break key;
                    }
                    f = self.wake.wait(f).unwrap_or_else(PoisonError::into_inner);
                };
                f.active.insert(key);
                (key, f.dir.clone(), f.generation)
            };
            self.one(key, &dir, generation);
        }
    }

    /// One download. False: it is still under way (in a browser), to be asked for again.
    fn one(&self, key: TileKey, dir: &Path, generation: u64) -> bool {
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.download(key, dir, generation)))
            .unwrap_or_else(|_| Err(DownloadError::Local("panic while downloading".into())));
        let mut f = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        f.active.remove(&key);
        // The folder or the server's address changed while downloading: what failed belongs to
        // the old one, and the queue now holds the new one's work.
        let stale = f.generation != generation;
        match result {
            Ok(()) => {}
            Err(DownloadError::Net(mcs_net::NetError::Refused(mcs_net::Refusal::UnderWay))) => return false,
            Err(_) if stale => {}
            // The server has no such tile.
            Err(DownloadError::Net(mcs_net::NetError::Status(404 | 403))) => {
                f.absent.insert(key);
            }
            // Everything else waiting would fail the same way: drop it; lookups ask again
            // once the gate's pause is over.
            Err(DownloadError::Net(e)) if e.is_network() || matches!(e, mcs_net::NetError::Refused(_)) => {
                log::warn!("terrain tiles: download failed, pausing downloads: {e}");
                f.queue.clear();
            }
            // A server error, or a tile that came back as no PNG or could not be saved (the
            // network worked, so the gate does not pause): not asked for again for a while.
            Err(e) => {
                log::warn!("terrain tile {}/{}/{}: {e}", key.0, key.1, key.2);
                f.failed.insert(key, Instant::now());
            }
        }
        drop(f);
        self.arrived.fetch_add(1, Ordering::Relaxed);
        true
    }

    /// Download tile `key` into `dir`. It is kept only if the folder and the server's address
    /// are still those of `generation` when it has arrived: a late answer from a mirror the user
    /// has replaced never becomes a tile in the folder.
    fn download(&self, key: TileKey, dir: &Path, generation: u64) -> Result<(), DownloadError> {
        let path = tile_path(dir, key);
        if path.is_file() {
            return Ok(()); // arrived meanwhile
        }
        let bytes = mcs_net::get(mcs_net::Service::TerrainTiles, self.url(key))
            .limit(MAX_BYTES)
            .bytes()
            .map_err(DownloadError::Net)?;
        if decode(&bytes).is_none() {
            return Err(DownloadError::Local("not a Terrarium PNG".into()));
        }
        let bad = |e: std::io::Error| DownloadError::Local(format!("{}: {e}", path.display()));
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder).map_err(bad)?;
        }
        // Through a .part file, so a lookup never reads half a file.
        let mut part = path.as_os_str().to_owned();
        part.push(".part");
        let part = PathBuf::from(part);
        std::fs::write(&part, &bytes).map_err(bad)?;
        // Checked and moved into place under the lock a folder or mirror change takes.
        let f = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        if f.generation != generation {
            drop(f);
            let _ = std::fs::remove_file(&part);
            return Err(DownloadError::Local("the folder or the server's address changed meanwhile".into()));
        }
        std::fs::rename(&part, &path).map_err(bad)
    }
}

/// Why a download failed: the request, or what MCS did with the answer.
enum DownloadError {
    Net(mcs_net::NetError),
    /// The server answered, but the tile is no Terrarium PNG or could not be saved.
    Local(String),
}

impl std::fmt::Display for DownloadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DownloadError::Net(e) => e.fmt(f),
            DownloadError::Local(e) => f.write_str(e),
        }
    }
}

/// Where a point falls in the tile grid of level `z`: the tile and the position in it (pixels
/// from its north-west corner).
pub struct TilePixel {
    pub key: TileKey,
    pub x: f64,
    pub y: f64,
}

/// The tile and pixel position of a point at level `z` (Web Mercator); `None` off the map.
pub fn pixel_of(z: u32, lat: f64, lon: f64) -> Option<TilePixel> {
    if !lat.is_finite() || !lon.is_finite() || lat.abs() > 85.0511 {
        return None;
    }
    let n = f64::from(1u32 << z);
    let lon = (lon + 180.0).rem_euclid(360.0) - 180.0;
    let fx = (lon + 180.0) / 360.0 * n;
    let r = lat.to_radians();
    let fy = (1.0 - (r.tan() + 1.0 / r.cos()).ln() / std::f64::consts::PI) / 2.0 * n;
    let (tx, ty) = ((fx.floor() as u32).min((1 << z) - 1), (fy.floor().max(0.0) as u32).min((1 << z) - 1));
    Some(TilePixel {
        key: (z, tx, ty),
        x: (fx - f64::from(tx)) * TILE_PX as f64,
        y: (fy - f64::from(ty)) * TILE_PX as f64,
    })
}

/// A Terrarium PNG's heights; `None` if it is not a 256 px 8-bit RGB(A) PNG.
fn decode(bytes: &[u8]) -> Option<Heights> {
    let mut reader = png::Decoder::new(std::io::Cursor::new(bytes)).read_info().ok()?;
    // Check the size before allocating: a small file can claim a huge image.
    let header = reader.info();
    if header.width as usize != TILE_PX || header.height as usize != TILE_PX {
        return None;
    }
    let mut buf = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    let channels = match (info.color_type, info.bit_depth) {
        (png::ColorType::Rgb, png::BitDepth::Eight) => 3,
        (png::ColorType::Rgba, png::BitDepth::Eight) => 4,
        _ => return None,
    };
    if info.width as usize != TILE_PX || info.height as usize != TILE_PX {
        return None;
    }
    let mut data = Vec::with_capacity(TILE_PX * TILE_PX);
    for row in buf.chunks(info.line_size).take(TILE_PX) {
        for p in row.chunks_exact(channels).take(TILE_PX) {
            if let [r, g, b, ..] = *p {
                data.push(f32::from(r) * 256.0 + f32::from(g) + f32::from(b) / 256.0 - 32768.0);
            }
        }
    }
    (data.len() == TILE_PX * TILE_PX).then_some(Heights { data })
}

fn tile_path(dir: &Path, (z, x, y): TileKey) -> PathBuf {
    dir.join(z.to_string()).join(x.to_string()).join(format!("{y}.png"))
}

/// The Terrain Tiles folder inside a data folder: `<data>\terrarium`.
pub fn dir_in(data_dir: &Path) -> PathBuf {
    data_dir.join("terrarium")
}

/// Number of tiles (`<z>\<x>\<y>.png`) in `dir`; `None` if the folder doesn't exist.
pub fn count_tiles(dir: &Path) -> Option<usize> {
    let levels = std::fs::read_dir(dir).ok()?;
    let mut n = 0;
    for z in levels.flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_dir())) {
        for x in std::fs::read_dir(z.path()).into_iter().flatten().flatten() {
            n += std::fs::read_dir(x.path())
                .into_iter()
                .flatten()
                .flatten()
                .filter(|e| e.path().extension().is_some_and(|x| x.eq_ignore_ascii_case("png")))
                .count();
        }
    }
    Some(n)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::io::{Read, Write};

    /// A Terrarium PNG whose every pixel is `h` m, as the service sends (RGB, 8 bits).
    pub(crate) fn flat_png(h: f64) -> Vec<u8> {
        let v = h + 32768.0;
        let px = [(v / 256.0).floor() as u8, (v.floor() as u32 % 256) as u8, ((v - v.floor()) * 256.0) as u8];
        let mut out = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut out, TILE_PX as u32, TILE_PX as u32);
            enc.set_color(png::ColorType::Rgb);
            enc.set_depth(png::BitDepth::Eight);
            let mut w = enc.write_header().unwrap();
            let data: Vec<u8> = (0..TILE_PX * TILE_PX).flat_map(|_| px).collect();
            w.write_image_data(&data).unwrap();
        }
        out
    }

    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("mcs-terrarium-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn its_server_is_its_service() {
        assert!(mcs_net::Service::TerrainTiles.allows(&format!("{URL}/12/655/1583.png")));
    }

    #[test]
    fn finds_the_tile_and_pixel() {
        // Level 0: the whole world; (0, 0) is its middle.
        let p = pixel_of(0, 0.0, 0.0).unwrap();
        assert_eq!(p.key, (0, 0, 0));
        assert!((p.x - 128.0).abs() < 1e-9 && (p.y - 128.0).abs() < 1e-9);
        // Seattle at level 12: tile 656 / 1430 (the slippy-map formula).
        assert_eq!(pixel_of(12, 47.6, -122.3).unwrap().key, (12, 656, 1430));
        assert!(pixel_of(12, 89.0, 0.0).is_none());
    }

    #[test]
    fn reads_terrarium_tiles_from_the_folder() {
        let dir = scratch("read");
        let t = TerrainTiles::new(dir.clone());
        t.set_online(false);
        let key = pixel_of(LOOKUP_LEVEL, 47.6, -122.3).unwrap().key;
        assert_eq!(t.lookup(47.6, -122.3, true), Terrain::Offline);
        std::fs::create_dir_all(tile_path(&dir, key).parent().unwrap()).unwrap();
        std::fs::write(tile_path(&dir, key), flat_png(123.5)).unwrap();
        assert_eq!(t.lookup(47.6, -122.3, false), Terrain::Height(123.5));
        assert_eq!(count_tiles(&dir), Some(1));
        // Deep sea floor is sea level's business.
        let sea = pixel_of(LOOKUP_LEVEL, 30.5, -40.5).unwrap().key;
        std::fs::create_dir_all(tile_path(&dir, sea).parent().unwrap()).unwrap();
        std::fs::write(tile_path(&dir, sea), flat_png(-4200.0)).unwrap();
        assert_eq!(t.lookup(30.5, -40.5, false), Terrain::Ocean);
        // Not a PNG: missing, not a crash.
        let junk = pixel_of(LOOKUP_LEVEL, 10.5, 10.5).unwrap().key;
        std::fs::create_dir_all(tile_path(&dir, junk).parent().unwrap()).unwrap();
        std::fs::write(tile_path(&dir, junk), b"not a png").unwrap();
        assert_eq!(t.lookup(10.5, 10.5, false), Terrain::Missing);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A tiny HTTP server on 127.0.0.1: `/terrarium/z/x/y.png` for the tiles given, 404 otherwise.
    fn serve(tiles: HashMap<TileKey, Vec<u8>>) -> (String, Arc<Mutex<Vec<String>>>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}/terrarium", listener.local_addr().unwrap());
        let log = Arc::new(Mutex::new(Vec::new()));
        let log2 = log.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                let mut req = Vec::new();
                let mut buf = [0u8; 1024];
                while !req.windows(4).any(|w| w == b"\r\n\r\n") {
                    match stream.read(&mut buf) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => req.extend_from_slice(&buf[..n]),
                    }
                }
                let req = String::from_utf8_lossy(&req);
                let path = req.split_whitespace().nth(1).unwrap_or("").to_string();
                log2.lock().unwrap().push(path.clone());
                let key: Option<TileKey> = path.strip_prefix("/terrarium/").and_then(|p| {
                    let mut it = p.trim_end_matches(".png").split('/').map(|s| s.parse::<u32>().ok());
                    Some((it.next()??, it.next()??, it.next()??))
                });
                let (status, body) = match key.and_then(|k| tiles.get(&k)) {
                    Some(b) => ("200 OK", b.clone()),
                    None => ("404 Not Found", b"not found".to_vec()),
                };
                let head = format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                let _ = stream.write_all(head.as_bytes());
                let _ = stream.write_all(&body);
            }
        });
        (base, log)
    }

    fn wait_for(t: &TerrainTiles, lat: f64, lon: f64) -> Terrain {
        let t0 = Instant::now();
        loop {
            let r = t.lookup(lat, lon, true);
            if r != Terrain::Downloading || t0.elapsed() > Duration::from_secs(20) {
                return r;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn downloads_missing_tiles_into_the_folder() {
        let here = pixel_of(LOOKUP_LEVEL, 47.6, -122.3).unwrap().key;
        let (base, log) = serve(HashMap::from([(here, flat_png(56.25))]));
        let dir = scratch("dl");
        let t = TerrainTiles::with_server(dir.clone(), &base);
        // Only lookups that ask for it download anything.
        assert_eq!(t.lookup(47.6, -122.3, false), Terrain::Missing);
        assert!(log.lock().unwrap().is_empty());
        let before = t.arrived();
        assert_eq!(wait_for(&t, 47.6, -122.3), Terrain::Height(56.25));
        assert!(t.arrived() > before);
        assert!(tile_path(&dir, here).is_file());
        // A tile the server doesn't have: missing, and not asked for again.
        assert_eq!(wait_for(&t, 10.5, 10.5), Terrain::Missing);
        let asked = log.lock().unwrap().len();
        assert_eq!(t.lookup(10.5, 10.5, true), Terrain::Missing);
        assert_eq!(log.lock().unwrap().len(), asked);
        // Until the server's address changes (a mirror).
        t.forget_misses();
        assert_eq!(wait_for(&t, 10.5, 10.5), Terrain::Missing);
        assert_eq!(log.lock().unwrap().len(), asked + 1);
        // No .part left behind.
        assert_eq!(count_tiles(&dir), Some(1));
        // Downloads off: missing tiles say so instead of queueing.
        t.set_online(false);
        assert_eq!(t.lookup(-33.9, 151.2, true), Terrain::Offline);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A server on 127.0.0.1 that answers every tile with `status` and `body`, each answer held
    /// until the test lets it go (`go`); `asked` counts the requests.
    fn held_server(status: &'static str, body: Vec<u8>) -> (String, std::sync::mpsc::Sender<()>, Arc<std::sync::atomic::AtomicUsize>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}/terrarium", listener.local_addr().unwrap());
        let (go, wait) = std::sync::mpsc::channel::<()>();
        let asked = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let asked2 = asked.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                let mut buf = [0u8; 1024];
                let _ = stream.read(&mut buf);
                asked2.fetch_add(1, Ordering::SeqCst);
                if wait.recv().is_err() {
                    return;
                }
                let head = format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                let _ = stream.write_all(head.as_bytes());
                let _ = stream.write_all(&body);
            }
        });
        (base, go, asked)
    }

    /// Waits until `asked` reaches `n` (a request has reached the server).
    fn until_asked(asked: &std::sync::atomic::AtomicUsize, n: usize) {
        let t0 = Instant::now();
        while asked.load(Ordering::SeqCst) < n && t0.elapsed() < Duration::from_secs(10) {
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// Waits until the download of the tile under a point has ended.
    fn until_done(t: &TerrainTiles, lat: f64, lon: f64) {
        let t0 = Instant::now();
        while t.lookup(lat, lon, false) == Terrain::Downloading && t0.elapsed() < Duration::from_secs(10) {
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn a_miss_from_before_a_mirror_change_does_not_count() {
        let (base, go, asked) = held_server("404 Not Found", Vec::new());
        let dir = scratch("mirror");
        let t = TerrainTiles::with_server(dir.clone(), &base);
        assert_eq!(t.lookup(47.6, -122.3, true), Terrain::Downloading);
        until_asked(&asked, 1);
        // The mirror changes while the old address is still answering.
        t.forget_misses();
        go.send(()).unwrap();
        until_done(&t, 47.6, -122.3);
        // Its 404 is not remembered: the tile is asked for again.
        assert_eq!(t.lookup(47.6, -122.3, true), Terrain::Downloading);
        go.send(()).unwrap();
        assert_eq!(wait_for(&t, 47.6, -122.3), Terrain::Missing);
        assert_eq!(asked.load(Ordering::SeqCst), 2);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_tile_from_before_a_mirror_change_is_not_kept() {
        let (base, go, asked) = held_server("200 OK", flat_png(56.25));
        let dir = scratch("mirror-late");
        let t = TerrainTiles::with_server(dir.clone(), &base);
        let here = pixel_of(LOOKUP_LEVEL, 47.6, -122.3).unwrap().key;
        assert_eq!(t.lookup(47.6, -122.3, true), Terrain::Downloading);
        until_asked(&asked, 1);
        // The mirror changes while the old address is still answering: its tile is dropped.
        t.forget_misses();
        go.send(()).unwrap();
        until_done(&t, 47.6, -122.3);
        assert!(!tile_path(&dir, here).is_file());
        let part = tile_path(&dir, here).with_extension("png.part");
        assert!(!part.exists(), "no .part left behind either");
        // Asked for again, from the new address, and kept.
        assert_eq!(t.lookup(47.6, -122.3, true), Terrain::Downloading);
        go.send(()).unwrap();
        assert_eq!(wait_for(&t, 47.6, -122.3), Terrain::Height(56.25));
        assert!(tile_path(&dir, here).is_file());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_tile_that_is_no_png_is_not_asked_for_again_at_once() {
        let here = pixel_of(LOOKUP_LEVEL, 47.6, -122.3).unwrap().key;
        let (base, log) = serve(HashMap::from([(here, b"not a png".to_vec())]));
        let dir = scratch("junk");
        let t = TerrainTiles::with_server(dir.clone(), &base);
        assert_eq!(wait_for(&t, 47.6, -122.3), Terrain::Missing);
        let asked = log.lock().unwrap().len();
        assert_eq!(asked, 1);
        assert_eq!(t.lookup(47.6, -122.3, true), Terrain::Missing);
        assert_eq!(log.lock().unwrap().len(), asked);
        assert_eq!(count_tiles(&dir), None);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_png_claiming_a_huge_image_is_refused_before_decoding() {
        let mut out = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut out, 16_000, 16_000);
            enc.set_color(png::ColorType::Rgb);
            enc.set_depth(png::BitDepth::Eight);
            // Only the header: the rest of the file never comes.
            drop(enc.write_header().unwrap());
        }
        assert!(decode(&out).is_none());
        assert!(decode(&flat_png(10.0)).is_some());
    }

    #[test]
    fn switching_folder_drops_old_tiles() {
        let base = scratch("switch");
        let (a, b) = (base.join("a"), base.join("b"));
        let key = pixel_of(LOOKUP_LEVEL, 41.86, -87.61).unwrap().key;
        for (d, h) in [(&a, 100.0), (&b, 250.0)] {
            std::fs::create_dir_all(tile_path(d, key).parent().unwrap()).unwrap();
            std::fs::write(tile_path(d, key), flat_png(h)).unwrap();
        }
        let t = TerrainTiles::new(a.clone());
        t.set_online(false);
        assert_eq!(t.lookup(41.86, -87.61, false), Terrain::Height(100.0));
        t.set_dir(b.clone());
        assert_eq!(t.lookup(41.86, -87.61, false), Terrain::Height(250.0));
        assert_eq!(t.dir(), b);
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn a_tile_not_saved_in_one_folder_is_downloaded_into_the_next() {
        let here = pixel_of(LOOKUP_LEVEL, 47.6, -122.3).unwrap().key;
        let (base_url, log) = serve(HashMap::from([(here, flat_png(56.25))]));
        let base = scratch("unsaved");
        std::fs::create_dir_all(&base).unwrap();
        // A folder that can't be made: its parent is a file.
        std::fs::write(base.join("file"), b"").unwrap();
        let (a, b) = (base.join("file").join("terrarium"), base.join("b"));
        let t = TerrainTiles::with_server(a, &base_url);
        assert_eq!(wait_for(&t, 47.6, -122.3), Terrain::Missing);
        // Not asked for again at once while that folder stays.
        let asked = log.lock().unwrap().len();
        assert_eq!(t.lookup(47.6, -122.3, true), Terrain::Missing);
        assert_eq!(log.lock().unwrap().len(), asked);
        // Another folder: downloaded and saved there.
        t.set_dir(b.clone());
        assert_eq!(wait_for(&t, 47.6, -122.3), Terrain::Height(56.25));
        assert!(tile_path(&b, here).is_file());
        let _ = std::fs::remove_dir_all(base);
    }

    /// The real service: `cargo test -p mcs-map --lib terrain_tiles -- --ignored` (internet).
    #[test]
    #[ignore]
    fn downloads_from_aws() {
        let dir = scratch("live");
        let t = TerrainTiles::new(dir.clone());
        // Meigs Field, Chicago: about 177 m AMSL.
        match wait_for(&t, 41.8586, -87.6081) {
            Terrain::Height(h) => assert!((150.0..200.0).contains(&h), "{h}"),
            other => panic!("{other:?}"),
        }
        let _ = std::fs::remove_dir_all(dir);
    }
}
