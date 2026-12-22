//! Per-vehicle telemetry state, decoded from MAVLink into UI-friendly units.
//!
//! Plays the role of Mission Planner's `CurrentState` (`ExtLibs/ArduPilot/CurrentState.cs`), but
//! is a plain data struct: it is updated only by the link thread and handed to the UI as an
//! immutable snapshot, so the UI can never block or corrupt the link.

use std::time::{Duration, Instant};

use mavlink::MavHeader;
use mavlink::dialects::ardupilotmega::{self as apm, MavAutopilot, MavMessage, MavModeFlag, MavSysStatusSensor, MavType};
use serde::Serialize;

use crate::calibration::{AccelCalStep, Battery, MagCal};
use crate::firmware_version::{FirmwareVersion, board_from_banner};
use crate::modes::{self, Firmware};
use crate::readouts::{self, ReadoutValue};
use crate::terrain::{TerrainReport, TerrainSupply};
use std::collections::BTreeMap;

/// How long without a HEARTBEAT before a vehicle is shown as lost.
pub const HEARTBEAT_TIMEOUT_MS: u64 = 3000;
/// Targets from NAV_CONTROLLER_OUTPUT older than this are no longer shown (ArduPlane stops
/// sending it in MANUAL; streams can be as slow as 1 Hz).
pub const NAV_OUTPUT_STALE: Duration = Duration::from_secs(3);
/// The flight path from a GLOBAL_POSITION_INT older than this is no longer shown (its stream
/// stopped while heartbeats still come).
pub const POSITION_STALE: Duration = Duration::from_secs(3);
/// The terrain report (height above terrain) is marked stale when no TERRAIN_REPORT came for this
/// long while it was coming (the user's choice; ArduPilot's docs don't give its rate).
pub const TERRAIN_REPORT_STALE: Duration = Duration::from_secs(3);

#[derive(Debug, Clone, Copy, Serialize, Default)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct Home {
    pub lat: f64,
    pub lon: f64,
    /// Meters above mean sea level.
    pub alt: f64,
}

/// The flight so far, since the vehicle was last armed (still readable after landing): what MCS
/// counted while it was in the air (crate::sources).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Default)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct Flight {
    /// Whole seconds in the air.
    pub air_s: f64,
    /// Meters over the ground while in the air.
    pub distance: f64,
}

/// EKF health (ArduPilot EKF_STATUS_REPORT variances, or PX4 ESTIMATOR_STATUS test ratios).
/// Each value is a normalized test ratio: < 0.5 good, 0.5-0.8 caution, > 0.8 bad, >= 1 failing.
#[derive(Debug, Clone, Copy, Serialize, Default)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct EkfStatus {
    pub velocity: f32,
    pub pos_horiz: f32,
    pub pos_vert: f32,
    pub compass: f32,
    pub terrain: f32,
    /// EKF_STATUS_FLAGS bits (ArduPilot) or ESTIMATOR_STATUS_FLAGS (PX4).
    pub flags: u16,
}

impl EkfStatus {
    /// Worst of the five ratios (what the HUD's EKF indicator colors by).
    pub fn worst(&self) -> f32 {
        self.velocity.max(self.pos_horiz).max(self.pos_vert).max(self.compass).max(self.terrain)
    }
}

/// VIBRATION: accelerometer vibration levels (m/s/s) and clipping counts per IMU.
#[derive(Debug, Clone, Copy, Serialize, Default)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct Vibration {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub clip0: u32,
    pub clip1: u32,
    pub clip2: u32,
}

/// RADIO_STATUS from a telemetry radio (e.g. SiK): signal levels are the radio's raw 0-255
/// units, as Mission Planner shows them.
#[derive(Debug, Clone, Copy, Serialize, Default)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct RadioStatus {
    pub rssi: u8,
    pub remrssi: u8,
    pub noise: u8,
    pub remnoise: u8,
    pub rxerrors: u16,
    pub fixed: u16,
    /// Free space in the radio's transmit buffer, percent.
    pub txbuf: u8,
}

/// Where the vehicle is going, from one GLOBAL_POSITION_INT velocity sample (the HUD's flight
/// path marker).
#[derive(Debug, Clone, Copy, Serialize, Default, PartialEq)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct FlightPath {
    /// Direction of travel over the ground, degrees true, 0-360.
    pub course: f32,
    /// Flight path angle, degrees, positive climbing.
    pub angle: f32,
}

impl FlightPath {
    /// From GLOBAL_POSITION_INT's velocity, cm/s NED; None below 1 m/s over the ground, where
    /// the direction is mostly noise.
    pub fn from_velocity(vx_north: i16, vy_east: i16, vz_down: i16) -> Option<Self> {
        let (n, e, d) = (vx_north as f32, vy_east as f32, vz_down as f32);
        let ground = n.hypot(e);
        (ground >= 100.0).then(|| FlightPath {
            course: e.atan2(n).to_degrees().rem_euclid(360.0),
            angle: (-d).atan2(ground).to_degrees(),
        })
    }
}

/// The autopilot's wind estimate (ArduPilot WIND, PX4 WIND_COV).
#[derive(Debug, Clone, Copy, Serialize, Default, PartialEq)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct Wind {
    /// Degrees true, 0-360: the direction the wind is coming FROM (meteorological convention).
    pub direction: f32,
    /// Horizontal speed, m/s.
    pub speed: f32,
    /// Vertical speed, m/s, positive up.
    pub speed_z: f32,
}

impl Wind {
    /// From wind velocity components (where the air is moving TO), NED, m/s.
    pub fn from_ned(north: f32, east: f32, down: f32) -> Self {
        Wind {
            direction: (east.atan2(north).to_degrees() + 180.0).rem_euclid(360.0),
            speed: north.hypot(east),
            speed_z: -down,
        }
    }
}

/// The ArduPlane parameter that lets TECS fly on synthetic airspeed without a sensor.
pub const TECS_SYNAIRSPEED: &str = "TECS_SYNAIRSPEED";

/// What ArduPlane's TECS (its speed / height controller) uses for airspeed now: HUD flag AIR /
/// SYN / NO SRC. From ArduPilot's source (AP_TECS::use_airspeed, GCS.cpp's SYS_STATUS flags): the
/// sensor while SYS_STATUS reports the airspeed sensor present, enabled (ARSPD_USE, not turned
/// off by its health check or an RC switch) and healthy; otherwise the AHRS estimate (ground
/// speed minus wind) when TECS_SYNAIRSPEED is 1; otherwise none (TECS holds height with pitch and
/// sets throttle from THR_CRUISE, not from a speed).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "lowercase")]
pub enum AirspeedSource {
    Sensor,
    Synthetic,
    None,
}

impl AirspeedSource {
    /// The HUD flag and readout text.
    pub fn flag(self) -> &'static str {
        match self {
            AirspeedSource::Sensor => "AIR",
            AirspeedSource::Synthetic => "SYN",
            AirspeedSource::None => "NO SRC",
        }
    }
}

/// Short class of vehicle (icons, logic functions), from MAV_TYPE.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "lowercase")]
pub enum VehicleClass {
    Plane,
    Vtol,
    Copter,
    Heli,
    Rover,
    Boat,
    Sub,
    Other,
}

/// Everything the UI needs to draw one vehicle. All angles in degrees, distances in meters,
/// speeds in m/s. Field names are camelCase on the TypeScript side.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct VehicleState {
    pub sysid: u8,
    pub compid: u8,
    pub firmware: Firmware,
    /// Raw MAV_TYPE number (1 fixed wing, 2 quad, 10 rover, 20+ VTOL…).
    pub mav_type: u8,
    /// Short class for icons and logic functions.
    pub vehicle_class: VehicleClass,
    /// Firmware version (AUTOPILOT_VERSION, else ArduPilot's "ArduPlane V4.5.7 (…)" banner);
    /// None until the autopilot reports it.
    pub firmware_version: Option<FirmwareVersion>,
    /// The board and its unique id, from ArduPilot's banner ("CubeOrange 0035003B 34395106
    /// 35333839"); None until it arrives (PX4 and SITL don't send one).
    pub board: Option<String>,

    // --- status ---
    pub armed: bool,
    pub mode_num: u32,
    pub mode_name: String,
    pub system_status: u8,
    /// True while heartbeats arrive (set at snapshot time).
    pub connected: bool,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub ms_since_heartbeat: u64,

    // --- attitude ---
    pub roll: f32,
    pub pitch: f32,
    pub yaw: f32,
    /// Body rotation rates (ATTITUDE rollspeed / pitchspeed / yawspeed), °/s: the 3D views
    /// carry the attitude on between messages with them.
    pub roll_rate: f32,
    pub pitch_rate: f32,
    pub yaw_rate: f32,

    // --- position / speed ---
    pub lat: f64,
    pub lon: f64,
    pub has_position: bool,
    /// A position arrived within [`POSITION_STALE`] while connected (set at snapshot time):
    /// `lat` / `lon` are current, not the last ones heard.
    pub position_fresh: bool,
    pub alt_msl: f32,
    pub alt_rel: f32,
    pub heading: f32,
    pub groundspeed: f32,
    /// Ground velocity north / east / down as of the last GLOBAL_POSITION_INT, m/s; null until
    /// one arrives. Synthetic airspeed uses it, and the 3D views carry the position on with it.
    pub velocity_ned: Option<[f32; 3]>,
    pub airspeed: f32,
    /// What TECS uses for airspeed (ArduPlane only): None for other vehicles, until SYS_STATUS
    /// arrives, and, with no sensor in use, until TECS_SYNAIRSPEED is known.
    pub airspeed_source: Option<AirspeedSource>,
    /// SYS_STATUS: an airspeed sensor is set up (ArduPilot: ARSPD_TYPE not 0), used or not. With
    /// SYN, false is the plane's normal setup; true means a sensor stopped being used.
    pub airspeed_sensor_fitted: bool,
    /// Synthetic airspeed worked out by MCS, m/s EAS (as VFR_HUD): the ground velocity minus the
    /// autopilot's wind estimate, as ArduPilot works out its own (its wind estimate is
    /// horizontal). Close to the autopilot's, not the same (the autopilot doesn't send its own).
    /// None without a wind estimate or a position fresher than [`POSITION_STALE`].
    pub synthetic_airspeed: Option<f32>,
    /// The airspeed TECS is flying on now, m/s EAS (HUD speed tape "Autopilot's airspeed"): the
    /// reported one (`airspeed`, the same value) when that is what it uses, `synthetic_airspeed`
    /// when it flies on synthetic airspeed while VFR_HUD still shows a sensor it no longer uses
    /// (ARSPD_USE 0, a sensor its health check turned off); None when TECS uses no airspeed (NO
    /// SRC), when the source isn't known, or when the synthetic one can't be worked out.
    pub tecs_airspeed: Option<f32>,
    pub climb: f32,
    /// Where it is going (HUD flight path marker): None while slower than 1 m/s over the ground,
    /// disconnected, or when GLOBAL_POSITION_INT is older than [`POSITION_STALE`].
    pub flight_path: Option<FlightPath>,
    pub throttle: u16,

    // --- navigation ---
    pub wp_dist: f32,
    pub nav_bearing: f32,
    pub target_bearing: f32,
    pub xtrack_error: f32,
    /// Target minus current altitude, m (NAV_CONTROLLER_OUTPUT).
    pub alt_error: f32,
    /// Target minus current airspeed, m/s (NAV_CONTROLLER_OUTPUT, made the same for every firmware).
    pub aspd_error: f32,
    /// The altitude above home the autopilot is flying to (HUD altitude tape): None while
    /// disarmed or when NAV_CONTROLLER_OUTPUT has stopped (ArduPlane MANUAL sends none).
    pub target_alt_rel: Option<f32>,
    /// The airspeed the autopilot is holding, m/s (HUD speed tape): planes and VTOLs only, same
    /// conditions as `target_alt_rel`.
    pub target_airspeed: Option<f32>,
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
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub packets_received: u64,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub packets_lost: u64,
    /// 0-100, over the whole connection.
    pub link_quality: f32,

    // --- health ---
    /// Pre-arm checks passing (SYS_STATUS pre-arm bit). None until SYS_STATUS arrives. When the
    /// autopilot doesn't run pre-arm checks at all it counts as passing (as Mission Planner does).
    pub prearm_ok: Option<bool>,
    /// The autopilot runs pre-arm checks (SYS_STATUS pre-arm bit enabled). False = `prearm_ok` says
    /// nothing about the vehicle: no check ran. None until SYS_STATUS arrives.
    pub prearm_enabled: Option<bool>,
    /// Hardware safety switch (ArduPilot, SYS_STATUS motor outputs): true = servos / motors live
    /// (safety off), false = safed; None when the vehicle doesn't report it.
    pub outputs_active: Option<bool>,
    pub ekf: Option<EkfStatus>,
    pub vibration: Option<Vibration>,
    /// From any telemetry radio on the link (radios have their own system id).
    pub radio: Option<RadioStatus>,
    /// Estimated wind; None until the autopilot reports one.
    pub wind: Option<Wind>,
    /// Angle of attack and sideslip in degrees (ArduPilot AOA_SSA); None until reported.
    pub aoa: Option<f32>,
    pub ssa: Option<f32>,

    // --- for logic functions (SYSTEM > Logic Functions) ---
    /// RC inputs in µs (RC_CHANNELS), index 0 = channel 1; empty until reported, 0 = no channel.
    pub rc_channels: Vec<u16>,
    /// Servo outputs in µs (SERVO_OUTPUT_RAW: port 0 = outputs 1-16, port 1 = 17-32), index 0 =
    /// output 1; empty until reported, 0 = not sent.
    pub servo_outputs: Vec<u16>,
    /// FENCE_STATUS: outside the fence now; None while the vehicle doesn't report a fence.
    pub fence_breached: Option<bool>,
    /// MISSION_ITEM_REACHED: the last mission item reached (vehicle numbering).
    pub last_wp_reached: Option<u16>,
    /// EXTENDED_SYS_STATE landed state (MAV_LANDED_STATE: 1 on ground, 2 in air, 3 taking off,
    /// 4 landing); None when the vehicle doesn't send it.
    pub landed_state: Option<u8>,

    // --- terrain (crate::terrain) ---
    /// The vehicle's terrain database (TERRAIN_REPORT); None until it reports one (terrain off,
    /// or PX4).
    pub terrain: Option<TerrainReport>,
    /// What MCS sent it for its terrain requests (filled in by the hub); None until it asks.
    pub terrain_supply: Option<TerrainSupply>,
    /// The flight so far (filled in by the hub); None until MCS has heard a position.
    pub flight: Option<Flight>,
    /// Every readout (crate::readouts) by id, worked out for each snapshot; unknown ones absent.
    pub readouts: BTreeMap<String, ReadoutValue>,
    /// The extra sources the UI shows now (crate::sources, HUD user items), by id; filled in by
    /// the hub, unknown ones absent.
    pub sources: BTreeMap<String, ReadoutValue>,

    // --- VEHICLE setup (crate::calibration) ---
    /// Each battery monitor (BATTERY_STATUS), by instance; empty until reported.
    pub batteries: Vec<Battery>,
    /// Magnetic field strength per compass in tesla (RAW_IMU = compass 1, SCALED_IMU2 = 2,
    /// SCALED_IMU3 = 3), index 0 = compass 1; 0 = not reported.
    pub mag_field: Vec<f32>,
    /// The six-position accelerometer calibration, from when it is started until the next one
    /// (None: none since connecting).
    pub accel_cal: Option<AccelCalStep>,
    /// Onboard compass calibration per compass (MAG_CAL_PROGRESS / MAG_CAL_REPORT), in compass
    /// order; empty until one runs, cleared when one is started or canceled.
    pub mag_cal: Vec<MagCal>,

    #[serde(skip)]
    last_heartbeat: Instant,
    /// When it armed (None while disarmed). A vehicle already armed when first seen counts as
    /// just armed.
    #[serde(skip)]
    armed_since: Option<Instant>,
    #[serde(skip)]
    last_seq: Option<u8>,
    #[serde(skip)]
    last_attitude: Option<Instant>,
    #[serde(skip)]
    last_nav_output: Option<Instant>,
    #[serde(skip)]
    last_position: Option<Instant>,
    #[serde(skip)]
    last_terrain_report: Option<Instant>,
    /// The flight path as of the last GLOBAL_POSITION_INT (shown by `show_flight_path`).
    #[serde(skip)]
    path_sample: Option<FlightPath>,
    /// SYS_STATUS: the airspeed sensor is present and healthy, in use or not. ArduPlane's VFR_HUD
    /// then shows its reading (GCS_MAVLINK_Plane::vfr_hud_airspeed checks only that), even when
    /// TECS doesn't use it.
    #[serde(skip)]
    airspeed_sensor_reporting: bool,
    /// The targets as of the last NAV_CONTROLLER_OUTPUT (shown by `show_targets`).
    #[serde(skip)]
    nav_target_alt_rel: f32,
    #[serde(skip)]
    nav_target_airspeed: f32,
    /// SYS_STATUS: the airspeed sensor is present, enabled and healthy (None until it arrives).
    #[serde(skip)]
    airspeed_sensor_in_use: Option<bool>,
    /// TECS_SYNAIRSPEED is set (None until the vehicle reports it).
    #[serde(skip)]
    tecs_synairspeed: Option<bool>,
    /// When `tecs_synairspeed` was last observed (or forgotten at a reboot): an older
    /// observation (a MAVFTP read started before it) doesn't replace it.
    #[serde(skip)]
    tecs_synairspeed_at: Option<Instant>,
    /// ATTITUDE's time since boot, last seen: it going back means the autopilot restarted.
    #[serde(skip)]
    last_boot_ms: Option<u32>,
    /// The autopilot restarted since the hub last asked ([`VehicleState::take_rebooted`]).
    #[serde(skip)]
    rebooted: bool,
}

/// Time since boot going back by more than this is a restart, not packets out of order.
const REBOOT_BACKSTEP_MS: u32 = 2_000;

/// Calibrated / true airspeed at `alt_msl` m (ISA troposphere, sqrt of the density ratio).
fn cas_per_tas(alt_msl: f32) -> f32 {
    (1.0 - 2.25577e-5 * alt_msl.clamp(-500.0, 11_000.0)).powf(4.2559 / 2.0)
}

impl VehicleState {
    pub fn new(sysid: u8, compid: u8) -> Self {
        Self {
            sysid,
            compid,
            firmware: Firmware::Unknown,
            mav_type: 0,
            vehicle_class: VehicleClass::Other,
            firmware_version: None,
            board: None,
            armed: false,
            mode_num: 0,
            mode_name: String::new(),
            system_status: 0,
            connected: true,
            ms_since_heartbeat: 0,
            roll: 0.0,
            pitch: 0.0,
            yaw: 0.0,
            roll_rate: 0.0,
            pitch_rate: 0.0,
            yaw_rate: 0.0,
            lat: 0.0,
            lon: 0.0,
            has_position: false,
            position_fresh: false,
            alt_msl: 0.0,
            alt_rel: 0.0,
            heading: 0.0,
            groundspeed: 0.0,
            airspeed: 0.0,
            airspeed_source: None,
            synthetic_airspeed: None,
            tecs_airspeed: None,
            climb: 0.0,
            flight_path: None,
            throttle: 0,
            wp_dist: 0.0,
            nav_bearing: 0.0,
            target_bearing: 0.0,
            xtrack_error: 0.0,
            alt_error: 0.0,
            aspd_error: 0.0,
            target_alt_rel: None,
            target_airspeed: None,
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
            prearm_ok: None,
            prearm_enabled: None,
            outputs_active: None,
            ekf: None,
            vibration: None,
            radio: None,
            wind: None,
            aoa: None,
            ssa: None,
            rc_channels: Vec::new(),
            servo_outputs: Vec::new(),
            fence_breached: None,
            last_wp_reached: None,
            landed_state: None,
            terrain: None,
            terrain_supply: None,
            flight: None,
            readouts: BTreeMap::new(),
            sources: BTreeMap::new(),
            batteries: Vec::new(),
            mag_field: Vec::new(),
            accel_cal: None,
            mag_cal: Vec::new(),
            last_heartbeat: Instant::now(),
            armed_since: None,
            last_seq: None,
            last_attitude: None,
            last_nav_output: None,
            last_position: None,
            last_terrain_report: None,
            path_sample: None,
            velocity_ned: None,
            airspeed_sensor_reporting: false,
            airspeed_sensor_fitted: false,
            nav_target_alt_rel: 0.0,
            nav_target_airspeed: 0.0,
            airspeed_sensor_in_use: None,
            tecs_synairspeed: None,
            tecs_synairspeed_at: None,
            last_boot_ms: None,
            rebooted: false,
        }
    }

    /// True once after the autopilot restarted (same ids, link still open): the hub then asks
    /// again for what it learned only once, such as TECS_SYNAIRSPEED.
    pub fn take_rebooted(&mut self) -> bool {
        std::mem::take(&mut self.rebooted)
    }

    /// The autopilot restarted: parameters learned before may have changed.
    fn forget_session(&mut self) {
        self.rebooted = true;
        self.tecs_synairspeed = None;
        self.tecs_synairspeed_at = Some(Instant::now());
        self.update_airspeed_source();
    }

    /// True while TECS_SYNAIRSPEED is needed and not known yet (the hub asks for it).
    pub fn wants_synthetic_airspeed_param(&self) -> bool {
        self.firmware == Firmware::ArduPlane && self.tecs_synairspeed.is_none()
    }

    /// Note a parameter value observed now (PARAM_VALUE): the ones telemetry uses.
    pub fn apply_param(&mut self, name: &str, value: f64) -> bool {
        self.apply_param_observed(name, value, Instant::now())
    }

    /// Note a parameter value as the vehicle had it at `observed` (a MAVFTP read: when it
    /// started). Ignored when a newer value, or a restart, was seen since. True when it changed
    /// what telemetry shows.
    pub fn apply_param_observed(&mut self, name: &str, value: f64, observed: Instant) -> bool {
        if name != TECS_SYNAIRSPEED || self.tecs_synairspeed_at.is_some_and(|at| at > observed) {
            return false;
        }
        self.tecs_synairspeed_at = Some(observed);
        let before = (self.tecs_synairspeed, self.airspeed_source);
        self.tecs_synairspeed = Some(value != 0.0);
        self.update_airspeed_source();
        before != (self.tecs_synairspeed, self.airspeed_source)
    }

    fn update_airspeed_source(&mut self) {
        self.airspeed_source = match (self.firmware, self.airspeed_sensor_in_use, self.tecs_synairspeed) {
            (Firmware::ArduPlane, Some(true), _) => Some(AirspeedSource::Sensor),
            (Firmware::ArduPlane, Some(false), Some(true)) => Some(AirspeedSource::Synthetic),
            (Firmware::ArduPlane, Some(false), Some(false)) => Some(AirspeedSource::None),
            _ => None,
        };
    }

    /// True when ATTITUDE arrived recently, i.e. telemetry streams are running.
    pub fn telemetry_flowing(&self) -> bool {
        self.last_attitude.is_some_and(|t| t.elapsed().as_secs() < 3)
    }

    /// Ms since the last heartbeat.
    /// How long it has been armed; None while disarmed.
    pub fn armed_for(&self) -> Option<Duration> {
        self.armed_since.filter(|_| self.armed).map(|t| t.elapsed())
    }

    pub fn heartbeat_age_ms(&self) -> u64 {
        self.last_heartbeat.elapsed().as_millis() as u64
    }

    fn set_mag_field(&mut self, i: usize, x: i16, y: i16, z: i16) {
        let (x, y, z) = (f32::from(x), f32::from(y), f32::from(z));
        if self.mag_field.len() <= i {
            self.mag_field.resize(i + 1, 0.0);
        }
        self.mag_field[i] = (x * x + y * y + z * z).sqrt() * 1e-7;
    }

    /// The calibration entry of compass `id`, added (in order) if new.
    fn mag_cal_entry(&mut self, id: u8) -> &mut MagCal {
        let i = match self.mag_cal.binary_search_by_key(&id, |m| m.compass) {
            Ok(i) => i,
            Err(i) => {
                self.mag_cal.insert(i, MagCal::new(id));
                i
            }
        };
        &mut self.mag_cal[i]
    }

    /// Fill in the HUD targets: shown while connected, armed and `nav_fresh` (the last
    /// NAV_CONTROLLER_OUTPUT is younger than [`NAV_OUTPUT_STALE`]; the hub decides this in log
    /// time while a log plays); the airspeed one for planes / VTOLs only.
    pub fn show_targets(&mut self, nav_fresh: bool) {
        let flying_to = self.connected && self.armed && nav_fresh;
        self.target_alt_rel = flying_to.then_some(self.nav_target_alt_rel);
        let has_airspeed = matches!(self.vehicle_class, VehicleClass::Plane | VehicleClass::Vtol);
        self.target_airspeed = (flying_to && has_airspeed).then_some(self.nav_target_airspeed);
    }

    /// Mark the terrain report stale unless `fresh` (the last TERRAIN_REPORT is younger than
    /// [`TERRAIN_REPORT_STALE`]; in log time while a log plays). Its numbers stay: the HUD shows
    /// them in yellow (its readouts and the gimbal's ground point stop using them).
    pub fn mark_terrain(&mut self, fresh: bool) {
        if let Some(t) = self.terrain.as_mut() {
            t.stale = !fresh;
        }
    }

    /// Fill in the flight path and the airspeeds worked out from the ground velocity: shown while
    /// connected and `position_fresh` (the last GLOBAL_POSITION_INT is younger than
    /// [`POSITION_STALE`]; in log time while a log plays).
    pub fn show_flight_path(&mut self, position_fresh: bool) {
        let fresh = self.connected && position_fresh;
        self.flight_path = if fresh { self.path_sample } else { None };
        self.synthetic_airspeed = if fresh { self.synthetic_now() } else { None };
        self.tecs_airspeed = match self.airspeed_source {
            Some(AirspeedSource::Sensor) => Some(self.airspeed),
            Some(AirspeedSource::Synthetic) if self.airspeed_sensor_reporting => self.synthetic_airspeed,
            Some(AirspeedSource::Synthetic) => Some(self.airspeed),
            Some(AirspeedSource::None) | None => None,
        };
    }

    /// Test vehicles: a fresh ground velocity, NED m/s (as GLOBAL_POSITION_INT gives it).
    #[cfg(all(test, feature = "ts"))] // the readout samples
    pub(crate) fn set_velocity(&mut self, ned: [f32; 3]) {
        self.velocity_ned = Some(ned);
        self.last_position = Some(Instant::now());
    }

    /// Ground velocity minus the wind estimate, as EAS (ArduPilot's synthetic airspeed: its wind
    /// estimate is horizontal; the climb rate counts). None without both.
    fn synthetic_now(&self) -> Option<f32> {
        let [n, e, d] = self.velocity_ned?;
        let w = self.wind?;
        // The wind comes FROM `direction`: the air moves the other way.
        let (s, c) = w.direction.to_radians().sin_cos();
        let (wn, we) = (-w.speed * c, -w.speed * s);
        let tas = ((n - wn).powi(2) + (e - we).powi(2) + d.powi(2)).sqrt();
        Some(tas * cas_per_tas(self.alt_msl))
    }

    /// The airspeed ArduPlane's controllers measure speed errors from (`AP_AHRS::airspeed_estimate`,
    /// NAV_CONTROLLER_OUTPUT's aspd_error): the sensor while it is in use, else the AHRS synthetic
    /// estimate. VFR_HUD shows the latter too, except while a sensor it doesn't use still reports.
    fn autopilot_airspeed_estimate(&self) -> f32 {
        let raw_but_unused = self.firmware == Firmware::ArduPlane && self.airspeed_sensor_reporting && self.airspeed_sensor_in_use == Some(false);
        if raw_but_unused {
            self.synthetic_now().unwrap_or(self.airspeed)
        } else {
            self.airspeed
        }
    }

    /// Copy for the UI with the time-dependent fields filled in.
    pub fn snapshot(&self) -> VehicleState {
        let mut s = self.clone();
        s.ms_since_heartbeat = self.heartbeat_age_ms();
        s.connected = s.ms_since_heartbeat < HEARTBEAT_TIMEOUT_MS;
        s.show_targets(self.last_nav_output.is_some_and(|t| t.elapsed() < NAV_OUTPUT_STALE));
        let fresh = self.last_position.is_some_and(|t| t.elapsed() < POSITION_STALE);
        s.position_fresh = s.connected && s.has_position && fresh;
        s.show_flight_path(fresh);
        s.mark_terrain(self.last_terrain_report.is_some_and(|t| t.elapsed() < TERRAIN_REPORT_STALE));
        s.readouts = readouts::all(&s);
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

    /// Telemetry radio status (the hub also calls this for radios with their own system id).
    pub fn apply_radio(&mut self, r: &apm::RADIO_STATUS_DATA) {
        self.radio = Some(RadioStatus {
            rssi: r.rssi,
            remrssi: r.remrssi,
            noise: r.noise,
            remnoise: r.remnoise,
            rxerrors: r.rxerrors,
            fixed: r.fixed,
            txbuf: r.txbuf,
        });
    }

    /// Apply one message from this vehicle's autopilot component.
    pub fn update(&mut self, _header: &MavHeader, msg: &MavMessage) {
        match msg {
            MavMessage::HEARTBEAT(hb) => {
                self.last_heartbeat = Instant::now();
                self.mav_type = hb.mavtype as u8;
                self.firmware = firmware_of(hb.autopilot, hb.mavtype);
                self.vehicle_class = class_of(hb.mavtype);
                let armed = hb.base_mode.contains(MavModeFlag::MAV_MODE_FLAG_SAFETY_ARMED);
                if armed && !self.armed {
                    self.armed_since = Some(Instant::now());
                }
                self.armed = armed;
                self.mode_num = hb.custom_mode;
                self.mode_name = modes::mode_name(self.firmware, hb.custom_mode);
                self.system_status = hb.system_status as u8;
                self.update_airspeed_source();
            }
            MavMessage::AUTOPILOT_VERSION(av) => {
                // The authoritative answer: replaces a version read from the banner text.
                if let Some(v) = FirmwareVersion::from_autopilot_version(av.flight_sw_version, &av.flight_custom_version) {
                    self.firmware_version = Some(v);
                }
            }
            MavMessage::STATUSTEXT(st) => {
                let text = String::from_utf8_lossy(&st.text[..]);
                let text = text.trim_end_matches('\0');
                if let Some(board) = board_from_banner(text) {
                    self.board = Some(board);
                }
                if self.firmware_version.is_none() {
                    self.firmware_version = FirmwareVersion::from_banner(text);
                }
            }
            MavMessage::ATTITUDE(a) => {
                self.last_attitude = Some(Instant::now());
                if self.last_boot_ms.is_some_and(|last| a.time_boot_ms.saturating_add(REBOOT_BACKSTEP_MS) < last) {
                    self.forget_session();
                }
                self.last_boot_ms = Some(a.time_boot_ms);
                self.roll = a.roll.to_degrees();
                self.pitch = a.pitch.to_degrees();
                self.yaw = a.yaw.to_degrees();
                self.roll_rate = a.rollspeed.to_degrees();
                self.pitch_rate = a.pitchspeed.to_degrees();
                self.yaw_rate = a.yawspeed.to_degrees();
            }
            MavMessage::GLOBAL_POSITION_INT(p) => {
                self.lat = p.lat as f64 / 1e7;
                self.lon = p.lon as f64 / 1e7;
                self.has_position = is_real_position(p.lat, p.lon);
                self.alt_msl = p.alt as f32 / 1000.0;
                self.alt_rel = p.relative_alt as f32 / 1000.0;
                if p.hdg != u16::MAX {
                    self.heading = p.hdg as f32 / 100.0;
                }
                self.last_position = Some(Instant::now());
                self.path_sample = FlightPath::from_velocity(p.vx, p.vy, p.vz);
                self.velocity_ned = Some([p.vx as f32 / 100.0, p.vy as f32 / 100.0, p.vz as f32 / 100.0]);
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
                self.battery_current = if s.current_battery < 0 { -1.0 } else { s.current_battery as f32 / 100.0 };
                self.battery_remaining = s.battery_remaining;
                let prearm = MavSysStatusSensor::MAV_SYS_STATUS_PREARM_CHECK;
                let enabled = s.onboard_control_sensors_enabled.contains(prearm);
                self.prearm_enabled = Some(enabled);
                self.prearm_ok = Some(!enabled || s.onboard_control_sensors_health.contains(prearm));
                // ArduPilot: motor outputs "enabled" = the safety switch is off (servos live).
                let outputs = MavSysStatusSensor::MAV_SYS_STATUS_SENSOR_MOTOR_OUTPUTS;
                self.outputs_active = s
                    .onboard_control_sensors_present
                    .contains(outputs)
                    .then(|| s.onboard_control_sensors_enabled.contains(outputs));
                // ArduPilot (GCS.cpp): present = a sensor is set up, enabled = ARSPD_USE and not
                // turned off (health check, RC switch, ARSPD_USE 2 under throttle), healthy =
                // every sensor healthy and the AHRS taking its data: all three = TECS uses it.
                let aspd = MavSysStatusSensor::MAV_SYS_STATUS_SENSOR_DIFFERENTIAL_PRESSURE;
                self.airspeed_sensor_in_use = Some(
                    s.onboard_control_sensors_present.contains(aspd)
                        && s.onboard_control_sensors_enabled.contains(aspd)
                        && s.onboard_control_sensors_health.contains(aspd),
                );
                // Not in use, "healthy" means the sensor itself is (health = all healthy and,
                // if used, taken by the AHRS): VFR_HUD then shows its reading.
                self.airspeed_sensor_fitted = s.onboard_control_sensors_present.contains(aspd);
                self.airspeed_sensor_reporting = s.onboard_control_sensors_present.contains(aspd) && s.onboard_control_sensors_health.contains(aspd);
                self.update_airspeed_source();
            }
            MavMessage::PARAM_VALUE(p) => {
                let value = crate::params::decode_value(self.firmware, p.param_value, p.param_type);
                self.apply_param(&crate::params::id_str(&p.param_id), value);
            }
            MavMessage::EKF_STATUS_REPORT(e) => {
                self.ekf = Some(EkfStatus {
                    velocity: e.velocity_variance,
                    pos_horiz: e.pos_horiz_variance,
                    pos_vert: e.pos_vert_variance,
                    compass: e.compass_variance,
                    terrain: e.terrain_alt_variance,
                    flags: e.flags.bits(),
                });
            }
            // PX4 reports the same kind of test ratios here (ArduPilot uses EKF_STATUS_REPORT).
            MavMessage::ESTIMATOR_STATUS(e) if self.firmware == Firmware::Px4 => {
                self.ekf = Some(EkfStatus {
                    velocity: e.vel_ratio,
                    pos_horiz: e.pos_horiz_ratio,
                    pos_vert: e.pos_vert_ratio,
                    compass: e.mag_ratio,
                    terrain: e.hagl_ratio,
                    flags: e.flags.bits(),
                });
            }
            MavMessage::VIBRATION(vb) => {
                self.vibration = Some(Vibration {
                    x: vb.vibration_x,
                    y: vb.vibration_y,
                    z: vb.vibration_z,
                    clip0: vb.clipping_0,
                    clip1: vb.clipping_1,
                    clip2: vb.clipping_2,
                });
            }
            MavMessage::RADIO_STATUS(r) => self.apply_radio(r),
            // ArduPilot: direction the wind comes from, already in degrees.
            MavMessage::WIND(w) if w.speed.is_finite() && w.direction.is_finite() => {
                self.wind = Some(Wind {
                    direction: w.direction.rem_euclid(360.0),
                    speed: w.speed,
                    speed_z: if w.speed_z.is_finite() { w.speed_z } else { 0.0 },
                });
            }
            // PX4 (and others): the wind's velocity vector, NED.
            MavMessage::WIND_COV(w) if w.wind_x.is_finite() && w.wind_y.is_finite() => {
                let down = if w.wind_z.is_finite() { w.wind_z } else { 0.0 };
                self.wind = Some(Wind::from_ned(w.wind_x, w.wind_y, down));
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
                self.last_nav_output = Some(Instant::now());
                self.alt_error = n.alt_error;
                // MAVLink gives the airspeed error no sign, and the firmwares differ: ArduPilot
                // sends target - current in cm/s, not m/s (ArduPlane GCS_MAVLink_Plane.cpp:
                // "incorrect units; see PR#7933"); PX4 sends current - target in m/s
                // (NAV_CONTROLLER_OUTPUT.hpp). Stored as target - current, m/s, like alt_error.
                self.aspd_error = match self.firmware {
                    Firmware::ArduPlane | Firmware::ArduCopter | Firmware::ArduRover | Firmware::ArduSub => n.aspd_error / 100.0,
                    Firmware::Px4 => -n.aspd_error,
                    Firmware::Unknown => n.aspd_error,
                };
                // The targets as of this message: they stay put while the vehicle moves until
                // the next one (the error is only true against the value it was taken from).
                self.nav_target_alt_rel = self.alt_rel + self.alt_error;
                // PX4's error is in true airspeed, the tape shows calibrated (VFR_HUD): scale it
                // by CAS/TAS (standard atmosphere). ArduPilot's is already in EAS, as VFR_HUD.
                let to_cas = if self.firmware == Firmware::Px4 { cas_per_tas(self.alt_msl) } else { 1.0 };
                // ArduPlane measures the error from its own estimate, which isn't the sensor
                // VFR_HUD shows when that sensor reports but isn't used.
                self.nav_target_airspeed = (self.autopilot_airspeed_estimate() + self.aspd_error * to_cas).max(0.0);
            }
            MavMessage::MISSION_CURRENT(m) => self.current_wp = m.seq,
            MavMessage::MISSION_ITEM_REACHED(m) => self.last_wp_reached = Some(m.seq),
            MavMessage::AOA_SSA(a) => {
                self.aoa = a.AOA.is_finite().then_some(a.AOA);
                self.ssa = a.SSA.is_finite().then_some(a.SSA);
            }
            MavMessage::RC_CHANNELS(r) => {
                let all = [
                    r.chan1_raw,
                    r.chan2_raw,
                    r.chan3_raw,
                    r.chan4_raw,
                    r.chan5_raw,
                    r.chan6_raw,
                    r.chan7_raw,
                    r.chan8_raw,
                    r.chan9_raw,
                    r.chan10_raw,
                    r.chan11_raw,
                    r.chan12_raw,
                    r.chan13_raw,
                    r.chan14_raw,
                    r.chan15_raw,
                    r.chan16_raw,
                    r.chan17_raw,
                    r.chan18_raw,
                ];
                let n = (r.chancount as usize).min(all.len());
                // UINT16_MAX = unused channel.
                self.rc_channels = all.iter().enumerate().map(|(i, &c)| if i < n && c != u16::MAX { c } else { 0 }).collect();
            }
            MavMessage::SERVO_OUTPUT_RAW(s) if s.port <= 1 => {
                let raw = [
                    s.servo1_raw,
                    s.servo2_raw,
                    s.servo3_raw,
                    s.servo4_raw,
                    s.servo5_raw,
                    s.servo6_raw,
                    s.servo7_raw,
                    s.servo8_raw,
                    s.servo9_raw,
                    s.servo10_raw,
                    s.servo11_raw,
                    s.servo12_raw,
                    s.servo13_raw,
                    s.servo14_raw,
                    s.servo15_raw,
                    s.servo16_raw,
                ];
                // ArduPilot sends port 1 (outputs 17-32) only on boards with more than 16.
                let start = s.port as usize * 16;
                if self.servo_outputs.len() < start + 16 {
                    self.servo_outputs.resize(start + 16, 0);
                }
                self.servo_outputs[start..start + 16].copy_from_slice(&raw);
            }
            MavMessage::BATTERY_STATUS(b) => {
                let b = Battery::from_mavlink(b);
                match self.batteries.binary_search_by_key(&b.id, |x| x.id) {
                    Ok(i) => self.batteries[i] = b,
                    Err(i) => self.batteries.insert(i, b),
                }
            }
            // Milligauss (1 mG = 1e-7 T).
            MavMessage::RAW_IMU(r) => self.set_mag_field(0, r.xmag, r.ymag, r.zmag),
            MavMessage::SCALED_IMU2(r) => self.set_mag_field(1, r.xmag, r.ymag, r.zmag),
            MavMessage::SCALED_IMU3(r) => self.set_mag_field(2, r.xmag, r.ymag, r.zmag),
            // The autopilot names the next accelerometer calibration position (or the result).
            MavMessage::COMMAND_LONG(c) if c.command == apm::MavCmd::MAV_CMD_ACCELCAL_VEHICLE_POS => {
                if let Some(step) = AccelCalStep::from_vehicle(c.param1) {
                    self.accel_cal = Some(step);
                }
            }
            MavMessage::MAG_CAL_PROGRESS(p) => self.mag_cal_entry(p.compass_id).apply_progress(p),
            MavMessage::MAG_CAL_REPORT(r) => self.mag_cal_entry(r.compass_id).apply_report(r),
            MavMessage::FENCE_STATUS(f) => self.fence_breached = Some(f.breach_status != 0),
            MavMessage::TERRAIN_REPORT(r) => {
                self.terrain = Some(TerrainReport::from_mavlink(r));
                self.last_terrain_report = Some(Instant::now());
            }
            MavMessage::EXTENDED_SYS_STATE(e) => {
                let s = e.landed_state as u8;
                self.landed_state = if s == 0 { None } else { Some(s) }; // 0 = undefined
            }
            MavMessage::HOME_POSITION(h) if is_real_position(h.latitude, h.longitude) => {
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

/// Before its EKF has an origin, an autopilot reports lat/lon 0 or a few 1e-7° of noise around it
/// (seen from ArduPilot SITL: 0.0000013, 0.0000169), which is "no position", not a place
/// ("Null Island", in the Gulf of Guinea). Anything within 0.001° (~110 m) of 0,0 counts as none.
pub fn is_real_position(lat_e7: i32, lon_e7: i32) -> bool {
    const NEAR_ZERO: i32 = 10_000; // 0.001° in 1e-7° units
    lat_e7.abs() > NEAR_ZERO || lon_e7.abs() > NEAR_ZERO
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

pub(crate) fn firmware_of(ap: MavAutopilot, t: MavType) -> Firmware {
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
            MAV_TYPE_QUADROTOR
            | MAV_TYPE_HEXAROTOR
            | MAV_TYPE_OCTOROTOR
            | MAV_TYPE_TRICOPTER
            | MAV_TYPE_COAXIAL
            | MAV_TYPE_HELICOPTER
            | MAV_TYPE_DODECAROTOR
            | MAV_TYPE_DECAROTOR
            | MAV_TYPE_GENERIC_MULTIROTOR => Firmware::ArduCopter,
            MAV_TYPE_GROUND_ROVER | MAV_TYPE_SURFACE_BOAT => Firmware::ArduRover,
            MAV_TYPE_SUBMARINE => Firmware::ArduSub,
            _ => Firmware::Unknown,
        },
        _ => Firmware::Unknown,
    }
}

fn class_of(t: MavType) -> VehicleClass {
    use MavType::*;
    use VehicleClass::*;
    match t {
        MAV_TYPE_FIXED_WING | MAV_TYPE_FLAPPING_WING | MAV_TYPE_KITE | MAV_TYPE_PARAFOIL => Plane,
        MAV_TYPE_VTOL_TAILSITTER_DUOROTOR
        | MAV_TYPE_VTOL_TAILSITTER_QUADROTOR
        | MAV_TYPE_VTOL_TILTROTOR
        | MAV_TYPE_VTOL_FIXEDROTOR
        | MAV_TYPE_VTOL_TAILSITTER
        | MAV_TYPE_VTOL_TILTWING
        | MAV_TYPE_VTOL_GYRODYNE => Vtol,
        MAV_TYPE_HELICOPTER => Heli,
        MAV_TYPE_QUADROTOR
        | MAV_TYPE_HEXAROTOR
        | MAV_TYPE_OCTOROTOR
        | MAV_TYPE_TRICOPTER
        | MAV_TYPE_COAXIAL
        | MAV_TYPE_DODECAROTOR
        | MAV_TYPE_DECAROTOR
        | MAV_TYPE_GENERIC_MULTIROTOR => Copter,
        MAV_TYPE_GROUND_ROVER => Rover,
        MAV_TYPE_SURFACE_BOAT => Boat,
        MAV_TYPE_SUBMARINE => Sub,
        _ => Other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flight_path_from_velocity() {
        let course = |n, e| FlightPath::from_velocity(n, e, 0).map(|p| p.course);
        assert_eq!(course(500, 0), Some(0.0));
        assert_eq!(course(0, 500), Some(90.0));
        assert_eq!(course(-500, 0), Some(180.0));
        assert_eq!(course(0, -500), Some(270.0));
        assert!((course(300, -300).unwrap() - 315.0).abs() < 1e-3);
        // Too slow over the ground to have a direction, even while climbing fast.
        assert_eq!(FlightPath::from_velocity(60, 60, -500), None);
        // Climbing (vz is down): 10 m/s forward, 1 m/s up.
        let climb = FlightPath::from_velocity(1000, 0, -100).unwrap();
        assert!((climb.angle - 0.1f32.atan().to_degrees()).abs() < 1e-3);
        assert!(FlightPath::from_velocity(1000, 0, 200).unwrap().angle < 0.0);
    }

    #[test]
    fn flight_path_shown_only_while_position_is_fresh() {
        let mut v = VehicleState::new(1, 1);
        let pos = MavMessage::GLOBAL_POSITION_INT(apm::GLOBAL_POSITION_INT_DATA {
            vy: 1000,
            ..Default::default()
        });
        v.update(&MavHeader::default(), &pos);
        assert_eq!(v.snapshot().flight_path.map(|p| p.course), Some(90.0));
        // The position stream stopped (heartbeats still coming).
        v.last_position = Some(Instant::now() - POSITION_STALE - Duration::from_millis(1));
        assert_eq!(v.snapshot().flight_path, None);
        // Slowed below 1 m/s.
        v.update(
            &MavHeader::default(),
            &MavMessage::GLOBAL_POSITION_INT(apm::GLOBAL_POSITION_INT_DATA { vy: 50, ..Default::default() }),
        );
        assert_eq!(v.snapshot().flight_path, None);
    }

    #[test]
    fn terrain_report_marked_stale_when_reports_pause() {
        let mut v = VehicleState::new(1, 1);
        let report = MavMessage::TERRAIN_REPORT(apm::TERRAIN_REPORT_DATA {
            lat: 1,
            lon: 1,
            spacing: 100,
            terrain_height: 180.0,
            current_height: 42.0,
            ..Default::default()
        });
        v.update(&MavHeader::default(), &report);
        assert_eq!(v.snapshot().terrain.map(|t| (t.current_height, t.stale)), Some((Some(42.0), false)));
        // Reports paused: the last numbers stay, marked stale; the readouts have none.
        v.last_terrain_report = Some(Instant::now() - TERRAIN_REPORT_STALE - Duration::from_millis(1));
        let s = v.snapshot();
        assert_eq!(s.terrain.map(|t| (t.current_height, t.stale)), Some((Some(42.0), true)));
        assert_eq!(s.readouts.get("heightAboveTerrain"), None);
        assert_eq!(s.readouts.get("terrainHeight"), None);
        // A new report: fresh again.
        v.update(&MavHeader::default(), &report);
        assert_eq!(v.snapshot().terrain.map(|t| t.stale), Some(false));
    }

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
            base_mode: MavModeFlag::MAV_MODE_FLAG_SAFETY_ARMED | MavModeFlag::MAV_MODE_FLAG_CUSTOM_MODE_ENABLED,
            system_status: apm::MavState::MAV_STATE_ACTIVE,
            mavlink_version: 3,
        };
        v.update(&MavHeader::default(), &MavMessage::HEARTBEAT(hb));
        assert_eq!(v.firmware, Firmware::ArduPlane);
        assert_eq!(v.vehicle_class, VehicleClass::Vtol);
        assert_eq!(v.mode_name, "QLoiter");
        assert!(v.armed);
    }

    #[test]
    fn tape_targets_from_nav_controller_output() {
        let h = MavHeader::default();
        let hb = |mavtype, autopilot, armed: bool| {
            MavMessage::HEARTBEAT(apm::HEARTBEAT_DATA {
                mavtype,
                autopilot,
                base_mode: if armed {
                    MavModeFlag::MAV_MODE_FLAG_SAFETY_ARMED
                } else {
                    MavModeFlag::empty()
                },
                ..Default::default()
            })
        };
        let nav = |alt_error, aspd_error| {
            MavMessage::NAV_CONTROLLER_OUTPUT(apm::NAV_CONTROLLER_OUTPUT_DATA {
                alt_error,
                aspd_error,
                ..Default::default()
            })
        };
        let ap = MavAutopilot::MAV_AUTOPILOT_ARDUPILOTMEGA;
        let mut v = VehicleState::new(1, 1);
        v.alt_rel = 100.0;
        v.airspeed = 15.0;

        // ArduPlane, disarmed: errors read (aspd in cm/s → m/s), but no targets.
        v.update(&h, &hb(MavType::MAV_TYPE_FIXED_WING, ap, false));
        v.update(&h, &nav(20.0, 250.0));
        assert_eq!(v.aspd_error, 2.5);
        let s = v.snapshot();
        assert_eq!((s.target_alt_rel, s.target_airspeed), (None, None));

        // Armed: target = current + error.
        v.update(&h, &hb(MavType::MAV_TYPE_FIXED_WING, ap, true));
        let s = v.snapshot();
        assert_eq!((s.target_alt_rel, s.target_airspeed), (Some(120.0), Some(17.5)));

        // The target stays where it was as the vehicle moves before the next NAV message.
        v.alt_rel = 110.0;
        v.airspeed = 16.0;
        assert_eq!((v.snapshot().target_alt_rel, v.snapshot().target_airspeed), (Some(120.0), Some(17.5)));
        v.alt_rel = 100.0;
        v.airspeed = 15.0;

        // Stale (ArduPlane MANUAL sends none): no targets.
        v.last_nav_output = Some(Instant::now() - NAV_OUTPUT_STALE - Duration::from_millis(1));
        let s = v.snapshot();
        assert_eq!((s.target_alt_rel, s.target_airspeed), (None, None));

        // Copter: altitude target only.
        v.update(&h, &hb(MavType::MAV_TYPE_QUADROTOR, ap, true));
        v.update(&h, &nav(-5.0, 0.0));
        let s = v.snapshot();
        assert_eq!((s.target_alt_rel, s.target_airspeed), (Some(95.0), None));

        // PX4 sends current - target, in m/s.
        v.update(&h, &hb(MavType::MAV_TYPE_FIXED_WING, MavAutopilot::MAV_AUTOPILOT_PX4, true));
        v.update(&h, &nav(0.0, -2.5));
        assert_eq!(v.aspd_error, 2.5);
        assert_eq!(v.snapshot().target_airspeed, Some(17.5));

        // PX4 up high: its true-airspeed error, in calibrated airspeed (CAS/TAS 0.86 at 3000 m).
        v.alt_msl = 3000.0;
        v.update(&h, &nav(0.0, -10.0));
        let t = v.snapshot().target_airspeed.unwrap();
        assert!((t - (15.0 + 10.0 * 0.8617)).abs() < 0.01, "{t}");
    }

    fn sys_status(enabled: MavSysStatusSensor, health: MavSysStatusSensor) -> MavMessage {
        MavMessage::SYS_STATUS(apm::SYS_STATUS_DATA {
            onboard_control_sensors_enabled: enabled,
            onboard_control_sensors_health: health,
            voltage_battery: 12_600,
            current_battery: 150,
            battery_remaining: 80,
            ..Default::default()
        })
    }

    #[test]
    fn safety_switch_follows_motor_outputs() {
        let out = MavSysStatusSensor::MAV_SYS_STATUS_SENSOR_MOTOR_OUTPUTS;
        let mut v = VehicleState::new(1, 1);
        let h = MavHeader::default();
        let status = |present, enabled| {
            MavMessage::SYS_STATUS(apm::SYS_STATUS_DATA {
                onboard_control_sensors_present: present,
                onboard_control_sensors_enabled: enabled,
                ..Default::default()
            })
        };
        assert_eq!(v.outputs_active, None);
        v.update(&h, &status(out, out)); // safety off: outputs live
        assert_eq!(v.outputs_active, Some(true));
        v.update(&h, &status(out, MavSysStatusSensor::empty())); // safety on
        assert_eq!(v.outputs_active, Some(false));
        v.update(&h, &status(MavSysStatusSensor::empty(), MavSysStatusSensor::empty())); // not reported
        assert_eq!(v.outputs_active, None);
    }

    #[test]
    fn airspeed_source_follows_sensor_bits_and_tecs_synairspeed() {
        let aspd = MavSysStatusSensor::MAV_SYS_STATUS_SENSOR_DIFFERENTIAL_PRESSURE;
        let none = MavSysStatusSensor::empty();
        let h = MavHeader::default();
        let status = |present, enabled, health| {
            MavMessage::SYS_STATUS(apm::SYS_STATUS_DATA {
                onboard_control_sensors_present: present,
                onboard_control_sensors_enabled: enabled,
                onboard_control_sensors_health: health,
                ..Default::default()
            })
        };
        let syn = |on: f32| {
            MavMessage::PARAM_VALUE(apm::PARAM_VALUE_DATA {
                param_id: TECS_SYNAIRSPEED.into(),
                param_value: on,
                param_type: apm::MavParamType::MAV_PARAM_TYPE_INT8,
                ..Default::default()
            })
        };
        let hb = |mavtype, autopilot, _armed: bool| {
            MavMessage::HEARTBEAT(apm::HEARTBEAT_DATA {
                mavtype,
                autopilot,
                ..Default::default()
            })
        };
        let plane = || hb(MavType::MAV_TYPE_FIXED_WING, MavAutopilot::MAV_AUTOPILOT_ARDUPILOTMEGA, true);
        let mut v = VehicleState::new(1, 1);
        v.update(&h, &plane());
        assert_eq!(v.airspeed_source, None, "nothing known yet");
        assert!(v.wants_synthetic_airspeed_param());
        v.update(&h, &status(aspd, aspd, aspd));
        assert_eq!(v.airspeed_source, Some(AirspeedSource::Sensor), "the sensor needs no parameter");
        v.update(&h, &status(aspd, none, aspd)); // ARSPD_USE 0 (or its health check turned it off)
        assert_eq!(v.airspeed_source, None, "no sensor in use: waits for TECS_SYNAIRSPEED");
        v.update(&h, &syn(0.0));
        assert_eq!(v.airspeed_source, Some(AirspeedSource::None));
        assert!(!v.wants_synthetic_airspeed_param());
        v.update(&h, &syn(1.0));
        assert_eq!(v.airspeed_source, Some(AirspeedSource::Synthetic));
        v.update(&h, &status(aspd, aspd, none)); // in use but unhealthy
        assert_eq!(v.airspeed_source, Some(AirspeedSource::Synthetic));
        v.update(&h, &status(none, none, none)); // no sensor set up (ARSPD_TYPE 0)
        assert_eq!(v.airspeed_source, Some(AirspeedSource::Synthetic));
        v.update(&h, &status(aspd, aspd, aspd));
        assert_eq!(v.airspeed_source, Some(AirspeedSource::Sensor), "sensor back");
        assert_eq!(v.snapshot().readouts.get("airspeedSource"), Some(&ReadoutValue::Text("AIR".into())));

        // Not ArduPlane: never shown, nothing asked.
        let mut c = VehicleState::new(1, 1);
        c.update(&h, &hb(MavType::MAV_TYPE_QUADROTOR, MavAutopilot::MAV_AUTOPILOT_ARDUPILOTMEGA, true));
        c.update(&h, &status(aspd, aspd, aspd));
        assert_eq!(c.airspeed_source, None);
        assert!(!c.wants_synthetic_airspeed_param());
        let mut p = VehicleState::new(1, 1);
        p.update(&h, &hb(MavType::MAV_TYPE_FIXED_WING, MavAutopilot::MAV_AUTOPILOT_PX4, true));
        p.update(&h, &status(aspd, aspd, aspd));
        assert_eq!(p.airspeed_source, None);
    }

    #[test]
    fn body_rates_and_ground_velocity() {
        let h = MavHeader::default();
        let mut v = VehicleState::new(1, 1);
        assert_eq!(v.velocity_ned, None);
        v.update(
            &h,
            &MavMessage::ATTITUDE(apm::ATTITUDE_DATA {
                rollspeed: 0.5,
                pitchspeed: -0.25,
                yawspeed: 0.1,
                ..Default::default()
            }),
        );
        assert!((v.roll_rate - 28.6479).abs() < 1e-3 && (v.pitch_rate + 14.3239).abs() < 1e-3 && (v.yaw_rate - 5.7296).abs() < 1e-3);
        v.update(
            &h,
            &MavMessage::GLOBAL_POSITION_INT(apm::GLOBAL_POSITION_INT_DATA {
                vx: 1200,
                vy: -300,
                vz: 150,
                ..Default::default()
            }),
        );
        assert_eq!(v.velocity_ned, Some([12.0, -3.0, 1.5]));
    }

    #[test]
    fn synthetic_and_tecs_airspeed() {
        let aspd = MavSysStatusSensor::MAV_SYS_STATUS_SENSOR_DIFFERENTIAL_PRESSURE;
        let none = MavSysStatusSensor::empty();
        let h = MavHeader::default();
        let status = |present, enabled, health| {
            MavMessage::SYS_STATUS(apm::SYS_STATUS_DATA {
                onboard_control_sensors_present: present,
                onboard_control_sensors_enabled: enabled,
                onboard_control_sensors_health: health,
                ..Default::default()
            })
        };
        let syn = |on: f32| {
            MavMessage::PARAM_VALUE(apm::PARAM_VALUE_DATA {
                param_id: TECS_SYNAIRSPEED.into(),
                param_value: on,
                ..Default::default()
            })
        };
        let mut v = VehicleState::new(1, 1);
        v.update(
            &h,
            &MavMessage::HEARTBEAT(apm::HEARTBEAT_DATA {
                mavtype: MavType::MAV_TYPE_FIXED_WING,
                autopilot: MavAutopilot::MAV_AUTOPILOT_ARDUPILOTMEGA,
                ..Default::default()
            }),
        );
        // 20 m/s north at sea level (alt 0: EAS = TAS) into a 5 m/s wind from the north.
        v.update(
            &h,
            &MavMessage::GLOBAL_POSITION_INT(apm::GLOBAL_POSITION_INT_DATA {
                vx: 2000,
                lat: 418594300,
                lon: -876086870,
                ..Default::default()
            }),
        );
        assert_eq!(v.snapshot().synthetic_airspeed, None, "no wind estimate yet");
        v.update(
            &h,
            &MavMessage::WIND(apm::WIND_DATA {
                direction: 0.0,
                speed: 5.0,
                speed_z: 0.0,
            }),
        );
        v.update(
            &h,
            &MavMessage::VFR_HUD(apm::VFR_HUD_DATA {
                airspeed: 30.0,
                ..Default::default()
            }),
        );
        let s = v.snapshot();
        assert!((s.synthetic_airspeed.unwrap() - 25.0).abs() < 1e-3, "{:?}", s.synthetic_airspeed);
        assert_eq!(s.tecs_airspeed, None, "source unknown");

        v.update(&h, &syn(1.0));
        v.update(&h, &status(aspd, aspd, aspd)); // AIR: the reported sensor
        assert_eq!(v.snapshot().tecs_airspeed, Some(30.0));
        v.update(&h, &status(aspd, none, aspd)); // SYN, sensor still reporting: MCS's synthetic
        let t = v.snapshot().tecs_airspeed.unwrap();
        assert!((t - 25.0).abs() < 1e-3, "{t}");
        // The speed target comes from the autopilot's estimate, not the unused sensor.
        v.update(
            &h,
            &MavMessage::NAV_CONTROLLER_OUTPUT(apm::NAV_CONTROLLER_OUTPUT_DATA {
                aspd_error: 200.0,
                ..Default::default()
            }),
        );
        assert!((v.nav_target_airspeed - 27.0).abs() < 1e-3, "{}", v.nav_target_airspeed);
        v.update(&h, &status(aspd, aspd, none)); // SYN, sensor dead: VFR_HUD already shows the estimate
        assert_eq!(v.snapshot().tecs_airspeed, Some(30.0));
        v.update(&h, &syn(0.0)); // NO SRC
        assert_eq!(v.snapshot().tecs_airspeed, None);

        // A stale position: nothing worked out from it.
        v.last_position = Some(Instant::now() - POSITION_STALE * 2);
        assert_eq!(v.snapshot().synthetic_airspeed, None);
    }

    #[test]
    fn synthetic_airspeed_uses_horizontal_wind_climb_and_air_density() {
        let h = MavHeader::default();
        let mut v = VehicleState::new(1, 1);
        v.update(
            &h,
            &MavMessage::GLOBAL_POSITION_INT(apm::GLOBAL_POSITION_INT_DATA {
                lat: 418594300,
                lon: -876086870,
                alt: 3000000,
                vx: 1200,
                vy: 900,
                vz: -1200,
                ..Default::default()
            }),
        );
        // Wind from the west (its vertical part ignored): relative NED velocity (12, 1, -12),
        // TAS 17 m/s; at 3 km ISA density EAS is about 14.65 m/s.
        v.update(
            &h,
            &MavMessage::WIND(apm::WIND_DATA {
                direction: 270.0,
                speed: 8.0,
                speed_z: 4.0,
            }),
        );
        v.connected = true;
        v.show_flight_path(true);
        let synthetic = v.synthetic_airspeed.expect("fresh velocity and wind");
        assert!((synthetic - 14.65).abs() < 0.02, "EAS: {synthetic}");
        v.connected = false;
        v.show_flight_path(true);
        assert_eq!(v.synthetic_airspeed, None, "disconnect invalidates the estimate");
    }

    #[test]
    fn expired_synthetic_is_not_replaced_by_the_unused_sensor() {
        let h = MavHeader::default();
        let mut v = VehicleState::new(1, 1);
        v.update(
            &h,
            &MavMessage::HEARTBEAT(apm::HEARTBEAT_DATA {
                mavtype: MavType::MAV_TYPE_FIXED_WING,
                autopilot: MavAutopilot::MAV_AUTOPILOT_ARDUPILOTMEGA,
                ..Default::default()
            }),
        );
        v.apply_param(TECS_SYNAIRSPEED, 1.0);
        assert_eq!(v.airspeed_source, None, "parameter arrived before sensor status");
        v.update(
            &h,
            &MavMessage::VFR_HUD(apm::VFR_HUD_DATA {
                airspeed: 31.0,
                ..Default::default()
            }),
        );
        v.update(
            &h,
            &MavMessage::GLOBAL_POSITION_INT(apm::GLOBAL_POSITION_INT_DATA {
                vx: 2000,
                ..Default::default()
            }),
        );
        v.update(
            &h,
            &MavMessage::WIND(apm::WIND_DATA {
                direction: 0.0,
                speed: 5.0,
                speed_z: 0.0,
            }),
        );
        let aspd = MavSysStatusSensor::MAV_SYS_STATUS_SENSOR_DIFFERENTIAL_PRESSURE;
        let status = |health| {
            MavMessage::SYS_STATUS(apm::SYS_STATUS_DATA {
                onboard_control_sensors_present: aspd,
                onboard_control_sensors_health: health,
                ..Default::default()
            })
        };
        v.connected = true;
        v.update(&h, &status(aspd)); // healthy and reporting, but not in use
        v.show_flight_path(true);
        assert_eq!(v.tecs_airspeed, Some(25.0));
        v.show_flight_path(false);
        assert_eq!(v.airspeed_source, Some(AirspeedSource::Synthetic));
        assert_eq!(v.synthetic_airspeed, None);
        assert_eq!(v.tecs_airspeed, None, "the raw sensor must not replace the expired estimate");
        v.update(&h, &status(MavSysStatusSensor::empty())); // VFR_HUD now carries the autopilot's estimate
        v.show_flight_path(false);
        assert_eq!(v.tecs_airspeed, Some(31.0), "the reported estimate needs no local velocity");
    }

    #[test]
    fn tecs_synairspeed_keeps_the_newest_observation_and_is_forgotten_at_a_restart() {
        let h = MavHeader::default();
        let aspd = MavSysStatusSensor::MAV_SYS_STATUS_SENSOR_DIFFERENTIAL_PRESSURE;
        let attitude = |ms| {
            MavMessage::ATTITUDE(apm::ATTITUDE_DATA {
                time_boot_ms: ms,
                ..Default::default()
            })
        };
        let mut v = VehicleState::new(1, 1);
        v.update(
            &h,
            &MavMessage::HEARTBEAT(apm::HEARTBEAT_DATA {
                mavtype: MavType::MAV_TYPE_FIXED_WING,
                autopilot: MavAutopilot::MAV_AUTOPILOT_ARDUPILOTMEGA,
                ..Default::default()
            }),
        );
        assert!(!v.airspeed_sensor_fitted);
        v.update(
            &h,
            &MavMessage::SYS_STATUS(apm::SYS_STATUS_DATA {
                onboard_control_sensors_present: aspd,
                ..Default::default()
            }),
        );
        assert!(v.airspeed_sensor_fitted, "present bit: a sensor is set up, used or not");

        let read_started = Instant::now() - Duration::from_secs(5);
        assert!(v.apply_param(TECS_SYNAIRSPEED, 1.0), "PARAM_VALUE now");
        assert!(!v.apply_param_observed(TECS_SYNAIRSPEED, 0.0, read_started), "an older read");
        assert_eq!(v.airspeed_source, Some(AirspeedSource::Synthetic));
        assert!(!v.apply_param(TECS_SYNAIRSPEED, 1.0), "same value: nothing changed");

        // Time since boot: small steps back are packets out of order; a big one is a restart.
        v.update(&h, &attitude(60_000));
        v.update(&h, &attitude(59_500));
        assert!(!v.take_rebooted());
        assert_eq!(v.airspeed_source, Some(AirspeedSource::Synthetic));
        v.update(&h, &attitude(1_200));
        assert!(v.take_rebooted());
        assert!(!v.take_rebooted(), "reported once");
        assert_eq!(v.airspeed_source, None, "the old session's TECS_SYNAIRSPEED is gone");
        assert!(v.wants_synthetic_airspeed_param());
        assert!(!v.apply_param_observed(TECS_SYNAIRSPEED, 1.0, read_started), "a read from before the restart");
        assert!(v.apply_param(TECS_SYNAIRSPEED, 0.0));
        assert_eq!(v.airspeed_source, Some(AirspeedSource::None));
    }

    #[test]
    fn prearm_bit_follows_sys_status() {
        let prearm = MavSysStatusSensor::MAV_SYS_STATUS_PREARM_CHECK;
        let none = MavSysStatusSensor::empty();
        let mut v = VehicleState::new(1, 1);
        assert_eq!((v.prearm_ok, v.prearm_enabled), (None, None));
        v.update(&MavHeader::default(), &sys_status(prearm, none));
        assert_eq!(v.prearm_ok, Some(false), "checks enabled and failing");
        v.update(&MavHeader::default(), &sys_status(prearm, prearm));
        assert_eq!(v.prearm_ok, Some(true), "checks enabled and passing");
        assert_eq!(v.prearm_enabled, Some(true));
        v.update(&MavHeader::default(), &sys_status(none, none));
        assert_eq!(v.prearm_ok, Some(true), "checks not run counts as passing");
        assert_eq!(v.prearm_enabled, Some(false), "but the UI can tell");
        assert!((v.battery_voltage - 12.6).abs() < 1e-4);
        assert!((v.battery_current - 1.5).abs() < 1e-4);
    }

    #[test]
    fn ekf_vibration_and_radio_are_decoded() {
        let mut v = VehicleState::new(1, 1);
        let h = MavHeader::default();
        v.update(
            &h,
            &MavMessage::EKF_STATUS_REPORT(apm::EKF_STATUS_REPORT_DATA {
                velocity_variance: 0.1,
                pos_horiz_variance: 0.2,
                pos_vert_variance: 0.9,
                compass_variance: 0.3,
                terrain_alt_variance: 0.0,
                ..Default::default()
            }),
        );
        assert!((v.ekf.unwrap().worst() - 0.9).abs() < 1e-6);
        v.update(
            &h,
            &MavMessage::VIBRATION(apm::VIBRATION_DATA {
                vibration_x: 12.0,
                vibration_y: 35.0,
                vibration_z: 8.0,
                clipping_1: 4,
                ..Default::default()
            }),
        );
        let vib = v.vibration.unwrap();
        assert_eq!((vib.y, vib.clip1), (35.0, 4));
        v.update(
            &h,
            &MavMessage::RADIO_STATUS(apm::RADIO_STATUS_DATA {
                rssi: 180,
                remrssi: 170,
                ..Default::default()
            }),
        );
        assert_eq!(v.radio.map(|r| (r.rssi, r.remrssi)), Some((180, 170)));
    }

    #[test]
    fn position_near_zero_is_no_position() {
        let mut v = VehicleState::new(1, 1);
        let h = MavHeader::default();
        let pos = |lat: i32, lon: i32| {
            MavMessage::GLOBAL_POSITION_INT(apm::GLOBAL_POSITION_INT_DATA {
                lat,
                lon,
                ..Default::default()
            })
        };
        // What ArduPilot SITL sent before it had a GPS fix: 0.0000013, 0.0000169.
        v.update(&h, &pos(13, 169));
        assert!(!v.has_position, "noise around 0,0 is not a position");
        v.update(&h, &pos(0, 0));
        assert!(!v.has_position);
        // Meigs Field, and places near the equator / prime meridian (but not at 0,0) are real.
        v.update(&h, &pos(418_594_300, -876_086_870));
        assert!(v.has_position);
        v.update(&h, &pos(51_000, 5_000_000)); // 0.0051° N, 0.5° E
        assert!(v.has_position);
        v.update(&h, &pos(0, -3_000_000)); // on the equator, 0.3° W
        assert!(v.has_position);
        // A HOME_POSITION at 0,0 is ignored; a real one is kept.
        v.update(
            &h,
            &MavMessage::HOME_POSITION(apm::HOME_POSITION_DATA {
                latitude: 4,
                longitude: -7,
                ..Default::default()
            }),
        );
        assert!(v.home.is_none());
        v.update(
            &h,
            &MavMessage::HOME_POSITION(apm::HOME_POSITION_DATA {
                latitude: 418_594_300,
                longitude: -876_086_870,
                ..Default::default()
            }),
        );
        assert!(v.home.is_some());
    }

    #[test]
    fn wind_is_decoded_from_ardupilot_and_px4() {
        let mut v = VehicleState::new(1, 1);
        let h = MavHeader::default();
        assert!(v.wind.is_none());
        // ArduPilot WIND: direction it comes from, can be sent as -180..180.
        v.update(
            &h,
            &MavMessage::WIND(apm::WIND_DATA {
                direction: -90.0,
                speed: 7.5,
                speed_z: 0.4,
            }),
        );
        assert_eq!(
            v.wind,
            Some(Wind {
                direction: 270.0,
                speed: 7.5,
                speed_z: 0.4
            })
        );
        // PX4 WIND_COV: air moving toward the south-east (N -3, E +3) comes from the north-west.
        v.update(
            &h,
            &MavMessage::WIND_COV(apm::WIND_COV_DATA {
                wind_x: -3.0,
                wind_y: 3.0,
                wind_z: -1.0,
                ..Default::default()
            }),
        );
        let w = v.wind.unwrap();
        assert!((w.direction - 315.0).abs() < 1e-3, "{}", w.direction);
        assert!((w.speed - 18f32.sqrt()).abs() < 1e-5);
        assert!((w.speed_z - 1.0).abs() < 1e-6);
        // Unknown (NaN) components keep the last estimate.
        v.update(
            &h,
            &MavMessage::WIND_COV(apm::WIND_COV_DATA {
                wind_x: f32::NAN,
                ..Default::default()
            }),
        );
        assert_eq!(v.wind, Some(w));
        // Wind from due north: air moving south.
        assert!((Wind::from_ned(-5.0, 0.0, 0.0).direction - 0.0).abs() < 1e-3);
    }

    #[test]
    fn logic_inputs_are_decoded() {
        let mut v = VehicleState::new(1, 1);
        let h = MavHeader::default();
        assert!(v.rc_channels.is_empty() && v.servo_outputs.is_empty());
        assert_eq!((v.fence_breached, v.last_wp_reached, v.landed_state), (None, None, None));

        // 8 channels reported: 9-18 read as 0 (not present), and UINT16_MAX inside the count too.
        v.update(
            &h,
            &MavMessage::RC_CHANNELS(apm::RC_CHANNELS_DATA {
                chancount: 8,
                chan1_raw: 1500,
                chan7_raw: 1900,
                chan8_raw: u16::MAX,
                chan9_raw: 1234,
                ..Default::default()
            }),
        );
        assert_eq!(v.rc_channels.len(), 18);
        assert_eq!((v.rc_channels[0], v.rc_channels[6], v.rc_channels[7], v.rc_channels[8]), (1500, 1900, 0, 0));

        // Port 0 = outputs 1-16, port 1 = 17-32 (only then the list grows to 32); other ports ignored.
        v.update(
            &h,
            &MavMessage::SERVO_OUTPUT_RAW(apm::SERVO_OUTPUT_RAW_DATA {
                servo3_raw: 1100,
                servo12_raw: 1700,
                ..Default::default()
            }),
        );
        assert_eq!(v.servo_outputs.len(), 16);
        v.update(
            &h,
            &MavMessage::SERVO_OUTPUT_RAW(apm::SERVO_OUTPUT_RAW_DATA {
                port: 1,
                servo3_raw: 999,
                ..Default::default()
            }),
        );
        v.update(
            &h,
            &MavMessage::SERVO_OUTPUT_RAW(apm::SERVO_OUTPUT_RAW_DATA {
                port: 2,
                servo3_raw: 5,
                ..Default::default()
            }),
        );
        assert_eq!(v.servo_outputs.len(), 32);
        assert_eq!((v.servo_outputs[2], v.servo_outputs[11], v.servo_outputs[18]), (1100, 1700, 999));
        v.update(
            &h,
            &MavMessage::SERVO_OUTPUT_RAW(apm::SERVO_OUTPUT_RAW_DATA {
                servo3_raw: 1200,
                ..Default::default()
            }),
        );
        assert_eq!((v.servo_outputs.len(), v.servo_outputs[2], v.servo_outputs[18]), (32, 1200, 999));

        v.update(
            &h,
            &MavMessage::FENCE_STATUS(apm::FENCE_STATUS_DATA {
                breach_status: 1,
                ..Default::default()
            }),
        );
        assert_eq!(v.fence_breached, Some(true));
        v.update(
            &h,
            &MavMessage::FENCE_STATUS(apm::FENCE_STATUS_DATA {
                breach_status: 0,
                ..Default::default()
            }),
        );
        assert_eq!(v.fence_breached, Some(false));

        v.update(&h, &MavMessage::MISSION_ITEM_REACHED(apm::MISSION_ITEM_REACHED_DATA { seq: 4 }));
        assert_eq!(v.last_wp_reached, Some(4));

        v.update(
            &h,
            &MavMessage::EXTENDED_SYS_STATE(apm::EXTENDED_SYS_STATE_DATA {
                landed_state: apm::MavLandedState::MAV_LANDED_STATE_IN_AIR,
                ..Default::default()
            }),
        );
        assert_eq!(v.landed_state, Some(2));

        assert_eq!((v.aoa, v.ssa), (None, None));
        v.update(
            &h,
            &MavMessage::AOA_SSA(apm::AOA_SSA_DATA {
                time_usec: 1,
                AOA: 6.5,
                SSA: -1.25,
            }),
        );
        assert_eq!((v.aoa, v.ssa), (Some(6.5), Some(-1.25)));
        v.update(
            &h,
            &MavMessage::AOA_SSA(apm::AOA_SSA_DATA {
                time_usec: 2,
                AOA: f32::NAN,
                SSA: 0.0,
            }),
        );
        assert_eq!((v.aoa, v.ssa), (None, Some(0.0)));
    }
}
