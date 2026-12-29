//! MAVLink's command numbers (<https://mavlink.io/en/messages/common.html#mav_commands>), by their
//! names there without `MAV_CMD_`. Held to the `mavlink` crate's by a test in `mcs-vehicle`
//! (`demo/plane.rs`); what each means in a mission is in `mission_commands`.

pub const NAV_WAYPOINT: u16 = 16;
pub const NAV_LOITER_UNLIM: u16 = 17;
pub const NAV_LOITER_TURNS: u16 = 18;
pub const NAV_LOITER_TIME: u16 = 19;
pub const NAV_RETURN_TO_LAUNCH: u16 = 20;
pub const NAV_LAND: u16 = 21;
pub const NAV_TAKEOFF: u16 = 22;
pub const NAV_CONTINUE_AND_CHANGE_ALT: u16 = 30;
pub const NAV_LOITER_TO_ALT: u16 = 31;
pub const NAV_SPLINE_WAYPOINT: u16 = 82;
pub const NAV_VTOL_TAKEOFF: u16 = 84;
pub const NAV_VTOL_LAND: u16 = 85;
/// Up to here a command goes somewhere; the ones after it are done at once.
pub const NAV_LAST: u16 = 95;
/// Param 1 is the mission sequence number it jumps to.
pub const DO_JUMP: u16 = 177;
pub const DO_CHANGE_SPEED: u16 = 178;
pub const DO_SET_CAM_TRIGG_DIST: u16 = 206;
/// Param 1 = 1: restart the autopilot.
pub const PREFLIGHT_REBOOT_SHUTDOWN: u16 = 246;
pub const NAV_FENCE_RETURN_POINT: u16 = 5000;
pub const NAV_FENCE_POLYGON_VERTEX_INCLUSION: u16 = 5001;
pub const NAV_FENCE_POLYGON_VERTEX_EXCLUSION: u16 = 5002;
pub const NAV_FENCE_CIRCLE_INCLUSION: u16 = 5003;
pub const NAV_FENCE_CIRCLE_EXCLUSION: u16 = 5004;
pub const NAV_RALLY_POINT: u16 = 5100;
