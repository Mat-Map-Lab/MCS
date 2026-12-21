//! Playing back an ArduPilot DataFlash log (`.bin`, the vehicle's onboard log) as a telemetry log
//! is played ([`crate::playback`]): [`to_tlog`] turns its messages into the MAVLink the vehicle
//! would have sent a ground station, in a telemetry log's format, so the same player, seek and
//! panels show the flight. Nothing new on the Hub side.
//!
//! The onboard log is much denser than a telemetry link, so streams are sent at most at
//! [`STREAM_GAP_US`] (10 Hz), like a fast telemetry link. Read from the log: attitude (ATT), GPS,
//! the EKF's position (POS), barometer climb rate (BARO), batteries (BAT), flight mode (MODE),
//! arming (EV), texts (MSG), parameters (PARM), the mission (CMD) and the item flown (MISE), RC in
//! and out (RCIN, RCOU), home and EKF origin (ORGN), airspeed (ARSP), throttle (CTUN), vibration
//! (VIBE), terrain (TERR), board power (POWR), angle of attack and sideslip (AOA), the EKF's
//! velocity, variances, solution status and wind (EKF3's XKF1 / XKF4 / XKF2, EKF2's NKF1 / NKF4 /
//! NKF2: the primary core),
//! Plane's navigation (NTUN: distance and bearing to the waypoint, altitude and airspeed errors)
//! and the telemetry radio (RAD). Arming: EV (armed / disarmed), ARM (ArmState),
//! Plane's STAT (Armed), whichever the log has. Field names, units and meanings: ArduPilot's log
//! message pages, https://ardupilot.org/copter/docs/logmessages.html and
//! https://ardupilot.org/plane/docs/logmessages.html. A DataFlash text has no severity: INFO.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use mavlink::dialects::ardupilotmega::{self as apm, MavMessage};
use mavlink::{MavHeader, MessageData};
use mcs_dataflash::Log;
use mcs_dataflash::log::Record;
use num_traits::FromPrimitive;

use crate::modes::Firmware;
use crate::tlog::encode;

/// Shortest time between two messages of one stream (and instance): 10 Hz.
pub const STREAM_GAP_US: i64 = 100_000;
/// A heartbeat every second, and at each mode change and arming.
const HEARTBEAT_GAP_US: i64 = 1_000_000;

/// The DataFlash messages read (texts come joined, from [`Log::texts`]).
const KINDS: &[&str] = &[
    "ATT", "GPS", "POS", "BARO", "BAT", "MODE", "EV", "ARM", "STAT", "PARM", "CMD", "MISE", "RCIN", "RCOU", "ORGN", "ARSP", "CTUN", "VIBE", "TERR", "POWR",
    "AOA", "XKF4", "NKF4", "XKF2", "NKF2", "NTUN", "RAD", "XKF1", "NKF1",
];

/// The EKF's velocity (XKF1 / NKF1) stands in for the GPS's and the barometer's this long after
/// it was logged; older (the EKF no longer logged), the GPS's and the barometer's again.
const EKF_VELOCITY_FRESH_US: i64 = 1_000_000;

/// EV ids (ArduPilot's log message pages): armed, disarmed, armed by AUTO_ARM.
const EV_ARMED: f64 = 10.0;
const EV_DISARMED: f64 = 11.0;
const EV_AUTO_ARMED: f64 = 15.0;

/// A DataFlash log, by its first bytes (each message starts 0xA3 0x95; the first is an FMT, 128)
/// or its name.
pub fn is_dataflash(path: &Path, data: &[u8]) -> bool {
    data.starts_with(&[0xA3, 0x95, 0x80]) || path.extension().is_some_and(|e| e.eq_ignore_ascii_case("bin"))
}

/// Read a DataFlash log's bytes and turn it into a telemetry log's ([`to_tlog`]); when the log has
/// no GPS time, it is placed so that it ends when the file was last written. With it: the Unix
/// time (µs) the telemetry log gives the DataFlash log's first record (its own time zero, where
/// LOG REVIEW's time axis starts).
pub fn read_as_tlog(path: &Path, data: &[u8]) -> Result<(Vec<u8>, u64), String> {
    log_as_tlog(path, &Log::parse(data.to_vec())?)
}

/// [`read_as_tlog`] for a log parsed already (`path`: its file, for when it was last written).
pub fn log_as_tlog(path: &Path, log: &Log) -> Result<(Vec<u8>, u64), String> {
    let modified = std::fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or_else(crate::tlog::now_us, |d| d.as_micros() as u64);
    let fallback = modified.saturating_sub((log.duration() * 1e6) as u64);
    let (bytes, data, origin) = convert(log, fallback);
    if data == 0 {
        return Err("nothing to play in this DataFlash log (no flight data)".into());
    }
    Ok((bytes, origin))
}

/// The log's messages as a telemetry log (MAVLink 2 frames, each after its time), from the vehicle
/// (its SYSID_THISMAV, else 1). Times: the log's GPS time, else from `fallback_start_unix_us`.
pub fn to_tlog(log: &Log, fallback_start_unix_us: u64) -> Vec<u8> {
    convert(log, fallback_start_unix_us).0
}

/// The vehicle's system id: its SYSID_THISMAV, else 1; never the ground station's (MCS's own, or
/// 255), which playback would take for ground station traffic.
fn vehicle_sysid(records: &[Record]) -> u8 {
    let gcs = crate::link::gcs_sysid();
    let usable = |v: u8| (1..=254).contains(&v) && v != gcs;
    records
        .iter()
        .filter(|r| r.kind() == "PARM" && r.text("Name").as_deref() == Some("SYSID_THISMAV"))
        .find_map(|r| r.number("Value"))
        .filter(|v| (1.0..=254.0).contains(v))
        .map(|v| v as u8)
        .filter(|&v| usable(v))
        .unwrap_or(if usable(1) { 1 } else { 2 })
}

/// [`to_tlog`], how many of the messages are data (not the heartbeats MCS adds), and the Unix time
/// (µs) given to the log's first record.
fn convert(log: &Log, fallback_start_unix_us: u64) -> (Vec<u8>, usize, u64) {
    let records = log.records(KINDS);
    let firmware = firmware_of(log, &records);
    let sysid = vehicle_sysid(&records);
    let fallback = i64::try_from(fallback_start_unix_us).unwrap_or(i64::MAX);
    // A GPS time that can't be (damaged: before 1970, or past what i64 µs holds) is not used.
    let gps_start = log.start_utc_ms().filter(|ms| ms.is_finite() && *ms >= 0.0 && *ms * 1000.0 < i64::MAX as f64);
    let start_unix_us = gps_start.map_or(fallback, |ms| (ms * 1000.0) as i64);
    let mut c = Converter {
        out: Vec::new(),
        header: MavHeader {
            system_id: sysid.into(),
            component_id: 1,
            sequence: 0,
        },
        // Saturating: a damaged GPS clock can put the start anywhere.
        base_us: start_unix_us.saturating_sub(log.start_us()),
        firmware,
        mav_type: mav_type(firmware),
        state: State::default(),
        last: HashMap::new(),
        params: params_in_order(&records),
        params_sent: HashSet::new(),
        next_cmd: None,
        next_heartbeat: None,
        pos_seen: false,
        text_id: 0,
        data: 0,
    };
    // Before its first MODE the vehicle was in the first mode logged; before its first arming
    // record, armed if that one disarms (EV, ARM) or says armed (STAT, a state, not a change).
    c.state.mode = records.iter().find(|r| r.kind() == "MODE").and_then(mode_of).unwrap_or(0);
    c.state.armed = records
        .iter()
        .find_map(|r| Some((r.kind() == "STAT", arming(r)?)))
        .is_some_and(|(state, armed)| armed == state);

    // Texts come in file order: put them in time order (equal times stay in file order).
    let mut texts: Vec<(i64, String)> = log
        .texts()
        .into_iter()
        .map(|t| (log.start_us().saturating_add((t.time * 1e6) as i64), t.text))
        .collect();
    texts.sort_by_key(|(t, _)| *t);
    let mut texts = texts.into_iter().peekable();
    for r in &records {
        let t = r.time_us();
        // Texts at their own time (in order: no earlier than what was sent before).
        while let Some((tt, text)) = texts.next_if(|(tt, _)| *tt <= t) {
            let tt = tt.max(c.state.last_t);
            c.heartbeats_until(tt);
            c.text(tt, &text);
            c.state.last_t = tt;
        }
        c.heartbeats_until(t);
        c.take(r);
        c.state.last_t = c.state.last_t.max(t);
    }
    for (tt, text) in texts {
        let tt = tt.max(c.state.last_t);
        c.heartbeats_until(tt);
        c.text(tt, &text);
        c.state.last_t = tt;
    }
    (c.out, c.data, start_unix_us.max(0) as u64)
}

/// The firmware: from its banner, else from parameters only one firmware has.
fn firmware_of(log: &Log, records: &[Record]) -> Firmware {
    let fw = log.banner().map_or(Firmware::Unknown, |b| Firmware::from_banner(&b));
    if fw != Firmware::Unknown {
        return fw;
    }
    let names: HashSet<String> = records.iter().filter(|r| r.kind() == "PARM").filter_map(|r| r.text("Name")).collect();
    let has = |n: &str| names.contains(n);
    if has("WPNAV_SPEED") {
        Firmware::ArduCopter
    } else if has("TECS_CLMB_MAX") {
        Firmware::ArduPlane
    } else if has("CRUISE_SPEED") {
        Firmware::ArduRover
    } else if has("SURFACE_DEPTH") {
        Firmware::ArduSub
    } else {
        Firmware::Unknown
    }
}

fn mav_type(fw: Firmware) -> apm::MavType {
    match fw {
        Firmware::ArduPlane => apm::MavType::MAV_TYPE_FIXED_WING,
        Firmware::ArduCopter => apm::MavType::MAV_TYPE_QUADROTOR,
        Firmware::ArduRover => apm::MavType::MAV_TYPE_GROUND_ROVER,
        Firmware::ArduSub => apm::MavType::MAV_TYPE_SUBMARINE,
        _ => apm::MavType::MAV_TYPE_GENERIC,
    }
}

/// MODE's mode number (`Mode`; `ModeNum` is the same number).
fn mode_of(r: &Record) -> Option<u32> {
    r.number("Mode").or_else(|| r.number("ModeNum")).filter(|n| *n >= 0.0).map(|n| n as u32)
}

/// Armed (true) or disarmed (false), from a record that says: EV ARMED / AUTO_ARMED / DISARMED,
/// ARM's ArmState ("true if vehicle is now armed"), Plane's STAT Armed ("Arm status").
fn arming(r: &Record) -> Option<bool> {
    match r.kind() {
        "EV" => match r.number("Id")? {
            EV_ARMED | EV_AUTO_ARMED => Some(true),
            EV_DISARMED => Some(false),
            _ => None,
        },
        "ARM" => Some(r.number("ArmState")? != 0.0),
        "STAT" => Some(r.number("Armed")? != 0.0),
        _ => None,
    }
}

/// Each parameter's index in the order first logged (the list as the vehicle would have sent it).
fn params_in_order(records: &[Record]) -> HashMap<String, u16> {
    let mut index = HashMap::new();
    for name in records.iter().filter(|r| r.kind() == "PARM").filter_map(|r| r.text("Name")) {
        if !name.is_empty() && !index.contains_key(&name) {
            let i = index.len().min(usize::from(u16::MAX - 1)) as u16;
            index.insert(name, i);
        }
    }
    index
}

/// The EKF core an XKF / NKF record is for (its instance, else its C field).
fn ekf_core(r: &Record) -> i64 {
    r.instance().or(r.number("C").map(|c| c as i64)).unwrap_or(0)
}

/// The first instance (GPS 1, battery 1…), or a type logged without instances.
fn first(r: &Record) -> bool {
    r.instance().is_none_or(|i| i == 0)
}

fn e7(deg: f64) -> i32 {
    (deg * 1e7).round() as i32
}

/// m → mm, or cm, … (`scale`), clamped into the type.
fn int<T: num_traits::Bounded + num_traits::NumCast>(v: f64, scale: f64) -> T {
    let v = (v * scale).round();
    num_traits::cast(v).unwrap_or(if v > 0.0 { T::max_value() } else { T::min_value() })
}

/// Degrees → radians in -π..π.
fn rad(deg: f64) -> f32 {
    let r = deg.to_radians();
    (r.sin().atan2(r.cos())) as f32
}

#[derive(Default)]
struct Gps {
    status: u8,
    /// m above sea level
    alt: f64,
    /// m/s
    speed: f64,
    /// degrees
    course: f64,
}

#[derive(Default)]
struct State {
    mode: u32,
    armed: bool,
    /// Degrees (ATT).
    attitude: Option<(f64, f64, f64)>,
    gps: Option<Gps>,
    /// m above sea level (POS, else GPS).
    alt: Option<f64>,
    /// m/s, up (BARO, else Copter's CTUN).
    climb: Option<f64>,
    climb_from_baro: bool,
    /// m/s (ARSP, else Plane's CTUN).
    airspeed: Option<f64>,
    airspeed_from_sensor: bool,
    /// The first airspeed sensor's (ARSP) being used and healthy flags, in logs that have them.
    airspeed_sensor: Option<(bool, bool)>,
    /// Percent.
    throttle: Option<f64>,
    home_alt: Option<f64>,
    /// The EKF's primary core (XKF4 / NKF4's PI): the core whose wind is sent.
    ekf_primary: Option<i64>,
    /// The primary core's velocity (XKF1 / NKF1), NED m/s, and when it was logged.
    ekf_velocity: Option<(i64, [f64; 3])>,
    /// Per IMU (VIBE): x, y, z, clipping.
    vibe: [(f32, f32, f32, u32); 3],
    last_t: i64,
}

struct Converter {
    out: Vec<u8>,
    header: MavHeader,
    /// Unix µs at the log's time 0 (boot).
    base_us: i64,
    firmware: Firmware,
    mav_type: apm::MavType,
    state: State,
    /// Last time each stream (message id, instance) was sent.
    last: HashMap<(u32, i64), i64>,
    /// Each parameter's index in the full list (by first appearance).
    params: HashMap<String, u16>,
    params_sent: HashSet<String>,
    /// The next CMD of the list being logged (CNum, and the list's CTot).
    next_cmd: Option<(u32, u16)>,
    next_heartbeat: Option<i64>,
    /// An EKF position (POS) was sent: the GPS's stops standing in for it.
    pos_seen: bool,
    text_id: u16,
    /// Messages sent that came from the log (not the heartbeats added).
    data: usize,
}

impl Converter {
    fn put(&mut self, t: i64, msg: MavMessage) {
        // Saturating: a damaged time can be anything up to i64::MAX (never a panic).
        let unix = self.base_us.saturating_add(t).max(0) as u64;
        if !matches!(msg, MavMessage::HEARTBEAT(_)) {
            self.data += 1;
        }
        self.out.extend(encode(unix, &self.header, &msg));
        self.header.sequence = self.header.sequence.wrapping_add(1);
    }

    /// Sends a stream's message only when [`STREAM_GAP_US`] has passed since its last.
    fn due(&mut self, id: u32, instance: i64, t: i64) -> bool {
        match self.last.get(&(id, instance)) {
            Some(&last) if t >= last && t - last < STREAM_GAP_US => false,
            _ => {
                self.last.insert((id, instance), t);
                true
            }
        }
    }

    fn heartbeat(&mut self, t: i64) {
        let mut base_mode = apm::MavModeFlag::MAV_MODE_FLAG_CUSTOM_MODE_ENABLED;
        if self.state.armed {
            base_mode |= apm::MavModeFlag::MAV_MODE_FLAG_SAFETY_ARMED;
        }
        let msg = MavMessage::HEARTBEAT(apm::HEARTBEAT_DATA {
            custom_mode: self.state.mode,
            mavtype: self.mav_type,
            autopilot: apm::MavAutopilot::MAV_AUTOPILOT_ARDUPILOTMEGA,
            base_mode,
            system_status: if self.state.armed {
                apm::MavState::MAV_STATE_ACTIVE
            } else {
                apm::MavState::MAV_STATE_STANDBY
            },
            mavlink_version: 3,
        });
        self.put(t, msg);
        self.next_heartbeat = Some(t.saturating_add(HEARTBEAT_GAP_US));
    }

    fn heartbeats_until(&mut self, t: i64) {
        match self.next_heartbeat {
            None => self.heartbeat(t),
            // A silence longer than playback plays through (or a damaged time far ahead): one
            // heartbeat after it, not one per second of it.
            Some(next) if t.saturating_sub(next) > crate::playback::MAX_GAP_US as i64 => self.heartbeat(t),
            Some(mut next) => {
                while next <= t {
                    self.heartbeat(next);
                    // At the end of time (a damaged i64::MAX): stop, don't wrap or spin.
                    let Some(after) = next.checked_add(HEARTBEAT_GAP_US) else { break };
                    next = after;
                }
            }
        }
    }

    /// A text, in 50-byte pieces (STATUSTEXT's id and chunk_seq) when longer.
    fn text(&mut self, t: i64, text: &str) {
        let mut pieces: Vec<&str> = Vec::new();
        let mut rest = text;
        while !rest.is_empty() {
            let mut cut = rest.len().min(50);
            while !rest.is_char_boundary(cut) {
                cut -= 1;
            }
            pieces.push(&rest[..cut]);
            rest = &rest[cut..];
        }
        // A piece that fills its message isn't the last (no NUL ends it): after a text that fills
        // its last piece exactly, an empty piece ends it. (MSG records can be pieces of a longer
        // text, joined when read, so this happens.)
        if pieces.len() > 1 && pieces.last().is_some_and(|p| p.len() == 50) {
            pieces.push("");
        }
        let id = if pieces.len() > 1 {
            self.text_id = self.text_id.wrapping_add(1).max(1);
            self.text_id
        } else {
            0
        };
        for (i, piece) in pieces.into_iter().enumerate() {
            let msg = MavMessage::STATUSTEXT(apm::STATUSTEXT_DATA {
                severity: apm::MavSeverity::MAV_SEVERITY_INFO,
                text: piece.into(),
                id,
                chunk_seq: i as u8,
            });
            self.put(t, msg);
        }
    }

    fn take(&mut self, r: &Record) {
        let t = r.time_us();
        let n = |f: &str| r.number(f);
        match r.kind() {
            "ATT" => {
                let (Some(roll), Some(pitch), Some(yaw)) = (n("Roll"), n("Pitch"), n("Yaw")) else {
                    return;
                };
                self.state.attitude = Some((roll, pitch, yaw));
                if self.due(30, 0, t) {
                    let msg = MavMessage::ATTITUDE(apm::ATTITUDE_DATA {
                        time_boot_ms: (t / 1000) as u32,
                        roll: rad(roll),
                        pitch: rad(pitch),
                        yaw: rad(yaw),
                        ..Default::default()
                    });
                    self.put(t, msg);
                }
                self.hud(t);
            }
            "GPS" if first(r) => {
                let (Some(lat), Some(lon)) = (n("Lat"), n("Lng")) else { return };
                let gps = Gps {
                    status: n("Status").unwrap_or(0.0) as u8,
                    alt: n("Alt").unwrap_or(0.0),
                    speed: n("Spd").unwrap_or(0.0),
                    course: n("GCrs").unwrap_or(0.0),
                };
                if self.due(24, 0, t) {
                    let msg = MavMessage::GPS_RAW_INT(apm::GPS_RAW_INT_DATA {
                        time_usec: t.max(0) as u64,
                        lat: e7(lat),
                        lon: e7(lon),
                        alt: int(gps.alt, 1000.0),
                        eph: n("HDop").map_or(u16::MAX, |h| int(h, 100.0)),
                        epv: u16::MAX,
                        vel: int(gps.speed, 100.0),
                        cog: int(gps.course.rem_euclid(360.0), 100.0),
                        // ArduPilot's GPS status numbers are MAVLink's fix types.
                        fix_type: apm::GpsFixType::from_u8(gps.status).unwrap_or_default(),
                        satellites_visible: n("NSats").map_or(u8::MAX, |s| int(s, 1.0)),
                        ..Default::default()
                    });
                    self.put(t, msg);
                }
                let fix = gps.status >= 3;
                self.state.gps = Some(gps);
                if !self.pos_seen && fix {
                    self.state.alt = n("Alt");
                    self.position(t, lat, lon, n("Alt").unwrap_or(0.0), None, false);
                }
                self.hud(t);
            }
            "POS" => {
                let (Some(lat), Some(lon), Some(alt)) = (n("Lat"), n("Lng"), n("Alt")) else {
                    return;
                };
                // Before the EKF has a position it logs 0, 0: the GPS's stays until it has one.
                if !crate::vehicle::is_real_position(e7(lat), e7(lon)) {
                    return;
                }
                // The first one is sent even within 100 ms of the GPS's last: with no POS after
                // it, the EKF's position would never show.
                let handoff = !self.pos_seen;
                self.pos_seen = true;
                self.state.alt = Some(alt);
                self.position(t, lat, lon, alt, n("RelHomeAlt"), handoff);
            }
            "BARO" if first(r) => {
                if let Some(c) = n("CRt") {
                    self.state.climb = Some(c);
                    self.state.climb_from_baro = true;
                }
            }
            "ARSP" if first(r) => {
                if let Some(a) = n("Airspeed") {
                    self.state.airspeed = Some(a);
                    self.state.airspeed_from_sensor = true;
                }
                // U: "True if sensor is being used", H: "True if sensor is healthy" (newer logs).
                if let (Some(used), Some(healthy)) = (n("U"), n("H")) {
                    self.state.airspeed_sensor = Some((used != 0.0, healthy != 0.0));
                }
            }
            "CTUN" => {
                // ThO: Copter's throttle output 0..1; Plane's "scaled output throttle", in percent.
                // Rover's CTUN has no throttle the pages describe the same way: left out.
                if let Some(th) = n("ThO") {
                    match self.firmware {
                        Firmware::ArduCopter => self.state.throttle = Some(th * 100.0),
                        Firmware::ArduPlane => self.state.throttle = Some(th),
                        _ => {}
                    }
                }
                if !self.state.airspeed_from_sensor
                    && let Some(a) = n("As")
                {
                    self.state.airspeed = Some(a);
                }
                if !self.state.climb_from_baro
                    && self.firmware == Firmware::ArduCopter
                    && let Some(c) = n("CRt")
                {
                    self.state.climb = Some(c);
                }
            }
            "BAT" => self.battery(r),
            "MODE" => {
                if let Some(m) = mode_of(r) {
                    self.state.mode = m;
                    self.heartbeat(t);
                }
            }
            "EV" | "ARM" | "STAT" => {
                if let Some(armed) = arming(r)
                    && armed != self.state.armed
                {
                    self.state.armed = armed;
                    self.heartbeat(t);
                }
            }
            "PARM" => self.param(r),
            "CMD" => self.mission_item(r),
            "MISE" => {
                if let Some(seq) = n("CNum") {
                    let msg = MavMessage::MISSION_CURRENT(apm::MISSION_CURRENT_DATA {
                        seq: int(seq, 1.0),
                        ..Default::default()
                    });
                    self.put(t, msg);
                }
            }
            "RCIN" if self.due(65, 0, t) => {
                let c = |i: usize| n(&format!("C{i}")).map_or(0, |v| int(v, 1.0));
                let count = (1..=18).filter(|&i| n(&format!("C{i}")).is_some()).count();
                let msg = MavMessage::RC_CHANNELS(apm::RC_CHANNELS_DATA {
                    time_boot_ms: (t / 1000) as u32,
                    chan1_raw: c(1),
                    chan2_raw: c(2),
                    chan3_raw: c(3),
                    chan4_raw: c(4),
                    chan5_raw: c(5),
                    chan6_raw: c(6),
                    chan7_raw: c(7),
                    chan8_raw: c(8),
                    chan9_raw: c(9),
                    chan10_raw: c(10),
                    chan11_raw: c(11),
                    chan12_raw: c(12),
                    chan13_raw: c(13),
                    chan14_raw: c(14),
                    chan15_raw: c(15),
                    chan16_raw: c(16),
                    chan17_raw: c(17),
                    chan18_raw: c(18),
                    chancount: count as u8,
                    rssi: u8::MAX,
                });
                self.put(t, msg);
            }
            "RCOU" if self.due(36, 0, t) => {
                let c = |i: usize| n(&format!("C{i}")).map_or(0, |v| int(v, 1.0));
                let msg = MavMessage::SERVO_OUTPUT_RAW(apm::SERVO_OUTPUT_RAW_DATA {
                    time_usec: t as u32,
                    servo1_raw: c(1),
                    servo2_raw: c(2),
                    servo3_raw: c(3),
                    servo4_raw: c(4),
                    servo5_raw: c(5),
                    servo6_raw: c(6),
                    servo7_raw: c(7),
                    servo8_raw: c(8),
                    port: 0,
                    servo9_raw: c(9),
                    servo10_raw: c(10),
                    servo11_raw: c(11),
                    servo12_raw: c(12),
                    servo13_raw: c(13),
                    servo14_raw: c(14),
                    servo15_raw: c(15),
                    servo16_raw: c(16),
                });
                self.put(t, msg);
            }
            "ORGN" => {
                let (Some(lat), Some(lon), Some(alt)) = (n("Lat"), n("Lng"), n("Alt")) else {
                    return;
                };
                // Type 0: the EKF's origin, 1: home.
                let ty = n("Type").or(r.instance().map(|i| i as f64));
                let msg = if ty == Some(1.0) {
                    self.state.home_alt = Some(alt);
                    MavMessage::HOME_POSITION(apm::HOME_POSITION_DATA {
                        latitude: e7(lat),
                        longitude: e7(lon),
                        altitude: int(alt, 1000.0),
                        ..Default::default()
                    })
                } else {
                    MavMessage::GPS_GLOBAL_ORIGIN(apm::GPS_GLOBAL_ORIGIN_DATA {
                        latitude: e7(lat),
                        longitude: e7(lon),
                        altitude: int(alt, 1000.0),
                        ..Default::default()
                    })
                };
                self.put(t, msg);
            }
            "VIBE" => {
                let imu = r.instance().or(n("IMU").map(|i| i as i64)).unwrap_or(0);
                let Some(slot) = usize::try_from(imu).ok().and_then(|i| self.state.vibe.get_mut(i)) else {
                    return;
                };
                *slot = (
                    n("VibeX").unwrap_or(0.0) as f32,
                    n("VibeY").unwrap_or(0.0) as f32,
                    n("VibeZ").unwrap_or(0.0) as f32,
                    n("Clip").map_or(0, |c| int(c, 1.0)),
                );
                if self.due(241, 0, t) {
                    let v = self.state.vibe;
                    let msg = MavMessage::VIBRATION(apm::VIBRATION_DATA {
                        time_usec: t.max(0) as u64,
                        vibration_x: v[0].0,
                        vibration_y: v[0].1,
                        vibration_z: v[0].2,
                        clipping_0: v[0].3,
                        clipping_1: v[1].3,
                        clipping_2: v[2].3,
                    });
                    self.put(t, msg);
                }
            }
            "TERR" if self.due(136, 0, t) => {
                let msg = MavMessage::TERRAIN_REPORT(apm::TERRAIN_REPORT_DATA {
                    lat: n("Lat").map_or(0, e7),
                    lon: n("Lng").map_or(0, e7),
                    terrain_height: n("TerrH").unwrap_or(0.0) as f32,
                    current_height: n("CHeight").unwrap_or(0.0) as f32,
                    spacing: n("Spacing").map_or(0, |v| int(v, 1.0)),
                    pending: n("Pending").map_or(0, |v| int(v, 1.0)),
                    loaded: n("Loaded").map_or(0, |v| int(v, 1.0)),
                });
                self.put(t, msg);
            }
            "POWR" if self.due(125, 0, t) => {
                let msg = MavMessage::POWER_STATUS(apm::POWER_STATUS_DATA {
                    Vcc: n("Vcc").map_or(0, |v| int(v, 1000.0)),
                    Vservo: n("VServo").map_or(0, |v| int(v, 1000.0)),
                    flags: apm::MavPowerStatus::from_bits_truncate(n("Flags").map_or(0, |v| int(v, 1.0))),
                });
                self.put(t, msg);
            }
            "AOA" if self.due(apm::AOA_SSA_DATA::ID, 0, t) => {
                let (Some(aoa), Some(ssa)) = (n("AOA"), n("SSA")) else { return };
                let msg = MavMessage::AOA_SSA(apm::AOA_SSA_DATA {
                    time_usec: t.max(0) as u64,
                    AOA: aoa as f32,
                    SSA: ssa as f32,
                });
                self.put(t, msg);
            }
            "XKF4" | "NKF4" => self.ekf_status(r),
            // The primary core's (core 0 until an XKF4 / NKF4 names it).
            "XKF1" | "NKF1" if ekf_core(r) == self.state.ekf_primary.unwrap_or(0) => {
                if let (Some(vn), Some(ve), Some(vd)) = (n("VN"), n("VE"), n("VD")) {
                    self.state.ekf_velocity = Some((t, [vn, ve, vd]));
                }
            }
            "XKF2" | "NKF2" => {
                // The primary core's (core 0 until an XKF4 / NKF4 names it).
                if ekf_core(r) != self.state.ekf_primary.unwrap_or(0) || !self.due(apm::WIND_DATA::ID, 0, t) {
                    return;
                }
                let (Some(north), Some(east)) = (n("VWN"), n("VWE")) else { return };
                // VWN / VWE: the wind's velocity, moving to north / east; WIND gives the
                // direction it comes from.
                let msg = MavMessage::WIND(apm::WIND_DATA {
                    direction: (-east).atan2(-north).to_degrees().rem_euclid(360.0) as f32,
                    speed: north.hypot(east) as f32,
                    speed_z: 0.0,
                });
                self.put(t, msg);
            }
            // Plane only (Copter logs no NTUN). The numbers NAV_CONTROLLER_OUTPUT sends, except
            // the airspeed error: logged in m/s, sent by ArduPilot in cm/s (see vehicle.rs).
            "NTUN" if self.due(apm::NAV_CONTROLLER_OUTPUT_DATA::ID, 0, t) => {
                let msg = MavMessage::NAV_CONTROLLER_OUTPUT(apm::NAV_CONTROLLER_OUTPUT_DATA {
                    alt_error: n("AltE").unwrap_or(0.0) as f32,
                    aspd_error: (n("AsE").unwrap_or(0.0) * 100.0) as f32,
                    xtrack_error: n("XT").unwrap_or(0.0) as f32,
                    nav_bearing: n("NavBrg").map_or(0, |b| int(b, 1.0)),
                    target_bearing: n("TBrg").map_or(0, |b| int(b.rem_euclid(360.0), 1.0)),
                    wp_dist: n("Dist").map_or(0, |d| int(d.max(0.0), 1.0)),
                    ..Default::default()
                });
                self.put(t, msg);
            }
            "RAD" if self.due(apm::RADIO_STATUS_DATA::ID, 0, t) => {
                let msg = MavMessage::RADIO_STATUS(apm::RADIO_STATUS_DATA {
                    rxerrors: n("RxErrors").map_or(0, |v| int(v, 1.0)),
                    fixed: n("Fixed").map_or(0, |v| int(v, 1.0)),
                    rssi: n("RSSI").map_or(0, |v| int(v, 1.0)),
                    remrssi: n("RemRSSI").map_or(0, |v| int(v, 1.0)),
                    txbuf: n("TxBuf").map_or(0, |v| int(v, 1.0)),
                    noise: n("Noise").map_or(0, |v| int(v, 1.0)),
                    remnoise: n("RemNoise").map_or(0, |v| int(v, 1.0)),
                });
                self.put(t, msg);
            }
            _ => {}
        }
    }

    /// XKF4 / NKF4 of the primary core (PI; core 0 in a log without it) as EKF_STATUS_REPORT:
    /// the variances the vehicle sends. The solution status (SS) bits up to PRED_HORIZ_POS_ABS
    /// (512) are MAVLink's EKF_STATUS_FLAGS; INITALIZED (65536, unset = EKF_UNINITIALIZED) and
    /// GPS_GLITCHING (16384) have other numbers there.
    fn ekf_status(&mut self, r: &Record) {
        const SS_GPS_GLITCHING: u32 = 16384;
        const SS_INITALIZED: u32 = 65536;
        let t = r.time_us();
        let n = |f: &str| r.number(f);
        let primary = n("PI").map_or(0, |p| p as i64);
        self.state.ekf_primary = Some(primary);
        if ekf_core(r) != primary || !self.due(apm::EKF_STATUS_REPORT_DATA::ID, 0, t) {
            return;
        }
        let ss: u32 = n("SS").map_or(0, |v| int(v, 1.0));
        let mut flags = (ss & 0x3FF) as u16;
        if ss & SS_INITALIZED == 0 {
            flags |= apm::EkfStatusFlags::EKF_UNINITIALIZED.bits();
        }
        if ss & SS_GPS_GLITCHING != 0 {
            flags |= apm::EkfStatusFlags::EKF_GPS_GLITCHING.bits();
        }
        let v = |f: &str| n(f).unwrap_or(0.0) as f32;
        let msg = MavMessage::EKF_STATUS_REPORT(apm::EKF_STATUS_REPORT_DATA {
            flags: apm::EkfStatusFlags::from_bits_truncate(flags),
            velocity_variance: v("SV"),
            pos_horiz_variance: v("SP"),
            pos_vert_variance: v("SH"),
            compass_variance: v("SM"),
            ..Default::default()
        });
        self.put(t, msg);
    }

    /// GLOBAL_POSITION_INT: velocity from the EKF (XKF1 / NKF1), else the GPS's with the
    /// barometer's climb; heading from ATT.
    /// `now`: sent even if one was sent less than [`STREAM_GAP_US`] ago.
    fn position(&mut self, t: i64, lat: f64, lon: f64, alt: f64, rel_home: Option<f64>, now: bool) {
        if now {
            self.last.insert((33, 0), t);
        } else if !self.due(33, 0, t) {
            return;
        }
        // The EKF's velocity, as the vehicle sends it: smooth and at its own rate. Without it the
        // GPS's (a few times a second) and the barometer's climb rate (noisy).
        let [vn, ve, vd] = match self.state.ekf_velocity {
            Some((at, v)) if t.saturating_sub(at) < EKF_VELOCITY_FRESH_US => v,
            _ => {
                let (speed, course) = self.state.gps.as_ref().map_or((0.0, 0.0), |g| (g.speed, g.course.to_radians()));
                [speed * course.cos(), speed * course.sin(), -self.state.climb.unwrap_or(0.0)]
            }
        };
        let relative = rel_home.or(self.state.home_alt.map(|h| alt - h)).unwrap_or(0.0);
        let hdg = self.state.attitude.map_or(u16::MAX, |(_, _, yaw)| int(yaw.rem_euclid(360.0), 100.0));
        let msg = MavMessage::GLOBAL_POSITION_INT(apm::GLOBAL_POSITION_INT_DATA {
            time_boot_ms: (t / 1000) as u32,
            lat: e7(lat),
            lon: e7(lon),
            alt: int(alt, 1000.0),
            relative_alt: int(relative, 1000.0),
            vx: int(vn, 100.0),
            vy: int(ve, 100.0),
            vz: int(vd, 100.0),
            hdg,
        });
        self.put(t, msg);
    }

    /// VFR_HUD from what is known so far (no airspeed logged: 0).
    fn hud(&mut self, t: i64) {
        let Some((_, _, yaw)) = self.state.attitude else { return };
        if !self.due(74, 0, t) {
            return;
        }
        let s = &self.state;
        let msg = MavMessage::VFR_HUD(apm::VFR_HUD_DATA {
            airspeed: s.airspeed.unwrap_or(0.0) as f32,
            groundspeed: s.gps.as_ref().map_or(0.0, |g| g.speed) as f32,
            alt: s.alt.unwrap_or(0.0) as f32,
            climb: s.climb.unwrap_or(0.0) as f32,
            heading: int(yaw.rem_euclid(360.0), 1.0),
            throttle: s.throttle.map_or(0, |th| int(th.clamp(0.0, 100.0), 1.0)),
        });
        self.put(t, msg);
    }

    /// BAT: BATTERY_STATUS per battery; the first also as SYS_STATUS.
    fn battery(&mut self, r: &Record) {
        let t = r.time_us();
        let n = |f: &str| r.number(f);
        let inst = r.instance().or(n("Inst").map(|i| i as i64)).unwrap_or(0);
        if !self.due(147, inst, t) {
            return;
        }
        let volt = n("Volt");
        let current: i16 = n("Curr").map_or(-1, |a| int(a, 100.0));
        let remaining: i8 = n("RemPct").map_or(-1, |p| int(p, 1.0));
        // The total in cell 0; above 65.534 V, split over the next cells (UINT16_MAX - 1 each).
        let mut cells = [u16::MAX; 14];
        if let Some(v) = volt {
            let mut mv = (v * 1000.0).round().max(0.0) as u32;
            for cell in cells.iter_mut() {
                if mv > u32::from(u16::MAX - 1) {
                    *cell = u16::MAX - 1;
                    mv -= u32::from(u16::MAX - 1);
                } else {
                    *cell = mv as u16;
                    break;
                }
            }
        }
        let mut voltages = [u16::MAX; 10];
        voltages.copy_from_slice(&cells[..10]);
        let mut voltages_ext = [0u16; 4];
        voltages_ext.copy_from_slice(&cells[10..]);
        voltages_ext.iter_mut().for_each(|v| *v = if *v == u16::MAX { 0 } else { *v });
        let msg = MavMessage::BATTERY_STATUS(apm::BATTERY_STATUS_DATA {
            id: int(inst as f64, 1.0),
            voltages,
            voltages_ext,
            current_battery: current,
            current_consumed: n("CurrTot").map_or(-1, |c| int(c, 1.0)),
            energy_consumed: n("EnrgTot").map_or(-1, |e| int(e, 360.0)), // W·h → hJ
            temperature: n("Temp").map_or(i16::MAX, |c| int(c, 100.0)),
            battery_remaining: remaining,
            ..Default::default()
        });
        self.put(t, msg);
        if inst == 0 {
            // The airspeed sensor as the vehicle reports it (vehicle.rs): present once ARSP says
            // so, enabled while used, healthy while healthy (what the HUD's AIR / SYN flag needs).
            let aspd = apm::MavSysStatusSensor::MAV_SYS_STATUS_SENSOR_DIFFERENTIAL_PRESSURE;
            let none = apm::MavSysStatusSensor::empty();
            let (present, enabled, health) = match self.state.airspeed_sensor {
                Some((used, healthy)) => (aspd, if used { aspd } else { none }, if healthy { aspd } else { none }),
                None => (none, none, none),
            };
            let msg = MavMessage::SYS_STATUS(apm::SYS_STATUS_DATA {
                onboard_control_sensors_present: present,
                onboard_control_sensors_enabled: enabled,
                onboard_control_sensors_health: health,
                voltage_battery: volt.map_or(u16::MAX, |v| int(v, 1000.0)),
                current_battery: current,
                battery_remaining: remaining,
                ..Default::default()
            });
            self.put(t, msg);
        }
    }

    /// PARM: PARAM_VALUE, numbered as a full list (by first appearance) the first time each
    /// parameter is logged, unsolicited (index 65535) when it changes later.
    fn param(&mut self, r: &Record) {
        let (Some(name), Some(value)) = (r.text("Name"), r.number("Value")) else {
            return;
        };
        if name.is_empty() {
            return;
        }
        let count = self.params.len().min(usize::from(u16::MAX - 1)) as u16;
        let index = if self.params_sent.insert(name.clone()) {
            self.params.get(&name).copied().unwrap_or(u16::MAX)
        } else {
            u16::MAX
        };
        let msg = MavMessage::PARAM_VALUE(apm::PARAM_VALUE_DATA {
            param_id: name.as_str().into(),
            param_value: value as f32,
            param_type: apm::MavParamType::MAV_PARAM_TYPE_REAL32,
            param_count: count,
            param_index: index,
        });
        self.put(r.time_us(), msg);
    }

    /// CMD: the vehicle logs its whole mission (home first, CNum 0) when logging starts and when
    /// one is uploaded: sent as a mission download (count, then the items) to the ground station.
    /// A list that doesn't start at 0 or skips an item is left out.
    fn mission_item(&mut self, r: &Record) {
        let t = r.time_us();
        let n = |f: &str| r.number(f);
        let (Some(seq), Some(command)) = (n("CNum"), n("CId")) else { return };
        let seq = seq as u32;
        if seq == 0 {
            let total = n("CTot").map_or(0, |c| int(c, 1.0));
            let msg = MavMessage::MISSION_COUNT(apm::MISSION_COUNT_DATA {
                count: total,
                target_system: crate::link::gcs_sysid(),
                target_component: crate::link::GCS_COMPID,
                ..Default::default()
            });
            self.put(t, msg);
            self.next_cmd = Some((0, total));
        }
        // The next item of the same list (same CTot): a later list whose start was lost never
        // completes an earlier one.
        let total = n("CTot").map_or(0, |c| int(c, 1.0));
        if self.next_cmd != Some((seq, total)) {
            self.next_cmd = None;
            return;
        }
        self.next_cmd = Some((seq + 1, total));
        let Some(cmd) = apm::MavCmd::from_u16(command as u16) else {
            self.next_cmd = None;
            return;
        };
        let msg = MavMessage::MISSION_ITEM_INT(apm::MISSION_ITEM_INT_DATA {
            seq: int(seq as f64, 1.0),
            target_system: crate::link::gcs_sysid(),
            target_component: crate::link::GCS_COMPID,
            command: cmd,
            // Older logs have no Frame: home absolute, the rest relative to home (as log.rs's
            // mission_items reads them).
            frame: match n("Frame") {
                Some(f) => apm::MavFrame::from_u8(f as u8).unwrap_or(apm::MavFrame::MAV_FRAME_GLOBAL),
                None if seq == 0 => apm::MavFrame::MAV_FRAME_GLOBAL,
                None => apm::MavFrame::MAV_FRAME_GLOBAL_RELATIVE_ALT,
            },
            param1: n("Prm1").unwrap_or(0.0) as f32,
            param2: n("Prm2").unwrap_or(0.0) as f32,
            param3: n("Prm3").unwrap_or(0.0) as f32,
            param4: n("Prm4").unwrap_or(0.0) as f32,
            // Lat / Lng as stored (degrees × 10⁷ for a position; the same integer otherwise).
            x: n("Lat").map_or(0, e7),
            y: n("Lng").map_or(0, e7),
            z: n("Alt").unwrap_or(0.0) as f32,
            autocontinue: 1,
            ..Default::default()
        });
        self.put(t, msg);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mission::MissionKind;
    use crate::playback::LogFile;
    use mcs_dataflash::synth::{Value as W, Writer};

    const START_UNIX_US: u64 = 1_765_000_000_000_000;

    /// A short ArduCopter flight: banner, parameters, a two-item mission, Stabilize then Auto,
    /// arming, attitude, GPS, EKF position, a battery and a text.
    fn flight() -> Vec<u8> {
        let mut w = Writer::new();
        w.units();
        let msg = w.format("MSG", "QZ", "TimeUS,Message", None);
        let parm = w.format("PARM", "QNff", "TimeUS,Name,Value,Default", None);
        let mode = w.format("MODE", "QMBB", "TimeUS,Mode,ModeNum,Rsn", None);
        let ev = w.format("EV", "QB", "TimeUS,Id", None);
        let cmd = w.format("CMD", "QHHHffffLLfB", "TimeUS,CTot,CNum,CId,Prm1,Prm2,Prm3,Prm4,Lat,Lng,Alt,Frame", None);
        let att = w.format("ATT", "Qccccff", "TimeUS,DesRoll,Roll,DesPitch,Pitch,DesYaw,Yaw", None);
        let gps = w.format(
            "GPS",
            "QBBIHBcLLfff",
            "TimeUS,I,Status,GMS,GWk,NSats,HDop,Lat,Lng,Alt,Spd,GCrs",
            Some(("s#-s--------", "F--C--------")),
        );
        let pos = w.format("POS", "QLLfff", "TimeUS,Lat,Lng,Alt,RelHomeAlt,RelOriginAlt", None);
        let bat = w.format("BAT", "QBfffB", "TimeUS,Inst,Volt,Curr,CurrTot,RemPct", Some(("s#vAi%", "F-----")));
        w.msg(msg, &[W::Q(1_000_000), W::Z("ArduCopter V4.5.7 (abcdef01)")]);
        w.msg(parm, &[W::Q(1_000_000), W::N("SYSID_THISMAV"), W::F(7.0), W::F(1.0)]);
        w.msg(parm, &[W::Q(1_000_000), W::N("RTL_ALT"), W::F(1500.0), W::F(1500.0)]);
        w.msg(mode, &[W::Q(1_100_000), W::B(0), W::B(0), W::B(0)]);
        // The mission: home, one waypoint.
        let item = |seq: u16, id: u16, lat: i32| {
            [
                W::Q(1_200_000),
                W::H(2),
                W::H(seq),
                W::H(id),
                W::F(0.0),
                W::F(0.0),
                W::F(0.0),
                W::F(0.0),
                W::L(lat),
                W::L(-876_000_000),
                W::F(50.0),
                W::B(3),
            ]
        };
        w.msg(cmd, &item(0, 16, 415_000_000));
        w.msg(cmd, &item(1, 16, 415_100_000));
        w.msg(ev, &[W::Q(2_000_000), W::B(10)]);
        for i in 0..40u64 {
            let t = 2_000_000 + i * 50_000; // 20 Hz for 2 s
            w.msg(att, &[W::Q(t), W::C(0), W::C(1000), W::C(0), W::C(-500), W::F(0.0), W::F(270.0)]);
            w.msg(
                gps,
                &[
                    W::Q(t),
                    W::B(0),
                    W::B(3),
                    W::I(100_000),
                    W::H(2300),
                    W::B(12),
                    W::C(80),
                    W::L(415_000_000),
                    W::L(-876_000_000),
                    W::F(200.0),
                    W::F(5.0),
                    W::F(90.0),
                ],
            );
            w.msg(pos, &[W::Q(t), W::L(415_000_000), W::L(-876_000_000), W::F(201.0), W::F(10.0), W::F(10.0)]);
            w.msg(bat, &[W::Q(t), W::B(0), W::F(12.6), W::F(3.5), W::F(100.0), W::B(90)]);
        }
        w.msg(mode, &[W::Q(3_000_000), W::B(3), W::B(3), W::B(1)]);
        w.msg(parm, &[W::Q(3_500_000), W::N("RTL_ALT"), W::F(3000.0), W::F(1500.0)]);
        w.finish()
    }

    fn messages(tlog: &[u8]) -> Vec<(u64, MavHeader, MavMessage)> {
        crate::tlog::frames(tlog).filter_map(|f| Some((f.time_us, f.header, f.msg?))).collect()
    }

    #[test]
    fn a_dataflash_log_plays_as_the_vehicle_sending_telemetry() {
        let log = Log::parse(flight()).unwrap();
        let tlog = to_tlog(&log, START_UNIX_US);
        let msgs = messages(&tlog);
        // From the vehicle's own system id, in time order.
        assert!(msgs.iter().all(|(_, h, _)| h.system_id == 7 && h.component_id == 1));
        assert!(msgs.windows(2).all(|w| w[0].0 <= w[1].0), "out of time order");
        // A copter heartbeat first, in Stabilize (the first mode), not armed.
        let MavMessage::HEARTBEAT(hb) = &msgs[0].2 else { panic!("{:?}", msgs[0].2) };
        assert_eq!((hb.mavtype, hb.custom_mode), (apm::MavType::MAV_TYPE_QUADROTOR, 0));
        assert!(!hb.base_mode.contains(apm::MavModeFlag::MAV_MODE_FLAG_SAFETY_ARMED));
        // Armed at 2 s, Auto (3) at 3 s.
        let last_hb = msgs
            .iter()
            .rev()
            .find_map(|(_, _, m)| if let MavMessage::HEARTBEAT(h) = m { Some(h.clone()) } else { None })
            .unwrap();
        assert_eq!(last_hb.custom_mode, 3);
        assert!(last_hb.base_mode.contains(apm::MavModeFlag::MAV_MODE_FLAG_SAFETY_ARMED));
        // Attitude in radians, yaw 270° as -90°; 20 Hz thinned to 10 Hz.
        let atts: Vec<_> = msgs
            .iter()
            .filter_map(|(_, _, m)| if let MavMessage::ATTITUDE(a) = m { Some(a.clone()) } else { None })
            .collect();
        assert_eq!(atts.len(), 20);
        assert!((atts[0].roll - 10f32.to_radians()).abs() < 1e-4);
        assert!((atts[0].pitch + 5f32.to_radians()).abs() < 1e-4);
        assert!((atts[0].yaw + 90f32.to_radians()).abs() < 1e-4);
        // Position: the GPS's until the EKF's (POS) first comes (logged just after it here), then
        // POS only: AMSL and above home in mm; ground velocity east at 5 m/s.
        let positions: Vec<_> = msgs
            .iter()
            .filter_map(|(_, _, m)| if let MavMessage::GLOBAL_POSITION_INT(p) = m { Some(p.clone()) } else { None })
            .collect();
        assert_eq!(positions[0].alt, 200_000, "the GPS's");
        let pos = &positions[1];
        assert_eq!((pos.lat, pos.lon, pos.alt, pos.relative_alt), (415_000_000, -876_000_000, 201_000, 10_000));
        assert_eq!((pos.vx, pos.vy), (0, 500));
        assert!(positions[1..].iter().all(|p| p.alt == 201_000), "POS only once it came");
        let gps = msgs
            .iter()
            .find_map(|(_, _, m)| if let MavMessage::GPS_RAW_INT(g) = m { Some(g.clone()) } else { None })
            .unwrap();
        assert_eq!(
            (gps.fix_type, gps.satellites_visible, gps.eph, gps.vel, gps.cog),
            (apm::GpsFixType::GPS_FIX_TYPE_3D_FIX, 12, 80, 500, 9000)
        );
        // Battery: volts in mV, amps in cA.
        let bat = msgs
            .iter()
            .find_map(|(_, _, m)| if let MavMessage::BATTERY_STATUS(b) = m { Some(b.clone()) } else { None })
            .unwrap();
        assert_eq!(
            (
                bat.voltages[0],
                bat.voltages[1],
                bat.current_battery,
                bat.current_consumed,
                bat.battery_remaining
            ),
            (12_600, u16::MAX, 350, 100, 90)
        );
        // The banner as a text.
        assert!(
            msgs.iter()
                .any(|(_, _, m)| matches!(m, MavMessage::STATUSTEXT(s) if s.text.to_str().unwrap_or("").starts_with("ArduCopter V4.5.7")))
        );
        // Times from the log's GPS time (week 2300, February 2024), not the fallback.
        let first_unix_ms = msgs[0].0 / 1000;
        assert!((1_707_000_000_000..1_708_000_000_000).contains(&first_unix_ms), "{first_unix_ms}");
    }

    /// A Plane log's AOA, EKF (two cores, the second primary), navigation, radio and airspeed
    /// sensor records play as the messages the HUD shows them from.
    #[test]
    fn the_hud_s_angle_of_attack_ekf_wind_waypoint_and_radio_play() {
        let mut w = Writer::new();
        w.units();
        let msg = w.format("MSG", "QZ", "TimeUS,Message", None);
        let aoa = w.format("AOA", "Qff", "TimeUS,AOA,SSA", None);
        let xkf4 = w.format("XKF4", "QBffffIB", "TimeUS,C,SV,SP,SH,SM,SS,PI", Some(("s#------", "--------")));
        let xkf2 = w.format("XKF2", "QBff", "TimeUS,C,VWN,VWE", Some(("s#nn", "----")));
        let ntun = w.format("NTUN", "Qfffffff", "TimeUS,Dist,TBrg,NavBrg,AltE,XT,XTi,AsE", None);
        let rad = w.format("RAD", "QBBBBBHH", "TimeUS,RSSI,RemRSSI,TxBuf,Noise,RemNoise,RxErrors,Fixed", None);
        let arsp = w.format("ARSP", "QBfBB", "TimeUS,I,Airspeed,U,H", Some(("s#n--", "-----")));
        let bat = w.format("BAT", "QBfffB", "TimeUS,Inst,Volt,Curr,CurrTot,RemPct", Some(("s#vAi%", "F-----")));
        let xkf1 = w.format("XKF1", "QBfff", "TimeUS,C,VN,VE,VD", Some(("s#nnn", "-----")));
        let pos = w.format("POS", "QLLfff", "TimeUS,Lat,Lng,Alt,RelHomeAlt,RelOriginAlt", None);
        w.msg(msg, &[W::Q(1_000_000), W::Z("ArduPlane V4.5.7 (abcdef01)")]);
        let t = 2_000_000;
        w.msg(aoa, &[W::Q(t), W::F(6.5), W::F(-1.5)]);
        // Core 0 is not the primary: its numbers are not sent.
        let healthy = 1 | 2 | 4 | 8 | 16 | 32 | 65536;
        w.msg(xkf4, &[W::Q(t), W::B(0), W::F(0.9), W::F(0.9), W::F(0.9), W::F(0.9), W::I(0), W::B(1)]);
        w.msg(
            xkf4,
            &[W::Q(t), W::B(1), W::F(0.1), W::F(0.2), W::F(0.3), W::F(0.4), W::I(healthy | 16384), W::B(1)],
        );
        w.msg(xkf2, &[W::Q(t), W::B(0), W::F(9.0), W::F(9.0)]);
        // Moving to the west at 5 m/s: from the east (90°).
        w.msg(xkf2, &[W::Q(t), W::B(1), W::F(0.0), W::F(-5.0)]);
        w.msg(
            ntun,
            &[W::Q(t), W::F(420.4), W::F(-10.0), W::F(355.0), W::F(2.5), W::F(-3.0), W::F(0.0), W::F(1.5)],
        );
        w.msg(rad, &[W::Q(t), W::B(180), W::B(170), W::B(90), W::B(40), W::B(45), W::H(3), W::H(2)]);
        w.msg(arsp, &[W::Q(t), W::B(0), W::F(22.0), W::B(1), W::B(1)]);
        w.msg(bat, &[W::Q(t), W::B(0), W::F(12.6), W::F(3.5), W::F(100.0), W::B(90)]);
        // The primary core's velocity, not core 0's, goes with the position.
        w.msg(xkf1, &[W::Q(t), W::B(0), W::F(9.0), W::F(9.0), W::F(9.0)]);
        w.msg(xkf1, &[W::Q(t), W::B(1), W::F(3.0), W::F(4.0), W::F(-1.5)]);
        w.msg(pos, &[W::Q(t), W::L(415_000_000), W::L(-876_000_000), W::F(201.0), W::F(10.0), W::F(10.0)]);
        // Over a second later, with no XKF1 since: no EKF velocity (no GPS either here: zero).
        w.msg(
            pos,
            &[W::Q(t + 1_500_000), W::L(415_000_000), W::L(-876_000_000), W::F(201.0), W::F(10.0), W::F(10.0)],
        );
        let msgs = messages(&to_tlog(&Log::parse(w.finish()).unwrap(), START_UNIX_US));
        let v: Vec<_> = msgs
            .iter()
            .filter_map(|(_, _, m)| {
                if let MavMessage::GLOBAL_POSITION_INT(p) = m {
                    Some((p.vx, p.vy, p.vz))
                } else {
                    None
                }
            })
            .collect();
        assert_eq!(v, [(300, 400, -150), (0, 0, 0)], "the EKF's velocity while it is fresh");
        let find = |f: &dyn Fn(&MavMessage) -> bool| msgs.iter().map(|(_, _, m)| m).filter(|m| f(m)).cloned().collect::<Vec<_>>();

        let [MavMessage::AOA_SSA(a)] = &find(&|m| matches!(m, MavMessage::AOA_SSA(_)))[..] else {
            panic!("one AOA_SSA")
        };
        assert_eq!((a.AOA, a.SSA), (6.5, -1.5));

        let [MavMessage::EKF_STATUS_REPORT(e)] = &find(&|m| matches!(m, MavMessage::EKF_STATUS_REPORT(_)))[..] else {
            panic!("one EKF_STATUS_REPORT, the primary core's")
        };
        assert_eq!(
            (e.velocity_variance, e.pos_horiz_variance, e.pos_vert_variance, e.compass_variance),
            (0.1, 0.2, 0.3, 0.4)
        );
        let f = apm::EkfStatusFlags::from_bits_truncate((1 | 2 | 4 | 8 | 16 | 32) as u16) | apm::EkfStatusFlags::EKF_GPS_GLITCHING;
        assert_eq!(e.flags, f, "initialized: no EKF_UNINITIALIZED; glitching moved to its MAVLink bit");

        let [MavMessage::WIND(wind)] = &find(&|m| matches!(m, MavMessage::WIND(_)))[..] else {
            panic!("one WIND, the primary core's")
        };
        assert!((wind.direction - 90.0).abs() < 1e-3 && (wind.speed - 5.0).abs() < 1e-3, "{wind:?}");

        let [MavMessage::NAV_CONTROLLER_OUTPUT(nav)] = &find(&|m| matches!(m, MavMessage::NAV_CONTROLLER_OUTPUT(_)))[..] else {
            panic!("one NAV_CONTROLLER_OUTPUT")
        };
        assert_eq!((nav.wp_dist, nav.target_bearing, nav.nav_bearing), (420, 350, 355));
        assert_eq!(
            (nav.alt_error, nav.xtrack_error, nav.aspd_error),
            (2.5, -3.0, 150.0),
            "airspeed error in cm/s, as ArduPilot sends it"
        );

        let [MavMessage::RADIO_STATUS(r)] = &find(&|m| matches!(m, MavMessage::RADIO_STATUS(_)))[..] else {
            panic!("one RADIO_STATUS")
        };
        assert_eq!(
            (r.rssi, r.remrssi, r.txbuf, r.noise, r.remnoise, r.rxerrors, r.fixed),
            (180, 170, 90, 40, 45, 3, 2)
        );

        let [MavMessage::SYS_STATUS(s)] = &find(&|m| matches!(m, MavMessage::SYS_STATUS(_)))[..] else {
            panic!("one SYS_STATUS")
        };
        let aspd = apm::MavSysStatusSensor::MAV_SYS_STATUS_SENSOR_DIFFERENTIAL_PRESSURE;
        assert!(
            s.onboard_control_sensors_present.contains(aspd)
                && s.onboard_control_sensors_enabled.contains(aspd)
                && s.onboard_control_sensors_health.contains(aspd)
        );
    }

    #[test]
    fn a_played_log_knows_where_its_own_clock_starts() {
        let bytes = flight();
        let log = Log::parse(bytes.clone()).unwrap();
        let path = std::env::temp_dir().join(format!("mcs-origin-{}.bin", std::process::id()));
        std::fs::write(&path, &bytes).unwrap();
        let file = LogFile::read(&path);
        std::fs::remove_file(&path).ok();
        let file = file.unwrap();
        let origin = file.origin_us.expect("a DataFlash log's own time zero");
        // The first ATT, as LOG REVIEW times it (from the log's first record) and as played
        // (ATTITUDE, MAVLink id 30): the same moment.
        let att = log.records(&["ATT"])[0].time_us() - log.start_us();
        let played = file.entries.iter().find(|e| e.msg_id == 30).unwrap().time_us - origin;
        assert_eq!(played as i64, att);
        // Playback starts after the log's first record: the offset LOG REVIEW's axis needs.
        assert!(file.entries[0].time_us >= origin);
    }

    #[test]
    fn the_logged_mission_and_parameters_are_found_by_playback() {
        let log = Log::parse(flight()).unwrap();
        let file = LogFile::from_bytes(Path::new("flight.bin"), to_tlog(&log, START_UNIX_US));
        let start = file.entries[0].time_us;
        let mission = file.mission_at(7, MissionKind::Mission, start).expect("the mission");
        assert_eq!(mission.home.as_ref().map(|h| h.x), Some(41.5));
        assert_eq!(mission.items.iter().map(|i| (i.command, i.x, i.z)).collect::<Vec<_>>(), vec![(16, 41.51, 50.0)]);
        let rtl = |t: u64| file.param_at(7, 1, "RTL_ALT", t);
        assert_eq!(rtl(start), Some(1500.0));
        assert_eq!(rtl(start + 10_000_000), Some(3000.0));
        // The mission, the full parameter list, then the change at 3.5 s: the UI reads again at each.
        assert_eq!(file.changes.len(), 3);
    }

    #[test]
    fn a_dataflash_log_is_told_from_a_telemetry_log() {
        assert!(is_dataflash(Path::new("x.dat"), &flight()));
        assert!(is_dataflash(Path::new("00000042.BIN"), b""));
        let tlog = crate::tlog::encode(START_UNIX_US, &MavHeader::default(), &MavMessage::HEARTBEAT(Default::default()));
        assert!(!is_dataflash(Path::new("flight.tlog"), &tlog));
    }

    #[test]
    fn arming_comes_from_plane_status_when_there_is_no_event() {
        let mut w = Writer::new();
        let stat = w.format("STAT", "QBB", "TimeUS,isFlying,Armed", None);
        w.msg(stat, &[W::Q(1_000_000), W::B(0), W::B(1)]);
        w.msg(stat, &[W::Q(3_000_000), W::B(0), W::B(0)]);
        let log = Log::parse(w.finish()).unwrap();
        let armed: Vec<bool> = messages(&to_tlog(&log, START_UNIX_US))
            .into_iter()
            .filter_map(|(_, _, m)| {
                if let MavMessage::HEARTBEAT(h) = m {
                    Some(h.base_mode.contains(apm::MavModeFlag::MAV_MODE_FLAG_SAFETY_ARMED))
                } else {
                    None
                }
            })
            .collect();
        // Armed from the start (1 s); the 1 Hz heartbeats at 2 s and 3 s, then the disarming at 3 s.
        assert_eq!(armed, vec![true, true, true, false]);
    }

    #[test]
    fn the_first_ekf_position_is_sent_even_right_after_the_gps_one() {
        let mut w = Writer::new();
        let gps = w.format("GPS", "QBLLf", "TimeUS,Status,Lat,Lng,Alt", None);
        let pos = w.format("POS", "QLLff", "TimeUS,Lat,Lng,Alt,RelHomeAlt", None);
        w.msg(gps, &[W::Q(1_000_000), W::B(3), W::L(415_000_000), W::L(-876_000_000), W::F(200.0)]);
        // 50 ms later, and the log's only POS.
        w.msg(pos, &[W::Q(1_050_000), W::L(415_000_100), W::L(-876_000_000), W::F(201.0), W::F(10.0)]);
        let log = Log::parse(w.finish()).unwrap();
        let alts: Vec<i32> = messages(&to_tlog(&log, START_UNIX_US))
            .into_iter()
            .filter_map(|(_, _, m)| if let MavMessage::GLOBAL_POSITION_INT(p) = m { Some(p.alt) } else { None })
            .collect();
        assert_eq!(alts, vec![200_000, 201_000]);
    }

    #[test]
    fn a_long_silence_gets_one_heartbeat_not_one_per_second() {
        let mut w = Writer::new();
        let att = w.format("ATT", "Qfff", "TimeUS,Roll,Pitch,Yaw", None);
        w.msg(att, &[W::Q(1_000_000), W::F(0.0), W::F(0.0), W::F(0.0)]);
        // A damaged time a day later.
        w.msg(att, &[W::Q(86_400_000_000), W::F(0.0), W::F(0.0), W::F(0.0)]);
        let log = Log::parse(w.finish()).unwrap();
        let heartbeats = messages(&to_tlog(&log, START_UNIX_US))
            .into_iter()
            .filter(|(_, _, m)| matches!(m, MavMessage::HEARTBEAT(_)))
            .count();
        assert_eq!(heartbeats, 2);
    }

    #[test]
    fn damaged_times_at_the_end_of_the_clock_neither_panic_nor_spin() {
        let mut w = Writer::new();
        let att = w.format("ATT", "Qfff", "TimeUS,Roll,Pitch,Yaw", None);
        let msg = w.format("MSG", "QZ", "TimeUS,Message", None);
        w.msg(att, &[W::Q(1_000_000), W::F(0.0), W::F(0.0), W::F(0.0)]);
        for _ in 0..3 {
            w.msg(att, &[W::Q(u64::MAX), W::F(0.0), W::F(0.0), W::F(0.0)]);
        }
        w.msg(msg, &[W::Q(u64::MAX), W::Z("at the end")]);
        let log = Log::parse(w.finish()).unwrap();
        let msgs = messages(&to_tlog(&log, START_UNIX_US));
        let heartbeats = msgs.iter().filter(|(_, _, m)| matches!(m, MavMessage::HEARTBEAT(_))).count();
        // At most one per record (5 records), never one per second of the gap.
        assert!(heartbeats <= 6, "{heartbeats} heartbeats");
        assert!(msgs.iter().any(|(_, _, m)| matches!(m, MavMessage::STATUSTEXT(_))));
    }

    #[test]
    fn a_damaged_gps_clock_does_not_panic() {
        let mut w = Writer::new();
        // GMS logged as a float so it can hold a value no real GPS sends.
        let gps = w.format("GPS", "QBBfHLLf", "TimeUS,I,Status,GMS,GWk,Lat,Lng,Alt", None);
        let att = w.format("ATT", "Qfff", "TimeUS,Roll,Pitch,Yaw", None);
        w.msg(att, &[W::Q(5_000_000), W::F(0.0), W::F(0.0), W::F(0.0)]);
        w.msg(
            gps,
            &[
                W::Q(5_000_000),
                W::B(0),
                W::B(3),
                W::F(-1e30),
                W::H(2300),
                W::L(415_000_000),
                W::L(-876_000_000),
                W::F(100.0),
            ],
        );
        w.msg(att, &[W::Q(6_000_000), W::F(0.0), W::F(0.0), W::F(0.0)]);
        let log = Log::parse(w.finish()).unwrap();
        let times: Vec<u64> = messages(&to_tlog(&log, START_UNIX_US))
            .into_iter()
            .filter_map(|(t, _, m)| matches!(m, MavMessage::ATTITUDE(_)).then_some(t))
            .collect();
        // The GPS time isn't used: the file's time is, and the records stay a second apart.
        assert_eq!(times.len(), 2);
        assert!(times[0] >= START_UNIX_US, "{times:?}");
        assert_eq!(times[1] - times[0], 1_000_000);
    }

    #[test]
    fn heartbeats_go_on_until_a_last_text() {
        let mut w = Writer::new();
        let att = w.format("ATT", "Qfff", "TimeUS,Roll,Pitch,Yaw", None);
        let msg = w.format("MSG", "QZ", "TimeUS,Message", None);
        w.msg(att, &[W::Q(1_000_000), W::F(0.0), W::F(0.0), W::F(0.0)]);
        w.msg(msg, &[W::Q(6_000_000), W::Z("the last thing logged")]);
        let log = Log::parse(w.finish()).unwrap();
        let msgs = messages(&to_tlog(&log, START_UNIX_US));
        let heartbeats = msgs.iter().filter(|(_, _, m)| matches!(m, MavMessage::HEARTBEAT(_))).count();
        assert!(heartbeats >= 5, "one a second through the text at 6 s: {heartbeats}");
    }

    #[test]
    fn a_mission_is_one_list_and_frames_are_guessed_in_older_logs() {
        let mut w = Writer::new();
        // An older CMD: no Frame.
        let cmd = w.format("CMD", "QHHHLLf", "TimeUS,CTot,CNum,CId,Lat,Lng,Alt", None);
        let item = |t: u64, total: u16, seq: u16| [W::Q(t), W::H(total), W::H(seq), W::H(16), W::L(415_000_000), W::L(-876_000_000), W::F(50.0)];
        // A list cut short (home only), then a later list whose home was lost: never one mission.
        w.msg(cmd, &item(1_000_000, 2, 0));
        w.msg(cmd, &item(2_000_000, 3, 1));
        w.msg(cmd, &item(2_000_000, 3, 2));
        // Then a whole list.
        w.msg(cmd, &item(3_000_000, 2, 0));
        w.msg(cmd, &item(3_000_000, 2, 1));
        let log = Log::parse(w.finish()).unwrap();
        let items: Vec<(u64, apm::MISSION_ITEM_INT_DATA)> = messages(&to_tlog(&log, START_UNIX_US))
            .into_iter()
            .filter_map(|(t, _, m)| if let MavMessage::MISSION_ITEM_INT(i) = m { Some((t, i)) } else { None })
            .collect();
        assert_eq!(
            items.iter().map(|(_, i)| i.seq).collect::<Vec<_>>(),
            vec![0, 0, 1],
            "the stray items of the second list are left out"
        );
        assert_eq!(items[1].1.frame, apm::MavFrame::MAV_FRAME_GLOBAL, "home: above sea level");
        assert_eq!(items[2].1.frame, apm::MavFrame::MAV_FRAME_GLOBAL_RELATIVE_ALT, "a waypoint: above home");
    }

    #[test]
    fn a_log_with_nothing_but_heartbeats_to_send_is_nothing_to_play() {
        let mut w = Writer::new();
        let att = w.format("ATT", "Qff", "TimeUS,Roll,Pitch", None); // no Yaw: not used
        w.msg(att, &[W::Q(1_000_000), W::F(0.0), W::F(0.0)]);
        let err = read_as_tlog(Path::new("nothing.bin"), &w.finish()).unwrap_err();
        assert!(err.contains("nothing to play"), "{err}");
    }

    #[test]
    fn texts_play_in_time_order() {
        let mut w = Writer::new();
        let msg = w.format("MSG", "QZ", "TimeUS,Message", None);
        w.msg(msg, &[W::Q(20_000_000), W::Z("later")]);
        w.msg(msg, &[W::Q(10_000_000), W::Z("earlier")]);
        let log = Log::parse(w.finish()).unwrap();
        let texts: Vec<(u64, String)> = messages(&to_tlog(&log, START_UNIX_US))
            .into_iter()
            .filter_map(|(t, _, m)| {
                if let MavMessage::STATUSTEXT(s) = m {
                    Some((t, s.text.to_str().unwrap_or("").trim_end_matches('\0').to_string()))
                } else {
                    None
                }
            })
            .collect();
        assert_eq!(texts.iter().map(|t| t.1.as_str()).collect::<Vec<_>>(), vec!["earlier", "later"]);
        assert_eq!(texts[1].0 - texts[0].0, 10_000_000, "each at its own time");
    }

    #[test]
    fn a_telemetry_log_named_bin_still_plays() {
        let dir = std::env::temp_dir().join(format!("mcs-bin-tlog-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("flight.bin");
        let hb = MavMessage::HEARTBEAT(apm::HEARTBEAT_DATA {
            autopilot: apm::MavAutopilot::MAV_AUTOPILOT_ARDUPILOTMEGA,
            ..Default::default()
        });
        std::fs::write(
            &path,
            crate::tlog::encode(
                START_UNIX_US,
                &MavHeader {
                    system_id: 1,
                    component_id: 1,
                    sequence: 0,
                },
                &hb,
            ),
        )
        .unwrap();
        let log = LogFile::read(&path);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(log.unwrap().len(), 1);
    }

    #[test]
    fn a_long_text_is_sent_in_pieces() {
        let mut w = Writer::new();
        let msg = w.format("MSG", "QZ", "TimeUS,Message", None);
        let long = "PreArm: ".to_string() + &"x".repeat(56);
        w.msg(msg, &[W::Q(1_000_000), W::Z(&long)]);
        let log = Log::parse(w.finish()).unwrap();
        let texts: Vec<_> = messages(&to_tlog(&log, START_UNIX_US))
            .into_iter()
            .filter_map(|(_, _, m)| if let MavMessage::STATUSTEXT(s) = m { Some(s) } else { None })
            .collect();
        assert_eq!(texts.len(), 2);
        assert!(texts[0].id != 0 && texts[0].id == texts[1].id);
        assert_eq!((texts[0].chunk_seq, texts[1].chunk_seq), (0, 1));
        assert_eq!(
            texts[0].text.to_str().unwrap().len() + texts[1].text.to_str().unwrap().trim_end_matches('\0').len(),
            long.len()
        );
    }

    #[test]
    fn a_text_that_fills_its_last_piece_gets_an_empty_one_to_end_it() {
        // Newer ArduPilot logs a long text as MSG pieces (ID, Seq): 64 + 36 = 100 characters.
        let mut w = Writer::new();
        let msg = w.format("MSG", "QBBZ", "TimeUS,ID,Seq,Message", None);
        w.msg(msg, &[W::Q(1_000_000), W::B(7), W::B(0), W::Z(&"y".repeat(64))]);
        w.msg(msg, &[W::Q(1_000_000), W::B(7), W::B(1), W::Z(&"y".repeat(36))]);
        let text = "y".repeat(100);
        let tlog = to_tlog(&Log::parse(w.finish()).unwrap(), START_UNIX_US);
        let texts: Vec<_> = messages(&tlog)
            .into_iter()
            .filter_map(|(_, _, m)| if let MavMessage::STATUSTEXT(s) = m { Some(s) } else { None })
            .collect();
        assert_eq!(texts.iter().map(|s| s.chunk_seq).collect::<Vec<_>>(), vec![0, 1, 2]);
        assert!(texts.iter().all(|s| s.id == texts[0].id && s.id != 0));
        assert_eq!(texts[2].text.to_str().unwrap().trim_end_matches('\0'), "", "the end");
        // And LOG REVIEW joins it back whole.
        let review = crate::tlog_review::TlogReview::from_bytes(Path::new("t.tlog"), tlog).unwrap();
        let joined: Vec<String> = review.texts().into_iter().map(|t| t.text).collect();
        assert_eq!(joined, vec![text]);
    }
}
