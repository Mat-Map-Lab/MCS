//! Terrain elevation from SRTM `.hgt` tiles: by default Mission Planner's cache
//! (`%ProgramData%\Mission Planner\srtm`, the same files MPDataFetcher packages), or a folder
//! the user picks on SETTINGS > General.
//!
//! Tiles are named after their south-west corner (`S36E149.hgt`), hold 1201×1201 (3")
//! or 3601×3601 (1") big-endian i16 samples in meters, rows north → south.
//!
//! Missing tiles are downloaded the way Mission Planner does it (same server, same files, so
//! both programs share the folder): only when a lookup asks for it ([`Srtm::lookup`] with
//! `fetch`; the maps ask only when zoomed in), one 1°×1° square at a time, at most one per
//! second, from terrain.ardupilot.org: SRTM1 (1") first, then SRTM3 (3"). The server's folder
//! listings are saved in the terrain folder (`SRTM1`, `SRTM3`, `North_America`…, one URL per
//! line, reused for 7 days, as Mission Planner writes them). A square on neither list is ocean
//! (remembered for the session). After a network failure downloads pause for 30 s, and the
//! network state (offline) turns them off ([`Srtm::set_online`]).

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::{Duration, SystemTime};

const VOID: i16 = -32768;
const SRTM1_URL: &str = "https://terrain.ardupilot.org/SRTM1/";
const SRTM3_URL: &str = "https://terrain.ardupilot.org/SRTM3/";
/// Saved server listings are reused this long (as Mission Planner).
const LISTING_MAX_AGE: Duration = Duration::from_secs(7 * 24 * 3600);

/// Memory the loaded squares may take unless the user picks another limit (SETTINGS > General;
/// a 1" square is 24.7 MB, so 8 of them).
pub const DEFAULT_CACHE_BYTES: usize = 200 << 20;

struct Tile {
    size: usize,
    data: Vec<i16>,
}

impl Tile {
    fn bytes(&self) -> usize {
        std::mem::size_of_val(self.data.as_slice())
    }
}

/// What a lookup found.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Terrain {
    /// Ground elevation, m AMSL.
    Height(f64),
    /// No land tile exists for this square (the server has none): sea level.
    Ocean,
    /// The square is being downloaded (or waits its turn): ask again shortly.
    Downloading,
    /// Not in the folder, and not fetched (not asked to, or a void in the data).
    Missing,
    /// Not in the folder, and downloads are off or the network just failed.
    Offline,
}

type Square = (i32, i32);

/// Terrain lookups from one folder of `.hgt` tiles; the folder can be changed at run time
/// (SETTINGS > General), which forgets every tile loaded from the old one.
pub struct Srtm {
    inner: Mutex<Inner>,
    fetch: Arc<Fetcher>,
}

struct Inner {
    dir: PathBuf,
    /// Loaded tiles. Missing files are not remembered (a lookup checks the folder again, so
    /// tiles copied in or downloaded later are found); unreadable ones are, in `bad`. Each with
    /// the `tick` it was last used at: over `limit` bytes the least recently used go.
    cache: HashMap<Square, (Arc<Tile>, u64)>,
    tick: u64,
    limit: usize,
    bad: HashSet<Square>,
}

impl Inner {
    /// Drop the least recently used squares until the rest fit the limit. The newest always
    /// stays, whatever its size, or every lookup would read its file again.
    fn trim(&mut self) {
        let mut bytes: usize = self.cache.values().map(|(t, _)| t.bytes()).sum();
        while bytes > self.limit && self.cache.len() > 1 {
            let Some(oldest) = self.cache.iter().min_by_key(|(_, (_, used))| *used).map(|(sq, _)| *sq) else {
                return;
            };
            if let Some((t, _)) = self.cache.remove(&oldest) {
                bytes -= t.bytes();
            }
        }
    }
}

struct Fetcher {
    state: Mutex<FetchState>,
    wake: Condvar,
    srtm1: String,
    srtm3: String,
    /// Pause after each download (Mission Planner: never more than one a second).
    gap: Duration,
}

struct FetchState {
    dir: PathBuf,
    queue: VecDeque<Square>,
    ocean: HashSet<Square>,
    enabled: bool,
    worker: bool,
    /// Squares finished since the queue was last empty: (downloaded, ocean), for one summary
    /// line per batch instead of one per square.
    batch: (u32, u32),
}

pub fn tile_name(lat_floor: i32, lon_floor: i32) -> String {
    format!(
        "{}{:02}{}{:03}",
        if lat_floor >= 0 { 'N' } else { 'S' },
        lat_floor.abs(),
        if lon_floor >= 0 { 'E' } else { 'W' },
        lon_floor.abs()
    )
}

impl Srtm {
    pub fn new(dir: PathBuf) -> Self {
        Self::with_servers(dir, SRTM1_URL, SRTM3_URL, Duration::from_secs(1))
    }

    fn with_servers(dir: PathBuf, srtm1: &str, srtm3: &str, gap: Duration) -> Self {
        Self {
            inner: Mutex::new(Inner {
                dir: dir.clone(),
                cache: HashMap::new(),
                tick: 0,
                limit: DEFAULT_CACHE_BYTES,
                bad: HashSet::new(),
            }),
            fetch: Arc::new(Fetcher {
                state: Mutex::new(FetchState {
                    dir,
                    queue: VecDeque::new(),
                    ocean: HashSet::new(),
                    enabled: true,
                    worker: false,
                    batch: (0, 0),
                }),
                wake: Condvar::new(),
                srtm1: srtm1.to_string(),
                srtm3: srtm3.to_string(),
                gap,
            }),
        }
    }

    /// In the default data folder ([`crate::tiles::default_data_dir`]): `<data>\srtm`.
    pub fn at_default_dir() -> Self {
        Self::new(dir_in(&crate::tiles::default_data_dir()))
    }

    pub fn dir(&self) -> PathBuf {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner).dir.clone()
    }

    /// Read tiles from `dir` from now on (tiles already loaded are dropped if it changes, and
    /// downloads still waiting for the old folder are canceled).
    pub fn set_dir(&self, dir: PathBuf) {
        let mut inner = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        if inner.dir != dir {
            inner.dir = dir.clone();
            inner.cache.clear();
            inner.bad.clear();
            let mut f = self.fetch.state.lock().unwrap_or_else(PoisonError::into_inner);
            f.dir = dir;
            f.queue.clear();
        }
    }

    /// How much memory the loaded squares may take; what is over it is dropped at once (and read
    /// from the folder again when needed).
    pub fn set_cache_limit(&self, bytes: usize) {
        let mut inner = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        inner.limit = bytes;
        inner.trim();
    }

    /// Allow downloading missing tiles (MCS is online). Turning it on also ends the
    /// pause after a network failure.
    pub fn set_online(&self, enabled: bool) {
        let mut f = self.fetch.state.lock().unwrap_or_else(PoisonError::into_inner);
        f.enabled = enabled;
        if enabled {
            mcs_net::clear_no_connection(&[mcs_net::Service::SrtmTerrain]);
        } else {
            f.queue.clear();
        }
    }

    fn tile(&self, sq: Square) -> Option<Arc<Tile>> {
        let mut inner = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        inner.tick += 1;
        let tick = inner.tick;
        if let Some((t, used)) = inner.cache.get_mut(&sq) {
            *used = tick;
            return Some(t.clone());
        }
        if inner.bad.contains(&sq) {
            return None;
        }
        let path = inner.dir.join(format!("{}.hgt", tile_name(sq.0, sq.1)));
        let bytes = std::fs::read(path).ok()?; // missing: look again next time
        match parse_hgt(&bytes) {
            Some(tile) => {
                let tile = Arc::new(tile);
                inner.cache.insert(sq, (tile.clone(), tick));
                inner.trim();
                Some(tile)
            }
            None => {
                inner.bad.insert(sq);
                None
            }
        }
    }

    /// Ground elevation (m AMSL) at a point, bilinearly interpolated, from tiles already in the
    /// folder (never downloads). `None` if the tile isn't there or the samples are voids.
    pub fn elevation(&self, lat: f64, lon: f64) -> Option<f64> {
        let tile = self.tile((lat.floor() as i32, lon.floor() as i32))?;
        interpolate(&tile, lat, lon)
    }

    /// Like [`Srtm::elevation`], and when the tile isn't in the folder and `fetch` is set, queue
    /// its download (unless downloads are off). Never waits for the network: a square being
    /// downloaded answers [`Terrain::Downloading`]; ask again later.
    pub fn lookup(&self, lat: f64, lon: f64, fetch: bool) -> Terrain {
        if !lat.is_finite() || !lon.is_finite() || lat.abs() >= 90.0 {
            return Terrain::Missing;
        }
        let sq = (lat.floor() as i32, lon.floor() as i32);
        if let Some(tile) = self.tile(sq) {
            return interpolate(&tile, lat, lon).map_or(Terrain::Missing, Terrain::Height);
        }
        if self.inner.lock().unwrap_or_else(PoisonError::into_inner).bad.contains(&sq) {
            return Terrain::Missing;
        }
        let mut f = self.fetch.state.lock().unwrap_or_else(PoisonError::into_inner);
        if f.ocean.contains(&sq) {
            return Terrain::Ocean;
        }
        if f.queue.contains(&sq) {
            return Terrain::Downloading;
        }
        if !fetch {
            return Terrain::Missing;
        }
        // Paused after a network failure, or the server refused requests: the gate's back-off.
        if !f.enabled || mcs_net::check(mcs_net::Service::SrtmTerrain, &self.fetch.srtm1).is_err() {
            return Terrain::Offline;
        }
        f.queue.push_back(sq);
        if !f.worker {
            f.worker = true;
            let fetcher = self.fetch.clone();
            let spawned = std::thread::Builder::new().name("srtm-download".into()).spawn(move || fetcher.run());
            if spawned.is_err() {
                f.worker = false;
                f.queue.clear();
                return Terrain::Offline;
            }
        }
        self.fetch.wake.notify_one();
        Terrain::Downloading
    }
}

fn parse_hgt(bytes: &[u8]) -> Option<Tile> {
    let size = match bytes.len() / 2 {
        n if n == 3601 * 3601 => 3601,
        n if n == 1201 * 1201 => 1201,
        _ => return None,
    };
    let data = bytes.as_chunks().0.iter().map(|b| i16::from_be_bytes(*b)).collect();
    Some(Tile { size, data })
}

fn interpolate(tile: &Tile, lat: f64, lon: f64) -> Option<f64> {
    let (lat_f, lon_f) = (lat.floor(), lon.floor());
    let n = (tile.size - 1) as f64;
    // Row 0 is the north edge.
    let row = (1.0 - (lat - lat_f)) * n;
    let col = (lon - lon_f) * n;
    let (r0, c0) = (row.floor() as usize, col.floor() as usize);
    let (r1, c1) = ((r0 + 1).min(tile.size - 1), (c0 + 1).min(tile.size - 1));
    let at = |r: usize, c: usize| tile.data.get(r * tile.size + c).copied();
    let corners = [at(r0, c0)?, at(r0, c1)?, at(r1, c0)?, at(r1, c1)?];
    if corners.contains(&VOID) {
        return None;
    }
    let (fr, fc) = (row - r0 as f64, col - c0 as f64);
    let top = corners[0] as f64 * (1.0 - fc) + corners[1] as f64 * fc;
    let bottom = corners[2] as f64 * (1.0 - fc) + corners[3] as f64 * fc;
    Some(top * (1.0 - fr) + bottom * fr)
}

/// The info line once the download queue runs dry, e.g. "terrain: 23 squares downloaded, 9 ocean".
fn batch_summary(downloaded: u32, ocean: u32) -> String {
    let squares = |n: u32| if n == 1 { "1 square".to_string() } else { format!("{n} squares") };
    match (downloaded, ocean) {
        (d, 0) => format!("terrain: {} downloaded", squares(d)),
        (0, o) => format!("terrain: {} ocean (no tile on the server)", squares(o)),
        (d, o) => format!("terrain: {} downloaded, {o} ocean (no tile on the server)", squares(d)),
    }
}

impl Fetcher {
    /// The download thread: one square at a time, oldest request first.
    fn run(&self) {
        loop {
            let (sq, dir) = {
                let mut f = self.state.lock().unwrap_or_else(PoisonError::into_inner);
                loop {
                    if let Some(&sq) = f.queue.front() {
                        break (sq, f.dir.clone());
                    }
                    f = self.wake.wait(f).unwrap_or_else(PoisonError::into_inner);
                }
            };
            let name = tile_name(sq.0, sq.1);
            let result =
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.fetch(&name, &dir))).unwrap_or_else(|_| Err("panic while downloading".into()));
            {
                let mut f = self.state.lock().unwrap_or_else(PoisonError::into_inner);
                f.queue.retain(|q| *q != sq);
                match result {
                    Ok(true) => {
                        log::debug!("terrain {name} downloaded");
                        f.batch.0 += 1;
                    }
                    Ok(false) => {
                        log::debug!("terrain {name}: no tile on the server (ocean)");
                        f.ocean.insert(sq);
                        f.batch.1 += 1;
                    }
                    Err(e) => {
                        // Everything else waiting would fail the same way: drop it; the maps
                        // ask again once the pause is over.
                        log::warn!("terrain {name} download failed, pausing downloads: {e}");
                        f.queue.clear();
                    }
                }
                if f.queue.is_empty() && f.batch != (0, 0) {
                    log::info!("{}", batch_summary(f.batch.0, f.batch.1));
                    f.batch = (0, 0);
                }
            }
            std::thread::sleep(self.gap);
        }
    }

    /// Find `<name>.hgt.zip` on the server (SRTM1, then SRTM3's regions) and unpack it into
    /// `dir`. `Ok(false)`: no list has it, so it's ocean.
    fn fetch(&self, name: &str, dir: &Path) -> Result<bool, String> {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        if dir.join(format!("{name}.hgt")).is_file() {
            return Ok(true); // appeared meanwhile (another program, or an earlier request)
        }
        let file = format!("/{name}.hgt.zip").to_ascii_lowercase();
        let find = |list: &[String]| list.iter().find(|u| u.to_ascii_lowercase().ends_with(&file)).cloned();
        let srtm1 = self.listing(dir, &self.srtm1)?;
        if let Some(url) = find(&srtm1) {
            return self.download(&url, dir, name).map(|_| true);
        }
        let regions = self.listing(dir, &self.srtm3)?;
        let regions: Vec<&String> = regions.iter().filter(|u| u.ends_with('/')).collect();
        if srtm1.is_empty() || regions.is_empty() {
            // An empty listing isn't proof of ocean: the server or its page format changed.
            return Err("the terrain server's file lists are empty".into());
        }
        for region in regions {
            if let Some(url) = find(&self.listing(dir, region)?) {
                return self.download(&url, dir, name).map(|_| true);
            }
        }
        Ok(false)
    }

    /// The links in a server folder page, as absolute URLs. Saved in `dir` under the folder's
    /// name (Mission Planner's format) and reused for a week.
    fn listing(&self, dir: &Path, url: &str) -> Result<Vec<String>, String> {
        let name = url.trim_end_matches('/').rsplit('/').next().unwrap_or("listing").to_string();
        let path = dir.join(&name);
        let fresh = std::fs::metadata(&path).ok().is_some_and(|m| {
            m.len() > 0
                && m.modified()
                    .ok()
                    .and_then(|t| SystemTime::now().duration_since(t).ok())
                    .is_some_and(|age| age < LISTING_MAX_AGE)
        });
        if fresh {
            if let Ok(text) = std::fs::read_to_string(&path) {
                let list: Vec<String> = text.lines().map(str::trim).filter(|l| !l.is_empty()).map(String::from).collect();
                if !list.is_empty() {
                    return Ok(list);
                }
            }
        }
        let html = self.get(url, 50 << 20)?;
        let list = parse_links(&String::from_utf8_lossy(&html), url);
        if !list.is_empty() {
            let mut text = list.join("\r\n");
            text.push_str("\r\n");
            write_atomic(&path, text.as_bytes())?;
        }
        Ok(list)
    }

    fn download(&self, url: &str, dir: &Path, name: &str) -> Result<(), String> {
        let zip = self.get(url, 200 << 20)?;
        let (_, hgt) = mcs_util::zip::read_entry(&zip, |n| n.to_ascii_lowercase().ends_with(".hgt"))
            .map_err(|e| format!("{url}: {e}"))?
            .ok_or_else(|| format!("{url}: no .hgt file inside"))?;
        if parse_hgt(&hgt).is_none() {
            return Err(format!("{url}: not a 1\" or 3\" SRTM tile ({} bytes)", hgt.len()));
        }
        write_atomic(&dir.join(format!("{name}.hgt")), &hgt)
    }

    fn get(&self, url: &str, limit: u64) -> Result<Vec<u8>, String> {
        mcs_net::get(mcs_net::Service::SrtmTerrain, url)
            .limit(limit)
            .bytes()
            .map_err(|e| format!("{url}: {e}"))
    }
}

/// `href="…"` targets in a server folder page, made absolute against `base`. Skips parent and
/// sort links and links to other sites.
fn parse_links(html: &str, base: &str) -> Vec<String> {
    let base = base.trim_end_matches('/');
    let lower = html.to_ascii_lowercase();
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(i) = lower.get(from..).and_then(|rest| rest.find("href=\"")) {
        let start = from + i + 6;
        let Some((href, _)) = html.get(start..).and_then(|rest| rest.split_once('"')) else {
            break;
        };
        from = start + href.len();
        if href.is_empty() || href.contains("..") || href.contains("://") || href.starts_with(['?', '/', '#']) {
            continue;
        }
        out.push(format!("{base}/{href}"));
    }
    out
}

/// Write through a `.part` file, so Mission Planner (or a lookup) never reads half a file.
fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    mcs_util::file::write_whole(path, bytes).map_err(|e| format!("{}: {e}", path.display()))
}

/// The terrain folder inside a Mission Planner-style data folder: `<data>\srtm`.
pub fn dir_in(data_dir: &Path) -> PathBuf {
    data_dir.join("srtm")
}

/// Number of `.hgt` tiles directly in `dir`; `None` if the folder doesn't exist or can't be read.
pub fn count_tiles(dir: &Path) -> Option<usize> {
    let entries = std::fs::read_dir(dir).ok()?;
    Some(
        entries
            .filter_map(|e| e.ok())
            .filter(|e| e.path().extension().is_some_and(|x| x.eq_ignore_ascii_case("hgt")) && e.file_type().is_ok_and(|t| t.is_file()))
            .count(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn its_servers_are_its_services() {
        use mcs_net::Service;
        assert!(Service::SrtmTerrain.allows(SRTM1_URL) && Service::SrtmTerrain.allows(SRTM3_URL));
    }

    #[test]
    fn names_tiles_like_mission_planner() {
        assert_eq!(tile_name(38, -77), "N38W077");
        assert_eq!(tile_name(-36, 149), "S36E149");
    }

    #[test]
    fn reads_and_interpolates() {
        // 1201x1201 tile: elevation = row index (so it rises toward the south edge).
        let dir = std::env::temp_dir().join(format!("mcs-srtm-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut bytes = Vec::with_capacity(1201 * 1201 * 2);
        for r in 0..1201i16 {
            for _ in 0..1201 {
                bytes.extend_from_slice(&r.to_be_bytes());
            }
        }
        std::fs::write(dir.join("S36E149.hgt"), bytes).unwrap();
        let s = Srtm::new(dir.clone());
        // North edge of tile S36 is lat -35 -> row 0; halfway -> row 600.
        assert!((s.elevation(-35.0 - 1e-9, 149.5).unwrap() - 0.0).abs() < 0.01);
        assert!((s.elevation(-35.5, 149.5).unwrap() - 600.0).abs() < 0.01);
        assert!(s.elevation(10.0, 10.0).is_none());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn switching_folder_drops_old_tiles() {
        // Two folders with the same tile at different heights; a cached miss must not stick either.
        let base = std::env::temp_dir().join(format!("mcs-srtm-switch-{}", std::process::id()));
        let (a, b, empty) = (base.join("a"), base.join("b"), base.join("empty"));
        for (d, h) in [(&a, 100i16), (&b, 250i16)] {
            std::fs::create_dir_all(d).unwrap();
            let bytes: Vec<u8> = (0..1201 * 1201).flat_map(|_| h.to_be_bytes()).collect();
            std::fs::write(d.join("N41W088.hgt"), bytes).unwrap();
        }
        std::fs::create_dir_all(&empty).unwrap();
        std::fs::write(empty.join("readme.txt"), b"x").unwrap();

        let s = Srtm::new(empty.clone());
        assert!(s.elevation(41.86, -87.61).is_none());
        s.set_dir(a.clone());
        assert!((s.elevation(41.86, -87.61).unwrap() - 100.0).abs() < 0.01);
        s.set_dir(b.clone());
        assert!((s.elevation(41.86, -87.61).unwrap() - 250.0).abs() < 0.01);
        assert_eq!(s.dir(), b);

        assert_eq!(count_tiles(&a), Some(1));
        assert_eq!(count_tiles(&empty), Some(0));
        assert_eq!(count_tiles(&base.join("missing")), None);
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn the_least_recently_used_squares_go_over_the_limit() {
        let dir = std::env::temp_dir().join(format!("mcs-srtm-limit-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for lon in 0..4 {
            std::fs::write(dir.join(format!("{}.hgt", tile_name(10, lon))), flat_tile(1201, 100 + lon as i16)).unwrap();
        }
        let s = Srtm::new(dir.clone());
        let read = |lon: i32| assert_eq!(s.elevation(10.5, f64::from(lon) + 0.5), Some(100.0 + f64::from(lon)));
        let loaded = || {
            let mut l: Vec<i32> = s.inner.lock().unwrap().cache.keys().map(|sq| sq.1).collect();
            l.sort();
            l
        };
        let square = 1201 * 1201 * 2;
        s.set_cache_limit(3 * square);
        for lon in [0, 1, 2] {
            read(lon);
        }
        assert_eq!(loaded(), [0, 1, 2], "exactly the limit fits");
        // 0 is used again, so 1 is the oldest when 3 comes in.
        read(0);
        read(3);
        assert_eq!(loaded(), [0, 2, 3]);
        // A dropped square is read from the folder again.
        read(1);
        assert_eq!(loaded(), [0, 1, 3]);
        // A lower limit counts at once; the newest square stays even when it alone is over it.
        s.set_cache_limit(1);
        assert_eq!(loaded(), [1]);
        read(2);
        assert_eq!(loaded(), [2]);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A tiny HTTP server on 127.0.0.1: fixed paths, 404 otherwise. Returns its base URL and the
    /// paths requested so far.
    fn serve(files: HashMap<String, Vec<u8>>) -> (String, Arc<Mutex<Vec<String>>>) {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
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
                let (status, body) = match files.get(&path) {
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

    fn flat_tile(size: usize, h: i16) -> Vec<u8> {
        (0..size * size).flat_map(|_| h.to_be_bytes()).collect()
    }

    fn wait_for(s: &Srtm, lat: f64, lon: f64) -> Terrain {
        let t0 = std::time::Instant::now();
        loop {
            let r = s.lookup(lat, lon, true);
            if r != Terrain::Downloading || t0.elapsed() > Duration::from_secs(20) {
                return r;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn downloads_missing_tiles_like_mission_planner() {
        let page = |links: &[&str]| {
            let mut html = String::from(r#"<html><a href="?C=N;O=D">Name</a> <a href="/">Parent Directory</a>"#);
            for l in links {
                html.push_str(&format!(r#" <A HREF="{l}">{l}</A>"#));
            }
            html.into_bytes()
        };
        let mut files = HashMap::new();
        files.insert("/SRTM1/".to_string(), page(&["N41W088.hgt.zip"]));
        files.insert("/SRTM1/N41W088.hgt.zip".to_string(), mcs_util::zip::build("N41W088.hgt", &flat_tile(3601, 180)));
        files.insert("/SRTM3/".to_string(), page(&["Africa/", "North_America/", "filelist_python"]));
        files.insert("/SRTM3/Africa/".to_string(), page(&["N10E010.hgt.zip"]));
        files.insert("/SRTM3/North_America/".to_string(), page(&["N40W088.hgt.zip"]));
        files.insert(
            "/SRTM3/North_America/N40W088.hgt.zip".to_string(),
            mcs_util::zip::build("N40W088.hgt", &flat_tile(1201, 200)),
        );
        let (base, log) = serve(files);

        let dir = std::env::temp_dir().join(format!("mcs-srtm-dl-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let s = Srtm::with_servers(dir.clone(), &format!("{base}/SRTM1/"), &format!("{base}/SRTM3/"), Duration::from_millis(10));

        // Only lookups that ask for it download anything.
        assert_eq!(s.lookup(41.5, -87.5, false), Terrain::Missing);
        assert_eq!(s.elevation(41.5, -87.5), None);
        assert!(log.lock().unwrap().is_empty());

        // SRTM1 first.
        assert_eq!(s.lookup(41.5, -87.5, true), Terrain::Downloading);
        assert_eq!(wait_for(&s, 41.5, -87.5), Terrain::Height(180.0));
        // Then SRTM3's regions.
        assert_eq!(wait_for(&s, 40.5, -87.5), Terrain::Height(200.0));
        // On no list: ocean, and not asked for again.
        assert_eq!(wait_for(&s, 30.5, -40.5), Terrain::Ocean);
        let requests = log.lock().unwrap().len();
        assert_eq!(s.lookup(30.5, -40.5, true), Terrain::Ocean);
        assert_eq!(log.lock().unwrap().len(), requests);

        // The listings are saved in Mission Planner's format and reused (each fetched once).
        let srtm1 = std::fs::read_to_string(dir.join("SRTM1")).unwrap();
        assert_eq!(srtm1.lines().collect::<Vec<_>>(), [format!("{base}/SRTM1/N41W088.hgt.zip")]);
        assert!(dir.join("SRTM3").is_file() && dir.join("North_America").is_file());
        let log = log.lock().unwrap();
        assert_eq!(log.iter().filter(|p| *p == "/SRTM1/").count(), 1, "{log:?}");
        assert_eq!(log.iter().filter(|p| *p == "/SRTM3/").count(), 1, "{log:?}");
        // The tiles are plain .hgt files, no .part or .zip left behind.
        assert_eq!(count_tiles(&dir), Some(2));
        let leftovers: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.ends_with(".part") || n.ends_with(".zip"))
            .collect();
        assert!(leftovers.is_empty(), "{leftovers:?}");

        // Downloads off: missing squares say so instead of queueing.
        s.set_online(false);
        assert_eq!(s.lookup(5.5, 5.5, true), Terrain::Offline);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn one_summary_line_per_batch() {
        assert_eq!(batch_summary(1, 0), "terrain: 1 square downloaded");
        assert_eq!(batch_summary(23, 9), "terrain: 23 squares downloaded, 9 ocean (no tile on the server)");
        assert_eq!(batch_summary(0, 3), "terrain: 3 squares ocean (no tile on the server)");
    }

    #[test]
    fn network_failure_pauses_downloads() {
        // A port nobody listens on.
        let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let base = format!("http://127.0.0.1:{port}");
        let dir = std::env::temp_dir().join(format!("mcs-srtm-offline-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let s = Srtm::with_servers(dir.clone(), &format!("{base}/SRTM1/"), &format!("{base}/SRTM3/"), Duration::from_millis(10));
        assert_eq!(s.lookup(41.5, -87.5, true), Terrain::Downloading);
        // Failed: not marked as ocean, and other squares aren't tried during the pause.
        assert_eq!(wait_for(&s, 41.5, -87.5), Terrain::Offline);
        assert_eq!(s.lookup(42.5, -87.5, true), Terrain::Offline);
        // Going online again ends the pause.
        s.set_online(true);
        assert_eq!(s.lookup(42.5, -87.5, true), Terrain::Downloading);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// The real server: `cargo test -p mcs-map --lib srtm -- --ignored` (internet).
    #[test]
    #[ignore]
    fn downloads_from_terrain_ardupilot_org() {
        let dir = std::env::temp_dir().join(format!("mcs-srtm-live-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let s = Srtm::new(dir.clone());
        // Meigs Field, Chicago: about 177 m AMSL.
        match wait_for(&s, 41.8586, -87.6081) {
            Terrain::Height(h) => assert!((150.0..200.0).contains(&h), "{h}"),
            other => panic!("{other:?}"),
        }
        // Mid-Atlantic: no tile.
        assert_eq!(wait_for(&s, 30.5, -40.5), Terrain::Ocean);
        let _ = std::fs::remove_dir_all(dir);
    }
}
