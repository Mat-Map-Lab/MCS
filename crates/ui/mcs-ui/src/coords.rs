//! How positions are shown and typed (src/core/coords.ts): decimal degrees, degrees-minutes-
//! seconds, UTM or MGRS. Positions inside MCS stay latitude / longitude in degrees.
//! The UTM / MGRS arithmetic is `mcs_geo::utm`; it covers 80°S to 84°N, nearer the poles positions
//! are shown in degrees.

use crate::tr;
use mcs_geo::utm::{from_mgrs, from_utm, split_zone, to_mgrs, to_utm};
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
        Some(Format::Mgrs) => from_mgrs(text),
        None => parse_degrees(text)
            .or_else(|| parse_utm(text))
            .or_else(|| from_mgrs(text))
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
        assert_eq!(format(85.0, 10.0, 4, Format::Mgrs), "85.0000, 10.0000");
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
