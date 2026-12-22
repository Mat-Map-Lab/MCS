//! MCS mission: the mission data model and what is done with it without a vehicle: the command
//! catalog of the waypoint table, `.mission`, `.waypoints` and QGroundControl `.plan` files,
//! KML / KMZ shapes.
//!
//! No I/O (no files, no network, no link): bytes and text in, values out. That is what lets the
//! web planner (`crates/mcs-web`, the GitHub Pages site) run this same code as WebAssembly. The
//! MAVLink mission protocol that moves these lists to and from a vehicle is in
//! `mcs_vehicle::mission`.

pub mod convert;
pub mod kml;
pub mod mission_commands;
pub mod missionfile;
pub mod qgcplan;
pub mod wpfile;

use serde::{Deserialize, Serialize};

/// Which of the vehicle's three lists a transfer is for. ArduPilot and PX4 store the mission,
/// the geofence and the rally points as separate lists, all moved with the same protocol.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "lowercase")]
pub enum MissionKind {
    Mission,
    Fence,
    Rally,
}

impl MissionKind {
    /// For messages: "mission", "fence", "rally points".
    pub fn noun(self) -> &'static str {
        match self {
            MissionKind::Mission => "mission",
            MissionKind::Fence => "fence",
            MissionKind::Rally => "rally points",
        }
    }
}

/// One mission item as the UI sees it. `x`/`y` are latitude/longitude in degrees for global
/// frames, or the raw param5/param6 for non-positional commands. `z` is altitude (m) / param7.
/// A parameter may be NaN (MAVLink's "not set": a vehicle or a QGroundControl plan can send
/// one); JSON has no NaN, so it travels as `null` and is read back as NaN.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct MissionItem {
    pub command: u16,
    pub frame: u8,
    #[serde(deserialize_with = "nan_if_null")]
    pub param1: f64,
    #[serde(deserialize_with = "nan_if_null")]
    pub param2: f64,
    #[serde(deserialize_with = "nan_if_null")]
    pub param3: f64,
    #[serde(deserialize_with = "nan_if_null")]
    pub param4: f64,
    #[serde(deserialize_with = "nan_if_null")]
    pub x: f64,
    #[serde(deserialize_with = "nan_if_null")]
    pub y: f64,
    #[serde(deserialize_with = "nan_if_null")]
    pub z: f64,
    pub autocontinue: bool,
}

/// A number, or `null` for NaN (how JSON carries a NaN written by serde_json or QGroundControl).
pub fn nan_if_null<'de, D: serde::Deserializer<'de>>(d: D) -> Result<f64, D::Error> {
    Ok(Option::<f64>::deserialize(d)?.unwrap_or(f64::NAN))
}

/// MAV_CMD_NAV_WAYPOINT.
const NAV_WAYPOINT: u16 = 16;
/// MAV_FRAME_GLOBAL (altitude above mean sea level).
const FRAME_GLOBAL: u8 = 0;

impl MissionItem {
    /// A plain waypoint (absolute frame) — used for home.
    pub fn home(lat: f64, lon: f64, alt_msl: f64) -> Self {
        MissionItem {
            command: NAV_WAYPOINT,
            frame: FRAME_GLOBAL,
            param1: 0.0,
            param2: 0.0,
            param3: 0.0,
            param4: 0.0,
            x: lat,
            y: lon,
            z: alt_msl,
            autocontinue: true,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct Mission {
    pub home: Option<MissionItem>,
    pub items: Vec<MissionItem>,
}

/// MAV_CMD_DO_JUMP: param 1 is the mission sequence number it jumps to.
pub const DO_JUMP: u16 = 177;

/// How a vehicle numbers its mission items, which a DO_JUMP's target is given in.
///
/// A plan always numbers them as ArduPilot does (home is item 0, the first row is 1, the row
/// number the waypoint table shows), whatever vehicle is connected, so a plan, a file and the
/// table mean the same row on every vehicle. PX4 has no home item (its first row is 0): its
/// targets are renumbered only where they move to or from a PX4 vehicle or its log.
pub fn jumps_from_px4(items: &mut [MissionItem]) {
    shift_jumps(items, 1.0);
}

/// The reverse of [`jumps_from_px4`]: a plan's DO_JUMP targets as PX4 numbers them.
pub fn jumps_to_px4(items: &mut [MissionItem]) {
    shift_jumps(items, -1.0);
}

fn shift_jumps(items: &mut [MissionItem], by: f64) {
    for it in items.iter_mut().filter(|it| it.command == DO_JUMP) {
        it.param1 += by;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn px4_jump_targets_are_renumbered_both_ways() {
        let jump = |p1: f64| MissionItem { command: DO_JUMP, param1: p1, ..MissionItem::home(0.0, 0.0, 0.0) };
        let mut items = vec![MissionItem::home(1.0, 2.0, 3.0), jump(0.0)];
        jumps_from_px4(&mut items);
        assert_eq!(items[0].param1, 0.0, "only DO_JUMP's param 1 moves");
        assert_eq!(items[1].param1, 1.0, "PX4's first item (0) is the plan's first row (1)");
        jumps_to_px4(&mut items);
        assert_eq!(items[1].param1, 0.0);
    }
}
