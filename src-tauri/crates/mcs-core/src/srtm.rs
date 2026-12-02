//! Terrain elevation from SRTM `.hgt` tiles: by default Mission Planner's cache
//! (`%ProgramData%\Mission Planner\srtm`, the same files MPDataFetcher packages), or a folder
//! the user picks on CONFIG > System.
//!
//! Tiles are named after their south-west corner (`S36E149.hgt`), hold 1201×1201 (3")
//! or 3601×3601 (1") big-endian i16 samples in metres, rows north → south.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

const VOID: i16 = -32768;

struct Tile {
    size: usize,
    data: Vec<i16>,
}

/// Terrain lookups from one folder of `.hgt` tiles; the folder can be changed at run time
/// (CONFIG > System), which forgets every tile loaded from the old one.
pub struct Srtm {
    inner: Mutex<Inner>,
}

struct Inner {
    dir: PathBuf,
    /// Loaded tiles (None = file missing, so we don't keep looking).
    cache: HashMap<(i32, i32), Option<Arc<Tile>>>,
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
        Self { inner: Mutex::new(Inner { dir, cache: HashMap::new() }) }
    }

    /// In the default data folder ([`crate::tiles::default_data_dir`]): `<data>\srtm`.
    pub fn at_default_dir() -> Self {
        Self::new(dir_in(&crate::tiles::default_data_dir()))
    }

    pub fn dir(&self) -> PathBuf {
        self.inner.lock().unwrap().dir.clone()
    }

    /// Read tiles from `dir` from now on (tiles already loaded are dropped if it changes).
    pub fn set_dir(&self, dir: PathBuf) {
        let mut inner = self.inner.lock().unwrap();
        if inner.dir != dir {
            inner.dir = dir;
            inner.cache.clear();
        }
    }

    fn tile(&self, lat_floor: i32, lon_floor: i32) -> Option<Arc<Tile>> {
        let mut inner = self.inner.lock().unwrap();
        let dir = inner.dir.clone();
        inner
            .cache
            .entry((lat_floor, lon_floor))
            .or_insert_with(|| {
                let path = dir.join(format!("{}.hgt", tile_name(lat_floor, lon_floor)));
                let bytes = std::fs::read(path).ok()?;
                let samples = bytes.len() / 2;
                let size = match samples {
                    n if n == 3601 * 3601 => 3601,
                    n if n == 1201 * 1201 => 1201,
                    _ => return None,
                };
                let data = bytes.chunks_exact(2).map(|b| i16::from_be_bytes([b[0], b[1]])).collect();
                Some(Arc::new(Tile { size, data }))
            })
            .clone()
    }

    /// Ground elevation (m AMSL) at a point, bilinearly interpolated. `None` if the tile isn't
    /// in the cache or the samples are voids.
    pub fn elevation(&self, lat: f64, lon: f64) -> Option<f64> {
        let (lat_f, lon_f) = (lat.floor() as i32, lon.floor() as i32);
        let tile = self.tile(lat_f, lon_f)?;
        let n = (tile.size - 1) as f64;
        // Row 0 is the north edge.
        let row = (1.0 - (lat - lat_f as f64)) * n;
        let col = (lon - lon_f as f64) * n;
        let (r0, c0) = (row.floor() as usize, col.floor() as usize);
        let (r1, c1) = ((r0 + 1).min(tile.size - 1), (c0 + 1).min(tile.size - 1));
        let at = |r: usize, c: usize| tile.data[r * tile.size + c];
        let corners = [at(r0, c0), at(r0, c1), at(r1, c0), at(r1, c1)];
        if corners.contains(&VOID) {
            return None;
        }
        let (fr, fc) = (row - r0 as f64, col - c0 as f64);
        let top = corners[0] as f64 * (1.0 - fc) + corners[1] as f64 * fc;
        let bottom = corners[2] as f64 * (1.0 - fc) + corners[3] as f64 * fc;
        Some(top * (1.0 - fr) + bottom * fr)
    }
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
            .filter(|e| {
                e.path().extension().is_some_and(|x| x.eq_ignore_ascii_case("hgt"))
                    && e.file_type().is_ok_and(|t| t.is_file())
            })
            .count(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
