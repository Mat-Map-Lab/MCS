//! Contour lines over the 3D views' terrain (3D Flight Map, Synthetic Vision): transparent
//! raster tiles, drawn from the same ground as their elevation tiles
//! ([`TerrainHeatmap::tile_3d`]), that MapLibre drapes over the terrain like any other layer
//! (`mcstile://localhost/TerrainContours/<lat>,<lon>[,<radius m>]/<interval>/z/x/y`).
//!
//! Each pixel is drawn from the ground under it and its four neighbors: its distance to the
//! nearest contour, in pixels, is the height difference over the slope, so every line is the
//! same width however steep the ground, and anti-aliased. Every 5th line (a major one) is wider
//! and darker. Where lines would crowd closer than a few pixels (steep ground, or a far, coarse
//! tile) they fade out, minor ones first, so cliffs never become black. Toward the edge of the
//! terrain (its last [`Radius3d::fade`], where it eases into the flat plane) the lines fade out too:
//! that slope isn't the ground's.

use crate::terrain_heatmap::{MIN_LEVEL_3D, Radius3d, TILE_PX, TerrainHeatmap, png_rgba};

/// The layer name its tiles are asked for under.
pub const LAYER: &str = "TerrainContours";
/// Tiles are drawn from this level up: a level-11 pixel is ~60 m, about the ground's own detail
/// (coarser tiles are the far terrain, where lines would only crowd).
pub const MIN_LEVEL: u32 = 11;
/// The deepest level drawn: a pixel ~0.6 m wide at 0° (the ground is interpolated between its
/// samples), so lines stay sharp from a cockpit or chase camera close to the ground; MapLibre
/// enlarges beyond.
pub const MAX_LEVEL: u32 = 18;
/// Every this many lines is a major one.
pub const MAJOR_EVERY: f64 = 5.0;
/// The smallest interval drawn (m): SRTM heights are whole meters with a few meters of noise.
pub const MIN_INTERVAL_M: f64 = 5.0;
/// The lines' color (dark brown): map data, readable over elevation colors and imagery.
const INK: [u8; 3] = [48, 32, 18];
/// Half a line's width, px, and its opacity (0–1): minor, major.
const MINOR: (f64, f64) = (0.5, 0.55);
const MAJOR: (f64, f64) = (0.9, 0.85);
/// Lines closer together than this (px) fade out, gone at half of it.
const CROWD_PX: f64 = 4.0;

/// Tile `z/x/y` of contour lines every `interval` m within `radius` of the 3D views' `focus` (lat, lon), an
/// RGBA PNG (transparent but for the lines). `None` outside [`MIN_LEVEL`]..=[`MAX_LEVEL`], for an
/// interval below [`MIN_INTERVAL_M`] or not a number, or a focus that is not a point. A tile
/// wholly beyond the terrain, or where no ground is known yet, is all transparent.
pub fn tile(heatmap: &TerrainHeatmap, focus: (f64, f64), radius: Radius3d, interval: f64, z: u32, x: u32, y: u32) -> Option<Vec<u8>> {
    if !(MIN_LEVEL..=MAX_LEVEL).contains(&z) || !interval.is_finite() || interval < MIN_INTERVAL_M {
        return None;
    }
    const { assert!(MIN_LEVEL >= MIN_LEVEL_3D) };
    if x >= 1 << z || y >= 1 << z || !focus.0.is_finite() || !focus.1.is_finite() || focus.0.abs() > 85.0 {
        return None;
    }
    let rgba = match heatmap.ground_3d(focus, radius, z, x, y) {
        Some(ground) => draw(&ground, radius, interval),
        None => vec![0; TILE_PX * TILE_PX * 4],
    };
    Some(png_rgba(TILE_PX, TILE_PX, &rgba))
}

/// The tile's pixels from [`TerrainHeatmap::ground_3d`]'s grid (one pixel of border).
fn draw(ground: &[(Option<f64>, f64)], radius: Radius3d, interval: f64) -> Vec<u8> {
    let n = TILE_PX + 2;
    let mut rgba = Vec::with_capacity(TILE_PX * TILE_PX * 4);
    for r in 1..=TILE_PX {
        for c in 1..=TILE_PX {
            let h = |r: usize, c: usize| ground[r * n + c].0;
            let a = match (h(r, c), h(r, c - 1), h(r, c + 1), h(r - 1, c), h(r + 1, c)) {
                (Some(h), Some(w), Some(e), Some(north), Some(s)) => {
                    let slope = ((e - w) / 2.0).hypot((s - north) / 2.0);
                    alpha(h, slope, interval) * (1.0 - radius.edge(ground[r * n + c].1))
                }
                _ => 0.0,
            };
            rgba.extend_from_slice(&INK);
            rgba.push((a * 255.0).round() as u8);
        }
    }
    rgba
}

/// A pixel's opacity (0–1) at ground `h` (m) whose slope is `slope` m per pixel.
fn alpha(h: f64, slope: f64, interval: f64) -> f64 {
    // Flat: no line crosses the pixel (a plateau exactly at a level has no edge to draw).
    if slope < 1e-6 {
        return 0.0;
    }
    let line = |step: f64, (half, ink): (f64, f64)| {
        let dist_px = (h - (h / step).round() * step).abs() / slope;
        let cover = (half + 0.5 - dist_px).clamp(0.0, 1.0);
        let crowd = ((step / slope - CROWD_PX / 2.0) / (CROWD_PX / 2.0)).clamp(0.0, 1.0);
        cover * crowd * ink
    };
    let major = line(interval * MAJOR_EVERY, MAJOR);
    // A minor line only where the nearest level isn't a major one (drawn above).
    let k = (h / interval).round();
    let minor = if (k / MAJOR_EVERY).fract().abs() < 1e-9 { 0.0 } else { line(interval, MINOR) };
    major.max(minor)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terrain_source::TerrainSources;
    use std::io::Read;
    use std::path::PathBuf;
    use std::sync::Arc;

    fn heatmap(name: &str) -> (TerrainHeatmap, PathBuf) {
        let dir = std::env::temp_dir().join(format!("mcs-contours-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let sources = Arc::new(TerrainSources::new(
            Arc::new(crate::srtm::Srtm::new(dir.clone())),
            Arc::new(crate::terrain_tiles::TerrainTiles::new(dir.join("terrarium"))),
        ));
        sources.set_online(false); // tests never download
        (TerrainHeatmap::new(sources), dir)
    }

    /// A 3" square rising 1 m per sample east (~70 m at 41° N).
    fn ramp_tile() -> Vec<u8> {
        (0..1201 * 1201).flat_map(|i| (100 + (i % 1201) as i16).to_be_bytes()).collect()
    }

    /// The Web Mercator tile at level `z` holding a (lat, lon) point.
    fn tile_of((lat, lon): (f64, f64), z: u32) -> (u32, u32) {
        let n = f64::from(1u32 << z);
        let lat = lat.to_radians();
        let y = (1.0 - (lat.tan() + 1.0 / lat.cos()).ln() / std::f64::consts::PI) / 2.0 * n;
        (((lon + 180.0) / 360.0 * n) as u32, y as u32)
    }

    /// RGBA back from png_rgba (one IDAT, no filtering).
    fn unpng(png: &[u8]) -> Vec<u8> {
        assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
        assert_eq!(png[8 + 8 + 9], 6, "color type RGBA");
        let (mut i, mut idat) = (8, Vec::new());
        while i < png.len() {
            let len = u32::from_be_bytes(png[i..i + 4].try_into().unwrap()) as usize;
            if &png[i + 4..i + 8] == b"IDAT" {
                idat.extend_from_slice(&png[i + 8..i + 8 + len]);
            }
            i += 12 + len;
        }
        let mut raw = Vec::new();
        flate2::read::ZlibDecoder::new(&idat[..]).read_to_end(&mut raw).unwrap();
        raw.as_chunks::<{ TILE_PX * 4 + 1 }>().0.iter().flat_map(|row| row[1..].to_vec()).collect()
    }

    #[test]
    fn lines_are_as_wide_on_gentle_and_steep_ground() {
        // Pixels either side of the 100 m line (minor at 100 m intervals), on ground rising 1 m
        // and 4 m per pixel: the same pixels covered, as opaque.
        let across = |slope: f64| (-4..=4).map(|i| alpha(100.0 + f64::from(i) * slope, slope, 100.0)).collect::<Vec<_>>();
        assert_eq!(across(1.0), across(4.0));
        assert!(across(1.0)[4] > 0.5);
        assert_eq!(across(1.0)[0], 0.0);
        // 30 m: a minor line; 50 m: a major one, darker.
        assert!(alpha(30.0, 1.0, 10.0) > 0.4);
        assert!(alpha(50.0, 1.0, 10.0) > alpha(30.0, 1.0, 10.0));
        // Halfway between lines: nothing.
        assert_eq!(alpha(35.0, 1.0, 10.0), 0.0);
    }

    #[test]
    fn crowded_lines_fade_minor_first_and_flat_ground_has_none() {
        assert_eq!(alpha(30.0, 0.0, 10.0), 0.0);
        // 10 m lines 2 px apart: minor gone, majors (10 px apart) still drawn.
        assert_eq!(alpha(30.0, 5.0, 10.0), 0.0);
        assert!(alpha(50.0, 5.0, 10.0) > 0.5);
        // Majors 1 px apart: gone too (a cliff is not a black wall).
        assert_eq!(alpha(50.0, 50.0, 10.0), 0.0);
    }

    #[test]
    fn fades_toward_the_terrain_edge() {
        // Ground rising 1 m per pixel eastward, its first pixel on a major line (50 m): drawn
        // fully inside the radius, fading over its edge, gone at it.
        let r = Radius3d::new(10_000.0);
        let n = TILE_PX + 2;
        let ground = |d: f64| (0..n * n).map(|i| (Some(49.0 + (i % n) as f64), d)).collect::<Vec<_>>();
        let a = |d: f64| draw(&ground(d), r, 10.0)[3];
        let inside = a(0.0);
        assert!(inside > 0);
        assert_eq!(a(r.m() - r.fade()), inside);
        assert!(a(r.m() - r.fade() / 2.0) < inside && a(r.m() - r.fade() / 2.0) > 0);
        assert_eq!(a(r.m()), 0);
    }

    #[test]
    fn draws_lines_from_the_terrain_folder() {
        let (h, dir) = heatmap("tile");
        std::fs::write(dir.join("N41W088.hgt"), ramp_tile()).unwrap();
        let focus = (41.5, -87.5);
        let (x, y) = tile_of(focus, 13);
        let r = Radius3d::DEFAULT;
        let rgba = unpng(&tile(&h, focus, r, 10.0, 13, x, y).expect("a tile"));
        let alphas: Vec<u8> = rgba.as_chunks::<4>().0.iter().map(|p| p[3]).collect();
        // The ground rises east only: every row the same, lines run north-south.
        let row = |r: usize| &alphas[r * TILE_PX..(r + 1) * TILE_PX];
        assert_eq!(row(0), row(TILE_PX - 1));
        let drawn = row(128).iter().filter(|&&a| a > 0).count();
        assert!(drawn > 0 && drawn < TILE_PX / 2, "{drawn}");
        assert!(rgba.as_chunks::<4>().0.iter().all(|p| p[..3] == INK));
        // Beyond the terrain (15 tiles, ~50 km east), and where there is no ground: transparent.
        let far = unpng(&tile(&h, focus, r, 10.0, 13, x + 15, y).unwrap());
        assert!(far.as_chunks::<4>().0.iter().all(|p| p[3] == 0));
        // ~36 km east (still in the square): beyond 30 km, within a wider radius.
        let beyond = unpng(&tile(&h, focus, r, 10.0, 13, x + 10, y).unwrap());
        assert!(beyond.as_chunks::<4>().0.iter().all(|p| p[3] == 0));
        let wide = unpng(&tile(&h, focus, Radius3d::new(80_000.0), 10.0, 13, x + 10, y).unwrap());
        assert!(wide.as_chunks::<4>().0.iter().any(|p| p[3] > 0));
        let empty = (40.5, -87.5);
        let (ex, ey) = tile_of(empty, 13);
        let none = unpng(&tile(&h, empty, r, 10.0, 13, ex, ey).unwrap());
        assert!(none.as_chunks::<4>().0.iter().all(|p| p[3] == 0));
        // Out of levels, a bad interval or focus: no tile.
        assert!(tile(&h, focus, r, 10.0, MIN_LEVEL - 1, 0, 0).is_none());
        assert!(tile(&h, focus, r, 10.0, MAX_LEVEL + 1, 0, 0).is_none());
        assert!(tile(&h, focus, r, 1.0, 13, x, y).is_none());
        assert!(tile(&h, focus, r, f64::NAN, 13, x, y).is_none());
        assert!(tile(&h, (f64::NAN, 0.0), r, 10.0, 13, x, y).is_none());
        let _ = std::fs::remove_dir_all(dir);
    }
}
