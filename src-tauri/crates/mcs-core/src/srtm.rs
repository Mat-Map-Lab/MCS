//! Terrain elevation from SRTM `.hgt` tiles in Mission Planner's cache
//! (`%ProgramData%\Mission Planner\srtm`, the same files MPDataFetcher packages).
//!
//! Tiles are named after their south-west corner (`S36E149.hgt`), hold 1201×1201 (3")
//! or 3601×3601 (1") big-endian i16 samples in metres, rows north → south.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

const VOID: i16 = -32768;

struct Tile {
    size: usize,
    data: Vec<i16>,
}

pub struct Srtm {
    dir: PathBuf,
    /// Loaded tiles (None = file missing, so we don't keep looking).
    cache: Mutex<HashMap<(i32, i32), Option<Arc<Tile>>>>,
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
        Self { dir, cache: Mutex::new(HashMap::new()) }
    }

    pub fn mission_planner_default() -> Self {
        Self::new(crate::tiles::mission_planner_data_dir().join("srtm"))
    }

    fn tile(&self, lat_floor: i32, lon_floor: i32) -> Option<Arc<Tile>> {
        let mut cache = self.cache.lock().unwrap();
        cache
            .entry((lat_floor, lon_floor))
            .or_insert_with(|| {
                let path = self.dir.join(format!("{}.hgt", tile_name(lat_floor, lon_floor)));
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
}
