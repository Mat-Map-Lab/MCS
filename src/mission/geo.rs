//! Geometry of plans: legs, great circles (src/mission/geo.ts, greatCircle.ts). Points are
//! (latitude, longitude) in degrees.

use mcs_mission::MissionItem;

use crate::plan::{ABSOLUTE, Item, RELATIVE, TERRAIN, has_position};

pub type LatLon = (f64, f64);

pub const EARTH_M: f64 = 6_371_000.0;

/// Meters between two points on the ground (haversine).
pub fn distance_m(a: LatLon, b: LatLon) -> f64 {
    let (la, lb) = (a.0.to_radians(), b.0.to_radians());
    let s = ((lb - la) / 2.0).sin().powi(2) + la.cos() * lb.cos() * ((b.1 - a.1).to_radians() / 2.0).sin().powi(2);
    2.0 * EARTH_M * s.sqrt().min(1.0).asin()
}

/// Where the great circle from `a` to `b` starts out: degrees true, 0..360.
pub fn bearing_deg(a: LatLon, b: LatLon) -> f64 {
    let (la, lb, d) = (a.0.to_radians(), b.0.to_radians(), (b.1 - a.1).to_radians());
    let y = d.sin() * lb.cos();
    let x = la.cos() * lb.sin() - la.sin() * lb.cos() * d.cos();
    y.atan2(x).to_degrees().rem_euclid(360.0)
}

/// The point `m` meters from `from` at `bearing` degrees (longitude in -180..180).
pub fn destination(from: LatLon, bearing: f64, m: f64) -> LatLon {
    let (la, d, t) = (from.0.to_radians(), m / EARTH_M, bearing.to_radians());
    let lat = (la.sin() * d.cos() + la.cos() * d.sin() * t.cos()).clamp(-1.0, 1.0).asin();
    let lon = (t.sin() * d.sin() * la.cos()).atan2(d.cos() - la.sin() * lat.sin());
    (lat.to_degrees(), wrap_lon(from.1 + lon.to_degrees()))
}

/// Longitude in -180..180; one already there comes back as it is, without rounding.
pub fn wrap_lon(lon: f64) -> f64 {
    if !lon.is_finite() || (-180.0..=180.0).contains(&lon) {
        return lon;
    }
    (lon + 180.0).rem_euclid(360.0) - 180.0
}

/// `lon` moved by whole turns to within 180° of `near` (continuous across the antimeridian).
pub fn unwrap_lon(near: f64, lon: f64) -> f64 {
    lon + 360.0 * ((near - lon) / 360.0).round()
}

type Vec3 = [f64; 3];

fn to_vec(p: LatLon) -> Vec3 {
    let ((s, c), (sl, cl)) = (p.0.to_radians().sin_cos(), p.1.to_radians().sin_cos());
    [c * cl, c * sl, s]
}

fn to_point([x, y, z]: Vec3) -> LatLon {
    (z.atan2(x.hypot(y)).to_degrees(), y.atan2(x).to_degrees())
}

fn angle(a: Vec3, b: Vec3) -> f64 {
    let cross = [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
    let dot = a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    cross.iter().map(|c| c * c).sum::<f64>().sqrt().atan2(dot)
}

/// Ends of an arc and the angle between them. Exactly opposite points have no shortest way: the
/// end is nudged to pick one.
fn arc(a: LatLon, b: LatLon) -> (Vec3, Vec3, f64) {
    let (va, mut vb) = (to_vec(a), to_vec(b));
    let mut d = angle(va, vb);
    if std::f64::consts::PI - d < 1e-9 {
        vb = to_vec((b.0 - 1e-5 * if b.0 > 0.0 { 1.0 } else { -1.0 }, b.1));
        d = angle(va, vb);
    }
    (va, vb, d)
}

fn between((a, b, d): (Vec3, Vec3, f64), t: f64) -> LatLon {
    let (wa, wb) = (((1.0 - t) * d).sin() / d.sin(), (t * d).sin() / d.sin());
    to_point(std::array::from_fn(|n| wa * a[n] + wb * b[n]))
}

/// The point a fraction `t` of the way along the great circle; the ends come back as given.
pub fn great_circle_point(a: LatLon, b: LatLon, t: f64) -> LatLon {
    let ab = arc(a, b);
    if t <= 0.0 || ab.2 < 1e-12 {
        return (a.0, wrap_lon(a.1));
    }
    if t >= 1.0 {
        return (b.0, wrap_lon(b.1));
    }
    between(ab, t)
}

/// ~11 km: the chord is within a few meters of the arc.
const STEP_DEG: f64 = 0.1;
const MAX_STEPS: f64 = 512.0;

/// The great circle through `points`, with points between on long legs. Longitudes are continuous
/// (they run past ±180 across the antimeridian).
pub fn great_circle_path(points: &[LatLon]) -> Vec<LatLon> {
    let mut out: Vec<LatLon> = Vec::with_capacity(points.len());
    let Some(first) = points.first() else { return out };
    out.push((first.0, wrap_lon(first.1)));
    for w in points.windows(2) {
        let ab = arc(w[0], w[1]);
        let steps = (ab.2.to_degrees() / STEP_DEG).ceil().clamp(1.0, MAX_STEPS) as usize;
        for p in (1..steps).map(|k| between(ab, k as f64 / steps as f64)).chain([w[1]]) {
            let last = out[out.len() - 1].1;
            out.push((p.0, unwrap_lon(last, p.1)));
        }
    }
    out
}

/// The point a fraction `f` of the way along a drawn line, and its heading there (degrees from
/// north); None for a line without length.
pub fn along_line(points: &[LatLon], f: f64) -> Option<(LatLon, f64)> {
    let d = |w: &[LatLon]| {
        let east = (w[1].1 - w[0].1) * ((w[0].0 + w[1].0) / 2.0).to_radians().cos();
        (east, w[1].0 - w[0].0)
    };
    let len = |w: &[LatLon]| d(w).0.hypot(d(w).1);
    let total: f64 = points.windows(2).map(len).sum();
    let mut left = f.clamp(0.0, 1.0) * total;
    let last = points.windows(2).rposition(|w| len(w) > 0.0)?;
    for (k, w) in points.windows(2).enumerate() {
        let l = len(w);
        if l == 0.0 || (left > l && k < last) {
            left -= l;
            continue;
        }
        let t = (left / l).min(1.0);
        let (east, north) = d(w);
        let at = (w[0].0 + (w[1].0 - w[0].0) * t, w[0].1 + (w[1].1 - w[0].1) * t);
        return Some((at, east.atan2(north).to_degrees().rem_euclid(360.0)));
    }
    None
}

/// A point the path goes through.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct PathPoint {
    /// Mission row; None: home.
    pub row: Option<usize>,
    pub lat: f64,
    pub lon: f64,
}

impl PathPoint {
    pub fn at(self) -> LatLon {
        (self.lat, self.lon)
    }
}

/// A home that is somewhere (0, 0 is not set).
pub fn home_set(home: Option<&MissionItem>) -> Option<&MissionItem> {
    home.filter(|h| h.x != 0.0 || h.y != 0.0)
}

/// Home, then every row with a position.
pub fn path(home: Option<&MissionItem>, rows: &[Item]) -> Vec<PathPoint> {
    let at = |row, it: &MissionItem| PathPoint { row, lat: it.x, lon: it.y };
    let rows = rows.iter().enumerate().filter(|(_, r)| has_position(&r.item));
    home_set(home)
        .map(|h| at(None, h))
        .into_iter()
        .chain(rows.map(|(i, r)| at(Some(i), &r.item)))
        .collect()
}

/// The leg to a row from the point before it.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Leg {
    /// The row it comes from; None: home.
    pub from: Option<usize>,
    pub dist: f64,
    pub bearing: f64,
    /// Climb (+) or descent angle, degrees; None when the two altitudes can't be compared, or the
    /// vehicle follows the ground along it.
    pub angle: Option<f64>,
    /// An end is in the Terrain frame: flown along the ground (`terrain_legs`).
    pub terrain: bool,
}

/// The leg to each row; None for rows without one.
pub fn legs(home: Option<&MissionItem>, rows: &[Item]) -> Vec<Option<Leg>> {
    let mut out = vec![None; rows.len()];
    let home = home_set(home);
    let msl = |it: &MissionItem| match it.frame {
        ABSOLUTE => Some(it.z),
        RELATIVE => Some(it.z + home?.z),
        _ => None,
    };
    let mut before: Option<(Option<usize>, &MissionItem)> = home.map(|h| (None, h));
    for (i, r) in rows.iter().enumerate().filter(|(_, r)| has_position(&r.item)) {
        let b = &r.item;
        if let Some((from, a)) = before {
            let (pa, pb) = ((a.x, a.y), (b.x, b.y));
            let dist = distance_m(pa, pb);
            let terrain = a.frame == TERRAIN || b.frame == TERRAIN;
            let up = match terrain {
                true => None,
                false if a.frame == b.frame => Some(b.z - a.z),
                false => msl(b).zip(msl(a)).map(|(b, a)| b - a),
            };
            out[i] = Some(Leg {
                from,
                dist,
                bearing: bearing_deg(pa, pb),
                angle: up.filter(|_| dist >= 0.1).map(|z| z.atan2(dist).to_degrees()),
                terrain,
            });
        }
        before = Some((Some(i), b));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn great_circles() {
        let p = great_circle_path(&[(60.0, 170.0), (60.0, -170.0)]);
        assert!(p.len() > 90 && p.windows(2).all(|w| w[1].1 > w[0].1), "continuous across 180°");
        assert!((p[p.len() - 1].1 - 190.0).abs() < 1e-9);
        assert!(p[p.len() / 2].0 > 60.3, "bulges toward the pole");
        let m = great_circle_point((60.0, 170.0), (60.0, -170.0), 0.5);
        assert!((m.1.abs() - 180.0).abs() < 1e-9);
        let d = destination((41.0, -87.0), 30.0, 5000.0);
        assert!((distance_m((41.0, -87.0), d) - 5000.0).abs() < 1e-3 && (bearing_deg((41.0, -87.0), d) - 30.0).abs() < 1e-6);
    }

    #[test]
    fn along() {
        let (at, heading) = along_line(&[(0.0, 0.0), (0.0, 1.0), (0.0, 1.0), (1.0, 1.0)], 0.75).unwrap();
        assert!((at.0 - 0.5).abs() < 1e-3 && at.1 == 1.0 && heading == 0.0);
        assert!(along_line(&[(1.0, 1.0), (1.0, 1.0)], 0.5).is_none());
    }
}
