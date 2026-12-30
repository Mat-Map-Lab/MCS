//! A leg between two waypoints as the lines it can be: the great circle, the
//! shortest, those ArduPilot flies ([`plane::leg_point`], [`copter::leg_point`]) and the rhumb
//! line; and how far from the great circle they get.

use mcs_geo::{EARTH_M, LatLon, bearing_deg, distance_m, rhumb_point, wrap180};

use crate::ardupilot::{copter, plane};

/// A shorter leg's lines are within centimeters of each other.
const LEAST_M: f64 = 1000.0;
/// A point every so many degrees, but at least and at most so many: the lines bend little.
const STEP_DEG: f64 = 0.25;
const POINTS: [f64; 2] = [16.0, 512.0];

/// One of the lines, and where it is farthest from the great circle.
#[derive(Clone, PartialEq, Debug)]
pub struct Line {
    pub points: Vec<LatLon>,
    pub apart_m: f64,
    pub at: LatLon,
}

#[derive(Clone, PartialEq, Debug)]
pub struct LegLines {
    pub plane: Line,
    /// Rover's too.
    pub copter: Line,
    pub rhumb: Line,
}

/// `origin`: the EKF's. None: too short to tell them apart.
pub fn leg_lines(origin: LatLon, a: LatLon, b: LatLon) -> Option<LegLines> {
    // The distance to a place that is no number isn't one that says so.
    let known = [origin, a, b].iter().all(|p| p.0.is_finite() && p.1.is_finite());
    if !known || distance_m(a, b) < LEAST_M {
        return None;
    }
    let steps = ((b.0 - a.0).abs().max(wrap180(b.1 - a.1).abs()) / STEP_DEG).ceil().clamp(POINTS[0], POINTS[1]);
    let line = |point: &dyn Fn(f64) -> LatLon| {
        let points: Vec<LatLon> = (0..=steps as usize).map(|k| point(k as f64 / steps)).collect();
        let farthest = points.iter().map(|p| (off_great_circle(a, b, *p), *p));
        let (apart_m, at) = farthest.fold((0.0, a), |most, p| if p.0 > most.0 { p } else { most });
        Line { points, apart_m, at }
    };
    Some(LegLines {
        plane: line(&|t| plane::leg_point(a, b, t)),
        copter: line(&|t| copter::leg_point(origin, a, b, t)),
        rhumb: line(&|t| rhumb_point(a, b, t)),
    })
}

/// How far `p` is from the great circle through `a` and `b`, m.
fn off_great_circle(a: LatLon, b: LatLon, p: LatLon) -> f64 {
    let turn = (bearing_deg(a, p) - bearing_deg(a, b)).to_radians().sin();
    ((distance_m(a, p) / EARTH_M).sin() * turn).asin().abs() * EARTH_M
}

#[cfg(test)]
mod tests {
    use mcs_geo::{M_PER_DEG, destination};

    use super::*;

    /// A leg of about `km` with its middle at `lat`: due east, or northeast.
    fn leg(lat: f64, km: f64, diagonal: bool) -> (LatLon, LatLon) {
        let m = km * 1000.0;
        let (n, e) = if diagonal { (m * 0.5_f64.sqrt(), m * 0.5_f64.sqrt()) } else { (0.0, m) };
        let (dlat, dlon) = (n / M_PER_DEG / 2.0, e / M_PER_DEG / lat.to_radians().cos() / 2.0);
        ((lat - dlat, -dlon), (lat + dlat, dlon))
    }

    /// The farthest a line gets from the rhumb line, m: each point of one is at the latitude of the
    /// other's.
    fn off_rhumb(l: &LegLines, line: &Line) -> f64 {
        let r = &l.rhumb.points;
        let gap = |(k, p): (usize, &LatLon)| {
            let course = bearing_deg(r[k], r[k + 1]).to_radians();
            (wrap180(p.1 - r[k].1) * M_PER_DEG * p.0.to_radians().cos() * course.cos()).abs()
        };
        line.points.iter().enumerate().take(r.len() - 1).map(gap).fold(0.0, f64::max)
    }

    /// `cargo test -p mcs-planner lines_compared -- --nocapture` prints how far apart they are. The
    /// copter's origin is as far from the leg's start as the leg is long, to the southwest.
    #[test]
    fn lines_compared() {
        println!("m from:                 the great circle                     the rhumb line");
        println!(
            "{:>4} {:>6} {:>9} {:>10} {:>10} {:>10} {:>10} {:>10}",
            "lat", "km", "course", "plane", "copter", "rhumb", "plane", "copter"
        );
        for lat in [0.0, 30.0, 45.0, 60.0, 75.0] {
            for km in [10.0, 100.0, 500.0, 1000.0] {
                for diagonal in [false, true] {
                    let (a, b) = leg(lat, km, diagonal);
                    let l = leg_lines(destination(a, 225.0, km * 1000.0), a, b).unwrap();
                    let [plane, copter] = [&l.plane, &l.copter].map(|x| off_rhumb(&l, x));
                    println!(
                        "{lat:>4} {km:>6} {:>9} {:>10.1} {:>10.1} {:>10.1} {plane:>10.3} {copter:>10.3}",
                        if diagonal { "northeast" } else { "east" },
                        l.plane.apart_m,
                        l.copter.apart_m,
                        l.rhumb.apart_m
                    );
                    assert!(diagonal || plane.max(copter) < 1e-3, "along a parallel they are the same");
                    assert!(lat == 0.0 || plane < l.plane.apart_m / 10.0, "{lat}° {km} km: {plane}");
                }
            }
        }
        let (a, b) = leg(45.0, 100.0, true);
        let l = leg_lines(a, a, b).unwrap();
        assert!((100.0..200.0).contains(&l.plane.apart_m) && off_rhumb(&l, &l.plane) < 1.0);
        assert!((l.plane.apart_m - l.copter.apart_m).abs() < 1e-3, "from the origin");
        assert!(leg_lines(a, a, (a.0, a.1 + 0.001)).is_none() && leg_lines(a, a, (f64::NAN, 0.0)).is_none());
    }
}
