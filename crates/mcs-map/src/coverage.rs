//! What the data folder holds, for the maps' "Offline coverage" layer: which places a map layer's
//! cached tiles cover and down to which zoom level, and where terrain is on this PC. So a pilot
//! sees before leaving for the field what an offline map will show there.
//!
//! A layer's folder (`<Layer>\<z>\<y>\<x>.jpg`) is read once, off the UI thread ([`Registry`]),
//! into a [`TileIndex`]; tiles downloaded afterwards are added as they are written, so it never has
//! to be read again until the data folder changes. Terrain is read from its own folders
//! ([`srtm_squares`], [`terrarium_tiles`]): few files, read again now and then by the caller.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError, RwLock};

/// How many levels below a cell its tiles are counted. Deeper than this a cell is too coarse to
/// say: the maps ask with smaller cells as they zoom in.
pub const DEPTH: u32 = 8;
/// The share of a level's tiles in a cell that makes it complete there: a few missing tiles show
/// their parent enlarged, which is still a map.
pub const COMPLETE: f32 = 0.95;
/// The deepest level a cache can hold (Web Mercator's 2^30 tiles a side, far past any server).
const MAX_LEVEL: u32 = 30;

/// Per tile (level, column, row): how many of its tiles are cached on each level from its own
/// (index 0: the tile itself) down [`DEPTH`] levels.
type Counts = [u32; DEPTH as usize + 1];

#[derive(Default)]
pub struct TileIndex {
    cells: HashMap<(u8, u32, u32), Counts>,
    tiles: usize,
    /// Goes up with every tile added: what was worked out from it may now be different.
    generation: u64,
}

/// What a layer's cache holds in a cell (a tile of one level).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Detail {
    /// The deepest level whose tiles cover the cell (at least [`COMPLETE`] of them); lower than the
    /// cell's own level when only a larger tile around it is cached. None: nothing.
    pub level: Option<u32>,
    /// Below that: the deepest level with some tiles in the cell, and their share.
    pub partial: Option<(u32, f32)>,
}

impl TileIndex {
    pub fn tiles(&self) -> usize {
        self.tiles
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// A tile is in the cache now; false if it was known already.
    pub fn add(&mut self, z: u32, x: u32, y: u32) -> bool {
        if z > MAX_LEVEL || x >> z != 0 || y >> z != 0 {
            return false;
        }
        let own = self.cells.entry((z as u8, x, y)).or_default();
        if own[0] > 0 {
            return false;
        }
        own[0] = 1;
        for up in 1..=DEPTH.min(z) {
            let a = z - up;
            if let Some(n) = self.cells.entry((a as u8, x >> up, y >> up)).or_default().get_mut(up as usize) {
                *n += 1;
            }
        }
        self.tiles += 1;
        self.generation += 1;
        true
    }

    pub fn has(&self, z: u32, x: u32, y: u32) -> bool {
        z <= MAX_LEVEL && self.cells.get(&(z as u8, x, y)).is_some_and(|c| c[0] > 0)
    }

    /// The share of each level's tiles (from the cell's own level down) cached in the cell.
    pub fn shares(&self, z: u32, x: u32, y: u32) -> [f32; DEPTH as usize + 1] {
        let mut out = [0.0; DEPTH as usize + 1];
        if let Some(c) = self.cells.get(&(z.min(MAX_LEVEL) as u8, x, y)) {
            for (k, (o, n)) in out.iter_mut().zip(c).enumerate() {
                *o = *n as f32 / 4f32.powi(k as i32);
            }
        }
        out
    }

    /// What the cache holds in the tile (`z`, `x`, `y`), counting levels up to `max_level` (the
    /// layer's deepest).
    pub fn detail(&self, z: u32, x: u32, y: u32, max_level: u32) -> Detail {
        let shares = self.shares(z, x, y);
        let deepest = max_level.saturating_sub(z).min(DEPTH);
        let mut level = None;
        let mut partial = None;
        for (k, s) in shares.iter().enumerate().take(deepest as usize + 1) {
            let l = z + k as u32;
            if *s >= COMPLETE {
                level = Some(l);
                partial = None;
            } else if *s > 0.0 {
                partial = Some((l, *s));
            }
        }
        if level.is_none() {
            // A larger tile around it is still a (coarse) map of it.
            level = (0..z).rev().find(|&a| self.has(a, x >> (z - a), y >> (z - a)));
        }
        Detail { level, partial }
    }
}

/// Reads a layer's folder: `<z>\<y>\<x>.jpg` (as `tiles::TileStore` writes them). Empty files and
/// unfinished downloads (`.part`) don't count, as the maps don't show them.
pub fn scan_layer(dir: &Path) -> TileIndex {
    let mut index = TileIndex::default();
    for (z, z_dir) in numbered(dir) {
        if z > MAX_LEVEL {
            continue;
        }
        for (y, y_dir) in numbered(&z_dir) {
            let Ok(files) = fs::read_dir(&y_dir) else { continue };
            for f in files.flatten() {
                let name = f.file_name();
                let Some(x) = name.to_str().and_then(|n| n.strip_suffix(".jpg")).and_then(|n| n.parse().ok()) else {
                    continue;
                };
                if f.metadata().is_ok_and(|m| m.is_file() && m.len() > 0) {
                    index.add(z, x, y);
                }
            }
        }
    }
    index
}

/// The folders in `dir` named by a number.
fn numbered(dir: &Path) -> Vec<(u32, PathBuf)> {
    let Ok(entries) = fs::read_dir(dir) else { return Vec::new() };
    entries
        .flatten()
        .filter_map(|e| Some((e.file_name().to_str()?.parse().ok()?, e.path())))
        .filter(|(_, p): &(u32, PathBuf)| p.is_dir())
        .collect()
}

/// A layer's index: being read, or ready.
enum Slot {
    /// Tiles written meanwhile, added once it is read (the folder may have been read before them).
    Reading(Vec<(u32, u32, u32)>),
    Ready(Arc<RwLock<TileIndex>>),
}

#[derive(Default)]
struct Slots {
    of: HashMap<String, Slot>,
    /// Goes up when the folder changes: an index read from the old one is dropped.
    epoch: u64,
}

/// The indexes of the layers the maps asked about, kept up to date by `tiles::TileStore`.
#[derive(Default)]
pub struct Registry {
    slots: Arc<Mutex<Slots>>,
}

impl Registry {
    /// The index of the layer in `dir` (its folder name `layer`), or None while it is being read
    /// (started now, on a thread of its own, if it wasn't asked for before).
    pub fn get(&self, layer: &str, dir: PathBuf) -> Option<Arc<RwLock<TileIndex>>> {
        let mut s = self.slots.lock().unwrap_or_else(PoisonError::into_inner);
        match s.of.get(layer) {
            Some(Slot::Ready(i)) => return Some(i.clone()),
            Some(Slot::Reading(_)) => return None,
            None => {}
        }
        s.of.insert(layer.to_string(), Slot::Reading(Vec::new()));
        let (slots, epoch, name) = (self.slots.clone(), s.epoch, layer.to_string());
        drop(s);
        let read = move || {
            let index = scan_layer(&dir);
            log::debug!("offline coverage: {name} has {} tiles", index.tiles());
            let mut s = slots.lock().unwrap_or_else(PoisonError::into_inner);
            if s.epoch != epoch {
                return;
            }
            let mut index = index;
            if let Some(Slot::Reading(later)) = s.of.get(&name) {
                for &(z, x, y) in later {
                    index.add(z, x, y);
                }
            }
            s.of.insert(name, Slot::Ready(Arc::new(RwLock::new(index))));
        };
        let started = std::thread::Builder::new().name("coverage-scan".into()).spawn(read);
        if let Err(e) = started {
            log::warn!("offline coverage: can't read the cache: {e}");
            // Asked again later.
            self.slots.lock().unwrap_or_else(PoisonError::into_inner).of.remove(layer);
        }
        None
    }

    /// A tile of `layer` was written to the cache.
    pub fn written(&self, layer: &str, z: u32, x: u32, y: u32) {
        let index = {
            let mut s = self.slots.lock().unwrap_or_else(PoisonError::into_inner);
            match s.of.get_mut(layer) {
                Some(Slot::Reading(later)) => {
                    later.push((z, x, y));
                    return;
                }
                Some(Slot::Ready(i)) => i.clone(),
                None => return,
            }
        };
        index.write().unwrap_or_else(PoisonError::into_inner).add(z, x, y);
    }

    /// The folder changed: every layer is read again when next asked for.
    pub fn clear(&self) {
        let mut s = self.slots.lock().unwrap_or_else(PoisonError::into_inner);
        s.of.clear();
        s.epoch += 1;
    }
}

/// The SRTM squares in the terrain folder, by the latitude and longitude of their south-west
/// corner (`N41W088.hgt`: (41, -88)).
pub fn srtm_squares(dir: &Path) -> HashSet<(i32, i32)> {
    let Ok(entries) = fs::read_dir(dir) else { return HashSet::new() };
    entries
        .flatten()
        .filter(|e| e.metadata().is_ok_and(|m| m.is_file() && m.len() > 0))
        .filter_map(|e| square_of(e.file_name().to_str()?))
        .collect()
}

/// The squares the SRTM server has (land), from its file lists saved in the terrain folder (one
/// URL per line, `srtm.rs`): `SRTM1`, and `SRTM3` with each region it names (`North_America`…).
/// A square on none is ocean, which lookups answer as sea level. None unless all of those lists
/// are there: a square missing from some of them may be land on another (`srtm.rs` saves `SRTM1`
/// alone when it has the square asked for).
pub fn srtm_land(dir: &Path) -> Option<HashSet<(i32, i32)>> {
    /// A list is ~1 MB; anything far larger is no list.
    const MAX_LIST: u64 = 16 << 20;
    let read = |name: &str| -> Option<Vec<String>> {
        let ours = !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
        let path = dir.join(name);
        let size = fs::metadata(&path).ok().filter(|m| m.is_file()).map(|m| m.len())?;
        let text = fs::read_to_string(&path).ok().filter(|_| ours && size > 0 && size <= MAX_LIST)?;
        Some(text.lines().map(str::trim).filter(|l| !l.is_empty()).map(String::from).collect())
    };
    let squares = |list: &[String]| -> Vec<(i32, i32)> {
        list.iter()
            .filter_map(|l| {
                let name = l.rsplit('/').next()?;
                let stem = name.get(..name.len().checked_sub(4)?).filter(|_| name.to_ascii_lowercase().ends_with(".zip"))?;
                square_of(stem)
            })
            .collect()
    };
    let mut land: HashSet<(i32, i32)> = squares(&read("SRTM1")?).into_iter().collect();
    let regions: Vec<String> = read("SRTM3")?.into_iter().filter(|u| u.ends_with('/')).collect();
    if regions.is_empty() {
        return None;
    }
    for region in regions {
        let name = region.trim_end_matches('/').rsplit('/').next()?;
        land.extend(squares(&read(name)?));
    }
    (!land.is_empty()).then_some(land)
}

/// `N41W088.hgt` → (41, -88).
fn square_of(name: &str) -> Option<(i32, i32)> {
    let n = name.to_ascii_uppercase();
    let n = n.strip_suffix(".HGT")?;
    let b = n.as_bytes();
    if b.len() != 7 {
        return None;
    }
    let lat: i32 = n.get(1..3)?.parse().ok()?;
    let lon: i32 = n.get(4..7)?.parse().ok()?;
    let lat = match b.first()? {
        b'N' => lat,
        b'S' => -lat,
        _ => return None,
    };
    let lon = match b.get(3)? {
        b'E' => lon,
        b'W' => -lon,
        _ => return None,
    };
    ((-90..90).contains(&lat) && (-180..180).contains(&lon)).then_some((lat, lon))
}

/// The Terrain Tiles of one level in their folder (`<z>\<x>\<y>.png`), by column and row.
pub fn terrarium_tiles(dir: &Path, z: u32) -> HashSet<(u32, u32)> {
    let mut out = HashSet::new();
    for (x, x_dir) in numbered(&dir.join(z.to_string())) {
        let Ok(files) = fs::read_dir(&x_dir) else { continue };
        for f in files.flatten() {
            let name = f.file_name();
            let Some(y) = name.to_str().and_then(|n| n.strip_suffix(".png")).and_then(|n| n.parse().ok()) else {
                continue;
            };
            if f.metadata().is_ok_and(|m| m.is_file() && m.len() > 0) {
                out.insert((x, y));
            }
        }
    }
    out
}

/// The outline of a set of grid squares (column `i`, row `j`; a square spans `i..i+1`,
/// `j..j+1`): the edges between a square in the set and one outside it, joined where they run on
/// in a line. Each is from one grid corner to another.
pub fn outline(squares: &HashSet<(i64, i64)>) -> Vec<[(i64, i64); 2]> {
    // Edges along rows (y = j) and along columns (x = i), as unit steps from their start.
    let mut across: HashMap<i64, Vec<i64>> = HashMap::new();
    let mut down: HashMap<i64, Vec<i64>> = HashMap::new();
    for &(i, j) in squares {
        if !squares.contains(&(i, j - 1)) {
            across.entry(j).or_default().push(i);
        }
        if !squares.contains(&(i, j + 1)) {
            across.entry(j + 1).or_default().push(i);
        }
        if !squares.contains(&(i - 1, j)) {
            down.entry(i).or_default().push(j);
        }
        if !squares.contains(&(i + 1, j)) {
            down.entry(i + 1).or_default().push(j);
        }
    }
    let mut out = Vec::new();
    for (line, along_rows) in [(across, true), (down, false)] {
        for (at, starts) in line {
            for (a, b) in runs(starts) {
                out.push(if along_rows { [(a, at), (b, at)] } else { [(at, a), (at, b)] });
            }
        }
    }
    out
}

/// Unit steps from their starts, joined where one ends at the next: (from, to).
fn runs(mut starts: Vec<i64>) -> Vec<(i64, i64)> {
    starts.sort_unstable();
    starts.dedup();
    let mut out: Vec<(i64, i64)> = Vec::new();
    for s in starts {
        match out.last_mut() {
            Some((_, end)) if *end == s => *end = s + 1,
            _ => out.push((s, s + 1)),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cell_is_covered_down_to_its_deepest_complete_level() {
        let mut i = TileIndex::default();
        // Level 10, all four tiles of 11 under it, one of the 16 of 12.
        assert!(i.add(10, 100, 200));
        assert!(!i.add(10, 100, 200), "once");
        for (x, y) in [(200, 400), (201, 400), (200, 401), (201, 401)] {
            i.add(11, x, y);
        }
        i.add(12, 400, 800);
        assert_eq!(i.tiles(), 6);
        let d = i.detail(10, 100, 200, 19);
        assert_eq!(d.level, Some(11));
        assert_eq!(d.partial, Some((12, 1.0 / 16.0)));
        // A neighbor: nothing of its own, nor around it at level 10, but its level-9 parent is
        // missing too.
        assert_eq!(i.detail(10, 101, 200, 19).level, None);
        // A tile of level 12 inside: covered by the level-11 tile around it.
        assert_eq!(
            i.detail(12, 401, 801, 19),
            Detail {
                level: Some(11),
                partial: None
            }
        );
        assert_eq!(i.detail(12, 400, 800, 19).level, Some(12));
        // The layer goes no deeper than 11: 12 isn't counted.
        assert_eq!(i.detail(10, 100, 200, 11).partial, None);
        // Out of the grid: refused.
        assert!(!i.add(3, 8, 0));
    }

    #[test]
    fn reads_a_layer_folder_as_the_store_writes_it() {
        let dir = std::env::temp_dir().join(format!("mcs-coverage-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        for (z, y, x, bytes) in [(5, 12, 9, &b"jpg"[..]), (6, 24, 18, b"jpg"), (6, 24, 19, b""), (6, 25, 18, b"x")] {
            let d = dir.join(z.to_string()).join(y.to_string());
            fs::create_dir_all(&d).unwrap();
            fs::write(d.join(format!("{x}.jpg")), bytes).unwrap();
        }
        fs::write(dir.join("6").join("24").join("20.part"), b"x").unwrap();
        fs::create_dir_all(dir.join("notes")).unwrap();
        let i = scan_layer(&dir);
        assert_eq!(i.tiles(), 3, "the empty tile and the unfinished one don't count");
        assert!(i.has(5, 9, 12) && i.has(6, 18, 24) && i.has(6, 18, 25) && !i.has(6, 19, 24));
        assert_eq!(scan_layer(&dir.join("missing")).tiles(), 0);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn tiles_written_while_reading_are_kept() {
        let dir = std::env::temp_dir().join(format!("mcs-coverage-reg-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let d = dir.join("3").join("2");
        fs::create_dir_all(&d).unwrap();
        fs::write(d.join("1.jpg"), b"jpg").unwrap();
        let r = Registry::default();
        assert!(r.get("L", dir.clone()).is_none(), "read first");
        r.written("L", 4, 5, 6);
        r.written("Other", 4, 5, 6);
        let index = (0..200)
            .find_map(|_| {
                std::thread::sleep(std::time::Duration::from_millis(10));
                r.get("L", dir.clone())
            })
            .unwrap();
        r.written("L", 7, 8, 9);
        let i = index.read().unwrap();
        assert!(i.has(3, 1, 2) && i.has(4, 5, 6) && i.has(7, 8, 9));
        drop(i);
        r.clear();
        assert!(r.get("L", dir.clone()).is_none(), "read again from the new folder");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn terrain_on_this_pc() {
        assert_eq!(square_of("N41W088.hgt"), Some((41, -88)));
        assert_eq!(square_of("s36e149.HGT"), Some((-36, 149)));
        assert_eq!(square_of("N41W088.hgt.zip"), None);
        assert_eq!(square_of("SRTM1"), None);
        let dir = std::env::temp_dir().join(format!("mcs-coverage-terrain-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("12").join("655")).unwrap();
        for (name, bytes) in [("N41W088.hgt", &b"h"[..]), ("N42W088.hgt", b""), ("SRTM1", b"list")] {
            fs::write(dir.join(name), bytes).unwrap();
        }
        fs::write(dir.join("12").join("655").join("1583.png"), b"png").unwrap();
        assert_eq!(srtm_squares(&dir), HashSet::from([(41, -88)]));
        assert_eq!(srtm_land(&dir), None, "a list of no squares says nothing");
        let list = "https://terrain.ardupilot.org/SRTM1/N41W088.hgt.zip\r\nhttps://terrain.ardupilot.org/SRTM1/s36E149.HGT.ZIP\r\n";
        fs::write(dir.join("SRTM1"), list).unwrap();
        // SRTM1 alone: a square not on it may be on a region's list, so nothing is known.
        assert_eq!(srtm_land(&dir), None);
        let srtm3 = "https://terrain.ardupilot.org/SRTM3/Africa/\nhttps://terrain.ardupilot.org/SRTM3/North_America/\n";
        fs::write(dir.join("SRTM3"), srtm3).unwrap();
        fs::write(dir.join("North_America"), "https://terrain.ardupilot.org/SRTM3/North_America/N40W088.hgt.zip\n").unwrap();
        assert_eq!(srtm_land(&dir), None, "Africa's list is missing");
        fs::write(dir.join("Africa"), "https://terrain.ardupilot.org/SRTM3/Africa/N10E010.hgt.zip\n").unwrap();
        fs::write(dir.join("notes.txt"), "https://x/N20E020.hgt.zip\n").unwrap();
        assert_eq!(srtm_land(&dir), Some(HashSet::from([(41, -88), (-36, 149), (40, -88), (10, 10)])));
        // A list naming a file outside the folder is no list.
        fs::write(dir.join("SRTM3"), "https://terrain.ardupilot.org/SRTM3/..%5C../\n").unwrap();
        assert_eq!(srtm_land(&dir), None);
        assert_eq!(terrarium_tiles(&dir, 12), HashSet::from([(655, 1583)]));
        assert!(terrarium_tiles(&dir, 11).is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_outline_goes_round_the_set_only() {
        let one = outline(&HashSet::from([(0, 0)]));
        assert_eq!(one.len(), 4);
        // Two side by side: one line along the top, one along the bottom, the two ends.
        let mut two = outline(&HashSet::from([(0, 0), (1, 0)]));
        two.sort();
        assert_eq!(two, vec![[(0, 0), (0, 1)], [(0, 0), (2, 0)], [(0, 1), (2, 1)], [(2, 0), (2, 1)]]);
        // A ring of 8 round a hole: the outside (4 lines) and the hole's edges (4 more).
        let ring: HashSet<_> = (0..3).flat_map(|i| (0..3).map(move |j| (i, j))).filter(|&s| s != (1, 1)).collect();
        assert_eq!(outline(&ring).len(), 8);
        assert!(outline(&HashSet::new()).is_empty());
    }
}
