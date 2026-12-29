//! Numbers that are ArduPilot's, not MCS's: they have to match it, so they change only when it does.
//! Checked against its source (master, December 2026); the file each is in is named. How missions
//! are flown has its own in `mcs_planner::ardupilot`; MAVLink's numbers are in `mcs_mission::mav_cmd`.

/// Meters per 1e-7° of latitude in its flat-earth math (AP_Math/definitions.h, LATLON_TO_M).
pub const M_PER_E7: f64 = 0.011_131_884_502_145_034;
/// What MAV_CMD_FLASH_BOOTLOADER's param 5 has to be (GCS_Common.cpp).
pub const FLASH_BOOTLOADER_MAGIC: f32 = 290_876.0;
/// RC input channels it reads (RC_Channel.h, NUM_RC_CHANNELS).
pub const RC_CHANNELS: usize = 16;
/// SERIAL_PASSTIMO's documented top, s (AP_SerialManager.cpp).
pub const SERIAL_PASSTIMO_MAX_S: u8 = 120;

/// The accelerometers' and gyros' check before arming (AP_Arming.cpp).
pub mod arming {
    /// ARMING_ACCTHRESH's default, m/s².
    pub const ACCTHRESH: f64 = 0.75;
    /// How long every sample must agree, ms.
    pub const IMU_CONSISTENT_MS: f64 = 10_000.0;
}

/// Ids of the log's EV messages (AP_Logger.h, LogEvent).
pub mod log_event {
    pub const ARMED: f64 = 10.0;
    pub const DISARMED: f64 = 11.0;
    pub const AUTO_ARMED: f64 = 15.0;
}

/// Bits of XKF4's / NKF4's SS that have another number in MAVLink (AP_Nav_Common.h,
/// nav_filter_status).
pub mod filter_status {
    pub const GPS_GLITCHING: u32 = 1 << 14;
    pub const INITALIZED: u32 = 1 << 16;
}

/// SERIALn_PROTOCOL (AP_SerialManager.h).
pub mod serial_protocol {
    pub const SLCAN: f64 = 22.0;
    pub const MSP: f64 = 32.0;
    pub const DJI_FPV: f64 = 33.0;
}

/// OSD_TYPE and OSD_TYPE2 (AP_OSD.h).
pub mod osd_type {
    /// The goggles draw the items themselves.
    pub const MSP: f64 = 3.0;
    /// The only one with HD text resolutions.
    pub const MSP_DISPLAYPORT: f64 = 5.0;
}

pub mod plane {
    /// Mode numbers (mode.h); MANUAL is Rover's too.
    pub const MODE_MANUAL: u32 = 0;
    pub const MODE_QSTABILIZE: u32 = 17;
    /// Longest motor test, s, and most motors in one (motor_test.cpp).
    pub const MOTOR_TEST_MAX_S: f32 = 30.0;
    pub const MOTOR_TEST_MAX_COUNT: u8 = 8;
}

pub mod copter {
    /// Longest motor test, s (motor_test.cpp, MOTOR_TEST_TIMEOUT_SEC).
    pub const MOTOR_TEST_MAX_S: f32 = 600.0;
}
