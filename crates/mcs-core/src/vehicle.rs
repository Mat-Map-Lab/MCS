//! Per-vehicle telemetry state, decoded from MAVLink into UI-friendly units.
//!
//! Plays the role of Mission Planner's `CurrentState` (`ExtLibs/ArduPilot/CurrentState.cs`), but
//! is a plain data struct: it is updated only by the link thread and handed to the UI as an
//! immutable snapshot, so the UI can never block or corrupt the link.

use std::time::Instant;

use mavlink::MavHeader;
use mavlink::dialects::ardupilotmega::{self as apm, MavAutopilot, MavMessage, MavModeFlag, MavType};
use serde::Serialize;

use crate::modes::{self, Firmware};

/// How long without a HEARTBEAT before a vehicle is shown as lost.
pub const HEARTBEAT_TIMEOUT_MS: u64 = 3000;

#[derive(Debug, Clone, Copy, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Home {
    pub lat: f64,
    pub lon: f64,
    /// Metres above mean sea level.
    pub alt: f64,
}

/// Everything the UI needs to draw one vehicle. All angles in degrees, distances in metres,
/// speeds in m/s. Field names are camelCase on the TypeScript side.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VehicleState {
    pub sysid: u8,
    pub compid: u8,
    pub firmware: Firmware,
    /// Raw MAV_TYPE number (1 fixed wing, 2 quad, 10 rover, 20+ VTOL…).
    pub mav_type: u8,
    /// Short class for icons: "plane" | "vtol" | "copter" | "heli" | "rover" | "boat" | "sub" | "other".
    pub vehicle_class: &'static str,

    // --- status ---
    pub armed: bool,
    pub mode_num: u32,
    pub mode_name: String,
    pub system_status: u8,
    /// True while heartbeats arrive (set at snapshot time).
    pub connected: bool,
    pub ms_since_heartbeat: u64,

    // --- attitude ---
    pub roll: f32,
    pub pitch: f32,
    pub yaw: f32,

    // --- position / speed ---
    pub lat: f64,
    pub lon: f64,
    pub has_position: bool,
    pub alt_msl: f32,
    pub alt_rel: f32,
    pub heading: f32,
    pub groundspeed: f32,
    pub airspeed: f32,
    pub climb: f32,
    pub throttle: u16,

    // --- navigation ---
    pub wp_dist: f32,
    pub nav_bearing: f32,
    pub target_bearing: f32,
    pub xtrack_error: f32,
    pub alt_error: f32,
    pub aspd_error: f32,
    pub current_wp: u16,
    pub home: Option<Home>,

    // --- GPS ---
    pub gps_fix: u8,
    pub gps_sats: u8,
    pub gps_hdop: f32,

    // --- power ---
    pub battery_voltage: f32,
    /// Amps; negative means the autopilot isn't measuring current.
    pub battery_current: f32,
    /// Percent; -1 when unknown.
    pub battery_remaining: i8,

    // --- link quality (from MAVLink sequence numbers) ---
    pub packets_received: u64,
    pub packets_lost: u64,
    /// 0-100, over the whole connection.
    pub link_quality: f32,

    #[serde(skip)]
    last_heartbeat: Instant,
    #[serde(skip)]
    last_seq: Option<u8>,
    #[serde(skip)]
    last_attitude: Option<Instant>,
}

impl VehicleState {
    pub fn new(sysid: u8, compid: u8) -> Self {
        Self {
            sysid,
            compid,
            firmware: Firmware::Unknown,
            mav_type: 0,
            vehicle_class: "other",
            armed: false,
            mode_num: 0,
            mode_name: String::new(),
            system_status: 0,
            connected: true,
            ms_since_heartbeat: 0,
            roll: 0.0,
            pitch: 0.0,
            yaw: 0.0,
            lat: 0.0,
            lon: 0.0,
            has_position: false,
            alt_msl: 0.0,
            alt_rel: 0.0,
            heading: 0.0,
            groundspeed: 0.0,
            airspeed: 0.0,
            climb: 0.0,
            throttle: 0,
            wp_dist: 0.0,
            nav_bearing: 0.0,
            target_bearing: 0.0,
            xtrack_error: 0.0,
            alt_error: 0.0,
            aspd_error: 0.0,
            current_wp: 0,
            home: None,
            gps_fix: 0,
            gps_sats: 0,
            gps_hdop: 0.0,
            battery_voltage: 0.0,
            battery_current: -1.0,
            battery_remaining: -1,
            packets_received: 0,
            packets_lost: 0,
            link_quality: 100.0,
            last_heartbeat: Instant::now(),
            last_seq: None,
            last_attitude: None,
        }
    }

    /// True when ATTITUDE arrived recently, i.e. telemetry streams are running.
    pub fn telemetry_flowing(&self) -> bool {
        self.last_attitude.is_some_and(|t| t.elapsed().as_secs() < 3)
    }

    /// Ms since the last heartbeat.
    pub fn heartbeat_age_ms(&self) -> u64 {
        self.last_heartbeat.elapsed().as_millis() as u64
    }

    /// Copy for the UI with the time-dependent fields filled in.
    pub fn snapshot(&self) -> VehicleState {
        let mut s = self.clone();
        s.ms_since_heartbeat = self.heartbeat_age_ms();
        s.connected = s.ms_since_heartbeat < HEARTBEAT_TIMEOUT_MS;
        s
    }

    /// Track packet loss from the 8-bit sequence counter.
    pub fn count_packet(&mut self, seq: u8) {
        if let Some(last) = self.last_seq {
            let gap = seq.wrapping_sub(last).wrapping_sub(1);
            // A huge "gap" is almost always a reboot/reorder, not 200 lost packets.
            if gap > 0 && gap < 128 {
                self.packets_lost += gap as u64;
            }
        }
        self.last_seq = Some(seq);
        self.packets_received += 1;
        let total = self.packets_received + self.packets_lost;
        self.link_quality = 100.0 * self.packets_received as f32 / total as f32;
    }

    /// Apply one message from this vehicle's autopilot component.
    pub fn update(&mut self, _header: &MavHeader, msg: &MavMessage) {
        match msg {
            MavMessage::HEARTBEAT(hb) => {
                self.last_heartbeat = Instant::now();
                self.mav_type = hb.mavtype as u8;
                self.firmware = firmware_of(hb.autopilot, hb.mavtype);
                self.vehicle_class = class_of(hb.mavtype);
                self.armed = hb.base_mode.contains(MavModeFlag::MAV_MODE_FLAG_SAFETY_ARMED);
                self.mode_num = hb.custom_mode;
                self.mode_name = modes::mode_name(self.firmware, hb.custom_mode);
                self.system_status = hb.system_status as u8;
            }
            MavMessage::ATTITUDE(a) => {
                self.last_attitude = Some(Instant::now());
                self.roll = a.roll.to_degrees();
                self.pitch = a.pitch.to_degrees();
                self.yaw = a.yaw.to_degrees();
            }
            MavMessage::GLOBAL_POSITION_INT(p) => {
                self.lat = p.lat as f64 / 1e7;
                self.lon = p.lon as f64 / 1e7;
                self.has_position = p.lat != 0 || p.lon != 0;
                self.alt_msl = p.alt as f32 / 1000.0;
                self.alt_rel = p.relative_alt as f32 / 1000.0;
                if p.hdg != u16::MAX {
                    self.heading = p.hdg as f32 / 100.0;
                }
            }
            MavMessage::VFR_HUD(v) => {
                self.airspeed = v.airspeed;
                self.groundspeed = v.groundspeed;
                self.climb = v.climb;
                self.throttle = v.throttle;
                self.heading = v.heading as f32;
            }
            MavMessage::SYS_STATUS(s) => {
                if s.voltage_battery != u16::MAX {
                    self.battery_voltage = s.voltage_battery as f32 / 1000.0;
                }
                self.battery_current = if s.current_battery < 0 {
                    -1.0
                } else {
                    s.current_battery as f32 / 100.0
                };
                self.battery_remaining = s.battery_remaining;
            }
            MavMessage::GPS_RAW_INT(g) => {
                self.gps_fix = g.fix_type as u8;
                self.gps_sats = g.satellites_visible;
                self.gps_hdop = if g.eph == u16::MAX { 99.99 } else { g.eph as f32 / 100.0 };
            }
            MavMessage::NAV_CONTROLLER_OUTPUT(n) => {
                self.wp_dist = n.wp_dist as f32;
                self.nav_bearing = n.nav_bearing as f32;
                self.target_bearing = n.target_bearing as f32;
                self.xtrack_error = n.xtrack_error;
                self.alt_error = n.alt_error;
                self.aspd_error = n.aspd_error;
            }
            MavMessage::MISSION_CURRENT(m) => self.current_wp = m.seq,
            MavMessage::HOME_POSITION(h) => {
                self.home = Some(Home {
                    lat: h.latitude as f64 / 1e7,
                    lon: h.longitude as f64 / 1e7,
                    alt: h.altitude as f64 / 1000.0,
                });
            }
            _ => {}
        }
    }
}

/// Is this HEARTBEAT from something we should treat as a vehicle (not a GCS, camera, gimbal…)?
pub fn is_vehicle_heartbeat(hb: &apm::HEARTBEAT_DATA) -> bool {
    if hb.autopilot == MavAutopilot::MAV_AUTOPILOT_INVALID {
        return false;
    }
    !matches!(
        hb.mavtype,
        MavType::MAV_TYPE_GCS
            | MavType::MAV_TYPE_GIMBAL
            | MavType::MAV_TYPE_CAMERA
            | MavType::MAV_TYPE_ADSB
            | MavType::MAV_TYPE_ONBOARD_CONTROLLER
            | MavType::MAV_TYPE_ANTENNA_TRACKER
            | MavType::MAV_TYPE_ODID
            | MavType::MAV_TYPE_OSD
            | MavType::MAV_TYPE_RADIO
    )
}

fn firmware_of(ap: MavAutopilot, t: MavType) -> Firmware {
    use MavType::*;
    match ap {
        MavAutopilot::MAV_AUTOPILOT_PX4 => Firmware::Px4,
        MavAutopilot::MAV_AUTOPILOT_ARDUPILOTMEGA => match t {
            MAV_TYPE_FIXED_WING
            | MAV_TYPE_VTOL_TAILSITTER_DUOROTOR
            | MAV_TYPE_VTOL_TAILSITTER_QUADROTOR
            | MAV_TYPE_VTOL_TILTROTOR
            | MAV_TYPE_VTOL_FIXEDROTOR
            | MAV_TYPE_VTOL_TAILSITTER
            | MAV_TYPE_VTOL_TILTWING => Firmware::ArduPlane,
            MAV_TYPE_QUADROTOR | MAV_TYPE_HEXAROTOR | MAV_TYPE_OCTOROTOR | MAV_TYPE_TRICOPTER
            | MAV_TYPE_COAXIAL | MAV_TYPE_HELICOPTER | MAV_TYPE_DODECAROTOR
            | MAV_TYPE_DECAROTOR | MAV_TYPE_GENERIC_MULTIROTOR => Firmware::ArduCopter,
            MAV_TYPE_GROUND_ROVER | MAV_TYPE_SURFACE_BOAT => Firmware::ArduRover,
            MAV_TYPE_SUBMARINE => Firmware::ArduSub,
            _ => Firmware::Unknown,
        },
        _ => Firmware::Unknown,
    }
}

fn class_of(t: MavType) -> &'static str {
    use MavType::*;
    match t {
        MAV_TYPE_FIXED_WING | MAV_TYPE_FLAPPING_WING | MAV_TYPE_KITE | MAV_TYPE_PARAFOIL => "plane",
        MAV_TYPE_VTOL_TAILSITTER_DUOROTOR
        | MAV_TYPE_VTOL_TAILSITTER_QUADROTOR
        | MAV_TYPE_VTOL_TILTROTOR
        | MAV_TYPE_VTOL_FIXEDROTOR
        | MAV_TYPE_VTOL_TAILSITTER
        | MAV_TYPE_VTOL_TILTWING
        | MAV_TYPE_VTOL_GYRODYNE => "vtol",
        MAV_TYPE_HELICOPTER => "heli",
        MAV_TYPE_QUADROTOR | MAV_TYPE_HEXAROTOR | MAV_TYPE_OCTOROTOR | MAV_TYPE_TRICOPTER
        | MAV_TYPE_COAXIAL | MAV_TYPE_DODECAROTOR | MAV_TYPE_DECAROTOR
        | MAV_TYPE_GENERIC_MULTIROTOR => "copter",
        MAV_TYPE_GROUND_ROVER => "rover",
        MAV_TYPE_SURFACE_BOAT => "boat",
        MAV_TYPE_SUBMARINE => "sub",
        _ => "other",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packet_loss_counts_gaps_and_wraps() {
        let mut v = VehicleState::new(1, 1);
        for s in [250u8, 251, 253, 254, 255, 0, 1] {
            v.count_packet(s);
        }
        assert_eq!(v.packets_received, 7);
        assert_eq!(v.packets_lost, 1); // 252 missing
    }

    #[test]
    fn heartbeat_sets_mode_and_firmware() {
        let mut v = VehicleState::new(1, 1);
        let hb = apm::HEARTBEAT_DATA {
            custom_mode: 19,
            mavtype: MavType::MAV_TYPE_VTOL_TILTROTOR,
            autopilot: MavAutopilot::MAV_AUTOPILOT_ARDUPILOTMEGA,
            base_mode: MavModeFlag::MAV_MODE_FLAG_SAFETY_ARMED
                | MavModeFlag::MAV_MODE_FLAG_CUSTOM_MODE_ENABLED,
            system_status: apm::MavState::MAV_STATE_ACTIVE,
            mavlink_version: 3,
        };
        v.update(&MavHeader::default(), &MavMessage::HEARTBEAT(hb));
        assert_eq!(v.firmware, Firmware::ArduPlane);
        assert_eq!(v.vehicle_class, "vtol");
        assert_eq!(v.mode_name, "QLoiter");
        assert!(v.armed);
    }
}
