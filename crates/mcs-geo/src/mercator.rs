//! Web Mercator, what web maps' tiles are cut from: 0-1 across the whole world, from the west edge
//! and from the north one.

use std::f64::consts::PI;

/// Where the square world ends, north and south.
pub const MAX_LAT: f64 = 85.051_128_779_806_6;
/// The world's width at the equator, m.
pub const AROUND_M: f64 = 40_075_016.686;

/// How near a pole something can be placed or a line drawn, 1 km: the poles themselves are infinitely far off the map.
pub const MOST_LAT: f64 = 89.99;

/// A place, one past the square world's edge on it.
pub fn world(lat: f64, lon: f64) -> [f64; 2] {
    projected(lat.clamp(-MAX_LAT, MAX_LAT), lon)
}

/// As [`world`], but past its edges too (y below 0 or above 1), where there are no tiles: a line that
/// goes on toward a pole. A globe shows it where it is.
pub fn world_past(lat: f64, lon: f64) -> [f64; 2] {
    projected(lat.clamp(-MOST_LAT, MOST_LAT), lon)
}

/// A height on the map, no farther past its edges than [`world_past`] goes.
pub fn clamp_past(y: f64) -> f64 {
    y.clamp(world_past(90.0, 0.0)[1], world_past(-90.0, 0.0)[1])
}

fn projected(lat: f64, lon: f64) -> [f64; 2] {
    let s = lat.to_radians().sin();
    [lon / 360.0 + 0.5, 0.5 - ((1.0 + s) / (1.0 - s)).ln() / (4.0 * PI)]
}

pub fn lat_lon([x, y]: [f64; 2]) -> (f64, f64) {
    (lat_at(y), (x - 0.5) * 360.0)
}

/// The latitude at a height on the map (0 = the north edge).
pub fn lat_at(y: f64) -> f64 {
    (PI * (1.0 - 2.0 * y)).sinh().atan().to_degrees()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn there_and_back() {
        for p in [(0.0, 0.0), (41.8594, -87.6085), (-33.8568, 151.2153), (85.0, -180.0)] {
            let q = lat_lon(world(p.0, p.1));
            assert!((p.0 - q.0).abs() < 1e-9 && (p.1 - q.1).abs() < 1e-9, "{p:?}: {q:?}");
        }
        assert_eq!(world(0.0, 0.0), [0.5, 0.5]);
        let [x, y] = world(90.0, 180.0);
        assert!(x == 1.0 && y.abs() < 1e-9, "a pole is on the edge");
        assert_eq!(world_past(41.0, -87.0), world(41.0, -87.0));
        let (lat, _) = lat_lon(world_past(88.0, 10.0));
        assert!((lat - 88.0).abs() < 1e-9 && world_past(90.0, 0.0)[1] > -1.0, "{lat}");
    }
}
