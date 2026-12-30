//! Geometry on the Earth. Points are (latitude, longitude) in degrees, lengths are in meters. Here:
//! distances, bearings, great circles and rhumb lines, on a sphere. [`utm`] (with MGRS) and [`ecef`] are on the
//! WGS 84 ellipsoid; [`mercator`] is the web maps' projection. [`simplify`] leaves
//! out the points a line can do without.
//!
//! Only arithmetic: nothing here knows a map, a mission or a vehicle.

pub mod ecef;
pub mod mercator;
pub mod simplify;
pub mod utm;
pub mod wgs84;

pub type LatLon = (f64, f64);

/// The Earth's radius, m.
pub const EARTH_M: f64 = 6_371_000.0;
/// One degree of latitude on that sphere, m: for what is compared with [`distance_m`].
pub const M_PER_DEG: f64 = EARTH_M * std::f64::consts::PI / 180.0;
/// One degree along the WGS 84 equator, m: for laying out and drawing on a flat piece of the Earth.
/// ArduPilot's own scale (`mcs_vehicle::ardupilot::M_PER_E7`) is within 6 mm per km of it. 0.11% more than
/// [`M_PER_DEG`]: what is worked out with one must be turned back with the same. No third value: the
/// real one goes from 110 574 at the equator to 111 694 at the poles, so none is better everywhere.
pub const EQUATOR_M_PER_DEG: f64 = wgs84::A * std::f64::consts::PI / 180.0;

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

/// An angle or a difference of two, degrees, as the short way round: -180 up to, not with, 180.
pub fn wrap180(deg: f64) -> f64 {
    (deg + 180.0).rem_euclid(360.0) - 180.0
}

/// Longitude in -180..180; one already there comes back as it is, without rounding.
pub fn wrap_lon(lon: f64) -> f64 {
    if !lon.is_finite() || (-180.0..=180.0).contains(&lon) {
        return lon;
    }
    wrap180(lon)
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

fn between(([ax, ay, az], [bx, by, bz], d): (Vec3, Vec3, f64), t: f64) -> LatLon {
    let (wa, wb) = (((1.0 - t) * d).sin() / d.sin(), (t * d).sin() / d.sin());
    to_point([wa * ax + wb * bx, wa * ay + wb * by, wa * az + wb * bz])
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

/// The point a fraction `t` of the way along the rhumb line, the way of one constant bearing (straight
/// on a Mercator map), going the short way round in longitude; the ends come back as given.
pub fn rhumb_point(a: LatLon, b: LatLon, t: f64) -> LatLon {
    /// Below this change in latitude (degrees) the ratio of two tiny differences is only noise, and the
    /// line is the parallel.
    const LEVEL_DEG: f64 = 1e-6;
    if t <= 0.0 {
        return (a.0, wrap_lon(a.1));
    }
    if t >= 1.0 {
        return (b.0, wrap_lon(b.1));
    }
    // The height on a Mercator map without an end.
    let up = |lat: f64| lat.to_radians().tan().asinh();
    let lat = a.0 + (b.0 - a.0) * t;
    let part = if (b.0 - a.0).abs() < LEVEL_DEG {
        t
    } else {
        (up(lat) - up(a.0)) / (up(b.0) - up(a.0))
    };
    (lat, wrap_lon(a.1 + wrap180(b.1 - a.1) * part))
}

/// ~11 km: the chord is within a few meters of the arc.
const STEP_DEG: f64 = 0.1;
const MAX_STEPS: f64 = 512.0;

/// The great circle through `points`, with points between on long legs. Longitudes are continuous
/// (they run past ±180 across the antimeridian).
pub fn great_circle_path(points: &[LatLon]) -> Vec<LatLon> {
    let mut out: Vec<LatLon> = Vec::with_capacity(points.len());
    let Some(first) = points.first() else { return out };
    let mut last = wrap_lon(first.1);
    out.push((first.0, last));
    for &[a, b] in points.array_windows() {
        let ab = arc(a, b);
        let steps = (ab.2.to_degrees() / STEP_DEG).ceil().clamp(1.0, MAX_STEPS) as usize;
        for p in (1..steps).map(|k| between(ab, k as f64 / steps as f64)).chain([b]) {
            last = unwrap_lon(last, p.1);
            out.push((p.0, last));
        }
    }
    out
}

/// The point a fraction `f` of the way along a drawn line, and its heading there (degrees from
/// north); None for a line without length.
pub fn along_line(points: &[LatLon], f: f64) -> Option<(LatLon, f64)> {
    let d = |[a, b]: &[LatLon; 2]| {
        let east = (b.1 - a.1) * ((a.0 + b.0) / 2.0).to_radians().cos();
        (east, b.0 - a.0)
    };
    let len = |w: &[LatLon; 2]| d(w).0.hypot(d(w).1);
    let total: f64 = points.array_windows().map(len).sum();
    let mut left = f.clamp(0.0, 1.0) * total;
    let last = points.array_windows().rposition(|w| len(w) > 0.0)?;
    for (k, w) in points.array_windows().enumerate() {
        let l = len(w);
        if l == 0.0 || (left > l && k < last) {
            left -= l;
            continue;
        }
        let t = (left / l).min(1.0);
        let (east, north) = d(w);
        let [a, b] = w;
        let at = (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
        return Some((at, east.atan2(north).to_degrees().rem_euclid(360.0)));
    }
    None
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
    fn rhumb_lines() {
        let m = rhumb_point((50.0, 170.0), (50.0, -170.0), 0.25);
        assert!((m.0 - 50.0).abs() < 1e-9 && (m.1 - 175.0).abs() < 1e-9, "along the parallel, over 180°: {m:?}");
        let (a, b) = ((-20.0, 10.0), (65.0, 80.0));
        let ([ax, ay], [bx, by]) = (mercator::world(a.0, a.1), mercator::world(b.0, b.1));
        for t in [0.1, 0.5, 0.9] {
            let p = rhumb_point(a, b, t);
            let [x, y] = mercator::world(p.0, p.1);
            assert!(((x - ax) * (by - ay) - (y - ay) * (bx - ax)).abs() < 1e-12, "straight on the map: {p:?}");
        }
        assert_eq!((rhumb_point(a, b, 0.0), rhumb_point(a, b, 1.0)), (a, b));
    }

    #[test]
    fn wraps() {
        assert_eq!(
            [-540.0, -190.0, -180.0, 0.0, 180.0, 190.0, 720.0].map(wrap180),
            [-180.0, 170.0, -180.0, 0.0, -180.0, -170.0, 0.0]
        );
        assert_eq!([-180.0, 180.0, 190.0].map(wrap_lon), [-180.0, 180.0, -170.0]);
    }

    #[test]
    fn along() {
        let (at, heading) = along_line(&[(0.0, 0.0), (0.0, 1.0), (0.0, 1.0), (1.0, 1.0)], 0.75).unwrap();
        assert!((at.0 - 0.5).abs() < 1e-3 && at.1 == 1.0 && heading == 0.0);
        assert!(along_line(&[(1.0, 1.0), (1.0, 1.0)], 0.5).is_none());
    }
}
