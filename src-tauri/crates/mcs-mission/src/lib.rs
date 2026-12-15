//! MCS mission: the mission data model and what is done with it without a vehicle: the command
//! catalog of the waypoint table, `.mission` and `.waypoints` files, KML / KMZ shapes.
//!
//! No I/O (no files, no network, no link): bytes and text in, values out. That is what lets the
//! web planner (`crates/mcs-web`, the GitHub Pages site) run this same code as WebAssembly. The
//! MAVLink mission protocol that moves these lists to and from a vehicle is in
//! `mcs_vehicle::mission`.

pub mod kml;
pub mod mission_commands;
pub mod missionfile;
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
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct MissionItem {
    pub command: u16,
    pub frame: u8,
    pub param1: f64,
    pub param2: f64,
    pub param3: f64,
    pub param4: f64,
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub autocontinue: bool,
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
