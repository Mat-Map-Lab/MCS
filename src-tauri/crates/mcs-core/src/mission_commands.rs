//! Mission command catalogue for the PLAN editor, with **fixed-meaning columns**.
//!
//! Mission Planner relabels its P1..P4 columns depending on the selected command, so the same
//! column means "Delay" on one row and "Turns" on the next. MCS instead has a fixed set of
//! columns ([`FIELDS`]), each with one meaning and unit. Every command states which column maps
//! to which raw parameter slot (P1..P4) and for which vehicle families.
//!
//! Safety rules (enforced by the tests at the bottom):
//! * A column maps to at most one slot per command and vehicle family, and no slot is claimed
//!   by two columns for the same family.
//! * Every column id used by a command exists in [`FIELDS`] (one unit/meaning per id).
//! * The UI reads and writes parameters **only** through these mappings; slots a command does
//!   not map are never modified, so values loaded from files or vehicles are preserved.
//!
//! Parameter meanings follow the MAVLink spec and ArduPilot's mission handling (`AP_Mission`),
//! cross-checked against Mission Planner's per-vehicle labels (`mavcmd.xml`).

use serde::Serialize;

/// Vehicle families a mapping applies to (bit flags).
pub const PLANE: u8 = 1;
pub const COPTER: u8 = 2;
pub const ROVER: u8 = 4;
pub const SUB: u8 = 8;
pub const ALL: u8 = PLANE | COPTER | ROVER | SUB;

/// A fixed column of the waypoint table.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FieldDef {
    pub id: &'static str,
    /// Column heading (never changes).
    pub label: &'static str,
    pub hint: &'static str,
    /// Shown by default; others can be enabled in the column chooser.
    pub default_visible: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Choice {
    pub value: f64,
    pub label: &'static str,
}

/// "Column `field` of this command is stored in parameter slot `slot` (1-4)".
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ParamMap {
    pub field: &'static str,
    pub slot: u8,
    pub vehicles: u8,
    /// If non-empty the value must be one of these (shown as a dropdown).
    pub choices: &'static [Choice],
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandDef {
    pub id: u16,
    /// Short name shown in the Command column (Mission Planner's names, so files read the same).
    pub name: &'static str,
    pub description: &'static str,
    pub vehicles: u8,
    /// Lat/Lon columns are meaningful.
    pub has_location: bool,
    /// Alt column is meaningful.
    pub has_alt: bool,
    pub params: &'static [ParamMap],
}

pub const FIELDS: &[FieldDef] = &[
    FieldDef { id: "hold", label: "Hold (s)", hint: "Time to wait/loiter at this item, seconds", default_visible: true },
    FieldDef { id: "radius", label: "Radius (m)", hint: "Loiter radius in metres; negative = counter-clockwise", default_visible: true },
    FieldDef { id: "turns", label: "Turns", hint: "Number of loiter turns", default_visible: true },
    FieldDef { id: "speed", label: "Speed (m/s)", hint: "Target speed, m/s (-1 = no change)", default_visible: true },
    FieldDef { id: "jumpTo", label: "Jump to #", hint: "Mission item number to jump to", default_visible: true },
    FieldDef { id: "repeat", label: "Repeat", hint: "Repeat count (-1 = forever)", default_visible: true },
    FieldDef { id: "option", label: "Option", hint: "Command-specific choice (see dropdown)", default_visible: true },
    FieldDef { id: "yaw", label: "Yaw (°)", hint: "Heading in degrees", default_visible: false },
    FieldDef { id: "acceptRadius", label: "Accept radius (m)", hint: "Distance at which the waypoint counts as reached", default_visible: false },
    FieldDef { id: "passRadius", label: "Pass radius (m)", hint: "Fly past the waypoint by this distance (0 = through it)", default_visible: false },
    FieldDef { id: "exitTangent", label: "Exit tangent", hint: "Leave the loiter on the tangent toward the next waypoint", default_visible: false },
    FieldDef { id: "takeoffPitch", label: "Takeoff pitch (°)", hint: "Minimum pitch during takeoff", default_visible: false },
    FieldDef { id: "abortAlt", label: "Abort alt (m)", hint: "Altitude to climb to if the landing is aborted (0 = default)", default_visible: false },
    FieldDef { id: "speedType", label: "Speed type", hint: "Which speed DO_CHANGE_SPEED sets", default_visible: false },
    FieldDef { id: "throttle", label: "Throttle (%)", hint: "Throttle percent (-1 = no change)", default_visible: false },
    FieldDef { id: "channel", label: "Channel #", hint: "Servo / relay / gripper number", default_visible: false },
    FieldDef { id: "value", label: "Value / PWM", hint: "Servo PWM (µs) or relay state", default_visible: false },
    FieldDef { id: "cycle", label: "Cycle (s)", hint: "Time between repeats, seconds", default_visible: false },
    FieldDef { id: "distance", label: "Distance (m)", hint: "Distance in metres", default_visible: false },
    FieldDef { id: "yawRate", label: "Yaw rate (°/s)", hint: "Turn rate, degrees per second", default_visible: false },
    FieldDef { id: "direction", label: "Direction", hint: "Turn direction", default_visible: false },
    FieldDef { id: "relative", label: "Relative", hint: "Absolute heading or relative to current", default_visible: false },
];

const fn pm(field: &'static str, slot: u8, vehicles: u8) -> ParamMap {
    ParamMap { field, slot, vehicles, choices: &[] }
}
const fn pc(field: &'static str, slot: u8, vehicles: u8, choices: &'static [Choice]) -> ParamMap {
    ParamMap { field, slot, vehicles, choices }
}
const fn ch(value: f64, label: &'static str) -> Choice {
    Choice { value, label }
}

const ON_OFF: &[Choice] = &[ch(0.0, "0 Disable"), ch(1.0, "1 Enable")];
const SPEED_TYPES: &[Choice] = &[
    ch(0.0, "0 Airspeed"),
    ch(1.0, "1 Ground speed"),
    ch(2.0, "2 Climb speed"),
    ch(3.0, "3 Descent speed"),
];

pub const COMMANDS: &[CommandDef] = &[
    // ---------------------------------------------------------------- navigation
    CommandDef {
        id: 16, name: "WAYPOINT", description: "Fly to a position",
        vehicles: ALL, has_location: true, has_alt: true,
        params: &[pm("hold", 1, COPTER | ROVER | SUB), pm("acceptRadius", 2, PLANE), pm("passRadius", 3, PLANE)],
    },
    CommandDef {
        id: 82, name: "SPLINE_WAYPOINT", description: "Fly to a position along a smooth curve",
        vehicles: COPTER, has_location: true, has_alt: true,
        params: &[pm("hold", 1, COPTER)],
    },
    CommandDef {
        id: 17, name: "LOITER_UNLIM", description: "Loiter at a position until the mode changes",
        vehicles: ALL, has_location: true, has_alt: true,
        params: &[pm("radius", 3, PLANE)],
    },
    CommandDef {
        id: 18, name: "LOITER_TURNS", description: "Circle a position a number of times",
        vehicles: ALL, has_location: true, has_alt: true,
        params: &[pm("turns", 1, ALL), pm("radius", 3, PLANE | COPTER | ROVER), pm("exitTangent", 4, PLANE)],
    },
    CommandDef {
        id: 19, name: "LOITER_TIME", description: "Loiter at a position for a time",
        vehicles: ALL, has_location: true, has_alt: true,
        params: &[pm("hold", 1, ALL), pm("radius", 3, PLANE), pm("exitTangent", 4, PLANE)],
    },
    CommandDef {
        id: 31, name: "LOITER_TO_ALT", description: "Circle a position until reaching the altitude",
        vehicles: PLANE, has_location: true, has_alt: true,
        params: &[pm("radius", 2, PLANE), pm("exitTangent", 4, PLANE)],
    },
    CommandDef {
        id: 20, name: "RETURN_TO_LAUNCH", description: "Return to home (or a rally point)",
        vehicles: ALL, has_location: false, has_alt: false, params: &[],
    },
    CommandDef {
        id: 21, name: "LAND", description: "Land at a position (0,0 = here)",
        vehicles: PLANE | COPTER, has_location: true, has_alt: true,
        params: &[pm("abortAlt", 1, PLANE)],
    },
    CommandDef {
        id: 22, name: "TAKEOFF", description: "Take off to the altitude",
        vehicles: PLANE | COPTER, has_location: false, has_alt: true,
        params: &[pm("takeoffPitch", 1, PLANE)],
    },
    CommandDef {
        id: 84, name: "VTOL_TAKEOFF", description: "QuadPlane: vertical takeoff to the altitude",
        vehicles: PLANE, has_location: false, has_alt: true, params: &[],
    },
    CommandDef {
        id: 85, name: "VTOL_LAND", description: "QuadPlane: vertical landing at a position",
        vehicles: PLANE, has_location: true, has_alt: true, params: &[],
    },
    CommandDef {
        id: 30, name: "CONTINUE_AND_CHANGE_ALT", description: "Keep heading and change altitude",
        vehicles: PLANE, has_location: false, has_alt: true, params: &[],
    },
    CommandDef {
        id: 93, name: "DELAY", description: "Wait for a number of seconds before the next command",
        vehicles: ALL, has_location: false, has_alt: false,
        params: &[pm("hold", 1, ALL)],
    },
    // ---------------------------------------------------------------- conditions
    CommandDef {
        id: 112, name: "CONDITION_DELAY", description: "Delay the next DO command by seconds",
        vehicles: ALL, has_location: false, has_alt: false,
        params: &[pm("hold", 1, ALL)],
    },
    CommandDef {
        id: 114, name: "CONDITION_DISTANCE", description: "Delay the next DO command until within a distance of the next waypoint",
        vehicles: ALL, has_location: false, has_alt: false,
        params: &[pm("distance", 1, ALL)],
    },
    CommandDef {
        id: 115, name: "CONDITION_YAW", description: "Turn to a heading",
        vehicles: COPTER | ROVER | SUB, has_location: false, has_alt: false,
        params: &[
            pm("yaw", 1, COPTER | ROVER | SUB),
            pm("yawRate", 2, COPTER | ROVER | SUB),
            pc("direction", 3, COPTER | ROVER | SUB, &[ch(-1.0, "-1 Counter-clockwise"), ch(1.0, "1 Clockwise")]),
            pc("relative", 4, COPTER | ROVER | SUB, &[ch(0.0, "0 Absolute"), ch(1.0, "1 Relative")]),
        ],
    },
    // ---------------------------------------------------------------- DO commands
    CommandDef {
        id: 177, name: "DO_JUMP", description: "Jump to a mission item, a number of times",
        vehicles: ALL, has_location: false, has_alt: false,
        params: &[pm("jumpTo", 1, ALL), pm("repeat", 2, ALL)],
    },
    CommandDef {
        id: 178, name: "DO_CHANGE_SPEED", description: "Change the target speed and/or throttle",
        vehicles: ALL, has_location: false, has_alt: false,
        params: &[pc("speedType", 1, ALL, SPEED_TYPES), pm("speed", 2, ALL), pm("throttle", 3, PLANE)],
    },
    CommandDef {
        id: 179, name: "DO_SET_HOME", description: "Set home to the current or a given position",
        vehicles: ALL, has_location: true, has_alt: true,
        params: &[pc("option", 1, ALL, &[ch(0.0, "0 Use given position"), ch(1.0, "1 Use current position")])],
    },
    CommandDef {
        id: 189, name: "DO_LAND_START", description: "Marks the start of a landing sequence",
        vehicles: PLANE | COPTER, has_location: true, has_alt: true, params: &[],
    },
    CommandDef {
        id: 181, name: "DO_SET_RELAY", description: "Turn a relay on or off",
        vehicles: ALL, has_location: false, has_alt: false,
        params: &[pm("channel", 1, ALL), pc("value", 2, ALL, &[ch(0.0, "0 Off"), ch(1.0, "1 On")])],
    },
    CommandDef {
        id: 182, name: "DO_REPEAT_RELAY", description: "Toggle a relay repeatedly",
        vehicles: ALL, has_location: false, has_alt: false,
        params: &[pm("channel", 1, ALL), pm("repeat", 2, ALL), pm("cycle", 3, ALL)],
    },
    CommandDef {
        id: 183, name: "DO_SET_SERVO", description: "Set a servo output to a PWM value",
        vehicles: ALL, has_location: false, has_alt: false,
        params: &[pm("channel", 1, ALL), pm("value", 2, ALL)],
    },
    CommandDef {
        id: 184, name: "DO_REPEAT_SERVO", description: "Move a servo back and forth repeatedly",
        vehicles: ALL, has_location: false, has_alt: false,
        params: &[pm("channel", 1, ALL), pm("value", 2, ALL), pm("repeat", 3, ALL), pm("cycle", 4, ALL)],
    },
    CommandDef {
        id: 206, name: "DO_SET_CAM_TRIGG_DIST", description: "Trigger the camera every N metres (0 = stop)",
        vehicles: ALL, has_location: false, has_alt: false,
        params: &[pm("distance", 1, ALL)],
    },
    CommandDef {
        id: 195, name: "DO_SET_ROI_LOCATION", description: "Point the camera/gimbal at a position",
        vehicles: ALL, has_location: true, has_alt: true, params: &[],
    },
    CommandDef {
        id: 197, name: "DO_SET_ROI_NONE", description: "Stop pointing at a region of interest",
        vehicles: ALL, has_location: false, has_alt: false, params: &[],
    },
    CommandDef {
        id: 207, name: "DO_FENCE_ENABLE", description: "Enable or disable the geofence",
        vehicles: ALL, has_location: false, has_alt: false,
        params: &[pc("option", 1, ALL, &[ch(0.0, "0 Disable"), ch(1.0, "1 Enable"), ch(2.0, "2 Disable floor only")])],
    },
    CommandDef {
        id: 208, name: "DO_PARACHUTE", description: "Arm, disarm or release the parachute",
        vehicles: PLANE | COPTER, has_location: false, has_alt: false,
        params: &[pc("option", 1, PLANE | COPTER, &[ch(0.0, "0 Disable"), ch(1.0, "1 Enable"), ch(2.0, "2 Release")])],
    },
    CommandDef {
        id: 211, name: "DO_GRIPPER", description: "Release or grab with a gripper",
        vehicles: ALL, has_location: false, has_alt: false,
        params: &[pm("channel", 1, ALL), pc("option", 2, ALL, &[ch(0.0, "0 Release"), ch(1.0, "1 Grab")])],
    },
    CommandDef {
        id: 210, name: "DO_INVERTED_FLIGHT", description: "Fly upside down",
        vehicles: PLANE, has_location: false, has_alt: false,
        params: &[pc("option", 1, PLANE, &[ch(0.0, "0 Normal"), ch(1.0, "1 Inverted")])],
    },
    CommandDef {
        id: 212, name: "DO_AUTOTUNE_ENABLE", description: "Turn autotune on or off",
        vehicles: PLANE, has_location: false, has_alt: false,
        params: &[pc("option", 1, PLANE, ON_OFF)],
    },
    CommandDef {
        id: 3000, name: "DO_VTOL_TRANSITION", description: "QuadPlane: switch between hover and forward flight",
        vehicles: PLANE, has_location: false, has_alt: false,
        params: &[pc("option", 1, PLANE, &[ch(3.0, "3 Multicopter (hover)"), ch(4.0, "4 Fixed wing")])],
    },
];

pub fn command(id: u16) -> Option<&'static CommandDef> {
    COMMANDS.iter().find(|c| c.id == id)
}

/// The full catalogue, for the UI.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Catalogue {
    pub fields: &'static [FieldDef],
    pub commands: &'static [CommandDef],
}

pub fn catalogue() -> Catalogue {
    Catalogue { fields: FIELDS, commands: COMMANDS }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mavlink::dialects::ardupilotmega::MavCmd;
    use num_traits::FromPrimitive;
    use std::collections::HashSet;

    #[test]
    fn command_ids_are_unique_and_valid_mavlink() {
        let mut seen = HashSet::new();
        for c in COMMANDS {
            assert!(seen.insert(c.id), "duplicate command id {}", c.id);
            assert!(MavCmd::from_u16(c.id).is_some(), "{} ({}) is not a MAVLink command", c.name, c.id);
        }
    }

    #[test]
    fn field_ids_are_unique_and_every_mapping_uses_a_known_field() {
        let mut ids = HashSet::new();
        for f in FIELDS {
            assert!(ids.insert(f.id), "duplicate field id {}", f.id);
        }
        for c in COMMANDS {
            for p in c.params {
                assert!(ids.contains(p.field), "{}: unknown field {}", c.name, p.field);
            }
        }
    }

    #[test]
    fn no_slot_or_field_is_mapped_twice_for_any_vehicle() {
        for c in COMMANDS {
            for veh in [PLANE, COPTER, ROVER, SUB] {
                let active: Vec<&ParamMap> = c.params.iter().filter(|p| p.vehicles & veh != 0).collect();
                let mut slots = HashSet::new();
                let mut fields = HashSet::new();
                for p in &active {
                    assert!((1..=4).contains(&p.slot), "{}: slot {} out of range", c.name, p.slot);
                    assert!(slots.insert(p.slot), "{}: slot P{} mapped twice for vehicle {veh}", c.name, p.slot);
                    assert!(fields.insert(p.field), "{}: field {} mapped twice for vehicle {veh}", c.name, p.field);
                }
            }
        }
    }

    #[test]
    fn mappings_only_apply_to_vehicles_that_support_the_command() {
        for c in COMMANDS {
            for p in c.params {
                assert_eq!(p.vehicles & !c.vehicles, 0, "{}: {} maps for a vehicle the command doesn't support", c.name, p.field);
            }
        }
    }

    #[test]
    fn spot_check_known_meanings() {
        // Values that would be dangerous to get wrong.
        let slot = |cmd: u16, field: &str, veh: u8| {
            command(cmd).unwrap().params.iter().find(|p| p.field == field && p.vehicles & veh != 0).map(|p| p.slot)
        };
        assert_eq!(slot(177, "jumpTo", COPTER), Some(1)); // DO_JUMP target is param1
        assert_eq!(slot(177, "repeat", COPTER), Some(2));
        assert_eq!(slot(18, "turns", PLANE), Some(1)); // LOITER_TURNS
        assert_eq!(slot(18, "radius", PLANE), Some(3));
        assert_eq!(slot(31, "radius", PLANE), Some(2)); // LOITER_TO_ALT radius is param2
        assert_eq!(slot(178, "speed", PLANE), Some(2)); // DO_CHANGE_SPEED speed is param2
        assert_eq!(slot(183, "value", ROVER), Some(2)); // DO_SET_SERVO PWM is param2
        assert_eq!(slot(16, "hold", PLANE), None); // ArduPlane ignores waypoint hold
    }
}
