//! Which tiles a globe shows ([`Camera::round`]): from the whole world down, each split while it
//! would show larger than its pixels. Toward a pole they are of lower levels: the map is stretched there.

use crate::camera::{Camera, Globe, TILE_PX};

/// The map ends at 85° of latitude: its first and last row go on to the poles, about this far
/// (world units).
pub const CAP: f64 = 2.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tile {
    pub z: u8,
    pub x: u32,
    pub y: u32,
    /// Left, top, right, bottom from the view's center, world units.
    pub rect: [f64; 4],
    /// From the view's center to its middle, px.
    pub away: f64,
}

/// The tiles in a view of this many px, none under level `least` nor over `most`.
pub fn tiles(camera: &Camera, globe: &Globe, size_px: [f64; 2], least: u8, most: u8) -> Vec<Tile> {
    let mut out = Vec::new();
    let mut open = vec![(0u8, 0u32, 0u32)];
    while let Some((z, x, y)) = open.pop() {
        let n = f64::from(1u32 << z);
        let at = |x: u32, y: u32| [f64::from(x) / n, f64::from(y) / n];
        let ([left, top], [right, bottom]) = (at(x, y), at(x + 1, y + 1));
        // The turn of the world it is on: the nearest to the view's center.
        let turn = ((left + right) / 2.0 - camera.x).round() + camera.x;
        let rect = [left - turn, top - camera.y, right - turn, bottom - camera.y];
        let middle = [(rect[0] + rect[2]) / 2.0, (top + bottom) / 2.0];
        let center = globe.toward(middle[0], middle[1]);
        // The two largest levels are half the world wide.
        if z >= 2 && !in_view(globe, size_px, center, rect, [top, middle[1], bottom], middle[0]) {
            continue;
        }
        // As wide as it is where it is widest.
        let near = if top >= 0.5 { top } else { bottom.min(0.5) };
        let wide = globe.radius * std::f64::consts::TAU / n / (std::f64::consts::PI * (1.0 - 2.0 * near)).cosh();
        if z < most && (z < least || wide > TILE_PX * std::f64::consts::SQRT_2) {
            open.extend([(0, 0), (1, 0), (0, 1), (1, 1)].map(|(dx, dy)| (z + 1, x * 2 + dx, y * 2 + dy)));
        } else if z >= least {
            let away = center[0].hypot(center[1]) * globe.radius;
            out.push(Tile { z, x, y, rect, away });
        }
    }
    out
}

/// Whether the ball around a tile's middle that has all of it in it can be seen.
fn in_view(globe: &Globe, size_px: [f64; 2], center: [f64; 3], rect: [f64; 4], [top, middle, bottom]: [f64; 3], x: f64) -> bool {
    let pole = |y: f64| match y {
        ..=0.0 => -CAP,
        1.0.. => 1.0 + CAP,
        _ => y,
    };
    let (top, bottom) = (pole(top), pole(bottom));
    let mut reach: f64 = 0.0;
    for (x, y) in [rect[0], x, rect[2]].into_iter().flat_map(|x| [top, middle, bottom].map(|y| (x, y))) {
        let p = globe.toward(x, y);
        reach = reach.max(p.iter().zip(center).map(|(a, b)| (a - b).powi(2)).sum::<f64>());
    }
    let reach = reach.sqrt() * 1.02;
    let beside = |at: f64, size: f64| (at.abs() - reach) * globe.radius > size / 2.0;
    center[2] + reach > 0.0 && !beside(center[0], size_px[0]) && !beside(center[1], size_px[1])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::lat_lon;

    #[test]
    fn every_place_in_view_has_one_tile() {
        let size = [1600.0, 900.0];
        for (lat, lon, zoom) in [(41.0, -87.0, 2.0), (41.0, 179.9, 4.4), (84.0, 0.0, 3.0), (-85.0, 30.0, 8.0), (10.0, 0.0, 13.5)] {
            let mut c = Camera::at(lat, lon, zoom);
            c.set_globe(true);
            let g = c.round().unwrap();
            let all = tiles(&c, &g, size, 0, 20);
            assert!(all.len() < 300, "{lat} {zoom}: {}", all.len());
            for (i, j) in (-8..=8).flat_map(|i| (-8..=8).map(move |j| (i, j))) {
                let Some(w) = c.ground([f64::from(i) * 99.0, f64::from(j) * 55.0]) else {
                    continue;
                };
                let w = [w[0].rem_euclid(1.0), w[1].clamp(0.0, 1.0 - 1e-12)];
                let on = |t: &&Tile| {
                    let n = f64::from(1u32 << t.z);
                    [(w[0] * n) as u32, (w[1] * n) as u32] == [t.x, t.y]
                };
                assert_eq!(all.iter().filter(on).count(), 1, "{:?} from {lat} {lon} {zoom}", lat_lon(w));
            }
        }
    }

    #[test]
    fn levels_keep_within_what_a_layer_has() {
        let mut c = Camera::at(60.0, 0.0, 8.0);
        c.set_globe(true);
        let g = c.round().unwrap();
        let levels = |least, most| {
            let all = tiles(&c, &g, [800.0, 600.0], least, most);
            (all.iter().map(|t| t.z).min(), all.iter().map(|t| t.z).max())
        };
        assert_eq!(levels(0, 5), (Some(5), Some(5)));
        assert_eq!(levels(9, 12), (Some(9), Some(9)));
    }
}
