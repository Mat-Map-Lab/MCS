//! Flight mode tables per firmware family.
//!
//! ArduPilot numbers match the FLTMODE1 / MODE1 parameter metadata that Mission Planner reads
//! (`reference-code/MissionPlanner-master/ParameterMetaDataBackup.xml`). PX4 modes are encoded the
//! way Mission Planner does it (`ExtLibs/ArduPilot/Common.cs`): `main_mode << 16 | sub_mode << 24`,
//! which is exactly the PX4 `custom_mode` value carried in HEARTBEAT.

use serde::{Deserialize, Serialize};

/// Which flight stack (and ArduPilot vehicle firmware) a vehicle runs. Decides mode tables,
/// HUD layout details and which commands make sense.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum Firmware {
    ArduPlane,
    ArduCopter,
    ArduRover,
    ArduSub,
    Px4,
    Unknown,
}

impl Firmware {
    /// The firmware an ArduPilot banner text names ("ArduPlane V4.5.7 (…)", logged in a .bin's MSG).
    pub fn from_banner(banner: &str) -> Firmware {
        match banner {
            b if b.starts_with("ArduPlane") => Firmware::ArduPlane,
            b if b.starts_with("ArduCopter") => Firmware::ArduCopter,
            b if b.starts_with("ArduRover") || b.starts_with("Rover V") => Firmware::ArduRover,
            b if b.starts_with("ArduSub") => Firmware::ArduSub,
            _ => Firmware::Unknown,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ModeInfo {
    pub number: u32,
    pub name: &'static str,
}

const fn m(number: u32, name: &'static str) -> ModeInfo {
    ModeInfo { number, name }
}

const PLANE: &[ModeInfo] = &[
    m(0, "Manual"),
    m(1, "Circle"),
    m(2, "Stabilize"),
    m(3, "Training"),
    m(4, "Acro"),
    m(5, "FBWA"),
    m(6, "FBWB"),
    m(7, "Cruise"),
    m(8, "Autotune"),
    m(10, "Auto"),
    m(11, "RTL"),
    m(12, "Loiter"),
    m(13, "Takeoff"),
    m(14, "Avoid_ADSB"),
    m(15, "Guided"),
    m(16, "Initialising"),
    m(17, "QStabilize"),
    m(18, "QHover"),
    m(19, "QLoiter"),
    m(20, "QLand"),
    m(21, "QRTL"),
    m(22, "QAutotune"),
    m(23, "QAcro"),
    m(24, "Thermal"),
    m(25, "Loiter to QLand"),
];

const COPTER: &[ModeInfo] = &[
    m(0, "Stabilize"),
    m(1, "Acro"),
    m(2, "AltHold"),
    m(3, "Auto"),
    m(4, "Guided"),
    m(5, "Loiter"),
    m(6, "RTL"),
    m(7, "Circle"),
    m(9, "Land"),
    m(11, "Drift"),
    m(13, "Sport"),
    m(14, "Flip"),
    m(15, "AutoTune"),
    m(16, "PosHold"),
    m(17, "Brake"),
    m(18, "Throw"),
    m(19, "Avoid_ADSB"),
    m(20, "Guided_NoGPS"),
    m(21, "Smart_RTL"),
    m(22, "FlowHold"),
    m(23, "Follow"),
    m(24, "ZigZag"),
    m(25, "SystemID"),
    m(26, "Heli_Autorotate"),
    m(27, "Auto RTL"),
];

const ROVER: &[ModeInfo] = &[
    m(0, "Manual"),
    m(1, "Acro"),
    m(3, "Steering"),
    m(4, "Hold"),
    m(5, "Loiter"),
    m(6, "Follow"),
    m(7, "Simple"),
    m(10, "Auto"),
    m(11, "RTL"),
    m(12, "SmartRTL"),
    m(15, "Guided"),
    m(16, "Initialising"),
];

const SUB: &[ModeInfo] = &[
    m(0, "Stabilize"),
    m(1, "Acro"),
    m(2, "AltHold"),
    m(3, "Auto"),
    m(4, "Guided"),
    m(7, "Circle"),
    m(9, "Surface"),
    m(16, "PosHold"),
    m(19, "Manual"),
];

pub(crate) const fn px4(main: u32, sub: u32) -> u32 {
    (main << 16) | (sub << 24)
}

// PX4 main modes: 1 manual, 2 altctl, 3 posctl, 4 auto, 5 acro, 6 offboard, 7 stabilized, 8 rattitude.
// PX4 auto sub-modes: 1 ready, 2 takeoff, 3 loiter, 4 mission, 5 rtl, 6 land.
const PX4: &[ModeInfo] = &[
    m(px4(1, 0), "Manual"),
    m(px4(5, 0), "Acro"),
    m(px4(7, 0), "Stabilized"),
    m(px4(8, 0), "Rattitude"),
    m(px4(2, 0), "Altitude Control"),
    m(px4(3, 0), "Position Control"),
    m(px4(6, 0), "Offboard Control"),
    m(px4(4, 1), "Auto: Ready"),
    m(px4(4, 2), "Auto: Takeoff"),
    m(px4(4, 3), "Loiter"),
    m(px4(4, 4), "Auto"),
    m(px4(4, 5), "RTL"),
    m(px4(4, 6), "Auto: Landing"),
];

/// PX4 modes a vehicle can be in that MCS doesn't offer to select (PX4 enters them itself, or by
/// another command), named as PX4 does (its `nav_state_names`; numbers: px4_custom_mode.h).
const PX4_OTHER: &[ModeInfo] = &[
    m(px4(3, 1), "Orbit"),
    m(px4(3, 2), "Position Slow"),
    m(px4(4, 7), "Return to Ground Station"),
    m(px4(4, 8), "Follow Target"),
    m(px4(4, 9), "Precision Landing"),
    m(px4(4, 10), "VTOL Takeoff"),
    m(px4(4, 11), "External 1"),
    m(px4(4, 12), "External 2"),
    m(px4(4, 13), "External 3"),
    m(px4(4, 14), "External 4"),
    m(px4(4, 15), "External 5"),
    m(px4(4, 16), "External 6"),
    m(px4(4, 17), "External 7"),
    m(px4(4, 18), "External 8"),
    m(px4(4, 19), "Guided Course"),
    m(px4(4, 20), "Descend"),
    m(px4(10, 0), "Termination"),
    m(px4(11, 0), "Altitude Cruise"),
    m(px4(12, 0), "Manual Parking"),
];

/// All selectable modes for a firmware family (empty for unknown).
pub fn modes(fw: Firmware) -> &'static [ModeInfo] {
    match fw {
        Firmware::ArduPlane => PLANE,
        Firmware::ArduCopter => COPTER,
        Firmware::ArduRover => ROVER,
        Firmware::ArduSub => SUB,
        Firmware::Px4 => PX4,
        Firmware::Unknown => &[],
    }
}

/// Human readable mode name; falls back to "Mode N" for numbers we don't know.
pub fn mode_name(fw: Firmware, custom_mode: u32) -> String {
    // PX4 sets reserved low bits occasionally; only main/sub bytes identify the mode.
    let key = if fw == Firmware::Px4 { custom_mode & 0xFFFF_0000 } else { custom_mode };
    let others = if fw == Firmware::Px4 { PX4_OTHER } else { &[] };
    modes(fw)
        .iter()
        .chain(others)
        .find(|mi| mi.number == key)
        .map(|mi| mi.name.to_string())
        .unwrap_or_else(|| format!("Mode {custom_mode}"))
}

/// Mode number used for "RTL" by each firmware, if it has one.
pub fn rtl_mode(fw: Firmware) -> Option<u32> {
    match fw {
        Firmware::ArduPlane | Firmware::ArduRover => Some(11),
        Firmware::ArduCopter => Some(6),
        Firmware::Px4 => Some(px4(4, 5)),
        Firmware::ArduSub | Firmware::Unknown => None,
    }
}

/// The mode a "fly to this point" target is flown in: ArduPilot's Guided. (PX4 has no such
/// mode number; it would take MAV_CMD_DO_REPOSITION instead, not supported yet.)
pub fn guided_mode(fw: Firmware) -> Option<u32> {
    match fw {
        Firmware::ArduPlane | Firmware::ArduRover => Some(15),
        Firmware::ArduCopter | Firmware::ArduSub => Some(4),
        Firmware::Px4 | Firmware::Unknown => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guided_is_guided_on_every_ardupilot_vehicle() {
        for fw in [Firmware::ArduPlane, Firmware::ArduCopter, Firmware::ArduRover, Firmware::ArduSub] {
            assert_eq!(mode_name(fw, guided_mode(fw).unwrap()), "Guided", "{fw:?}");
        }
        assert_eq!(guided_mode(Firmware::Px4), None);
    }

    #[test]
    fn known_and_unknown_modes() {
        assert_eq!(mode_name(Firmware::ArduPlane, 19), "QLoiter");
        assert_eq!(mode_name(Firmware::ArduCopter, 6), "RTL");
        assert_eq!(mode_name(Firmware::ArduRover, 99), "Mode 99");
        assert_eq!(mode_name(Firmware::Px4, px4(4, 4)), "Auto");
        assert_eq!(mode_name(Firmware::Px4, px4(3, 1)), "Orbit");
        assert!(!modes(Firmware::Px4).iter().any(|m| m.name == "Orbit"), "named, not offered");
    }
}
