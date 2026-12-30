//! The way a leg between two waypoints is flown: which points are on it, how long it is, which way it
//! goes. The table, the maps, the graph, the ground check and the locks all ask here, so they are of
//! the same line. It depends on the firmware: ArduPlane flies its own line ([`plane::leg_point`]),
//! Copter, Rover and Sub another ([`copter::leg_point`]).
//! Others are drawn and checked along the great circle until theirs is known here.

use mcs_geo::{EARTH_M, LatLon, bearing_deg, distance_m, great_circle_path, great_circle_point, unwrap_lon, wrap_lon, wrap180};
use mcs_mission::mission_commands::PLANE;

use crate::ardupilot::{copter, plane};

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
    /// Copter's, Rover's and Sub's: measured from where the vehicle's EKF started.
    FromOrigin(Origin),
}

/// Where the EKF started, in 1e-7 degrees, as the vehicle has it.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Origin([i32; 2]);

impl Origin {
    pub fn new(at: LatLon) -> Self {
        Self([at.0, wrap_lon(at.1)].map(|v| (v * 1e7).round() as i32))
    }

    fn at(self) -> LatLon {
        let [lat, lon] = self.0.map(|v| f64::from(v) / 1e7);
        (lat, lon)
    }
}

/// ArduPilot's lines have a point this often (degrees), at most so many: it bends little.
const STEP_DEG: f64 = 0.25;
const MAX_STEPS: f64 = 512.0;

impl LegPath {
    /// `autopilot` None: no vehicle was seen yet, or one that doesn't say. Then it is taken for
    /// ArduPilot, as the rest of the planner does. `home`: the planned one, near which the vehicle
    /// starts, stands in for the EKF's origin.
    pub fn of(family: u8, autopilot: Option<Autopilot>, home: Option<LatLon>) -> Self {
        match autopilot {
            Some(Autopilot::Px4) => Self::GreatCircle,
            Some(Autopilot::ArduPilot) | None if family == PLANE => Self::ArduPlane,
            Some(Autopilot::ArduPilot) | None => home.map_or(Self::GreatCircle, |h| Self::FromOrigin(Origin::new(h))),
        }
    }

    /// The point a fraction `t` of the way; the ends come back as given.
    pub fn point(self, a: LatLon, b: LatLon, t: f64) -> LatLon {
        match self {
            Self::GreatCircle => great_circle_point(a, b, t),
            Self::ArduPlane => plane::leg_point(a, b, t),
            Self::FromOrigin(o) => copter::leg_point(o.at(), a, b, t),
        }
    }

    /// How far east it goes, degrees. Not always the short way round: from an origin, a leg can't
    /// cross the longitude opposite of it.
    pub fn turn(self, from: f64, to: f64) -> f64 {
        match self {
            Self::GreatCircle | Self::ArduPlane => wrap180(to - from),
            Self::FromOrigin(o) => wrap180(to - o.at().1) - wrap180(from - o.at().1),
        }
    }

    /// The end from the start as ArduPilot has it for its distances and bearings (Location.cpp,
    /// get_distance and get_bearing): radians north and east, at the latitude half way. (Its cosine is
    /// never less than 0.01, which matters beyond 89.43°; not so here, where locks need it smooth.) Plane's line
    /// itself is longer or shorter by less than 0.01 % at 100 km up to 75° north, by 1 % at 1000 km
    /// there, and by more nearer to the pole.
    fn flat(self, a: LatLon, b: LatLon) -> (f64, f64) {
        let east = self.turn(a.1, b.1).to_radians() * f64::midpoint(a.0, b.0).to_radians().cos();
        ((b.0 - a.0).to_radians(), east)
    }

    /// Meters; ArduPilot's as it measures them itself.
    pub fn length(self, a: LatLon, b: LatLon) -> f64 {
        match self {
            Self::GreatCircle => distance_m(a, b),
            Self::ArduPlane | Self::FromOrigin(_) => {
                let (north, east) = self.flat(a, b);
                EARTH_M * north.hypot(east)
            }
        }
    }

    /// Where it starts out (ArduPilot's: its course all along), degrees true, 0..360.
    pub fn bearing(self, a: LatLon, b: LatLon) -> f64 {
        match self {
            Self::GreatCircle => bearing_deg(a, b),
            Self::ArduPlane | Self::FromOrigin(_) => {
                let (north, east) = self.flat(a, b);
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
        let far = (b.0 - a.0).abs().max(self.turn(a.1, b.1).abs());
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

#[cfg(test)]
mod tests {
    use mcs_mission::mission_commands::{COPTER, ROVER, SUB};

    use super::*;

    #[test]
    fn by_the_firmware_seen_else_by_the_type() {
        let home = (45.0, 7.0);
        let of = |family| [None, Some(Autopilot::ArduPilot), Some(Autopilot::Px4)].map(|a| LegPath::of(family, a, Some(home)));
        assert_eq!(of(PLANE), [LegPath::ArduPlane, LegPath::ArduPlane, LegPath::GreatCircle]);
        let from_home = LegPath::FromOrigin(Origin::new(home));
        assert_eq!([COPTER, ROVER, SUB].map(of), [[from_home, from_home, LegPath::GreatCircle]; 3]);
        assert_eq!(LegPath::of(COPTER, None, None), LegPath::GreatCircle, "no home: from where isn't known");
    }

    /// Two waypoints either side of the longitude opposite home: a copter goes back past home's.
    #[test]
    fn from_an_origin_a_leg_may_go_the_long_way_round() {
        let (home, a, b) = ((82.025, -115.518), (83.672, -64.802), (83.354, 80.433));
        let p = LegPath::of(COPTER, None, Some(home));
        let line = p.points(a, b);
        let along: f64 = line.array_windows().map(|[a, b]| distance_m(*a, *b)).sum();
        assert!((p.length(a, b) / along - 1.0).abs() < 2e-3 && along > 2.6e6, "{} {along}", p.length(a, b));
        assert!(line.iter().any(|q| wrap180(q.1 - home.1).abs() < 0.2) && p.bearing(a, b) > 180.0);
        assert!(line.iter().all(|q| (83.3..83.7).contains(&q.0)), "round the pole, not over it");
        assert!(LegPath::ArduPlane.length(a, b) < 1.9e6);
    }

    #[test]
    fn length_and_bearing_are_of_the_line_itself() {
        for (p, (a, b)) in [LegPath::ArduPlane, LegPath::FromOrigin(Origin::new((47.0, 3.0)))].into_iter().flat_map(|p| {
            [
                ((45.0, 7.0), (45.0, 8.27)),
                ((50.0, 175.0), (53.0, -178.0)),
                ((83.0, -40.0), (83.0, 125.0)),
                ((-30.0, 10.0), (-33.0, 6.0)),
            ]
            .map(|leg| (p, leg))
        }) {
            let line = p.points(a, b);
            let along: f64 = line.array_windows().map(|[a, b]| distance_m(*a, *b)).sum();
            assert!((p.length(a, b) / along - 1.0).abs() < 1e-3, "{a:?} {b:?}: {} {along}", p.length(a, b));
            assert!(line.array_windows().all(|[a, b]| (a.1 - b.1).abs() < 1.0), "continuous over 180°");
            let middle = line.len() / 2;
            let course = bearing_deg(line[middle - 1], line[middle]);
            assert!(wrap180(p.bearing(a, b) - course).abs() < 0.5, "{} {course}", p.bearing(a, b));
        }
        // On a leg of an everyday length the two are the same.
        let p = LegPath::ArduPlane;
        let (a, b) = ((45.0, 7.0), (45.02, 7.02));
        assert!((p.length(a, b) - LegPath::GreatCircle.length(a, b)).abs() < 1e-3);
        assert!((p.bearing(a, b) - LegPath::GreatCircle.bearing(a, b)).abs() < 0.01);
    }
}
