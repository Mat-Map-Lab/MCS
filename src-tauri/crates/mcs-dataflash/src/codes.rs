//! The names of ArduPilot's logged error subsystems and codes (ERR) and events (EV), and how
//! serious each is. The numbers and names are ArduPilot's (libraries/AP_Logger/AP_Logger.h:
//! LogErrorSubsystem, LogErrorCode, LogEvent), which only ever adds to them.

/// MAVLink severities, as a .tlog's STATUSTEXT gives them.
const ERROR: u8 = 3;
const WARNING: u8 = 4;
const NOTICE: u8 = 5;
const INFO: u8 = 6;

/// An error subsystem's name (ERR.Subsys).
pub fn subsystem(n: u8) -> Option<&'static str> {
    Some(match n {
        1 => "MAIN",
        2 => "RADIO",
        3 => "COMPASS",
        4 => "OPTFLOW",
        5 => "FAILSAFE_RADIO",
        6 => "FAILSAFE_BATT",
        7 => "FAILSAFE_GPS",
        8 => "FAILSAFE_GCS",
        9 => "FAILSAFE_FENCE",
        10 => "FLIGHT_MODE",
        11 => "GPS",
        12 => "CRASH_CHECK",
        13 => "FLIP",
        14 => "AUTOTUNE",
        15 => "PARACHUTES",
        16 => "EKFCHECK",
        17 => "FAILSAFE_EKFINAV",
        18 => "BARO",
        19 => "CPU",
        20 => "FAILSAFE_ADSB",
        21 => "TERRAIN",
        22 => "NAVIGATION",
        23 => "FAILSAFE_TERRAIN",
        24 => "EKF_PRIMARY",
        25 => "THRUST_LOSS_CHECK",
        26 => "FAILSAFE_SENSORS",
        27 => "FAILSAFE_LEAK",
        28 => "PILOT_INPUT",
        29 => "FAILSAFE_VIBE",
        30 => "INTERNAL_ERROR",
        31 => "FAILSAFE_DEADRECKON",
        _ => return None,
    })
}

/// An error code's name (ERR.ECode): most codes mean something only for their subsystem.
pub fn error_code(subsystem: u8, code: u8) -> Option<&'static str> {
    let failsafe = matches!(subsystem, 5..=9 | 17 | 20 | 23 | 26 | 27 | 29 | 31);
    Some(match (subsystem, code) {
        (16, 0) => "EKFCHECK_VARIANCE_CLEARED",
        (_, 0) if failsafe => "FAILSAFE_RESOLVED",
        (_, 0) => "ERROR_RESOLVED",
        (_, 1) if failsafe => "FAILSAFE_OCCURRED",
        (1, 1) => "MAIN_INS_DELAY",
        (12, 1) => "CRASH_CHECK_CRASH",
        (12, 2) => "CRASH_CHECK_LOSS_OF_CONTROL",
        (30, 1) => "INTERNAL_ERRORS_DETECTED",
        (_, 1) => "FAILED_TO_INITIALISE",
        (2, 2) => "RADIO_LATE_FRAME",
        (13, 2) => "FLIP_ABANDONED",
        (21, 2) => "MISSING_TERRAIN_DATA",
        (22, 2) => "FAILED_TO_SET_DESTINATION",
        (22, 3) => "RESTARTED_RTL",
        (22, 4) => "FAILED_CIRCLE_INIT",
        (22, 5) => "DEST_OUTSIDE_FENCE",
        (22, 6) => "RTL_MISSING_RNGFND",
        (15, 2) => "PARACHUTE_TOO_LOW",
        (15, 3) => "PARACHUTE_LANDED",
        (16, 2) => "EKFCHECK_BAD_VARIANCE",
        (18, 2) => "BARO_GLITCH",
        (18, 3) => "BAD_DEPTH",
        (11, 2) => "GPS_GLITCH",
        (_, 4) => "UNHEALTHY",
        _ => return None,
    })
}

/// How serious an error is: a code 0 is the error cleared (a notice), any other an error.
pub fn error_severity(code: u8) -> u8 {
    if code == 0 { NOTICE } else { ERROR }
}

/// An event's name (EV.Id).
pub fn event(id: u8) -> Option<&'static str> {
    Some(match id {
        10 => "ARMED",
        11 => "DISARMED",
        15 => "AUTO_ARMED",
        17 => "LAND_COMPLETE_MAYBE",
        18 => "LAND_COMPLETE",
        19 => "LOST_GPS",
        21 => "FLIP_START",
        22 => "FLIP_END",
        25 => "SET_HOME",
        26 => "SET_SIMPLE_ON",
        27 => "SET_SIMPLE_OFF",
        28 => "NOT_LANDED",
        29 => "SET_SUPERSIMPLE_ON",
        30 => "AUTOTUNE_INITIALISED",
        31 => "AUTOTUNE_OFF",
        32 => "AUTOTUNE_RESTART",
        33 => "AUTOTUNE_SUCCESS",
        34 => "AUTOTUNE_FAILED",
        35 => "AUTOTUNE_REACHED_LIMIT",
        36 => "AUTOTUNE_PILOT_TESTING",
        37 => "AUTOTUNE_SAVEDGAINS",
        38 => "SAVE_TRIM",
        39 => "SAVEWP_ADD_WP",
        41 => "FENCE_ENABLE",
        42 => "FENCE_DISABLE",
        43 => "ACRO_TRAINER_OFF",
        44 => "ACRO_TRAINER_LEVELING",
        45 => "ACRO_TRAINER_LIMITED",
        46 => "GRIPPER_GRAB",
        47 => "GRIPPER_RELEASE",
        49 => "PARACHUTE_DISABLED",
        50 => "PARACHUTE_ENABLED",
        51 => "PARACHUTE_RELEASED",
        52 => "LANDING_GEAR_DEPLOYED",
        53 => "LANDING_GEAR_RETRACTED",
        54 => "MOTORS_EMERGENCY_STOPPED",
        55 => "MOTORS_EMERGENCY_STOP_CLEARED",
        56 => "MOTORS_INTERLOCK_DISABLED",
        57 => "MOTORS_INTERLOCK_ENABLED",
        58 => "ROTOR_RUNUP_COMPLETE",
        59 => "ROTOR_SPEED_BELOW_CRITICAL",
        60 => "EKF_ALT_RESET",
        61 => "LAND_CANCELLED_BY_PILOT",
        62 => "EKF_YAW_RESET",
        63 => "AVOIDANCE_ADSB_ENABLE",
        64 => "AVOIDANCE_ADSB_DISABLE",
        65 => "AVOIDANCE_PROXIMITY_ENABLE",
        66 => "AVOIDANCE_PROXIMITY_DISABLE",
        67 => "GPS_PRIMARY_CHANGED",
        71 => "ZIGZAG_STORE_A",
        72 => "ZIGZAG_STORE_B",
        73 => "LAND_REPO_ACTIVE",
        74 => "STANDBY_ENABLE",
        75 => "STANDBY_DISABLE",
        76 => "FENCE_ALT_MAX_ENABLE",
        77 => "FENCE_ALT_MAX_DISABLE",
        78 => "FENCE_CIRCLE_ENABLE",
        79 => "FENCE_CIRCLE_DISABLE",
        80 => "FENCE_ALT_MIN_ENABLE",
        81 => "FENCE_ALT_MIN_DISABLE",
        82 => "FENCE_POLYGON_ENABLE",
        83 => "FENCE_POLYGON_DISABLE",
        85 => "EK3_SOURCES_SET_TO_PRIMARY",
        86 => "EK3_SOURCES_SET_TO_SECONDARY",
        87 => "EK3_SOURCES_SET_TO_TERTIARY",
        90 => "AIRSPEED_PRIMARY_CHANGED",
        163 => "SURFACED",
        164 => "NOT_SURFACED",
        165 => "BOTTOMED",
        166 => "NOT_BOTTOMED",
        167 => "EKF_MAG_OFFSETS_SAVED",
        _ => return None,
    })
}

/// How serious an event is: losing GPS, a rotor too slow, an emergency stop, a parachute out or an
/// autotune failed are warnings; the rest information.
pub fn event_severity(id: u8) -> u8 {
    if matches!(id, 19 | 34 | 51 | 54 | 59) { WARNING } else { INFO }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_severities() {
        assert_eq!(subsystem(6), Some("FAILSAFE_BATT"));
        assert_eq!(error_code(6, 1), Some("FAILSAFE_OCCURRED"));
        assert_eq!(error_code(6, 0), Some("FAILSAFE_RESOLVED"));
        assert_eq!(error_code(16, 2), Some("EKFCHECK_BAD_VARIANCE"));
        assert_eq!(error_code(3, 1), Some("FAILED_TO_INITIALISE"));
        assert_eq!(error_code(3, 4), Some("UNHEALTHY"));
        assert_eq!(error_code(3, 9), None);
        assert_eq!((error_severity(0), error_severity(2)), (NOTICE, ERROR));
        assert_eq!((event(10), event(19), event(200)), (Some("ARMED"), Some("LOST_GPS"), None));
        assert_eq!((event_severity(10), event_severity(19)), (INFO, WARNING));
    }
}
