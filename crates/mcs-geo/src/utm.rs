//! UTM and MGRS on WGS 84 with Krüger's series to sixth order in n (C. F. F. Karney, "Transverse
//! Mercator with an accuracy of a few nanometers", J. Geodesy 85 (2011)). UTM covers 80°S to 84°N.

use crate::{WGS84_A as A, WGS84_F as F, wrap180};

const K0: f64 = 0.9996;
const N: f64 = F / (2.0 - F);
const N2: f64 = N * N;
const N3: f64 = N2 * N;
const N4: f64 = N3 * N;
const N5: f64 = N4 * N;
const N6: f64 = N5 * N;
/// Rectifying radius.
const AR: f64 = A / (1.0 + N) * (1.0 + N2 / 4.0 + N4 / 64.0 + N6 / 256.0);
const ALPHA: [f64; 6] = [
    N / 2.0 - 2.0 * N2 / 3.0 + 5.0 * N3 / 16.0 + 41.0 * N4 / 180.0 - 127.0 * N5 / 288.0 + 7891.0 * N6 / 37800.0,
    13.0 * N2 / 48.0 - 3.0 * N3 / 5.0 + 557.0 * N4 / 1440.0 + 281.0 * N5 / 630.0 - 1_983_433.0 * N6 / 1_935_360.0,
    61.0 * N3 / 240.0 - 103.0 * N4 / 140.0 + 15061.0 * N5 / 26880.0 + 167_603.0 * N6 / 181_440.0,
    49561.0 * N4 / 161_280.0 - 179.0 * N5 / 168.0 + 6_601_661.0 * N6 / 7_257_600.0,
    34729.0 * N5 / 80640.0 - 3_418_889.0 * N6 / 1_995_840.0,
    212_378_941.0 * N6 / 319_334_400.0,
];
const BETA: [f64; 6] = [
    N / 2.0 - 2.0 * N2 / 3.0 + 37.0 * N3 / 96.0 - N4 / 360.0 - 81.0 * N5 / 512.0 + 96199.0 * N6 / 604_800.0,
    N2 / 48.0 + N3 / 15.0 - 437.0 * N4 / 1440.0 + 46.0 * N5 / 105.0 - 1_118_711.0 * N6 / 3_870_720.0,
    17.0 * N3 / 480.0 - 37.0 * N4 / 840.0 - 209.0 * N5 / 4480.0 + 5569.0 * N6 / 90720.0,
    4397.0 * N4 / 161_280.0 - 11.0 * N5 / 504.0 - 830_251.0 * N6 / 7_257_600.0,
    4583.0 * N5 / 161_280.0 - 108_847.0 * N6 / 3_991_680.0,
    20_648_693.0 * N6 / 638_668_800.0,
];
const BANDS: &[u8] = b"CDEFGHJKLMNPQRSTUVWX";
const ROWS: &[u8] = b"ABCDEFGHJKLMNPQRSTUV";
const COLUMNS: [&[u8]; 3] = [b"ABCDEFGH", b"JKLMNPQR", b"STUVWXYZ"];

#[derive(Debug, Clone, Copy)]
pub struct Utm {
    pub zone: u32,
    /// Latitude band, C (80°S) to X; N and above are the northern hemisphere.
    pub band: char,
    pub easting: f64,
    /// With the 10 000 km false northing south of the equator.
    pub northing: f64,
}

/// With the Norway and Svalbard exceptions.
fn zone_of(lat: f64, lon: f64) -> u32 {
    let zone = (((lon + 180.0) / 6.0).floor() as u32 + 1).min(60);
    match lon {
        3.0..12.0 if (56.0..64.0).contains(&lat) => 32,
        0.0..9.0 if lat >= 72.0 => 31,
        9.0..21.0 if lat >= 72.0 => 33,
        21.0..33.0 if lat >= 72.0 => 35,
        33.0..42.0 if lat >= 72.0 => 37,
        _ => zone,
    }
}

fn meridian(zone: u32) -> f64 {
    f64::from(zone) * 6.0 - 183.0
}

fn eccentricity() -> f64 {
    (F * (2.0 - F)).sqrt()
}

/// None past its range, or for a bad position.
pub fn to_utm(lat: f64, lon: f64) -> Option<Utm> {
    if !lon.is_finite() || !(-80.0..84.0).contains(&lat) {
        return None;
    }
    let lon = wrap180(lon);
    let (zone, e) = (zone_of(lat, lon), eccentricity());
    let lam = (lon - meridian(zone)).to_radians();
    let tau = lat.to_radians().tan();
    let sigma = (e * (e * tau / tau.hypot(1.0)).atanh()).sinh();
    let tau = tau * sigma.hypot(1.0) - sigma * tau.hypot(1.0);
    let xi0 = tau.atan2(lam.cos());
    let eta0 = (lam.sin() / tau.hypot(lam.cos())).asinh();
    let (mut xi, mut eta) = (xi0, eta0);
    for (j, a) in (1..).zip(ALPHA) {
        let k = 2.0 * f64::from(j);
        xi += a * (k * xi0).sin() * (k * eta0).cosh();
        eta += a * (k * xi0).cos() * (k * eta0).sinh();
    }
    let band = *BANDS.get((((lat + 80.0) / 8.0).floor() as usize).min(19))?;
    Some(Utm {
        zone,
        band: band.into(),
        easting: K0 * AR * eta + 500_000.0,
        northing: K0 * AR * xi + if lat < 0.0 { 10_000_000.0 } else { 0.0 },
    })
}

/// Latitude and longitude; `north`: of the equator.
pub fn from_utm(zone: u32, north: bool, easting: f64, northing: f64) -> (f64, f64) {
    let y = if north { northing } else { northing - 10_000_000.0 };
    let (xi, eta) = (y / (K0 * AR), (easting - 500_000.0) / (K0 * AR));
    let (mut xi0, mut eta0) = (xi, eta);
    for (j, b) in (1..).zip(BETA) {
        let k = 2.0 * f64::from(j);
        xi0 -= b * (k * xi).sin() * (k * eta).cosh();
        eta0 -= b * (k * xi).cos() * (k * eta).sinh();
    }
    let want = xi0.sin() / eta0.sinh().hypot(xi0.cos());
    let lam = eta0.sinh().atan2(xi0.cos());
    let (e, mut tau) = (eccentricity(), want);
    for _ in 0..10 {
        let s = (e * (e * tau / tau.hypot(1.0)).atanh()).sinh();
        let now = tau * s.hypot(1.0) - s * tau.hypot(1.0);
        let d = (want - now) / now.hypot(1.0) * (1.0 + (1.0 - e * e) * tau * tau) / ((1.0 - e * e) * tau.hypot(1.0));
        tau += d;
        if d.abs() < 1e-12 {
            break;
        }
    }
    (tau.atan().to_degrees(), lam.to_degrees() + meridian(zone))
}

/// "16T DM 47953 34134": 1 m, truncated as MGRS does.
pub fn to_mgrs(lat: f64, lon: f64) -> Option<String> {
    let u = to_utm(lat, lon)?;
    let column = COLUMNS
        .get((u.zone as usize).checked_sub(1)? % 3)?
        .get(((u.easting / 1e5) as usize).checked_sub(1)?)?;
    let shift = if u.zone.is_multiple_of(2) { 5 } else { 0 };
    let row = ROWS.get(((u.northing / 1e5) as usize + shift) % 20)?;
    let rest = |v: f64| (v % 1e5) as u32;
    let (column, row) = (char::from(*column), char::from(*row));
    Some(format!("{}{} {column}{row} {:05} {:05}", u.zone, u.band, rest(u.easting), rest(u.northing)))
}

/// The zone and band a UTM or MGRS position in capitals starts with, and the rest of it.
pub fn split_zone(text: &str) -> Option<(u32, u8, &str)> {
    let digits = text.bytes().take_while(u8::is_ascii_digit).count();
    let (zone, rest) = text.split_at_checked(digits).filter(|(d, _)| (1..=2).contains(&d.len()))?;
    let (zone, rest) = (zone.parse().ok()?, rest.trim_start());
    let band = rest.bytes().next().filter(|b| BANDS.contains(b))?;
    (1..=60).contains(&zone).then_some((zone, band, rest.get(1..)?))
}

/// An MGRS position as latitude and longitude: the southwest corner of the square it names; 1 to 5 pairs of digits, spaces allowed.
pub fn from_mgrs(text: &str) -> Option<(f64, f64)> {
    let clean: String = text.to_uppercase().split_whitespace().collect();
    let (zone, band, rest) = split_zone(&clean)?;
    let [first, second, ..] = rest.as_bytes() else { return None };
    let digits = rest
        .get(2..)
        .filter(|d| d.len() % 2 == 0 && d.len() <= 10 && d.bytes().all(|c| c.is_ascii_digit()))?;
    let column = COLUMNS.get((zone as usize).checked_sub(1)? % 3)?.iter().position(|c| c == first)?;
    let row = ROWS.iter().position(|c| c == second)?;
    let half = digits.len() / 2;
    let (east, north) = digits.split_at_checked(half)?;
    let part = |s: &str| s.parse::<f64>().unwrap_or(0.0) * 10f64.powi(5 - half as i32);
    let e = (column + 1) as f64 * 1e5 + part(east);
    let shift = if zone.is_multiple_of(2) { 5 } else { 0 };
    let mut n = ((row + 20 - shift) % 20) as f64 * 1e5 + part(north);
    // The row letters repeat every 2000 km: the first northing at or above the band's south edge.
    let south = -80.0 + BANDS.iter().position(|c| *c == band)? as f64 * 8.0;
    let least = to_utm(south, meridian(zone))?.northing;
    while n < least - 1e5 {
        n += 2e6;
    }
    Some(from_utm(zone, band >= b'N', e, n))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn apart(a: (f64, f64), b: (f64, f64)) -> f64 {
        ((a.0 - b.0) * 111_320.0).hypot((a.1 - b.1) * 111_320.0 * a.0.to_radians().cos())
    }

    /// The app's own test values (coords.test.ts).
    #[test]
    fn utm_and_mgrs() {
        for (lat, lon, zone, band, e, n, mgrs) in [
            (40.748433, -73.985656, 18, 'T', 585_632.081, 4_511_326.154, "18T WL 85632 11326"),
            (-33.8568, 151.2153, 56, 'H', 334_900.57, 6_252_288.753, "56H LH 34900 52288"),
            (60.0, 5.0, 32, 'V', 276_979.926, 6_658_157.203, "32V KM 76979 58157"),
            (41.8594, -87.6085, 16, 'T', 449_494.589, 4_634_344.729, "16T DM 49494 34344"),
        ] {
            let u = to_utm(lat, lon).unwrap();
            assert!(
                u.zone == zone && u.band == band && (u.easting - e).abs() < 0.05 && (u.northing - n).abs() < 0.05,
                "{u:?}"
            );
            assert_eq!(to_mgrs(lat, lon).unwrap(), mgrs);
        }
        for lat in [-79.9, -45.3, -33.8568, -0.0001, 0.0, 0.5, 23.4, 41.8594, 63.9, 71.9, 83.9] {
            for lon in [-179.99, -87.6085, -3.1, 0.0, 4.9, 15.2, 151.2153, 179.99] {
                let u = to_utm(lat, lon).unwrap();
                assert!(apart(from_utm(u.zone, u.band >= 'N', u.easting, u.northing), (lat, lon)) < 0.001);
                assert!(apart(from_mgrs(&to_mgrs(lat, lon).unwrap()).unwrap(), (lat, lon)) < 1.5, "{lat}, {lon}");
            }
        }
        assert!(to_utm(84.5, 10.0).is_none() && to_utm(f64::NAN, 0.0).is_none());
    }
}
