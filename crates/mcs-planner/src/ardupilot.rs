//! Numbers that are ArduPilot's, not MCS's: how a mission is flown depends on them, so they change
//! only when ArduPilot does. Checked against its source (master, December 2026); the file each is
//! in is named. Parameters' defaults stand in until the vehicle's own are read.

pub mod plane {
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
}

/// All in config.h.
pub mod copter {
    /// RTL_ALT_M's default, m above home.
    pub const RTL_ALT_M: f64 = 15.0;
    /// RTL_CONE_SLOPE's default.
    pub const RTL_CONE_SLOPE: f64 = 3.0;
    /// The lowest RTL altitude, m.
    pub const RTL_ALT_MIN_M: f64 = 0.3;
    /// A cone slope less than this is no cone.
    pub const RTL_MIN_CONE_SLOPE: f64 = 0.5;
}
