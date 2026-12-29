//! MAVLink's frames of mission items (<https://mavlink.io/en/messages/common.html#MAV_FRAME>), by
//! their names there without `MAV_FRAME_`. A mission has the plain frames only, not the `_INT` ones.

/// Altitude above mean sea level.
pub const GLOBAL: u8 = 0;
/// Altitude above home.
pub const GLOBAL_RELATIVE_ALT: u8 = 3;
/// Altitude above the ground.
pub const GLOBAL_TERRAIN_ALT: u8 = 10;
