//! What a PX4 ULog (`.ulg`, [`mcs_ulog`]) says in MCS's terms: its firmware version, its flight
//! modes by MAVLink number, and playing it back as a telemetry log is played
//! ([`crate::playback`]): [`log_as_tlog`] turns its topics into the MAVLink PX4 would have sent a
//! ground station, as [`crate::dataflash_playback`] does ArduPilot's.
//!
//! Which topic becomes which message, and how, follows what PX4's MAVLink module sends
//! (<https://docs.px4.io/main/en/mavlink/>); streams go out at most every
//! [`crate::log_sender::STREAM_GAP_US`]. Fields and units: PX4's message definitions
//! (<https://docs.px4.io/main/en/msg_docs/>). PX4 renames topics and fields between versions; the
//! names used are those of v1.8 to v1.16, and what a log doesn't have is left out.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;

use mavlink::dialects::ardupilotmega::{self as apm, MavMessage};
use mcs_dataflash::log::ReviewMode;
use mcs_ulog::log::{ekf_position, is_place};
use mcs_ulog::{Log, Record};
use num_traits::FromPrimitive;

use crate::firmware_version::FirmwareVersion;
use crate::log_sender::{Sender, cells, e7, ended_when_written, int, playable_sysid, start_unix_us};
use crate::modes::{Firmware, mode_name, px4};
use crate::params::encode_value;

/// The topics read (texts and parameters come apart).
const TOPICS: &[&str] = &[
    "vehicle_status",
    "vehicle_attitude",
    "vehicle_local_position",
    "vehicle_global_position",
    "vehicle_gps_position",
    "sensor_gps",
    "home_position",
    "airspeed_validated",
    "airspeed",
    "battery_status",
    "vehicle_thrust_setpoint",
    "actuator_controls_0",
    "actuator_outputs",
    "input_rc",
    "vehicle_imu_status",
    "sensor_selection",
    "estimator_status",
    "estimator_selector_status",
    "wind",
    "wind_estimate",
    "radio_status",
    "position_controller_status",
    "tecs_status",
    "mission_result",
    "vehicle_land_detected",
];

/// vehicle_status.msg's ARMING_STATE_ARMED (the same in every version).
const ARMED: f64 = 2.0;

/// PX4 v1.15.0, as `ver_sw_release` numbers it: from here nav_state 6 to 8 are other modes.
const V1_15: u32 = 0x010F_0000;

/// Named as a PX4 log.
pub fn is_ulog_name(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("ulg"))
}

/// The log's firmware: PX4, unless it names another program (others write ULog too).
pub fn firmware(log: &Log) -> Firmware {
    if log.is_px4() || log.info_text("sys_name").is_none() {
        Firmware::Px4
    } else {
        Firmware::Unknown
    }
}

/// The PX4 version that wrote it.
pub fn version(log: &Log) -> Option<FirmwareVersion> {
    let mut hash = [0u8; 8];
    let git = log.info_text("ver_sw").unwrap_or_default();
    hash.iter_mut().zip(git.bytes()).for_each(|(h, b)| *h = b);
    FirmwareVersion::from_autopilot_version(log.version()?, &hash)
}

/// "PX4 V1.15.0 (1a2b3c4d)", as ArduPilot's logs give theirs; just "PX4" for a log without its version.
pub fn banner(log: &Log) -> Option<String> {
    let name = log.info_text("sys_name")?;
    Some(match version(log) {
        Some(v) => match &v.git {
            Some(git) => format!("{name} V{} ({git})", v.label()),
            None => format!("{name} V{}", v.label()),
        },
        None => name,
    })
}

/// The `custom_mode` PX4's heartbeat gives a `nav_state` (px4_custom_mode.h,
/// `get_px4_custom_mode`; before v1.15, mavlink_messages.cpp). None: a number that version didn't
/// use.
pub fn custom_mode(nav_state: u8, version: Option<u32>) -> Option<u32> {
    let new = version.is_some_and(|v| v >= V1_15);
    Some(match nav_state {
        0 => px4(1, 0),
        1 => px4(2, 0),
        2 => px4(3, 0),
        3 => px4(4, 4),
        4 => px4(4, 3),
        5 => px4(4, 5),
        // Position Slow; before, the return after losing RC.
        6 => {
            if new {
                px4(3, 2)
            } else {
                px4(4, 5)
            }
        }
        // Guided Course; before, the return to the ground station.
        7 => {
            if new {
                px4(4, 19)
            } else {
                px4(4, 7)
            }
        }
        // Altitude Cruise; before, landing after an engine failure, and after losing GPS.
        8 => {
            if new {
                px4(11, 0)
            } else {
                px4(4, 6)
            }
        }
        9 => {
            if new {
                px4(12, 0)
            } else {
                px4(4, 6)
            }
        }
        10 => px4(5, 0),
        12 => px4(4, 20),
        13 => px4(10, 0),
        14 => px4(6, 0),
        15 => px4(7, 0),
        16 => px4(8, 0),
        17 => px4(4, 2),
        18 => px4(4, 6),
        19 => px4(4, 8),
        20 => px4(4, 9),
        21 => px4(3, 1),
        22 => px4(4, 10),
        n @ 23..=30 => px4(4, u32::from(n) - 23 + 11),
        _ => return None,
    })
}

/// The log's flight modes, named; a nav_state that version didn't use, by its number.
pub fn modes(log: &Log) -> Vec<ReviewMode> {
    log.nav_states()
        .into_iter()
        .map(|n| match custom_mode(n.state, log.version()) {
            Some(number) => ReviewMode {
                time: n.time,
                number,
                name: mode_name(Firmware::Px4, number),
            },
            None => ReviewMode {
                time: n.time,
                number: n.state.into(),
                name: format!("Mode {}", n.state),
            },
        })
        .collect()
}

/// The log as a telemetry log (see [`crate::dataflash_playback::log_as_tlog`]): its bytes, and
/// the Unix time (µs) given to the log's own time zero.
pub fn log_as_tlog(path: &Path, log: &Log) -> Result<(Vec<u8>, u64), String> {
    let (bytes, data, origin) = convert(log, ended_when_written(path, log.duration()));
    if data == 0 {
        return Err("nothing to play in this PX4 log (no flight data)".into());
    }
    Ok((bytes, origin))
}

fn convert(log: &Log, fallback_start_unix_us: u64) -> (Vec<u8>, usize, u64) {
    let records = log.records(TOPICS);
    let has = |topic: &str| records.iter().any(|r| r.kind() == topic);
    let status = |field: &str| {
        records
            .iter()
            .filter(|r| r.kind() == "vehicle_status")
            .find_map(|r| r.number(field).filter(|v| *v > 0.0))
    };
    let param = |name: &str| log.param_records().iter().find(|p| p.name == name).map(|p| p.value);
    let id = status("system_id").or(param("MAV_SYS_ID")).filter(|v| (1.0..=254.0).contains(v)).unwrap_or(1.0);
    // From v1.16 the log says rotary wing, fixed wing, rover; before, the MAV_TYPE too.
    let mav_type = status("system_type")
        .or(param("MAV_TYPE"))
        .and_then(|t| apm::MavType::from_u8(t as u8))
        .unwrap_or(match status("vehicle_type") {
            Some(1.0) => apm::MavType::MAV_TYPE_QUADROTOR,
            Some(2.0) => apm::MavType::MAV_TYPE_FIXED_WING,
            Some(3.0) => apm::MavType::MAV_TYPE_GROUND_ROVER,
            _ => apm::MavType::MAV_TYPE_GENERIC,
        });
    let autopilot = match firmware(log) {
        Firmware::Px4 => apm::MavAutopilot::MAV_AUTOPILOT_PX4,
        _ => apm::MavAutopilot::MAV_AUTOPILOT_GENERIC,
    };
    let start = start_unix_us(log.start_utc_ms(), fallback_start_unix_us);
    let mut index = HashMap::new();
    for p in log.param_records() {
        let next = index.len().min(usize::from(u16::MAX - 1)) as u16;
        index.entry(p.name.as_str()).or_insert(next);
    }
    let mut c = Converter {
        send: Sender::new(playable_sysid(id as u8), autopilot, mav_type, start.saturating_sub(log.start_us())),
        version: log.version(),
        gps_topic: if has("vehicle_gps_position") { "vehicle_gps_position" } else { "sensor_gps" },
        validated_airspeed: has("airspeed_validated"),
        wind_topic: if has("wind") { "wind" } else { "wind_estimate" },
        params: index,
        params_sent: HashSet::new(),
        state: State::default(),
    };
    // Before its first status, the vehicle was as that one says.
    if let Some(r) = records.iter().find(|r| r.kind() == "vehicle_status") {
        c.status(r);
    }
    let us = |seconds: f64| log.start_us().saturating_add((seconds * 1e6).round() as i64);
    let mut texts = log.texts().into_iter().peekable();
    let mut params = log.param_records().iter().peekable();
    // Everything in time order: at the same time, parameters, then texts, then data.
    for r in records.iter().map(Some).chain([None]) {
        let t = r.map_or(i64::MAX, |r| r.time_us());
        loop {
            let param_at = params.peek().map_or(i64::MAX, |p| p.time_us);
            let text_at = texts.peek().map_or(i64::MAX, |x| us(x.time));
            if param_at <= text_at && param_at <= t {
                let Some(p) = params.next() else { break };
                c.send.heartbeats_until(p.time_us);
                c.param(p);
            } else if text_at <= t {
                let Some(x) = texts.next() else { break };
                c.send.heartbeats_until(text_at);
                let severity = x.severity.and_then(apm::MavSeverity::from_u8).unwrap_or(apm::MavSeverity::MAV_SEVERITY_INFO);
                c.send.text(text_at, severity, &x.text);
            } else {
                break;
            }
        }
        if let Some(r) = r {
            c.send.heartbeats_until(t);
            c.take(r);
        }
    }
    (c.send.out, c.send.data, start.max(0) as u64)
}

#[derive(Default)]
struct State {
    /// Radians: roll, pitch, yaw.
    attitude: Option<(f64, f64, f64)>,
    /// North and east, m/s, from the EKF (None: not valid).
    ground: Option<[f64; 2]>,
    /// Down, m/s, from the EKF (None: not valid).
    down: Option<f64>,
    /// The GPS's velocity (NED, m/s), for where the EKF has none.
    gps_velocity: Option<[f64; 3]>,
    /// Radians, from the EKF (else the attitude's).
    heading: Option<f64>,
    /// m above sea level.
    alt: Option<f64>,
    /// m above where the EKF started (what PX4 sends until there is a home).
    local_alt: Option<f64>,
    home_alt: Option<f64>,
    /// Fixed wing: the altitude aimed for (m above sea level), and the airspeed less the one aimed
    /// for (m/s).
    target_alt: Option<f64>,
    airspeed_error: Option<f64>,
    /// m/s, calibrated.
    airspeed: Option<f64>,
    /// The airspeed is a sensor's (logs that say).
    airspeed_sensor: Option<bool>,
    /// 0 to 1, per thrust setpoint (a VTOL has one for hover and one for forward flight).
    thrust: [f64; 2],
    /// Remaining charge (0 to 1) of each battery.
    batteries: BTreeMap<u8, f64>,
    /// Clipping per IMU, all axes.
    clipping: [u32; 3],
    /// The accelerometer in use.
    accel: Option<f64>,
    /// The estimator in use.
    estimator: u8,
    /// An EKF position was sent: the GPS's stops standing in for it.
    ekf_seen: bool,
    reached: Option<u16>,
}

struct Converter<'a> {
    send: Sender,
    version: Option<u32>,
    /// The GPS PX4 used, or in logs without it the first receiver.
    gps_topic: &'static str,
    validated_airspeed: bool,
    wind_topic: &'static str,
    /// Each parameter's index in the full list.
    params: HashMap<&'a str, u16>,
    params_sent: HashSet<&'a str>,
    state: State,
}

/// Roll, pitch and yaw (radians) of the rotation from body (forward, right, down) to north, east,
/// down, `q` as (w, x, y, z): what vehicle_attitude's q is.
fn euler(q: [f64; 4]) -> Option<(f64, f64, f64)> {
    let norm = q.iter().map(|v| v * v).sum::<f64>().sqrt();
    if !(0.5..2.0).contains(&norm) {
        return None; // not set yet
    }
    let [w, x, y, z] = q.map(|v| v / norm);
    let roll = (2.0 * (w * x + y * z)).atan2(1.0 - 2.0 * (x * x + y * y));
    let pitch = (2.0 * (w * y - z * x)).clamp(-1.0, 1.0).asin();
    let yaw = (2.0 * (w * z + x * y)).atan2(1.0 - 2.0 * (y * y + z * z));
    Some((roll, pitch, yaw))
}

/// Radians → degrees, 0 to 360.
fn compass(rad: f64) -> f64 {
    rad.to_degrees().rem_euclid(360.0)
}

impl<'a> Converter<'a> {
    /// The mode and arming a vehicle_status gives; whether they changed.
    fn status(&mut self, r: &Record) -> bool {
        let before = (self.send.mode, self.send.armed);
        if let Some(mode) = r.number("nav_state").and_then(|n| custom_mode(n as u8, self.version)) {
            self.send.mode = mode;
        }
        if let Some(state) = r.number("arming_state") {
            self.send.armed = state == ARMED;
        }
        before != (self.send.mode, self.send.armed)
    }

    /// PARAM_VALUE, numbered as a full list the first time, unsolicited (index 65535) when it
    /// changes later; integers as PX4 sends them, their bits in the float.
    fn param(&mut self, p: &'a mcs_ulog::log::ParamRecord) {
        let name = p.name.as_str();
        let first = self.params_sent.insert(name);
        let param_type = if p.integer {
            apm::MavParamType::MAV_PARAM_TYPE_INT32
        } else {
            apm::MavParamType::MAV_PARAM_TYPE_REAL32
        };
        let msg = MavMessage::PARAM_VALUE(apm::PARAM_VALUE_DATA {
            param_id: name.into(),
            param_value: encode_value(Firmware::Px4, p.value, param_type),
            param_type,
            param_count: self.params.len().min(usize::from(u16::MAX - 1)) as u16,
            param_index: if first {
                self.params.get(name).copied().unwrap_or(u16::MAX)
            } else {
                u16::MAX
            },
        });
        self.send.put(p.time_us, msg);
    }

    fn take(&mut self, r: &Record) {
        let t = r.time_us();
        let n = |f: &str| r.number(f);
        let ms = (t / 1000) as u32;
        let usec = t.max(0) as u64;
        // Topics with one instance per sensor: the first, where only one is sent.
        let first = r.instance() == 0;
        match r.kind() {
            "vehicle_status" if first => {
                if self.status(r) {
                    self.send.heartbeat(t);
                }
            }
            "vehicle_attitude" if first => {
                let (Some(w), Some(x), Some(y), Some(z)) = (n("q[0]"), n("q[1]"), n("q[2]"), n("q[3]")) else {
                    return;
                };
                let Some(attitude) = euler([w, x, y, z]) else { return };
                self.state.attitude = Some(attitude);
                if self.send.due(30, 0, t) {
                    let msg = MavMessage::ATTITUDE(apm::ATTITUDE_DATA {
                        time_boot_ms: ms,
                        roll: attitude.0 as f32,
                        pitch: attitude.1 as f32,
                        yaw: attitude.2 as f32,
                        ..Default::default()
                    });
                    self.send.put(t, msg);
                }
                self.hud(t);
            }
            "vehicle_local_position" if first => {
                let ok = |f: &str| r.flag(f).unwrap_or(true);
                self.state.ground = n("vx").zip(n("vy")).filter(|_| ok("v_xy_valid")).map(|(vn, ve)| [vn, ve]);
                self.state.down = n("vz").filter(|_| ok("v_z_valid"));
                self.state.heading = n("heading").or(n("yaw")).or(self.state.heading);
                if let Some(z) = n("z").filter(|_| r.flag("z_valid").unwrap_or(true)) {
                    self.state.local_alt = Some(-z);
                    if let Some(origin) = n("ref_alt").filter(|_| r.flag("z_global") == Some(true)) {
                        self.state.alt = Some(origin - z);
                    }
                }
                self.hud(t);
            }
            "vehicle_global_position" if first => {
                let Some((lat, lon, alt)) = ekf_position(r).filter(|&(lat, lon, _)| is_place(lat, lon)) else {
                    return;
                };
                // Up to v1.8 it has the velocity and heading too.
                if let (Some(vn), Some(ve), Some(vd)) = (n("vel_n"), n("vel_e"), n("vel_d")) {
                    self.state.ground = Some([vn, ve]);
                    self.state.down = Some(vd);
                }
                self.state.heading = n("yaw").or(self.state.heading);
                // The first one is sent even just after the GPS's last.
                let handoff = !self.state.ekf_seen;
                self.state.ekf_seen = true;
                self.position(t, lat, lon, alt, handoff);
            }
            topic @ ("vehicle_gps_position" | "sensor_gps") if first && topic == self.gps_topic => self.gps(r),
            "home_position" if first => {
                let (Some(lat), Some(lon), Some(alt)) = (n("lat"), n("lon"), n("alt")) else {
                    return;
                };
                if r.flag("valid_alt").unwrap_or(true) {
                    self.state.home_alt = Some(alt);
                }
                if r.flag("valid_hpos").unwrap_or(true) && is_place(lat, lon) && self.send.due(242, 0, t) {
                    let msg = MavMessage::HOME_POSITION(apm::HOME_POSITION_DATA {
                        latitude: e7(lat),
                        longitude: e7(lon),
                        altitude: int(alt, 1000.0),
                        ..Default::default()
                    });
                    self.send.put(t, msg);
                }
            }
            "airspeed_validated" if first => {
                self.state.airspeed = n("calibrated_airspeed_m_s").or(n("equivalent_airspeed_m_s"));
                // airspeed_source: 1 to 3 a sensor, else worked out (AirspeedValidated.msg).
                self.state.airspeed_sensor = r
                    .flag("airspeed_sensor_measurement_valid")
                    .or(n("airspeed_source").map(|s| (1.0..=3.0).contains(&s)));
            }
            "airspeed" if first && !self.validated_airspeed => self.state.airspeed = n("indicated_airspeed_m_s"),
            "battery_status" => self.battery(r),
            "vehicle_thrust_setpoint" => {
                if let (Some(slot), Some(x), Some(y), Some(z)) = (self.state.thrust.get_mut(usize::from(r.instance())), n("xyz[0]"), n("xyz[1]"), n("xyz[2]")) {
                    *slot = (x * x + y * y + z * z).sqrt();
                }
            }
            // Up to v1.13; control 3 is the throttle.
            "actuator_controls_0" if first => self.state.thrust[0] = n("control[3]").unwrap_or(0.0),
            "actuator_outputs" if r.instance() <= 1 && self.send.due(36, r.instance().into(), t) => {
                let o = |i: usize| n(&format!("output[{i}]")).map_or(0, |v| int(v, 1.0));
                let msg = MavMessage::SERVO_OUTPUT_RAW(apm::SERVO_OUTPUT_RAW_DATA {
                    time_usec: t as u32,
                    port: r.instance(),
                    servo1_raw: o(0),
                    servo2_raw: o(1),
                    servo3_raw: o(2),
                    servo4_raw: o(3),
                    servo5_raw: o(4),
                    servo6_raw: o(5),
                    servo7_raw: o(6),
                    servo8_raw: o(7),
                    servo9_raw: o(8),
                    servo10_raw: o(9),
                    servo11_raw: o(10),
                    servo12_raw: o(11),
                    servo13_raw: o(12),
                    servo14_raw: o(13),
                    servo15_raw: o(14),
                    servo16_raw: o(15),
                });
                self.send.put(t, msg);
            }
            "input_rc" if first && self.send.due(65, 0, t) => {
                let count: u8 = n("channel_count").map_or(0, |v| int(v, 1.0));
                let c = |i: u8| n(&format!("values[{i}]")).filter(|_| i < count).map_or(u16::MAX, |v| int(v, 1.0));
                let msg = MavMessage::RC_CHANNELS(apm::RC_CHANNELS_DATA {
                    time_boot_ms: ms,
                    chan1_raw: c(0),
                    chan2_raw: c(1),
                    chan3_raw: c(2),
                    chan4_raw: c(3),
                    chan5_raw: c(4),
                    chan6_raw: c(5),
                    chan7_raw: c(6),
                    chan8_raw: c(7),
                    chan9_raw: c(8),
                    chan10_raw: c(9),
                    chan11_raw: c(10),
                    chan12_raw: c(11),
                    chan13_raw: c(12),
                    chan14_raw: c(13),
                    chan15_raw: c(14),
                    chan16_raw: c(15),
                    chan17_raw: c(16),
                    chan18_raw: c(17),
                    chancount: count,
                    // -1: not known.
                    rssi: n("rssi").filter(|v| *v >= 0.0).map_or(u8::MAX, |v| int(v, 1.0)),
                });
                self.send.put(t, msg);
            }
            "sensor_selection" => self.state.accel = n("accel_device_id"),
            "vehicle_imu_status" => {
                if let Some(slot) = self.state.clipping.get_mut(usize::from(r.instance())) {
                    *slot = int((0..3).filter_map(|i| n(&format!("accel_clipping[{i}]"))).sum(), 1.0);
                }
                // The accelerometer in use (the first, in a log that doesn't say).
                let used = match self.state.accel {
                    Some(id) => n("accel_device_id") == Some(id),
                    None => first,
                };
                if used && self.send.due(241, 0, t) {
                    let v = |f: &str| n(f).unwrap_or(0.0) as f32;
                    // PX4's own use of the three numbers: coning, gyro and accelerometer vibration.
                    let msg = MavMessage::VIBRATION(apm::VIBRATION_DATA {
                        time_usec: usec,
                        vibration_x: n("delta_angle_coning_metric").or(n("gyro_coning_vibration")).unwrap_or(0.0) as f32,
                        vibration_y: v("gyro_vibration_metric"),
                        vibration_z: v("accel_vibration_metric"),
                        clipping_0: self.state.clipping[0],
                        clipping_1: self.state.clipping[1],
                        clipping_2: self.state.clipping[2],
                    });
                    self.send.put(t, msg);
                }
            }
            "estimator_selector_status" => self.state.estimator = n("primary_instance").map_or(0, |i| int(i, 1.0)),
            "estimator_status" if r.instance() == self.state.estimator && n("vel_test_ratio").is_some() && self.send.due(230, 0, t) => {
                let v = |f: &str| n(f).unwrap_or(0.0) as f32;
                let msg = MavMessage::ESTIMATOR_STATUS(apm::ESTIMATOR_STATUS_DATA {
                    time_usec: usec,
                    vel_ratio: v("vel_test_ratio"),
                    pos_horiz_ratio: v("pos_test_ratio"),
                    pos_vert_ratio: v("hgt_test_ratio"),
                    mag_ratio: n("mag_test_ratio").or(n("hdg_test_ratio")).unwrap_or(0.0) as f32,
                    hagl_ratio: v("hagl_test_ratio"),
                    tas_ratio: v("tas_test_ratio"),
                    pos_horiz_accuracy: v("pos_horiz_accuracy"),
                    pos_vert_accuracy: v("pos_vert_accuracy"),
                    flags: apm::EstimatorStatusFlags::from_bits_truncate(n("solution_status_flags").map_or(0, |f| int(f, 1.0))),
                });
                self.send.put(t, msg);
            }
            topic @ ("wind" | "wind_estimate") if first && topic == self.wind_topic => {
                let (Some(north), Some(east)) = (n("windspeed_north"), n("windspeed_east")) else {
                    return;
                };
                if self.send.due(231, 0, t) {
                    let msg = MavMessage::WIND_COV(apm::WIND_COV_DATA {
                        time_usec: usec,
                        wind_x: north as f32,
                        wind_y: east as f32,
                        ..Default::default()
                    });
                    self.send.put(t, msg);
                }
            }
            "radio_status" if first && self.send.due(109, 0, t) => {
                let msg = MavMessage::RADIO_STATUS(apm::RADIO_STATUS_DATA {
                    rxerrors: n("rxerrors").map_or(0, |v| int(v, 1.0)),
                    fixed: n("fix").map_or(0, |v| int(v, 1.0)),
                    rssi: n("rssi").map_or(0, |v| int(v, 1.0)),
                    remrssi: n("remote_rssi").map_or(0, |v| int(v, 1.0)),
                    txbuf: n("txbuf").map_or(0, |v| int(v, 1.0)),
                    noise: n("noise").map_or(0, |v| int(v, 1.0)),
                    remnoise: n("remote_noise").map_or(0, |v| int(v, 1.0)),
                });
                self.send.put(t, msg);
            }
            "position_controller_status" if first && self.send.due(62, 0, t) => {
                let msg = MavMessage::NAV_CONTROLLER_OUTPUT(apm::NAV_CONTROLLER_OUTPUT_DATA {
                    nav_bearing: n("nav_bearing").map_or(0, |b| int(b.to_degrees(), 1.0)),
                    target_bearing: n("target_bearing").map_or(0, |b| int(b.to_degrees(), 1.0)),
                    wp_dist: n("wp_dist").map_or(0, |d| int(d, 1.0)),
                    xtrack_error: n("xtrack_error").unwrap_or(0.0) as f32,
                    alt_error: self.state.target_alt.zip(self.state.alt).map_or(0.0, |(target, alt)| target - alt) as f32,
                    // PX4's sign: too fast is positive (vehicle.rs turns it round).
                    aspd_error: self.state.airspeed_error.unwrap_or(0.0) as f32,
                    ..Default::default()
                });
                self.send.put(t, msg);
            }
            // Altitude and airspeed control (altitudeSp, airspeedSp: up to v1.8).
            "tecs_status" if first => {
                self.state.target_alt = n("altitude_sp").or(n("altitudeSp"));
                let now = n("true_airspeed_filtered").or(n("airspeed_filtered"));
                let target = n("true_airspeed_sp").or(n("airspeed_sp")).or(n("airspeedSp"));
                self.state.airspeed_error = now.zip(target).map(|(now, target)| now - target);
            }
            "mission_result" if first => {
                if let Some(seq) = n("seq_current") {
                    let msg = MavMessage::MISSION_CURRENT(apm::MISSION_CURRENT_DATA {
                        seq: int(seq, 1.0),
                        ..Default::default()
                    });
                    self.send.put(t, msg);
                }
                let reached = r.item_reached().map(|s| s.min(u32::from(u16::MAX)) as u16);
                if let Some(seq) = reached.filter(|_| reached != self.state.reached) {
                    self.send.put(t, MavMessage::MISSION_ITEM_REACHED(apm::MISSION_ITEM_REACHED_DATA { seq }));
                }
                self.state.reached = reached;
            }
            "vehicle_land_detected" if first && self.send.due(245, 0, t) => {
                let Some(landed) = r.flag("landed") else { return };
                let msg = MavMessage::EXTENDED_SYS_STATE(apm::EXTENDED_SYS_STATE_DATA {
                    landed_state: if landed {
                        apm::MavLandedState::MAV_LANDED_STATE_ON_GROUND
                    } else {
                        apm::MavLandedState::MAV_LANDED_STATE_IN_AIR
                    },
                    ..Default::default()
                });
                self.send.put(t, msg);
            }
            _ => {}
        }
    }

    fn gps(&mut self, r: &Record) {
        let t = r.time_us();
        let n = |f: &str| r.number(f);
        let Some(p) = r.gps() else { return };
        self.state.gps_velocity = match (n("vel_n_m_s"), n("vel_e_m_s"), n("vel_d_m_s")) {
            (Some(vn), Some(ve), Some(vd)) if p.fix >= 3 => Some([vn, ve, vd]),
            _ => None,
        };
        if self.send.due(24, 0, t) {
            let msg = MavMessage::GPS_RAW_INT(apm::GPS_RAW_INT_DATA {
                time_usec: t.max(0) as u64,
                lat: e7(p.lat),
                lon: e7(p.lon),
                alt: int(p.alt, 1000.0),
                eph: n("hdop").map_or(u16::MAX, |h| int(h, 100.0)),
                epv: n("vdop").map_or(u16::MAX, |h| int(h, 100.0)),
                vel: n("vel_m_s").map_or(u16::MAX, |v| int(v, 100.0)),
                cog: n("cog_rad").map_or(u16::MAX, |c| int(compass(c), 100.0)),
                fix_type: apm::GpsFixType::from_u8(p.fix).unwrap_or_default(),
                satellites_visible: n("satellites_used").map_or(u8::MAX, |s| int(s, 1.0)),
                ..Default::default()
            });
            self.send.put(t, msg);
        }
        // Until the EKF has a position.
        if !self.state.ekf_seen && p.fix >= 3 && is_place(p.lat, p.lon) {
            self.position(t, p.lat, p.lon, p.alt, false);
        }
    }

    /// GLOBAL_POSITION_INT. `now`: even if one was just sent.
    fn position(&mut self, t: i64, lat: f64, lon: f64, alt: f64, now: bool) {
        self.state.alt = Some(alt);
        if now {
            self.send.last.insert((33, 0), t);
        } else if !self.send.due(33, 0, t) {
            return;
        }
        let relative = self.state.home_alt.map(|h| alt - h).or(self.state.local_alt).unwrap_or(0.0);
        let [vn, ve, vd] = self.velocity();
        let msg = MavMessage::GLOBAL_POSITION_INT(apm::GLOBAL_POSITION_INT_DATA {
            time_boot_ms: (t / 1000) as u32,
            lat: e7(lat),
            lon: e7(lon),
            alt: int(alt, 1000.0),
            relative_alt: int(relative, 1000.0),
            vx: int(vn, 100.0),
            vy: int(ve, 100.0),
            vz: int(vd, 100.0),
            hdg: self.heading().map_or(u16::MAX, |h| int(compass(h), 100.0)),
        });
        self.send.put(t, msg);
    }

    /// NED, m/s: the EKF's, else the GPS's; 0 where neither has it.
    fn velocity(&self) -> [f64; 3] {
        let [gn, ge, gd] = self.state.gps_velocity.unwrap_or_default();
        let [vn, ve] = self.state.ground.unwrap_or([gn, ge]);
        [vn, ve, self.state.down.unwrap_or(gd)]
    }

    fn heading(&self) -> Option<f64> {
        self.state.heading.or(self.state.attitude.map(|a| a.2))
    }

    /// VFR_HUD from what is known so far (no airspeed logged: 0).
    fn hud(&mut self, t: i64) {
        let Some(heading) = self.heading() else { return };
        if !self.send.due(74, 0, t) {
            return;
        }
        let s = &self.state;
        let [vn, ve, vd] = self.velocity();
        // PX4 sends 0 while disarmed, and the larger of a VTOL's two.
        let throttle = if self.send.armed { s.thrust[0].max(s.thrust[1]) } else { 0.0 };
        let msg = MavMessage::VFR_HUD(apm::VFR_HUD_DATA {
            airspeed: s.airspeed.unwrap_or(0.0) as f32,
            groundspeed: vn.hypot(ve) as f32,
            alt: s.alt.unwrap_or(0.0) as f32,
            climb: -vd as f32,
            heading: int(compass(heading), 1.0),
            throttle: int(throttle.clamp(0.0, 1.0), 100.0),
        });
        self.send.put(t, msg);
    }

    /// BATTERY_STATUS per battery; the one with the least left also as SYS_STATUS, as PX4 does.
    fn battery(&mut self, r: &Record) {
        let t = r.time_us();
        let n = |f: &str| r.number(f);
        let id = r.instance();
        // Disconnected: PX4 goes on sending it, with nothing known.
        let connected = r.flag("connected").unwrap_or(true);
        let n = |f: &str| n(f).filter(|_| connected);
        let left = n("remaining").filter(|v| *v >= 0.0);
        let unplugged = if connected {
            self.state.batteries.insert(id, left.unwrap_or(1.0));
            false
        } else {
            self.state.batteries.remove(&id).is_some()
        };
        if !self.send.due(147, id.into(), t) && !unplugged {
            return;
        }
        // 0 V, -1 A, -1 mAh, -1 left: not known (BatteryStatus.msg).
        let volt = n("voltage_v").filter(|v| *v > 0.0);
        let current: i16 = n("current_a").filter(|v| *v >= 0.0).map_or(-1, |a| int(a, 100.0));
        let remaining: i8 = left.map_or(-1, |v| int(v, 100.0));
        let (voltages, voltages_ext) = cells(volt);
        let msg = MavMessage::BATTERY_STATUS(apm::BATTERY_STATUS_DATA {
            id,
            voltages,
            voltages_ext,
            current_battery: current,
            current_consumed: n("discharged_mah").filter(|v| *v >= 0.0).map_or(-1, |c| int(c, 1.0)),
            energy_consumed: -1,
            temperature: n("temperature").map_or(i16::MAX, |c| int(c, 100.0)),
            battery_remaining: remaining,
            ..Default::default()
        });
        self.send.put(t, msg);
        let lowest = self.state.batteries.iter().min_by(|a, b| a.1.total_cmp(b.1)).map(|(&id, _)| id);
        if lowest.is_none_or(|l| l == id) {
            let aspd = apm::MavSysStatusSensor::MAV_SYS_STATUS_SENSOR_DIFFERENTIAL_PRESSURE;
            let sensor = if self.state.airspeed_sensor == Some(true) {
                aspd
            } else {
                apm::MavSysStatusSensor::empty()
            };
            let msg = MavMessage::SYS_STATUS(apm::SYS_STATUS_DATA {
                onboard_control_sensors_present: sensor,
                onboard_control_sensors_enabled: sensor,
                onboard_control_sensors_health: sensor,
                voltage_battery: volt.map_or(u16::MAX, |v| int(v, 1000.0)),
                current_battery: current,
                battery_remaining: remaining,
                ..Default::default()
            });
            self.send.put(t, msg);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::open_log::{LogSource, OpenLog};
    use crate::playback::LogFile;
    use mavlink::MavHeader;
    use mcs_ulog::synth::{Value as V, Writer};

    const START: u64 = 10_000_000;
    const UTC: u64 = 1_765_000_000_000_000;

    /// A short flight of a PX4 v1.14 quad, system 7: Hold, armed, then Return.
    fn flight() -> Vec<u8> {
        let mut w = Writer::new(START, 0, 0);
        w.info_text("sys_name", "PX4");
        w.info_text("ver_sw", "1a2b3c4d5e6f");
        w.info_u32("ver_sw_release", 0x010E_03FF);
        w.param("MAV_SYS_ID", V::I32(7));
        w.param("MPC_XY_VEL_MAX", V::F(12.5));
        w.format("vehicle_status:uint64_t timestamp;uint8_t nav_state;uint8_t arming_state;uint8_t system_type;uint8_t system_id;");
        w.format("vehicle_attitude:uint64_t timestamp;float[4] q;");
        w.format("vehicle_local_position:uint64_t timestamp;float z;float vx;float vy;float vz;float heading;bool z_valid;bool v_xy_valid;");
        w.format("vehicle_global_position:uint64_t timestamp;double lat;double lon;float alt;");
        w.format("vehicle_gps_position:uint64_t timestamp;uint64_t time_utc_usec;int32_t lat;int32_t lon;int32_t alt;float hdop;float vel_m_s;uint8_t fix_type;uint8_t satellites_used;");
        w.format("home_position:uint64_t timestamp;double lat;double lon;float alt;bool valid_alt;bool valid_hpos;");
        w.format("battery_status:uint64_t timestamp;float voltage_v;float current_a;float discharged_mah;float remaining;bool connected;");
        w.format("vehicle_thrust_setpoint:uint64_t timestamp;float[3] xyz;");
        let status = w.subscribe("vehicle_status", 0);
        let att = w.subscribe("vehicle_attitude", 0);
        let local = w.subscribe("vehicle_local_position", 0);
        let global = w.subscribe("vehicle_global_position", 0);
        let gps = w.subscribe("vehicle_gps_position", 0);
        let home = w.subscribe("home_position", 0);
        let batteries = [w.subscribe("battery_status", 0), w.subscribe("battery_status", 1)];
        let thrust = w.subscribe("vehicle_thrust_setpoint", 0);
        let state = |t: u64, nav: u8, arm: u8| [V::U64(START + t), V::U8(nav), V::U8(arm), V::U8(2), V::U8(7)];
        w.data(status, &state(0, 4, 1));
        w.data(home, &[V::U64(START), V::D(41.5), V::D(-87.6), V::F(200.0), V::U8(1), V::U8(1)]);
        w.data(status, &state(500_000, 4, 2));
        w.text(4, START + 600_000, "Low battery level! Return advised");
        for i in 1..=40u64 {
            let t = V::U64(START + i * 50_000);
            // Rolled 90 degrees right, heading north.
            let half = std::f32::consts::FRAC_1_SQRT_2;
            w.data(thrust, &[t, V::F(0.0), V::F(0.0), V::F(-0.5)]);
            w.data(
                local,
                &[
                    t,
                    V::F(-10.0),
                    V::F(3.0),
                    V::F(4.0),
                    V::F(-1.0),
                    V::F(-std::f32::consts::FRAC_PI_2),
                    V::U8(1),
                    V::U8(1),
                ],
            );
            w.data(att, &[t, V::F(half), V::F(half), V::F(0.0), V::F(0.0)]);
            w.data(
                gps,
                &[
                    t,
                    V::U64(UTC + i * 50_000),
                    V::I32(415_000_000),
                    V::I32(-876_000_000),
                    V::I32(210_000),
                    V::F(0.8),
                    V::F(5.0),
                    V::U8(3),
                    V::U8(12),
                ],
            );
            w.data(global, &[t, V::D(41.5), V::D(-87.6), V::F(210.0)]);
            w.data(batteries[0], &[t, V::F(16.0), V::F(10.0), V::F(100.0), V::F(0.9), V::U8(1)]);
            w.data(batteries[1], &[t, V::F(15.0), V::F(-1.0), V::F(-1.0), V::F(0.4), V::U8(1)]);
        }
        w.data(status, &state(2_100_000, 5, 2));
        w.param("MAV_SYS_ID", V::I32(9));
        w.finish()
    }

    fn played(bytes: Vec<u8>) -> Vec<(u64, MavHeader, MavMessage)> {
        let (tlog, _, _) = convert(&Log::parse(bytes).unwrap(), 0);
        crate::tlog::frames(&tlog).filter_map(|f| Some((f.time_us, f.header, f.msg?))).collect()
    }

    #[test]
    fn a_px4_log_plays_as_the_vehicle_sending_telemetry() {
        let msgs = played(flight());
        assert!(msgs.iter().all(|(_, h, _)| h.system_id == 7 && h.component_id == 1));
        assert!(msgs.windows(2).all(|w| w[0].0 <= w[1].0), "in time order");
        assert_eq!(msgs[0].0, UTC, "on the GPS's clock");
        let MavMessage::HEARTBEAT(hb) = &msgs[0].2 else { panic!("a heartbeat first") };
        assert_eq!(
            (hb.autopilot, hb.mavtype, hb.custom_mode),
            (apm::MavAutopilot::MAV_AUTOPILOT_PX4, apm::MavType::MAV_TYPE_QUADROTOR, px4(4, 3))
        );
        assert!(!hb.base_mode.contains(apm::MavModeFlag::MAV_MODE_FLAG_SAFETY_ARMED));

        // The vehicle as MCS shows it live, at the end.
        let mut v = crate::vehicle::VehicleState::new(7, 1);
        msgs.iter().for_each(|(_, h, m)| v.update(h, m));
        assert_eq!(v.firmware, Firmware::Px4);
        let hb = msgs
            .iter()
            .rev()
            .find_map(|m| if let MavMessage::HEARTBEAT(h) = &m.2 { Some(h) } else { None })
            .unwrap();
        assert_eq!(hb.custom_mode, px4(4, 5));
        assert!(hb.base_mode.contains(apm::MavModeFlag::MAV_MODE_FLAG_SAFETY_ARMED));

        let last = |id: u32| {
            use mavlink::Message;
            msgs.iter().rev().find(|m| m.2.message_id() == id).map(|m| m.2.clone()).unwrap()
        };
        let MavMessage::ATTITUDE(a) = last(30) else { panic!() };
        assert!((a.roll.to_degrees() - 90.0).abs() < 0.1 && a.pitch.abs() < 1e-3, "{a:?}");
        let MavMessage::GLOBAL_POSITION_INT(g) = last(33) else { panic!() };
        assert_eq!(
            (g.lat, g.alt, g.relative_alt, g.vx, g.vz, g.hdg),
            (415_000_000, 210_000, 10_000, 300, -100, 27_000)
        );
        let MavMessage::VFR_HUD(h) = last(74) else { panic!() };
        assert_eq!((h.groundspeed, h.climb, h.heading, h.throttle), (5.0, 1.0, 270, 50));
        let MavMessage::GPS_RAW_INT(g) = last(24) else { panic!() };
        assert_eq!((g.eph, g.vel, g.satellites_visible, g.fix_type as u8), (80, 500, 12, 3));
        let MavMessage::SYS_STATUS(s) = last(1) else { panic!() };
        assert_eq!(
            (s.voltage_battery, s.current_battery, s.battery_remaining),
            (15_000, -1, 40),
            "the battery with the least left"
        );
        assert!(
            msgs.iter()
                .any(|m| matches!(&m.2, MavMessage::STATUSTEXT(t) if t.severity == apm::MavSeverity::MAV_SEVERITY_WARNING))
        );
        // 2 s of 20 Hz attitude, at 10 Hz.
        assert_eq!(msgs.iter().filter(|m| matches!(m.2, MavMessage::ATTITUDE(_))).count(), 20);
    }

    #[test]
    fn climb_and_ground_speed_are_valid_apart_and_the_gps_s_stand_in() {
        let mut w = Writer::new(START, 0, 0);
        w.format("vehicle_local_position:uint64_t timestamp;float vx;float vy;float vz;float heading;bool v_xy_valid;bool v_z_valid;");
        w.format("sensor_gps:uint64_t timestamp;int32_t lat;int32_t lon;int32_t alt;float vel_n_m_s;float vel_e_m_s;float vel_d_m_s;uint8_t fix_type;");
        let (local, gps) = (w.subscribe("vehicle_local_position", 0), w.subscribe("sensor_gps", 0));
        let speeds = [(0, 1), (1, 0), (0, 0)];
        for (i, (xy, z)) in speeds.into_iter().enumerate() {
            let t = V::U64(START + 1_000_000 * (i as u64 + 1));
            w.data(local, &[t, V::F(3.0), V::F(4.0), V::F(-2.0), V::F(0.0), V::U8(xy), V::U8(z)]);
        }
        for (i, speed) in [6.0, 7.0].into_iter().enumerate() {
            let t = V::U64(START + 1_000_000 * (i as u64 + 4));
            w.data(
                gps,
                &[
                    t,
                    V::I32(415_000_000),
                    V::I32(-876_000_000),
                    V::I32(0),
                    V::F(speed),
                    V::F(0.0),
                    V::F(1.0),
                    V::U8(3),
                ],
            );
        }
        let msgs = played(w.finish());
        let huds: Vec<_> = msgs
            .iter()
            .filter_map(|m| {
                if let MavMessage::VFR_HUD(h) = &m.2 {
                    Some((h.groundspeed, h.climb))
                } else {
                    None
                }
            })
            .collect();
        assert_eq!(huds, [(0.0, 2.0), (5.0, 0.0), (0.0, 0.0)]);
        let gps: Vec<_> = msgs
            .iter()
            .filter_map(|m| {
                if let MavMessage::GLOBAL_POSITION_INT(g) = &m.2 {
                    Some((g.vx, g.vz))
                } else {
                    None
                }
            })
            .collect();
        assert_eq!(gps, [(600, 100), (700, 100)], "as it changes");
    }

    #[test]
    fn an_unplugged_battery_is_not_known_any_more() {
        let mut w = Writer::new(START, 0, 0);
        w.format("battery_status:uint64_t timestamp;float voltage_v;float current_a;float remaining;bool connected;");
        let id = w.subscribe("battery_status", 0);
        // Unplugged within the 100 ms between two messages: sent all the same.
        for (t, connected) in [(0, 1), (50_000, 0), (1_000_000, 1)] {
            w.data(id, &[V::U64(START + t), V::F(16.0), V::F(5.0), V::F(0.5), V::U8(connected)]);
        }
        let msgs = played(w.finish());
        let main: Vec<_> = msgs
            .iter()
            .filter_map(|m| {
                if let MavMessage::SYS_STATUS(s) = &m.2 {
                    Some((s.voltage_battery, s.battery_remaining))
                } else {
                    None
                }
            })
            .collect();
        assert_eq!(main, [(16_000, 50), (u16::MAX, -1), (16_000, 50)]);
        let each: Vec<_> = msgs
            .iter()
            .filter_map(|m| {
                if let MavMessage::BATTERY_STATUS(b) = &m.2 {
                    Some((b.voltages[0], b.current_battery))
                } else {
                    None
                }
            })
            .collect();
        assert_eq!(each, [(16_000, 500), (u16::MAX, -1), (16_000, 500)]);
    }

    #[test]
    fn the_altitude_and_airspeed_aimed_for_play() {
        for names in [
            ["altitude_sp", "true_airspeed_filtered", "true_airspeed_sp"],
            ["altitudeSp", "airspeed_filtered", "airspeedSp"],
        ] {
            let mut w = Writer::new(START, 0, 0);
            w.format(&format!(
                "tecs_status:uint64_t timestamp;float {};float {};float {};",
                names[0], names[1], names[2]
            ));
            w.format("vehicle_global_position:uint64_t timestamp;double lat;double lon;float alt;");
            w.format("position_controller_status:uint64_t timestamp;float wp_dist;");
            let (tecs, pos, nav) = (
                w.subscribe("tecs_status", 0),
                w.subscribe("vehicle_global_position", 0),
                w.subscribe("position_controller_status", 0),
            );
            w.data(pos, &[V::U64(START), V::D(41.5), V::D(-87.6), V::F(200.0)]);
            w.data(tecs, &[V::U64(START), V::F(230.0), V::F(20.0), V::F(18.0)]);
            w.data(nav, &[V::U64(START), V::F(50.0)]);
            let nav = played(w.finish())
                .into_iter()
                .find_map(|m| if let MavMessage::NAV_CONTROLLER_OUTPUT(n) = m.2 { Some(n) } else { None })
                .unwrap();
            assert_eq!((nav.wp_dist, nav.alt_error, nav.aspd_error), (50, 30.0, 2.0), "{names:?}");
        }
    }

    #[test]
    fn parameters_come_back_as_logged() {
        let log = Log::parse(flight()).unwrap();
        let (tlog, _, origin) = convert(&log, 0);
        let file = LogFile::from_onboard_log(Path::new("flight.ulg"), tlog, origin);
        let values: Vec<(String, f64)> = file.params[&(7, 1)].iter().map(|p| (p.param.name.clone(), p.param.value)).collect();
        assert_eq!(
            values,
            [("MAV_SYS_ID".into(), 7.0), ("MPC_XY_VEL_MAX".into(), 12.5), ("MAV_SYS_ID".into(), 9.0)]
        );
    }

    #[test]
    fn opens_by_its_first_bytes_and_plays_on_review_s_time_axis() {
        for name in ["flight.ulg", "flight.bin", "flight"] {
            let open = OpenLog::from_bytes(Path::new(name), flight()).unwrap();
            assert!(matches!(open.source(), LogSource::Ulog(_)), "{name}");
            let att = open.values("vehicle_attitude.q[0]").unwrap();
            let file = open.playback().unwrap();
            let first = file.entries.iter().find(|e| e.msg_id == 30).unwrap();
            assert!(((first.time_us - file.start_us()) as f64 / 1e6 - att.time[0]).abs() < 1e-6);
        }
        assert!(
            OpenLog::from_bytes(Path::new("x.ulg"), b"something else".to_vec())
                .unwrap_err()
                .contains("not a PX4 log")
        );
    }

    #[test]
    fn modes_and_version() {
        let log = Log::parse(flight()).unwrap();
        assert_eq!(banner(&log).as_deref(), Some("PX4 V1.14.3 (1a2b3c4d)"));
        assert_eq!(firmware(&log), Firmware::Px4);
        assert_eq!(modes(&log).iter().map(|m| m.name.clone()).collect::<Vec<_>>(), ["Loiter", "RTL"]);
        // The same number, another mode from v1.15.
        assert_eq!(custom_mode(6, Some(0x010E_03FF)), Some(px4(4, 5)));
        assert_eq!(custom_mode(6, Some(0x010F_00FF)), Some(px4(3, 2)));
        assert_eq!(custom_mode(30, None), Some(px4(4, 18)));
        assert_eq!(custom_mode(31, None), None);
        for n in (0..=30).filter(|&n| n != 11) {
            for v in [None, Some(0x0110_00FF)] {
                let name = mode_name(Firmware::Px4, custom_mode(n, v).unwrap());
                assert!(!name.starts_with("Mode "), "nav_state {n} has no name");
            }
        }
    }
}
