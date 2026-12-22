//! WGS84 positions: Earth-centered (ECEF, what a u-blox base reports and is given) and latitude,
//! longitude, height above the ellipsoid (what the page shows and the user types). Meters and
//! degrees. The ellipsoid is WGS84's defining a = 6378137 m, 1/f = 298.257223563.

const A: f64 = 6_378_137.0;
const F: f64 = 1.0 / 298.257_223_563;
const E2: f64 = F * (2.0 - F);

/// Latitude, longitude (degrees) and height above the ellipsoid (m) → ECEF (m).
pub fn llh_to_ecef(lat: f64, lon: f64, height: f64) -> [f64; 3] {
    let (phi, lambda) = (lat.to_radians(), lon.to_radians());
    let n = A / (1.0 - E2 * phi.sin().powi(2)).sqrt();
    [
        (n + height) * phi.cos() * lambda.cos(),
        (n + height) * phi.cos() * lambda.sin(),
        (n * (1.0 - E2) + height) * phi.sin(),
    ]
}

/// ECEF (m) → latitude, longitude (degrees) and height above the ellipsoid (m). Iterated to well
/// under a millimeter (a base position is kept to 0.1 mm).
pub fn ecef_to_llh([x, y, z]: [f64; 3]) -> (f64, f64, f64) {
    let lon = y.atan2(x);
    let p = x.hypot(y);
    let mut lat = z.atan2(p * (1.0 - E2));
    let mut height = 0.0;
    for _ in 0..10 {
        let n = A / (1.0 - E2 * lat.sin().powi(2)).sqrt();
        height = p / lat.cos() - n;
        lat = z.atan2(p * (1.0 - E2 * n / (n + height)));
    }
    (lat.to_degrees(), lon.to_degrees(), height)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_to_a_tenth_of_a_millimeter() {
        for (lat, lon, h) in [(41.8586, -87.6081, 180.0), (-35.36, 149.16, 584.0), (0.0, 0.0, 0.0), (64.1, -21.9, 30.5)] {
            let e = llh_to_ecef(lat, lon, h);
            let (lat2, lon2, h2) = ecef_to_llh(e);
            let back = llh_to_ecef(lat2, lon2, h2);
            for i in 0..3 {
                assert!((e[i] - back[i]).abs() < 1e-4, "{lat},{lon}: {e:?} vs {back:?}");
            }
            assert!((h - h2).abs() < 1e-4);
        }
        // On the equator at the prime meridian, ECEF x is the semi-major axis.
        assert!((llh_to_ecef(0.0, 0.0, 0.0)[0] - A).abs() < 1e-6);
    }
}
