//! Numbers and math that are ArduPilot's, not MCS's: how a mission is flown depends on them, so they change
//! only when ArduPilot does. Checked against its source (master, December 2026); the file each is
//! in is named. Parameters' defaults stand in until the vehicle's own are read.

/// The least a degree of longitude is taken to shrink to toward a pole (Location.cpp,
/// longitude_scale).
const LONGITUDE_SCALE_MIN: f64 = 0.01;

/// How long a degree of longitude is taken to be between two latitudes, of one of latitude.
fn longitude_scale(a: f64, b: f64) -> f64 {
    f64::midpoint(a, b).to_radians().cos().max(LONGITUDE_SCALE_MIN)
}

pub mod plane {
    use mcs_geo::{LatLon, wrap_lon, wrap180};

    use super::longitude_scale;

    /// WP_LOITER_RAD's default, m; also flown when that is 1 m or less (config.h,
    /// LOITER_RADIUS_DEFAULT; navigation.cpp).
    pub const LOITER_RADIUS_DEFAULT_M: f64 = 60.0;
    /// The largest loiter radius a mission item keeps, m: 255 steps of 10 (AP_Mission.cpp).
    pub const LOITER_RADIUS_MAX_M: f64 = 2550.0;
    /// ALT_SLOPE_MIN's default, m: a smaller altitude change isn't sloped (Parameters.cpp). Before
    /// 4.7 it is GLIDE_SLOPE_MIN, with the same default.
    pub const ALT_SLOPE_MIN_M: f64 = 15.0;
    /// RTL_ALTITUDE's default, m above home (config.h, ALT_HOLD_HOME). Before 4.5 it is ALT_HOLD_RTL,
    /// in cm, the same height (ReleaseNotes.txt).
    pub const RTL_ALTITUDE_M: f64 = 100.0;
    /// FLIGHT_OPTIONS bit 14: in AUTO, climb to the next waypoint's altitude immediately (defines.h,
    /// IMMEDIATE_CLIMB_IN_AUTO).
    pub const IMMEDIATE_CLIMB_IN_AUTO: u32 = 1 << 14;

    /// The point a fraction `t` of the way along the line a plane steers to between two waypoints; the
    /// ends come back as given. Neither a great circle nor quite a rhumb line: the leg and the aircraft
    /// are each measured flat from `a`, north and east, with the cosine of the latitude half way
    /// between the two (AP_L1_Control.cpp, update_waypoint; Location.cpp, get_distance_NE; the same
    /// in 4.7.3). The line is where both point the same way. SITL 4.7.3 stayed within 1 m of it at 60°
    /// and at 89.3° north.
    ///
    /// Only Plane's: Copter's and Rover's is [`super::copter::leg_point`].
    pub fn leg_point(a: LatLon, b: LatLon, t: f64) -> LatLon {
        if t <= 0.0 {
            return (a.0, wrap_lon(a.1));
        }
        if t >= 1.0 {
            return (b.0, wrap_lon(b.1));
        }
        let lat = a.0 + (b.0 - a.0) * t;
        (
            lat,
            wrap_lon(a.1 + wrap180(b.1 - a.1) * t * longitude_scale(a.0, b.0) / longitude_scale(a.0, lat)),
        )
    }
}

/// The numbers are in config.h.
pub mod copter {
    use mcs_geo::{LatLon, wrap_lon, wrap180};

    use super::longitude_scale;

    /// RTL_ALT_M's default, m above home.
    pub const RTL_ALT_M: f64 = 15.0;
    /// RTL_CONE_SLOPE's default.
    pub const RTL_CONE_SLOPE: f64 = 3.0;
    /// The lowest RTL altitude, m.
    pub const RTL_ALT_MIN_M: f64 = 0.3;
    /// A cone slope less than this is no cone.
    pub const RTL_MIN_CONE_SLOPE: f64 = 0.5;

    /// The point a fraction `t` of the way along the line a copter flies between two waypoints (not a
    /// spline or an arc); the ends come back as given. Both are measured flat from the EKF's `origin`,
    /// north and east, with the cosine of the latitude half way between it and them, and the line is
    /// straight in that (Location.cpp, get_vector_xy_from_origin_NE_cm; AC_WPNav.cpp,
    /// get_vector_NED_m; the same in 4.6.3 and 4.7.3). The EKF measures the copter alike
    /// (AP_NavEKF3_PosVelFusion.cpp). From the origin itself it is Plane's line.
    ///
    /// Rover's too: it converts its waypoints the same way (AR_WPNav.cpp). In SITL 4.7.3 both stayed
    /// within 3 m of it at 60° and at 89.3° north, there also going the long way round.
    pub fn leg_point(origin: LatLon, a: LatLon, b: LatLon, t: f64) -> LatLon {
        if t <= 0.0 {
            return (a.0, wrap_lon(a.1));
        }
        if t >= 1.0 {
            return (b.0, wrap_lon(b.1));
        }
        // In degrees of latitude: their length in meters cancels out.
        let east = |p: LatLon| wrap180(p.1 - origin.1) * longitude_scale(origin.0, p.0);
        let lat = a.0 + (b.0 - a.0) * t;
        let e = east(a) + (east(b) - east(a)) * t;
        (lat, wrap_lon(origin.1 + e / longitude_scale(origin.0, lat)))
    }
}

#[cfg(test)]
mod tests {
    use mcs_geo::{LatLon, distance_m, great_circle_point};

    use super::{copter, plane};

    #[test]
    fn a_leg_goes_the_short_way() {
        let (a, b) = ((50.0, 170.0), (50.0, -170.0));
        for p in [plane::leg_point(a, b, 0.75), copter::leg_point((49.0, 175.0), a, b, 0.75)] {
            assert!((p.0 - 50.0).abs() < 1e-9 && (p.1 + 175.0).abs() < 1e-9, "over 180°, along the parallel: {p:?}");
        }
        // The great circle goes over the pole; a plane goes round it.
        let (a, b) = ((83.0, 0.0), (83.0, 179.0));
        assert!(plane::leg_point(a, b, 0.5).0 < 83.1 && great_circle_point(a, b, 0.5).0 > 89.0);
    }

    #[test]
    fn a_copters_leg_depends_on_the_origin() {
        let (a, b): (LatLon, LatLon) = ((45.0, 7.0), (45.6, 8.0));
        let from = |origin| distance_m(copter::leg_point(origin, a, b, 0.5), plane::leg_point(a, b, 0.5));
        assert!(from(a) < 1e-3, "from the origin: a plane's, {}", from(a));
        assert!(from((44.0, 5.0)) > 1.0, "{}", from((44.0, 5.0)));
        assert_eq!(copter::leg_point((44.0, 5.0), a, b, 1.0), b);
    }
}
