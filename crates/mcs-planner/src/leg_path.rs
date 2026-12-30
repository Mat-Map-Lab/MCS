//! The way a leg between two waypoints is flown: which points are on it, how long it is, which way it
//! goes. The table, the maps, the graph, the ground check and the locks all ask here, so they are of
//! the same line. It depends on the firmware: ArduPlane flies its own line ([`plane::leg_point`]).
//! Others are drawn and checked along the great circle until theirs is known here.

use mcs_geo::{EARTH_M, LatLon, bearing_deg, distance_m, great_circle_path, great_circle_point, unwrap_lon, wrap_lon, wrap180};
use mcs_mission::mission_commands::PLANE;

use crate::ardupilot::plane;

/// The flight stack a vehicle was seen to run.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Autopilot {
    ArduPilot,
    Px4,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub enum LegPath {
    #[default]
    GreatCircle,
    ArduPlane,
}

/// ArduPlane's line has a point this often (degrees), at most so many: it bends little.
const STEP_DEG: f64 = 0.25;
const MAX_STEPS: f64 = 512.0;

impl LegPath {
    /// `autopilot` None: no vehicle was seen yet, or one that doesn't say. Then it is taken for
    /// ArduPilot, as the rest of the planner does.
    pub fn of(family: u8, autopilot: Option<Autopilot>) -> Self {
        match autopilot {
            Some(Autopilot::Px4) => Self::GreatCircle,
            Some(Autopilot::ArduPilot) | None if family == PLANE => Self::ArduPlane,
            Some(Autopilot::ArduPilot) | None => Self::GreatCircle,
        }
    }

    /// The point a fraction `t` of the way; the ends come back as given.
    pub fn point(self, a: LatLon, b: LatLon, t: f64) -> LatLon {
        match self {
            Self::GreatCircle => great_circle_point(a, b, t),
            Self::ArduPlane => plane::leg_point(a, b, t),
        }
    }

    /// Meters.
    pub fn length(self, a: LatLon, b: LatLon) -> f64 {
        match self {
            Self::GreatCircle => distance_m(a, b),
            Self::ArduPlane => {
                let (north, east) = flat(a, b);
                EARTH_M * north.hypot(east)
            }
        }
    }

    /// Where it starts out (ArduPlane's: its course all along), degrees true, 0..360.
    pub fn bearing(self, a: LatLon, b: LatLon) -> f64 {
        match self {
            Self::GreatCircle => bearing_deg(a, b),
            Self::ArduPlane => {
                let (north, east) = flat(a, b);
                east.atan2(north).to_degrees().rem_euclid(360.0)
            }
        }
    }

    /// Its points to draw it by, both ends included; longitudes are continuous (they run past ±180
    /// across the antimeridian).
    pub fn points(self, a: LatLon, b: LatLon) -> Vec<LatLon> {
        if self == Self::GreatCircle {
            return great_circle_path(&[a, b]);
        }
        let far = (b.0 - a.0).abs().max(wrap180(b.1 - a.1).abs());
        let steps = (far / STEP_DEG).ceil().clamp(1.0, MAX_STEPS) as usize;
        let mut last = wrap_lon(a.1);
        let point = |k: usize| {
            let p = self.point(a, b, k as f64 / steps as f64);
            last = unwrap_lon(last, p.1);
            (p.0, last)
        };
        (0..=steps).map(point).collect()
    }
}

/// `b` from `a` as ArduPlane has it: radians north and east, at the latitude half way.
fn flat(a: LatLon, b: LatLon) -> (f64, f64) {
    let east = wrap180(b.1 - a.1).to_radians() * f64::midpoint(a.0, b.0).to_radians().cos();
    ((b.0 - a.0).to_radians(), east)
}

#[cfg(test)]
mod tests {
    use mcs_mission::mission_commands::{COPTER, ROVER};

    use super::*;

    #[test]
    fn by_the_firmware_seen_else_by_the_type() {
        let of = |family| [None, Some(Autopilot::ArduPilot), Some(Autopilot::Px4)].map(|a| LegPath::of(family, a));
        assert_eq!(of(PLANE), [LegPath::ArduPlane, LegPath::ArduPlane, LegPath::GreatCircle]);
        assert_eq!([of(COPTER), of(ROVER)], [[LegPath::GreatCircle; 3]; 2]);
    }

    #[test]
    fn length_and_bearing_are_of_the_line_itself() {
        let p = LegPath::ArduPlane;
        for (a, b) in [
            ((45.0, 7.0), (45.0, 8.27)),
            ((50.0, 175.0), (53.0, -178.0)),
            ((83.0, -40.0), (83.0, 125.0)),
            ((-30.0, 10.0), (-33.0, 6.0)),
        ] {
            let line = p.points(a, b);
            let along: f64 = line.array_windows().map(|[a, b]| distance_m(*a, *b)).sum();
            assert!((p.length(a, b) / along - 1.0).abs() < 1e-3, "{a:?} {b:?}: {} {along}", p.length(a, b));
            assert!(line.array_windows().all(|[a, b]| (a.1 - b.1).abs() < 1.0), "continuous over 180°");
            let middle = line.len() / 2;
            let course = bearing_deg(line[middle - 1], line[middle]);
            assert!(wrap180(p.bearing(a, b) - course).abs() < 0.5, "{} {course}", p.bearing(a, b));
        }
        // On a leg of an everyday length the two are the same.
        let (a, b) = ((45.0, 7.0), (45.02, 7.02));
        assert!((p.length(a, b) - LegPath::GreatCircle.length(a, b)).abs() < 1e-3);
        assert!((p.bearing(a, b) - LegPath::GreatCircle.bearing(a, b)).abs() < 0.01);
    }
}
