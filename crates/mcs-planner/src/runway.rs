//! A runway's geometry, its names and the dimensions drawn on its approaches
//! (src/mission/runwayGeo.ts, runwayNames.ts, runwayDims.ts). The extended centerline is the great
//! circle through the threshold along the runway, on the solver's sphere: a point put on it here is
//! on it there. What moves waypoints is in `plan/runways.rs`.

use mcs_mission::missionfile::{Runway, RunwayAim, RunwayApproach};

use super::declination::declination_deg;
use super::geo::{EARTH_M, LatLon, bearing_deg, destination, distance_m};

/// Which end: 0 the threshold, 1 the far end (the threshold when landing the other way).
pub type End = usize;

pub fn ends(r: &Runway) -> [LatLon; 2] {
    [(r.lat, r.lon), (r.end_lat, r.end_lon)]
}

/// The landing heading, degrees true.
pub fn heading(r: &Runway) -> f64 {
    let [a, b] = ends(r);
    bearing_deg(a, b)
}

/// m.
pub fn length(r: &Runway) -> f64 {
    let [a, b] = ends(r);
    distance_m(a, b)
}

/// The point `m` meters past the threshold along the centerline (negative: before it, on the approach).
pub fn on_centerline(r: &Runway, m: f64) -> LatLon {
    destination((r.lat, r.lon), heading(r), m)
}

/// How far (m) past the threshold a point is, along the runway (negative: before it, on the approach).
pub fn along(r: &Runway, p: LatLon) -> f64 {
    let from = (r.lat, r.lon);
    let d = distance_m(from, p) / EARTH_M;
    if d == 0.0 {
        return 0.0;
    }
    let off = (bearing_deg(from, p) - heading(r)).to_radians();
    EARTH_M * (d.sin() * off.cos()).atan2(d.cos())
}

/// The end whose approach a place on the centerline is on: the nearer one.
pub fn end_at(r: &Runway, p: LatLon) -> End {
    usize::from(along(r, p) >= length(r) / 2.0)
}

/// What is set for the approach to an end.
pub fn approach(r: &Runway, end: End) -> RunwayApproach {
    if end == 0 { r.approach.clone() } else { r.far.clone().unwrap_or_default() }
}

pub fn approach_mut(r: &mut Runway, end: End) -> &mut RunwayApproach {
    if end == 0 { &mut r.approach } else { r.far.get_or_insert_default() }
}

/// The share of the runway from the end landed over.
fn share(a: &RunwayApproach) -> f64 {
    match a.aim.unwrap_or(RunwayAim::Start) {
        RunwayAim::Start => 0.0,
        RunwayAim::Quarter => 0.25,
        RunwayAim::Third => 1.0 / 3.0,
        RunwayAim::Half => 0.5,
        RunwayAim::End => 1.0,
    }
}

/// How far (m) past the threshold (end 0's) the aim point of the approach to `end` is.
pub fn aim_along(r: &Runway, end: End) -> f64 {
    let m = share(&approach(r, end)) * length(r);
    if end == 0 { m } else { length(r) - m }
}

pub fn aim_point(r: &Runway, end: End) -> LatLon {
    let [threshold, far] = ends(r);
    let (own, other) = if end == 0 { (threshold, far) } else { (far, threshold) };
    match share(&approach(r, end)) {
        0.0 => own,
        1.0 => other,
        _ => on_centerline(r, aim_along(r, end)),
    }
}

/// The same runway landed on from its other end, each end keeping its approach's settings.
pub fn reversed(r: &Runway) -> Runway {
    Runway {
        lat: r.end_lat,
        lon: r.end_lon,
        end_lat: r.lat,
        end_lon: r.lon,
        approach: approach(r, 1),
        far: Some(r.approach.clone()),
        ..r.clone()
    }
}

/// The approach is drawn at least this far out (m), and past the last waypoint held on it.
const APPROACH_M: f64 = 3000.0;

/// The outer end of the approach to `end`: the farthest of `held` with a little to spare.
pub fn approach_start(r: &Runway, end: End, held: &[Held]) -> LatLon {
    let before = |p: &Held| {
        let m = along(r, p.at);
        if end == 0 { -m } else { m - length(r) }
    };
    let out = held.iter().map(|p| 1.1 * before(p)).fold(APPROACH_M, f64::max);
    on_centerline(r, if end == 0 { -out } else { length(r) + out })
}

// ---------------------------------------------------------------- names

/// The runway's two numbers, 01 to 36: landing over its threshold, and over its far end.
fn numbers(r: &Runway) -> [String; 2] {
    let magnetic = heading(r) - declination_deg(r.lat, r.lon);
    let n = match ((magnetic / 10.0).round() as i64).rem_euclid(36) {
        0 => 36,
        n => n,
    };
    [n, if n > 18 { n - 18 } else { n + 18 }].map(|n| format!("{n:02}"))
}

/// Like a real one: the magnetic headings of its two directions in tens of degrees, the lower first.
fn base_name(r: &Runway) -> String {
    let mut n = numbers(r);
    n.sort();
    format!("RWY {}", n.join("/"))
}

/// The name a runway gets by itself; a second one with the same numbers: "RWY 09/27 (2)".
pub fn default_name(r: &Runway, others: &[Runway]) -> String {
    let base = base_name(r);
    let taken = |name: &str| others.iter().any(|o| o.id != r.id && o.name == name);
    if !taken(&base) {
        return base;
    }
    (2..).map(|n| format!("{base} ({n})")).find(|n| !taken(n)).unwrap_or(base)
}

/// Whether it still has the name it got by itself (so a turn renames it).
pub fn has_default_name(r: &Runway) -> bool {
    let numbered = r.name.strip_suffix(')').and_then(|n| n.rsplit_once(" ("));
    let bare = numbered.filter(|(_, n)| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
    bare.map_or(r.name.as_str(), |b| b.0) == base_name(r)
}

/// A number of one or two digits and L, C or R, at the end (or the start) of `s`.
fn number_in(s: &str, at_end: bool) -> Option<(&str, u32)> {
    let b = s.as_bytes();
    let (from, n, to) = if at_end {
        let letter = usize::from(matches!(b.last(), Some(b'L' | b'C' | b'R')));
        let n = b.iter().rev().skip(letter).take_while(|c| c.is_ascii_digit()).count();
        (b.len() - letter - n, n, b.len())
    } else {
        let n = b.iter().take_while(|c| c.is_ascii_digit()).count();
        let letter = usize::from(matches!(b.get(n), Some(b'L' | b'C' | b'R')));
        // As the name goes on with a digit, it is no runway's.
        if letter == 1 && b.get(n + 1).is_some_and(u8::is_ascii_digit) {
            return None;
        }
        (0, n, n + letter)
    };
    let number = s.get(from..from + n).filter(|_| (1..=2).contains(&n))?;
    Some((s.get(from..to)?, number.parse().ok()?))
}

/// What the maps write on the runway's ends (threshold, far end): each direction's number, as its
/// name has them ("RWY 09L/27R", typed or not); a name without them: all of it, on the threshold.
pub fn end_labels(r: &Runway) -> [String; 2] {
    let pair = r.name.match_indices('/').find_map(|(i, _)| {
        let (a, na) = number_in(r.name.get(..i)?, true)?;
        let (b, nb) = number_in(r.name.get(i + 1..)?, false)?;
        (na.abs_diff(nb) == 18).then(|| (a.to_owned(), na, b.to_owned()))
    });
    let Some((a, n, b)) = pair else {
        return [r.name.clone(), String::new()];
    };
    let off = mcs_geo::wrap180(heading(r) - f64::from(n) * 10.0).abs();
    if off <= 90.0 { [a, b] } else { [b, a] }
}

/// What its two directions are called: as on the maps, else by their headings.
pub fn direction_names(r: &Runway) -> [String; 2] {
    let labels = end_labels(r);
    if labels[1].is_empty() { numbers(r) } else { labels }
}

// ---------------------------------------------------------------- dimensions

/// A waypoint held on a runway's approach.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Held {
    pub at: LatLon,
    /// Its number in the mission.
    pub n: usize,
    /// The end whose approach it is on.
    pub end: End,
}

/// As on a CAD drawing: for each waypoint held on an approach, a line beside the centerline from
/// the runway's nearer end to it, with its distance.
#[derive(Default)]
pub struct Dims {
    /// Extension lines, dimension lines and their arrowheads.
    pub lines: Vec<Vec<LatLon>>,
    /// Where each distance is written, the waypoint's number and the distance (m).
    pub labels: Vec<(LatLon, usize, f64)>,
}

/// Lines are this far apart, as a share of the farthest distance, and at least this many meters.
const STEP: f64 = 0.06;
const MIN_STEP_M: f64 = 15.0;

/// The dimensions of the waypoints held on runway `r`; one over the runway itself has none.
pub fn dims(r: &Runway, held: &[Held]) -> Dims {
    let mut out = Dims::default();
    let (heading, length) = (heading(r), length(r));
    // `off`: meters right of the centerline.
    let at = |along: f64, off: f64| destination(on_centerline(r, along), heading + 90.0, off);
    // The approach to the threshold, then the one to the far end: `dir` points away from the runway.
    for (end, dir) in [(0.0, -1.0), (length, 1.0)] {
        let mut side: Vec<(usize, f64)> = held.iter().map(|p| (p.n, (along(r, p.at) - end) * dir)).filter(|p| p.1 >= 1.0).collect();
        side.sort_by(|a, b| a.1.total_cmp(&b.1)); // the nearest innermost, so no line crosses another's
        let Some(farthest) = side.last() else { continue };
        let step = MIN_STEP_M.max(STEP * farthest.1);
        let extension = |along: f64, to: f64| vec![at(along, 0.25 * step), at(along, to + 0.3 * step)];
        out.lines.push(extension(end, side.len() as f64 * step));
        for (i, (n, m)) in side.into_iter().enumerate() {
            let off = (i + 1) as f64 * step;
            let far = end + dir * m;
            out.lines.push(extension(far, off));
            out.lines.push(vec![at(end, off), at(far, off)]);
            let head = (0.35 * step).min(m / 4.0);
            for (tip, back) in [(end, dir), (far, -dir)] {
                let side = |s: f64| at(tip + back * head, off + s * head / 3.0);
                out.lines.push(vec![side(-1.0), at(tip, off), side(1.0)]);
            }
            out.labels.push((at(end + dir * m / 2.0, off), n, m));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn runway(a: LatLon, b: LatLon) -> Runway {
        Runway {
            id: 1,
            name: String::new(),
            lat: a.0,
            lon: a.1,
            end_lat: b.0,
            end_lon: b.1,
            approach: RunwayApproach::default(),
            far: None,
            hidden: false,
            locked: false,
        }
    }

    #[test]
    fn a_distance_comes_back() {
        let r = runway((-17.0, 179.99), (-17.01, -179.99));
        for m in [-5000.0, -1.0, 0.0, 800.0, 5000.0] {
            let p = on_centerline(&r, m);
            assert!(p.1.abs() <= 180.0 && (along(&r, p) - m).abs() < 1e-3);
        }
        let r = runway((40.0, -87.0), (40.0, -86.99));
        let held = |m, end| Held {
            at: on_centerline(&r, m),
            n: 1,
            end,
        };
        assert!((along(&r, approach_start(&r, 0, &[held(-8000.0, 0)])) + 8800.0).abs() < 0.5);
        assert!((along(&r, approach_start(&r, 1, &[held(-8000.0, 0)])) - length(&r) - 3000.0).abs() < 0.5);
    }

    #[test]
    fn named_as_real_ones() {
        let mut r = runway((40.0, -87.0), (40.0, -86.987));
        r.name = default_name(&r, &[]);
        assert_eq!(r.name, "RWY 09/27");
        assert_eq!(end_labels(&r), ["09", "27"]);
        assert_eq!(end_labels(&reversed(&r)), ["27", "09"]);
        let mut second = Runway { id: 2, ..r.clone() };
        second.name = default_name(&second, &[r.clone()]);
        assert_eq!(second.name, "RWY 09/27 (2)");
        assert!(has_default_name(&second) && has_default_name(&reversed(&r)));
        let named = |name: &str| {
            end_labels(&Runway {
                name: name.into(),
                ..r.clone()
            })
        };
        assert_eq!(named("Field 27R/09L"), ["09L", "27R"]);
        assert_eq!(named("Grass strip"), ["Grass strip", ""]);
        assert_eq!(named("Strip 1/2"), ["Strip 1/2", ""]);
        assert_eq!(named("Área 109/27"), ["Área 109/27", ""]);
    }

    /// Each from the nearer end, the farther ones farther out; one over the runway has none.
    #[test]
    fn dimensions() {
        let r = runway((40.0, -87.0), (40.0, -86.987));
        let at = [-3000.0, -1200.0, 500.0, length(&r) + 800.0];
        let held: Vec<Held> = at
            .iter()
            .enumerate()
            .map(|(i, m)| Held {
                at: on_centerline(&r, *m),
                n: i + 4,
                end: 0,
            })
            .collect();
        let d = dims(&r, &held);
        let got: Vec<(usize, i64)> = d.labels.iter().map(|l| (l.1, l.2.round() as i64)).collect();
        assert_eq!(got, [(5, 1200), (4, 3000), (7, 800)]);
        assert!((along(&r, d.labels[1].0) + 1500.0).abs() < 0.5);
        let out = |i: usize| distance_m(on_centerline(&r, along(&r, d.labels[i].0)), d.labels[i].0);
        assert!((out(1) - 2.0 * out(0)).abs() < 0.5);
    }
}
