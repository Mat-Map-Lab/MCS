//! How positions are shown and typed (src/core/coords.ts): decimal degrees, degrees-minutes-
//! seconds, UTM or MGRS. Positions inside MCS stay latitude / longitude in degrees.
//!
//! UTM / MGRS on WGS 84 with Krüger's series to sixth order in n (C. F. F. Karney, "Transverse
//! Mercator with an accuracy of a few nanometers", J. Geodesy 85 (2011)). UTM covers 80°S to
//! 84°N; nearer the poles positions are shown in degrees.

use crate::tr;
use serde::{Deserialize, Serialize};

use mcs_platform::settings::Key;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    #[default]
    Dd,
    Dms,
    Utm,
    Mgrs,
}

impl Format {
    pub const ALL: [Self; 4] = [Self::Dd, Self::Dms, Self::Utm, Self::Mgrs];

    pub fn name(self) -> &'static str {
        match self {
            Self::Dd => tr!("Decimal degrees (latitude, longitude)"),
            Self::Dms => tr!("Degrees, minutes, seconds (latitude, longitude)"),
            Self::Utm => tr!("UTM (zone and band, easting, northing)"),
            Self::Mgrs => tr!("MGRS (grid zone, 100 km square, 1 m)"),
        }
    }

    pub fn short(self) -> &'static str {
        match self {
            Self::Dd => "DD",
            Self::Dms => "DMS",
            Self::Utm => "UTM",
            Self::Mgrs => "MGRS",
        }
    }
}

/// The format chosen; in a panel use `units::of(ctx).format`.
pub const FORMAT: Key<Format> = Key::new("coords.format.v1", Format::default);

const K0: f64 = 0.9996;
const F: f64 = 1.0 / 298.257_223_563;
const N: f64 = F / (2.0 - F);
const N2: f64 = N * N;
const N3: f64 = N2 * N;
const N4: f64 = N3 * N;
const N5: f64 = N4 * N;
const N6: f64 = N5 * N;
/// Rectifying radius.
const AR: f64 = 6_378_137.0 / (1.0 + N) * (1.0 + N2 / 4.0 + N4 / 64.0 + N6 / 256.0);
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
    let lon = (lon + 180.0).rem_euclid(360.0) - 180.0;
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

fn split_zone(text: &str) -> Option<(u32, u8, &str)> {
    let digits = text.bytes().take_while(u8::is_ascii_digit).count();
    let (zone, rest) = text.split_at_checked(digits).filter(|(d, _)| (1..=2).contains(&d.len()))?;
    let (zone, rest) = (zone.parse().ok()?, rest.trim_start());
    let band = rest.bytes().next().filter(|b| BANDS.contains(b))?;
    (1..=60).contains(&zone).then_some((zone, band, rest.get(1..)?))
}

/// The southwest corner of the square it names; 1 to 5 pairs of digits, spaces allowed.
fn parse_mgrs(text: &str) -> Option<(f64, f64)> {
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

/// "16T 449494 4634344"; an "E" / "N" or "m" after a number is allowed.
fn parse_utm(text: &str) -> Option<(f64, f64)> {
    let clean = text.trim().to_uppercase();
    let (zone, band, rest) = split_zone(&clean)?;
    if !rest.starts_with([' ', ',', '\t']) {
        return None;
    }
    let mut numbers = Vec::new();
    for p in rest
        .split([' ', ',', '\t'])
        .filter(|p| !p.is_empty() && !matches!(*p, "M" | "E" | "N" | "ME" | "MN"))
    {
        let own = if numbers.is_empty() { 'E' } else { 'N' };
        let p = p.strip_suffix(own).unwrap_or(p);
        let p = p.strip_suffix('M').unwrap_or(p);
        numbers.push(plain(p)?);
    }
    let [e, n] = numbers[..] else { return None };
    ((1e5..=9e5).contains(&e) && n <= 1e7).then(|| from_utm(zone, band >= b'N', e, n))
}

/// Digits with at most one point between them, no sign.
fn plain(s: &str) -> Option<f64> {
    let ok = s.starts_with(|c: char| c.is_ascii_digit()) && !s.ends_with('.') && s.bytes().all(|c| c.is_ascii_digit() || c == b'.');
    ok.then(|| s.parse().ok()).flatten()
}

/// `41°51'33.8"N 87°36'30.6"W`, `N41 51 33.8, W87 36 30.6`, `41 51.564 N 87 36.51 W`, or signed
/// without letters, latitude first. With letters either order works.
fn parse_dms(text: &str) -> Option<(f64, f64)> {
    let mut spaced = String::new();
    for c in text.to_uppercase().chars() {
        match c {
            '°' | 'º' | '˚' | '′' | '″' | '\'' | '"' | ',' | ';' => spaced.push(' '),
            'N' | 'S' | 'E' | 'W' => spaced.extend([' ', c, ' ']),
            c => spaced.push(c),
        }
    }
    let tokens: Vec<&str> = spaced.split_whitespace().collect();
    let letter = |t: &str| t.bytes().next().filter(|c| b"NSEW".contains(c));
    let letters: Vec<usize> = tokens.iter().enumerate().filter(|(_, t)| letter(t).is_some()).map(|(i, _)| i).collect();
    let halves: [(Option<u8>, &[&str]); 2] = match letters[..] {
        [] if tokens.len().is_multiple_of(2) => {
            let (a, b) = tokens.split_at(tokens.len() / 2);
            [(None, a), (None, b)]
        }
        [0, b] => {
            let (one, two) = tokens.split_at_checked(b)?;
            let ((h1, one), (h2, two)) = (one.split_first()?, two.split_first()?);
            [(letter(h1), one), (letter(h2), two)]
        }
        [a, b] if b + 1 == tokens.len() => {
            let (h2, rest) = tokens.split_last()?;
            let (one, two) = rest.split_at_checked(a)?;
            let (h1, two) = two.split_first()?;
            [(letter(h1), one), (letter(h2), two)]
        }
        _ => return None,
    };
    let value = |(hemi, numbers): (Option<u8>, &[&str])| {
        let (first, rest) = numbers.split_first().filter(|n| n.1.len() <= 2)?;
        let (_, whole) = numbers.split_last()?;
        let bare = first.trim_start_matches(['-', '+']);
        // Only the degrees may carry a sign (and not with a letter), only the last a fraction.
        let signed = first.len() - bare.len();
        if signed > 1 || (signed == 1 && hemi.is_some()) || whole.iter().any(|n| n.contains('.')) {
            return None;
        }
        let d = plain(bare)?;
        let (m, s) = (rest.first().map_or(Some(0.0), |m| plain(m))?, rest.get(1).map_or(Some(0.0), |s| plain(s))?);
        let v = d + m / 60.0 + s / 3600.0;
        let negative = first.starts_with('-') || matches!(hemi, Some(b'S' | b'W'));
        (m < 60.0 && s < 60.0).then_some(if negative { -v } else { v })
    };
    let (a, b) = (value(halves[0])?, value(halves[1])?);
    let is_lat = |h: Option<u8>| h.map(|h| matches!(h, b'N' | b'S'));
    match (is_lat(halves[0].0), is_lat(halves[1].0)) {
        (None, None) | (Some(true), Some(false)) => Some((a, b)),
        (Some(false), Some(true)) => Some((b, a)),
        // N and S, or E and W.
        _ => None,
    }
}

fn parse_degrees(text: &str) -> Option<(f64, f64)> {
    let mut parts = text.split([' ', ',', '\t']).filter(|p| !p.is_empty());
    let mut next = || {
        let p = parts.next()?;
        let bare = p.strip_prefix(['-', '+']).unwrap_or(p);
        plain(bare).map(|v| if p.starts_with('-') { -v } else { v })
    };
    let both = (next()?, next()?);
    parts.next().is_none().then_some(both)
}

/// A typed position, in any of the formats (or only `format`): latitude, longitude.
pub fn parse(text: &str, format: Option<Format>) -> Option<(f64, f64)> {
    let p = match format {
        Some(Format::Dd) => parse_degrees(text),
        Some(Format::Dms) => parse_dms(text),
        Some(Format::Utm) => parse_utm(text),
        Some(Format::Mgrs) => parse_mgrs(text),
        None => parse_degrees(text)
            .or_else(|| parse_utm(text))
            .or_else(|| parse_mgrs(text))
            .or_else(|| parse_dms(text)),
    };
    p.filter(|(lat, lon)| lat.abs() <= 90.0 && lon.abs() <= 180.0)
}

/// One angle; rounding carries into the minutes and degrees, never 60".
fn dms(v: f64, positive: char, negative: char, decimals: usize) -> String {
    let scale = 10u64.pow(decimals as u32);
    let total = (v.abs() * 3600.0 * scale as f64).round() as u64;
    let (d, m) = (total / (3600 * scale), total % (3600 * scale) / (60 * scale));
    let s = (total % (60 * scale)) as f64 / scale as f64;
    let width = if decimals > 0 { 3 + decimals } else { 2 };
    let hemi = if v < 0.0 && total > 0 { negative } else { positive };
    format!("{d}°{m:02}'{s:0width$.decimals$}\"{hemi}")
}

/// `decimals`: of decimal degrees (also used where UTM doesn't reach); the seconds get 4 fewer.
pub fn format(lat: f64, lon: f64, decimals: usize, format: Format) -> String {
    let other = match format {
        Format::Dd => None,
        Format::Dms if lat.is_finite() && lon.is_finite() => {
            let n = decimals.saturating_sub(4).min(3);
            Some(format!("{} {}", dms(lat, 'N', 'S', n), dms(lon, 'E', 'W', n)))
        }
        Format::Dms => None,
        Format::Utm => to_utm(lat, lon).map(|u| format!("{}{} {} {}", u.zone, u.band, u.easting as u32, u.northing as u32)),
        Format::Mgrs => to_mgrs(lat, lon),
    };
    other.unwrap_or_else(|| format!("{lat:.decimals$}, {lon:.decimals$}"))
}

/// In every format, a line each (for a tooltip).
pub fn in_all_formats(lat: f64, lon: f64, decimals: usize) -> String {
    let lines = Format::ALL.map(|f| format!("{}: {}", f.short(), self::format(lat, lon, decimals, f)));
    lines.join("\n")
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
                assert!(apart(parse_mgrs(&to_mgrs(lat, lon).unwrap()).unwrap(), (lat, lon)) < 1.5, "{lat}, {lon}");
            }
        }
        assert!(to_utm(84.5, 10.0).is_none() && to_utm(f64::NAN, 0.0).is_none());
        assert_eq!(format(85.0, 10.0, 4, Format::Mgrs), "85.0000, 10.0000");
    }

    #[test]
    fn a_typed_position_in_any_format() {
        let here = (41.8594, -87.6085);
        for text in [
            "41.8594, -87.6085",
            "41.8594 -87.6085",
            "16T 449494 4634344",
            "16t 449494mE 4634344mN",
            "16T DM 49494 34344",
            "16TDM4949434344",
            "41°51'33.84\"N 87°36'30.6\"W",
            "41°51′33.84″N, 87°36′30.6″W",
            "N41 51 33.84 W87 36 30.6",
            "87°36'30.6\"W 41°51'33.84\"N",
            "41 51.564 N 87 36.51 W",
            "41 51 33.84, -87 36 30.6",
        ] {
            assert!(parse(text, None).is_some_and(|p| apart(p, here) < 1.5), "{text}");
        }
        for bad in [
            "",
            "91, 10",
            "16T 449494",
            "16T 50 4634344",
            "hello",
            "18T WL 8562 113",
            "61T WL",
            "18TWI1234",
            "41°51'33\"N 41°51'33\"N",
            "41°61'33\"N 87°36'30\"W",
            "41.5°51'33\"N 87°36'30\"W",
            "-41°51'33\"N 87°36'30\"W",
            "41°51'33\"N 87°36'30\"",
            "41 51 33 87 36",
            "é",
            "16Té 1 2",
        ] {
            assert!(parse(bad, None).is_none(), "{bad}");
        }
        assert!(parse("16T 449494 4634344", Some(Format::Mgrs)).is_none());
    }

    #[test]
    fn degrees_minutes_seconds() {
        let f = |lat, lon, n| format(lat, lon, n, Format::Dms);
        assert_eq!(f(41.8594, -87.6085, 7), "41°51'33.840\"N 87°36'30.600\"W");
        assert_eq!(f(-33.8568, 151.2153, 4), "33°51'24\"S 151°12'55\"E");
        assert_eq!(f(-0.000_000_1, 10.0, 4), "0°00'00\"N 10°00'00\"E");
        assert_eq!(f(10.999_999_9, 20.0, 5), "11°00'00.0\"N 20°00'00.0\"E");
    }
}
