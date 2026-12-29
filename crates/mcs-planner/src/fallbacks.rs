//! Mission fields an item may leave to the autopilot: 0 there means "the firmware decides", and
//! the best guess at what the vehicle will fly is shown instead. As the app's
//! src/mission/fallbacks.ts. Each follows the firmware's own behavior (ArduPlane); add one only
//! where it really does it. Copter and Rover have none: a 0 loiter radius there is a 0 radius.

use crate::ardupilot::plane;
use mcs_mission::MissionItem;
use mcs_mission::mav_cmd;
use mcs_mission::mission_commands::{COPTER, PLANE};

use crate::plan::Item;

/// A vehicle parameter's value; None: not read.
pub type Lookup<'a> = &'a dyn Fn(&str) -> Option<f64>;

/// What a field left at 0 becomes.
#[derive(Clone, Debug, PartialEq)]
pub struct FallbackValue {
    /// In the field's own unit (SI) and sign (a negative loiter radius: counter-clockwise).
    pub value: f64,
    /// For the cell's hover text: where the value comes from.
    pub source: String,
}

enum Fallback {
    Param(&'static str),
    TakeoffPitch,
    AbortAlt,
}

fn fallback(command: u16, field: &str, family: u8) -> Option<Fallback> {
    match (command, field) {
        _ if family != PLANE => None,
        // LOITER_UNLIM, LOITER_TURNS, LOITER_TIME, LOITER_TO_ALT (a fence circle has none).
        (17..=19 | 31, "radius") => Some(Fallback::Param("WP_LOITER_RAD")),
        (mav_cmd::NAV_WAYPOINT, "acceptRadius") => Some(Fallback::Param("WP_RADIUS")),
        (mav_cmd::NAV_TAKEOFF, "takeoffPitch") => Some(Fallback::TakeoffPitch),
        (mav_cmd::NAV_LAND, "abortAlt") => Some(Fallback::AbortAlt),
        _ => None,
    }
}

/// The parameter `command`'s `field` falls back to when it is 0, for this vehicle family.
pub fn fallback_param(command: u16, field: &str, family: u8) -> Option<&'static str> {
    match fallback(command, field, family)? {
        Fallback::Param(name) => Some(name),
        _ => None,
    }
}

/// The firmware's default for a parameter a fallback reads, assumed until the vehicle's own is
/// read: drawn faint and said to be assumed, never saved.
pub fn assumed_param(name: &str) -> Option<f64> {
    (name == "WP_LOITER_RAD").then_some(plane::LOITER_RADIUS_DEFAULT_M)
}

/// ArduPlane never reads a LOITER_TIME radius (no room for it in its mission storage): it always
/// flies WP_LOITER_RAD, and only a negative value is used, as counter-clockwise.
pub fn radius_ignored(command: u16, field: &str, family: u8) -> bool {
    command == mav_cmd::NAV_LOITER_TIME && field == "radius" && family == PLANE
}

/// The radius (m) of a LOITER_TURNS as ArduPlane keeps it: whole tens of meters over 255 m, 2550 m
/// at most.
pub fn loiter_radius_flown(r: f64) -> f64 {
    if r > 255.0 { ((r / 10.0).floor() * 10.0).min(2550.0) } else { r }
}

fn plane_loiter(wp_loiter_rad: f64) -> f64 {
    let r = wp_loiter_rad.abs();
    if r <= 1.0 { plane::LOITER_RADIUS_DEFAULT_M } else { r }
}

/// A plane's LOITER_TIME radius says something the vehicle won't fly (marked in the table): a
/// radius over 1 m other than WP_LOITER_RAD's, or a positive one while WP_LOITER_RAD is negative
/// (still counter-clockwise). With WP_LOITER_RAD unknown, any radius over 1 m.
pub fn loiter_time_radius_misleads(value: f64, wp_loiter_rad: Option<f64>) -> bool {
    if value.abs() <= 1.0 {
        return false; // only the direction
    }
    // 0.05: a radius typed in feet comes back a little off.
    wp_loiter_rad.is_none_or(|p| (value.abs() - plane_loiter(p)).abs() > 0.05 || (value > 0.0 && p < 0.0))
}

/// The radius the vehicle flies, signed (negative: counter-clockwise), when it uses its parameter
/// instead of the item's `value`; None when it flies the item's own (or the parameter isn't known).
/// ArduPlane: a loiter radius of 1 m or less (and every LOITER_TIME) flies |WP_LOITER_RAD|,
/// counter-clockwise when the item's value or the parameter is negative; an acceptance radius of 0
/// is WP_RADIUS.
pub fn param_radius(command: u16, field: &str, family: u8, value: f64, param: Lookup) -> Option<f64> {
    let name = fallback_param(command, field, family)?;
    let loiter = field == "radius";
    if value != 0.0 && !(loiter && (radius_ignored(command, field, family) || value.abs() <= 1.0)) {
        return None;
    }
    let p = param(name).filter(|p| p.is_finite())?;
    Some(match loiter {
        false => p,
        true if value < 0.0 || p < 0.0 => -plane_loiter(p),
        true => plane_loiter(p),
    })
}

/// Height above home of a TAKEOFF, as ArduPlane takes it (Terrain: about the same).
fn above_home(it: &MissionItem, home: Option<&MissionItem>) -> f64 {
    let absolute = matches!(it.frame, 0 | 5);
    it.z - if absolute { home.map_or(0.0, |h| h.z) } else { 0.0 }
}

/// What row `row`'s `field` becomes when it is 0 (ask only then). None: no fallback, or its
/// parameter isn't known.
pub fn field_fallback(rows: &[Item], row: usize, home: Option<&MissionItem>, field: &str, family: u8, param: Lookup) -> Option<FallbackValue> {
    let command = rows.get(row)?.item.command;
    let (value, source) = match fallback(command, field, family)? {
        Fallback::TakeoffPitch => (4.0, "ArduPlane's default takeoff pitch".into()),
        Fallback::AbortAlt => match rows.iter().enumerate().take(row).rfind(|(_, r)| r.item.command == mav_cmd::NAV_TAKEOFF) {
            Some((i, r)) => (
                above_home(&r.item, home),
                format!("the altitude of the TAKEOFF before it (row {}), above home", i + 1),
            ),
            None => (
                30.0,
                "ArduPlane's default abort altitude (no takeoff in this mission; a takeoff earlier in the flight is used instead)".into(),
            ),
        },
        Fallback::Param(name) => match param_radius(command, field, family, 0.0, param) {
            Some(v) => (v, format!("the vehicle's {name} ({})", param(name)?)),
            None => {
                let v = param_radius(command, field, family, 0.0, &assumed_param)?;
                (v, format!("{name}'s default ({}), assumed until the vehicle's is read", assumed_param(name)?))
            }
        },
    };
    Some(FallbackValue { value, source })
}

/// The altitude (m above home) a plane returns to home at; negative: it keeps its own. Plane 4.5
/// renamed ALT_HOLD_RTL (cm) to RTL_ALTITUDE (m).
pub fn plane_rtl_altitude(param: Lookup) -> f64 {
    param("RTL_ALTITUDE")
        .or_else(|| param("ALT_HOLD_RTL").map(|cm| cm / 100.0))
        .unwrap_or(plane::RTL_ALTITUDE_M)
}

/// A plane takes a descent smaller than this (m) at once, not sloped along the leg; None: not a
/// plane. Plane 4.7 renamed GLIDE_SLOPE_MIN to ALT_SLOPE_MIN.
pub fn slope_min(family: u8, param: Lookup) -> Option<f64> {
    let own = || param("ALT_SLOPE_MIN").or_else(|| param("GLIDE_SLOPE_MIN"));
    (family == PLANE).then(|| own().unwrap_or(plane::ALT_SLOPE_MIN_M))
}

/// The parameters to read by name when a vehicle of this family connects: the fallbacks', and what
/// else the mission table and maps need.
pub fn fallback_params(family: u8) -> &'static [&'static str] {
    match family {
        PLANE => &[
            "WP_LOITER_RAD",
            "WP_RADIUS",
            // Terrain waypoints, and the clearance of small descents.
            "TERRAIN_ENABLE",
            "ALT_SLOPE_MIN",
            "GLIDE_SLOPE_MIN",
            // The leg back after a RETURN_TO_LAUNCH, to home or a rally point.
            "RTL_ALTITUDE",
            "ALT_HOLD_RTL",
            "RALLY_INCL_HOME",
            "RALLY_LIMIT_KM",
            // How many turns a LOITER_TO_ALT takes on the 3D maps.
            "TECS_CLMB_MAX",
            "TECS_SINK_MAX",
            "AIRSPEED_CRUISE",
            "TRIM_ARSPD_CM",
            // The steepest leg it can fly (`climb_limits`), under the newer and the older names.
            "PTCH_LIM_MAX_DEG",
            "PTCH_LIM_MIN_DEG",
            "LIM_PITCH_MAX",
            "LIM_PITCH_MIN",
            "TECS_PITCH_MAX",
            "TECS_PITCH_MIN",
        ],
        COPTER => &[
            "TERRAIN_ENABLE",
            "WPNAV_RFND_USE",
            // Copter 4.7 renamed RTL_ALT and RTL_CLIMB_MIN (cm) to .._M (m): both asked.
            "RTL_ALT",
            "RTL_ALT_M",
            "RTL_CLIMB_MIN",
            "RTL_CLIMB_MIN_M",
            "RTL_CONE_SLOPE",
            "RTL_ALT_TYPE",
            "RALLY_INCL_HOME",
            "RALLY_LIMIT_KM",
        ],
        _ => &[],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(command: u16, frame: u8, z: f64) -> Item {
        let item = MissionItem {
            command,
            frame,
            z,
            ..MissionItem::home(41.86, -87.6, 0.0)
        };
        Item {
            uid: 0,
            item,
            locks: vec![],
            survey: None,
            runway: None,
            tangent_entry: false,
            entry_point: false,
            poly: None,
        }
    }

    #[test]
    fn only_a_planes_fields_fall_back() {
        assert_eq!(fallback_param(mav_cmd::NAV_LOITER_TURNS, "radius", PLANE), Some("WP_LOITER_RAD"));
        assert_eq!(fallback_param(mav_cmd::NAV_WAYPOINT, "acceptRadius", PLANE), Some("WP_RADIUS"));
        assert_eq!(fallback_param(5004, "radius", PLANE), None); // a fence circle's 0 is just 0
        assert_eq!(fallback_param(mav_cmd::NAV_LOITER_TURNS, "radius", COPTER), None);
        assert!(radius_ignored(mav_cmd::NAV_LOITER_TIME, "radius", PLANE) && !radius_ignored(mav_cmd::NAV_LOITER_TIME, "radius", COPTER));
    }

    #[test]
    fn field_fallbacks() {
        let home = MissionItem::home(41.86, -87.6, 180.0);
        let get = |rows: &[Item], row, field, family| field_fallback(rows, row, Some(&home), field, family, &|_| None);
        let value = |rows: &[Item], row, field| get(rows, row, field, PLANE).map(|f| f.value);
        assert_eq!(value(&[row(mav_cmd::NAV_TAKEOFF, 3, 0.0)], 0, "takeoffPitch"), Some(4.0));
        assert_eq!(get(&[row(mav_cmd::NAV_TAKEOFF, 3, 0.0)], 0, "takeoffPitch", COPTER), None);
        let (land, wp) = (row(mav_cmd::NAV_LAND, 3, 0.0), row(mav_cmd::NAV_WAYPOINT, 3, 100.0));
        assert_eq!(
            value(&[row(mav_cmd::NAV_TAKEOFF, 3, 60.0), wp.clone(), land.clone()], 2, "abortAlt"),
            Some(60.0)
        );
        assert_eq!(value(&[row(mav_cmd::NAV_TAKEOFF, 0, 250.0), land.clone()], 1, "abortAlt"), Some(70.0));
        assert_eq!(value(&[land, row(mav_cmd::NAV_TAKEOFF, 3, 60.0)], 0, "abortAlt"), Some(30.0)); // only one before it
        assert_eq!(value(&[wp], 0, "acceptRadius"), None); // no default assumed

        let turns = [row(mav_cmd::NAV_LOITER_TURNS, 3, 100.0)];
        let text = |value, source: &str| Some(FallbackValue { value, source: source.into() });
        assert_eq!(
            get(&turns, 0, "radius", PLANE),
            text(60.0, "WP_LOITER_RAD's default (60), assumed until the vehicle's is read")
        );
        assert_eq!(
            field_fallback(&turns, 0, None, "radius", PLANE, &|_| Some(-80.0)),
            text(-80.0, "the vehicle's WP_LOITER_RAD (-80)")
        );
    }

    #[test]
    fn misleading_loiter_time_radius() {
        for v in [0.0, 1.0, -1.0, 80.0, -80.0, 80.0004] {
            assert!(!loiter_time_radius_misleads(v, Some(80.0)));
        }
        assert!(!loiter_time_radius_misleads(-60.0, Some(0.0))); // the plane flies 60 m
        assert!(loiter_time_radius_misleads(200.0, Some(80.0)));
        assert!(loiter_time_radius_misleads(80.0, Some(-80.0)) && !loiter_time_radius_misleads(-80.0, Some(-80.0)));
        assert!(loiter_time_radius_misleads(80.0, None));
    }
}
