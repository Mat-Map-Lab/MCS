//! The web demo's vehicle: a plane in the page itself (`plane`) behind an ArduPilot that speaks
//! MAVLink, so that everything from the link up is as with a real one. A page and the tests have
//! it; the desktop has the simulator (SITL).

mod params;
mod plane;

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::Instant;

use mavlink::MavHeader;
use mavlink::dialects::ardupilotmega::{self as apm, MavCmd, MavMessage, MavMissionResult, MavMissionType, MavResult, MavSysStatusSensor};
use mcs_mission::{Mission, MissionItem, MissionKind, wpfile};
use num_traits::FromPrimitive;

use crate::ftp_fake::FakeFtp;
use crate::mission::{item_from_int, mav_type, to_int_msg};
use crate::modes::Firmware;
use params::Params;
use plane::{CAPACITY, HOME, MAX_BANK, Plane, WIND, mode, moved};

pub const SYSID: u8 = 1;
const COMPID: u8 = 1;
/// The version it says it is, and its documentation's.
pub const VERSION: (u8, u8, u8) = (4, 6, 2);
/// Its parameters' documentation, as ArduPilot publishes it (apm.pdef.xml).
pub const DOCS: &str = include_str!("docs.xml");
pub const DESCRIPTION: &str = "Demo vehicle (simulated, in this browser)";
const MISSION: &str = include_str!("../../../../samples/Meigs Field Mission.waypoints");
const FENCE: &str = include_str!("../../../../samples/Meigs geofence.waypoints");

/// s of its time between two attitudes; the rest comes less often.
const EVERY: f64 = 0.1;
/// s it catches up at most, after a page was asleep.
const MOST: f64 = 60.0;

/// Where SIMULATE starts it.
#[derive(Debug, Clone, Copy)]
pub struct Start {
    pub lat: f64,
    pub lon: f64,
    /// m AMSL
    pub alt: f64,
    pub heading: f64,
    pub speedup: f64,
    /// Its parameters and lists go back to what a new one has.
    pub wipe: bool,
}

/// A list on its way from the ground station.
struct Upload {
    kind: MissionKind,
    count: u16,
    items: Vec<MissionItem>,
}

pub struct Demo {
    plane: Plane,
    params: Params,
    /// Of the plane, the mission; the fence and rally points it only keeps.
    fence: Vec<MissionItem>,
    rally: Vec<MissionItem>,
    upload: Option<Upload>,
    files: FakeFtp,
    running: bool,
    speedup: f64,
    /// Flown up to here.
    at: Instant,
    /// s since the last messages, and how many times they were sent.
    since: f64,
    ticks: u64,
    /// A link listens.
    heard: bool,
    out: VecDeque<MavMessage>,
}

fn list(text: &str) -> Vec<MissionItem> {
    wpfile::parse(text).map_or_else(|_| Vec::new(), |m: Mission| m.items)
}

/// The one plane: it flies on while nothing is connected.
pub fn shared() -> &'static Arc<Mutex<Demo>> {
    static DEMO: OnceLock<Arc<Mutex<Demo>>> = OnceLock::new();
    DEMO.get_or_init(|| Arc::new(Mutex::new(Demo::new(Instant::now()))))
}

#[cfg(target_arch = "wasm32")]
mod drive {
    use std::cell::RefCell;

    type Step = Box<dyn FnMut() -> bool>;
    thread_local!(static STEP: RefCell<Option<Step>> = const { RefCell::new(None) });

    /// `step` brings what the plane says to MCS. True: there was something.
    pub fn drive(step: impl FnMut() -> bool + 'static) {
        STEP.with_borrow_mut(|s| *s = Some(Box::new(step)));
        // Who waits for an answer gets it: nothing else runs meanwhile.
        std::idle::set(pump);
    }

    /// One step: call it some fifty times a second.
    pub fn pump() -> bool {
        // Taken out: it may be called from inside.
        let Some(mut step) = STEP.with_borrow_mut(Option::take) else { return false };
        let heard = step();
        STEP.with_borrow_mut(|s| _ = s.get_or_insert(step));
        heard
    }
}
#[cfg(target_arch = "wasm32")]
pub use drive::{drive, pump};

pub fn lock(d: &Mutex<Demo>) -> MutexGuard<'_, Demo> {
    d.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Demo {
    /// Flying the sample mission inside its fence.
    pub fn new(now: Instant) -> Self {
        let params = Params::default();
        let mut plane = Plane::new(HOME, 0.0);
        plane.fly(list(MISSION), &params);
        let mut demo = Self {
            plane,
            params,
            fence: list(FENCE),
            rally: Vec::new(),
            upload: None,
            files: FakeFtp::default(),
            running: true,
            speedup: 1.0,
            at: now,
            since: 0.0,
            ticks: 0,
            heard: false,
            out: VecDeque::new(),
        };
        demo.publish_params();
        demo
    }

    /// On the ground at a place, disarmed in Manual, with a full battery.
    pub fn restart(&mut self, s: Start) {
        let mut plane = Plane::new((s.lat, s.lon, s.alt), s.heading);
        if s.wipe {
            self.params = Params::wiped();
            self.publish_params();
            (self.fence, self.rally) = (Vec::new(), Vec::new());
        } else {
            plane.mission = std::mem::take(&mut self.plane.mission);
        }
        // Its clock goes on: one that starts again would be another boot.
        plane.time = self.plane.time;
        self.plane = plane;
        self.upload = None;
        self.speedup = s.speedup.clamp(1.0, 20.0);
        self.running = true;
        self.at = Instant::now();
    }

    pub fn stop(&mut self) {
        self.running = false;
    }

    pub fn is_running(&self) -> bool {
        self.running
    }

    /// A link opened or closed.
    pub fn listen(&mut self, on: bool) {
        self.heard = on;
        self.out.clear();
        if on {
            self.ticks = 0;
            self.since = EVERY;
        }
    }

    pub fn next(&mut self) -> Option<(MavHeader, MavMessage)> {
        let header = MavHeader {
            system_id: SYSID.into(),
            component_id: COMPID,
            sequence: self.ticks as u8,
        };
        self.out.pop_front().map(|m| (header, m))
    }

    /// Fly up to `now`.
    pub fn go_on(&mut self, now: Instant) {
        let mut left = now.saturating_duration_since(self.at).as_secs_f64().min(MOST) * self.speedup;
        self.at = now;
        if !self.running {
            return;
        }
        self.since += left / self.speedup;
        while left > 0.0 {
            let dt = left.min(0.1);
            self.plane.step(dt, &self.params);
            left -= dt;
        }
        self.tell();
        if self.since >= EVERY {
            self.since %= EVERY;
            if self.heard {
                self.telemetry();
            }
            self.ticks += 1;
        }
    }

    /// What it has to say, at once.
    fn tell(&mut self) {
        let said = std::mem::take(&mut self.plane.said);
        let reached = std::mem::take(&mut self.plane.reached);
        if !self.heard {
            return;
        }
        for (severity, text) in said {
            self.say(severity, &text);
        }
        for seq in reached {
            self.out
                .push_back(MavMessage::MISSION_ITEM_REACHED(apm::MISSION_ITEM_REACHED_DATA { seq: seq as u16 }));
        }
    }

    fn say(&mut self, severity: u8, text: &str) {
        self.out.push_back(MavMessage::STATUSTEXT(apm::STATUSTEXT_DATA {
            severity: apm::MavSeverity::from_u8(severity).unwrap_or(apm::MavSeverity::MAV_SEVERITY_INFO),
            text: text.into(),
            ..Default::default()
        }));
    }

    // ---- what it streams

    fn telemetry(&mut self) {
        let ms = (self.plane.time * 1000.0) as u32;
        let p = &self.plane;
        let out = &mut self.out;
        let shake = |k: f64| (p.time * 37.0 * k).sin() * (0.1 + p.throttle / 100.0);
        let (north, east) = p.over_ground();
        let [roll, pitch, heading] = [p.roll, p.pitch, p.heading].map(f64::to_radians);
        let gyro = p.rates.map(f64::to_radians);
        if self.ticks % 10 == 0 {
            out.push_back(heartbeat(p));
        }
        out.push_back(MavMessage::ATTITUDE(apm::ATTITUDE_DATA {
            time_boot_ms: ms,
            roll: roll as f32,
            pitch: pitch as f32,
            yaw: heading as f32,
            rollspeed: gyro[0] as f32,
            pitchspeed: gyro[1] as f32,
            yawspeed: gyro[2] as f32,
        }));
        out.push_back(MavMessage::VFR_HUD(apm::VFR_HUD_DATA {
            airspeed: p.airspeed as f32,
            groundspeed: north.hypot(east) as f32,
            alt: p.alt as f32,
            climb: p.climb as f32,
            heading: p.heading as i16,
            throttle: p.throttle.round() as u16,
        }));
        out.push_back(MavMessage::GLOBAL_POSITION_INT(apm::GLOBAL_POSITION_INT_DATA {
            time_boot_ms: ms,
            lat: e7(p.at.0),
            lon: e7(p.at.1),
            alt: (p.alt * 1000.0) as i32,
            relative_alt: ((p.alt - p.home.2) * 1000.0) as i32,
            vx: (north * 100.0) as i16,
            vy: (east * 100.0) as i16,
            vz: (-p.climb * 100.0) as i16,
            hdg: (p.heading * 100.0) as u16,
        }));
        // As ArduPlane: none in Manual.
        if let Some((alt, speed)) = p.commanded.filter(|_| p.mode != mode::MANUAL) {
            out.push_back(MavMessage::NAV_CONTROLLER_OUTPUT(apm::NAV_CONTROLLER_OUTPUT_DATA {
                nav_roll: p.demanded.0 as f32,
                nav_pitch: p.demanded.1 as f32,
                alt_error: (alt - p.alt) as f32,
                aspd_error: ((speed - p.airspeed) * 100.0) as f32,
                xtrack_error: p.nav.crosstrack as f32,
                nav_bearing: p.nav.bearing as i16,
                target_bearing: p.nav.bearing as i16,
                wp_dist: p.nav.distance.min(65_000.0) as u16,
            }));
        }
        // mG and mrad/s. The second reads a little off, for something to compare.
        let g = 1000.0 / roll.cos();
        let imu = |off: f64| {
            let acc = [1000.0 * pitch.sin(), 0.0, -g * pitch.cos()];
            let a = |v: f64, i: f64| (v + off + 30.0 * shake(1.0 + i * 0.3 + off)) as i16;
            let r = |v: f64, i: f64| (v * 1000.0 + off + 8.0 * shake(0.7 + i * 0.2 + off)) as i16;
            let a = [a(acc[0], 0.0), a(acc[1], 1.0), a(acc[2], 2.0)];
            let r = [r(gyro[0], 0.0), r(gyro[1], 1.0), r(gyro[2], 2.0)];
            (a, r)
        };
        let ((a, r), (a2, r2)) = (imu(0.0), imu(2.0));
        out.push_back(MavMessage::RAW_IMU(apm::RAW_IMU_DATA {
            time_usec: u64::from(ms) * 1000,
            xacc: a[0],
            yacc: a[1],
            zacc: a[2],
            xgyro: r[0],
            ygyro: r[1],
            zgyro: r[2],
            ..Default::default()
        }));
        out.push_back(MavMessage::SCALED_IMU2(apm::SCALED_IMU2_DATA {
            time_boot_ms: ms,
            xacc: a2[0],
            yacc: a2[1],
            zacc: a2[2],
            xgyro: r2[0],
            ygyro: r2[1],
            zgyro: r2[2],
            ..Default::default()
        }));
        let pwm = |x: f64| (1500.0 + x.clamp(-1.0, 1.0) * 400.0) as u16;
        let motor = if p.armed { (1100.0 + p.throttle * 8.0) as u16 } else { 1000 };
        out.push_back(MavMessage::SERVO_OUTPUT_RAW(apm::SERVO_OUTPUT_RAW_DATA {
            time_usec: ms.wrapping_mul(1000),
            servo1_raw: pwm(p.roll / MAX_BANK),
            servo2_raw: pwm(-p.pitch / 20.0),
            servo3_raw: motor,
            servo4_raw: 1500,
            ..Default::default()
        }));
        if self.ticks % 5 == 0 {
            self.slow(ms);
        }
    }

    /// Twice a second.
    fn slow(&mut self, ms: u32) {
        let p = &self.plane;
        let out = &mut self.out;
        let cell = (p.volts() * 1000.0) as u16;
        let charge = p.charge().round() as i8;
        let sensors = MavSysStatusSensor::MAV_SYS_STATUS_PREARM_CHECK
            | MavSysStatusSensor::MAV_SYS_STATUS_SENSOR_MOTOR_OUTPUTS
            | MavSysStatusSensor::MAV_SYS_STATUS_SENSOR_DIFFERENTIAL_PRESSURE
            | MavSysStatusSensor::MAV_SYS_STATUS_SENSOR_GPS;
        out.push_back(MavMessage::SYS_STATUS(apm::SYS_STATUS_DATA {
            onboard_control_sensors_present: sensors,
            onboard_control_sensors_enabled: sensors,
            onboard_control_sensors_health: sensors,
            voltage_battery: cell * 4,
            current_battery: (p.amps() * 100.0) as i16,
            battery_remaining: charge,
            ..Default::default()
        }));
        let mut voltages = [u16::MAX; 10];
        voltages[..4].fill(cell);
        out.push_back(MavMessage::BATTERY_STATUS(apm::BATTERY_STATUS_DATA {
            voltages,
            current_battery: (p.amps() * 100.0) as i16,
            current_consumed: (p.used.min(CAPACITY) * 1000.0) as i32,
            energy_consumed: -1,
            temperature: 3000,
            battery_remaining: charge,
            ..Default::default()
        }));
        out.push_back(MavMessage::GPS_RAW_INT(apm::GPS_RAW_INT_DATA {
            time_usec: u64::from(ms) * 1000,
            lat: e7(p.at.0),
            lon: e7(p.at.1),
            alt: (p.alt * 1000.0) as i32,
            eph: 70,
            epv: 110,
            fix_type: apm::GpsFixType::GPS_FIX_TYPE_3D_FIX,
            satellites_visible: 16,
            ..Default::default()
        }));
        out.push_back(MavMessage::WIND(apm::WIND_DATA {
            direction: WIND.0 as f32,
            speed: WIND.1 as f32,
            speed_z: 0.0,
        }));
        let small = |x: f64| ((p.time * x).sin() * 0.2) as f32;
        out.push_back(MavMessage::VIBRATION(apm::VIBRATION_DATA {
            vibration_x: 4.0 + small(3.1),
            vibration_y: 4.0 + small(2.7),
            vibration_z: 9.0 + small(3.7),
            ..Default::default()
        }));
        out.push_back(MavMessage::EKF_STATUS_REPORT(apm::EKF_STATUS_REPORT_DATA {
            velocity_variance: 0.05,
            pos_horiz_variance: 0.04,
            pos_vert_variance: 0.06,
            compass_variance: 0.03,
            flags: apm::EkfStatusFlags::from_bits_truncate(0x33f),
            ..Default::default()
        }));
        out.push_back(MavMessage::RC_CHANNELS(apm::RC_CHANNELS_DATA {
            time_boot_ms: ms,
            chancount: 8,
            chan1_raw: 1500,
            chan2_raw: 1500,
            chan3_raw: 1100,
            chan4_raw: 1500,
            chan5_raw: 1800,
            chan6_raw: 1500,
            chan7_raw: 1500,
            chan8_raw: 1500,
            rssi: 254,
            ..Default::default()
        }));
        out.push_back(MavMessage::MISSION_CURRENT(apm::MISSION_CURRENT_DATA {
            seq: if p.mission.is_empty() { 0 } else { p.current as u16 },
            total: p.mission.len() as u16,
            ..Default::default()
        }));
        out.push_back(MavMessage::EXTENDED_SYS_STATE(apm::EXTENDED_SYS_STATE_DATA {
            landed_state: if p.on_ground {
                apm::MavLandedState::MAV_LANDED_STATE_ON_GROUND
            } else {
                apm::MavLandedState::MAV_LANDED_STATE_IN_AIR
            },
            ..Default::default()
        }));
        out.push_back(MavMessage::AOA_SSA(apm::AOA_SSA_DATA {
            time_usec: u64::from(ms) * 1000,
            AOA: if p.on_ground { 0.0 } else { (3.0 + p.pitch * 0.1) as f32 },
            SSA: 0.0,
        }));
        out.extend(traffic(p.time).map(MavMessage::ADSB_VEHICLE));
    }

    // ---- what it is told

    #[allow(deprecated)] // as the hub's requests
    pub fn hear(&mut self, m: &MavMessage) {
        if !self.running {
            return;
        }
        match m {
            MavMessage::COMMAND_LONG(c) if c.target_system == SYSID => {
                let result = self.command(c);
                self.out.push_back(MavMessage::COMMAND_ACK(apm::COMMAND_ACK_DATA {
                    command: c.command,
                    result,
                    ..Default::default()
                }));
            }
            MavMessage::MISSION_SET_CURRENT(m) if m.target_system == SYSID => {
                self.plane.set_current(m.seq.into());
            }
            MavMessage::MISSION_REQUEST_LIST(r) if r.target_system == SYSID => {
                let count = self.list(r.mission_type).map(|l| l.len() as u16);
                match count {
                    Some(count) => self.out.push_back(MavMessage::MISSION_COUNT(apm::MISSION_COUNT_DATA {
                        count,
                        mission_type: r.mission_type,
                        ..Default::default()
                    })),
                    None => self.answer(r.mission_type, MavMissionResult::MAV_MISSION_UNSUPPORTED),
                }
            }
            MavMessage::MISSION_REQUEST_INT(r) if r.target_system == SYSID => {
                let kind = kind_of(r.mission_type);
                let item = self.list(r.mission_type).and_then(|l| l.into_iter().nth(r.seq.into()));
                match kind.zip(item).and_then(|(k, i)| to_int_msg(&i, r.seq, 0, 0, k).ok()) {
                    Some(m) => self.out.push_back(m),
                    None => self.answer(r.mission_type, MavMissionResult::MAV_MISSION_INVALID_SEQUENCE),
                }
            }
            MavMessage::MISSION_COUNT(c) if c.target_system == SYSID => {
                let Some(kind) = kind_of(c.mission_type) else {
                    return self.answer(c.mission_type, MavMissionResult::MAV_MISSION_UNSUPPORTED);
                };
                self.upload = Some(Upload {
                    kind,
                    count: c.count,
                    items: Vec::new(),
                });
                self.ask_on();
            }
            MavMessage::MISSION_CLEAR_ALL(c) if c.target_system == SYSID => {
                if let Some(kind) = kind_of(c.mission_type) {
                    self.keep(kind, Vec::new());
                }
                self.answer(c.mission_type, MavMissionResult::MAV_MISSION_ACCEPTED);
            }
            MavMessage::MISSION_ITEM_INT(i) if i.target_system == SYSID => self.item(i),
            MavMessage::PARAM_REQUEST_LIST(r) if r.target_system == SYSID && r.target_component == COMPID => {
                (0..self.params.len()).for_each(|i| self.send_param(i, false));
            }
            MavMessage::PARAM_REQUEST_READ(r) if r.target_system == SYSID && r.target_component == COMPID => {
                let of = match usize::try_from(r.param_index) {
                    Ok(i) => Some(i),
                    Err(_) => self.params.index(&crate::params::id_str(&r.param_id)),
                };
                if let Some(i) = of {
                    self.send_param(i, false);
                }
            }
            MavMessage::PARAM_SET(s) if s.target_system == SYSID && s.target_component == COMPID => {
                let name = crate::params::id_str(&s.param_id);
                if let Some(i) = self.params.index(&name) {
                    // Every digit that was typed, not those of the nearest f32.
                    self.params.set(&name, s.param_value.to_string().parse().unwrap_or(0.0));
                    self.publish_params();
                    self.send_param(i, true);
                }
            }
            MavMessage::FILE_TRANSFER_PROTOCOL(f) if f.target_system == SYSID && f.target_component == COMPID => {
                for payload in self.files.handle(&f.payload) {
                    self.out.push_back(MavMessage::FILE_TRANSFER_PROTOCOL(apm::FILE_TRANSFER_PROTOCOL_DATA {
                        payload,
                        ..Default::default()
                    }));
                }
            }
            _ => {}
        }
        self.tell();
    }

    #[allow(deprecated)]
    fn command(&mut self, c: &apm::COMMAND_LONG_DATA) -> MavResult {
        /// ArduPilot's for "even in the air" and "whatever the checks say".
        const FORCED: [f32; 2] = [21196.0, 2989.0];
        let ok = |yes: bool| if yes { MavResult::MAV_RESULT_ACCEPTED } else { MavResult::MAV_RESULT_DENIED };
        let p = &mut self.plane;
        let done = match c.command {
            MavCmd::MAV_CMD_COMPONENT_ARM_DISARM => {
                let done = p.arm(c.param1 > 0.5, FORCED.contains(&c.param2));
                self.beat();
                done
            }
            MavCmd::MAV_CMD_DO_SET_MODE => self.set_mode(c.param2 as u32),
            MavCmd::MAV_CMD_NAV_RETURN_TO_LAUNCH => self.set_mode(mode::RTL),
            MavCmd::MAV_CMD_NAV_LOITER_UNLIM => self.set_mode(mode::LOITER),
            MavCmd::MAV_CMD_MISSION_START => {
                p.set_current((c.param1 as usize).max(1));
                self.set_mode(mode::AUTO)
            }
            MavCmd::MAV_CMD_DO_SET_MISSION_CURRENT => p.set_current(c.param1 as usize),
            MavCmd::MAV_CMD_DO_CHANGE_SPEED => {
                if c.param2 > 0.0 {
                    self.params.set("AIRSPEED_CRUISE", c.param2.into());
                    self.publish_params();
                }
                c.param2 > 0.0
            }
            MavCmd::MAV_CMD_RUN_PREARM_CHECKS => true,
            MavCmd::MAV_CMD_PREFLIGHT_REBOOT_SHUTDOWN => {
                let refused = p.armed;
                if !refused {
                    self.say(6, "Demo vehicle: reboot is pretend, nothing restarts");
                }
                !refused
            }
            MavCmd::MAV_CMD_GET_HOME_POSITION => self.send(242),
            MavCmd::MAV_CMD_REQUEST_AUTOPILOT_CAPABILITIES => self.send(148),
            MavCmd::MAV_CMD_REQUEST_MESSAGE => self.send(c.param1 as u32),
            MavCmd::MAV_CMD_DO_SEND_BANNER => {
                let (a, b, c) = VERSION;
                self.say(6, &format!("ArduPlane V{a}.{b}.{c} (demo)"));
                true
            }
            _ => return MavResult::MAV_RESULT_UNSUPPORTED,
        };
        ok(done)
    }

    /// Said at once: MCS waits for the heartbeat that has it.
    fn set_mode(&mut self, to: u32) -> bool {
        let done = self.plane.set_mode(to);
        self.beat();
        done
    }

    fn beat(&mut self) {
        self.out.push_back(heartbeat(&self.plane));
    }

    /// The message with this number, asked for once.
    fn send(&mut self, id: u32) -> bool {
        let home = self.plane.home;
        let m = match id {
            148 => MavMessage::AUTOPILOT_VERSION(apm::AUTOPILOT_VERSION_DATA {
                // The last byte: an official release.
                flight_sw_version: u32::from_be_bytes([VERSION.0, VERSION.1, VERSION.2, 255]),
                ..Default::default()
            }),
            242 => MavMessage::HOME_POSITION(apm::HOME_POSITION_DATA {
                latitude: e7(home.0),
                longitude: e7(home.1),
                altitude: (home.2 * 1000.0) as i32,
                ..Default::default()
            }),
            _ => return false,
        };
        self.out.push_back(m);
        true
    }

    // ---- lists

    /// As it is sent: the mission has home first.
    fn list(&self, of: MavMissionType) -> Option<Vec<MissionItem>> {
        let (lat, lon, alt) = self.plane.home;
        Some(match kind_of(of)? {
            MissionKind::Mission => std::iter::once(MissionItem::home(lat, lon, alt))
                .chain(self.plane.mission.iter().cloned())
                .collect(),
            MissionKind::Fence => self.fence.clone(),
            MissionKind::Rally => self.rally.clone(),
        })
    }

    fn answer(&mut self, mission_type: MavMissionType, result: MavMissionResult) {
        self.out.push_back(MavMessage::MISSION_ACK(apm::MISSION_ACK_DATA {
            mavtype: result,
            mission_type,
            ..Default::default()
        }));
    }

    /// For the upload's next item; or it is all there.
    fn ask_on(&mut self) {
        let Some(u) = &self.upload else { return };
        let mission_type = mav_type(u.kind);
        if u.items.len() < usize::from(u.count) {
            let seq = u.items.len() as u16;
            let ask = apm::MISSION_REQUEST_INT_DATA {
                seq,
                mission_type,
                ..Default::default()
            };
            return self.out.push_back(MavMessage::MISSION_REQUEST_INT(ask));
        }
        if let Some(mut u) = self.upload.take() {
            if u.kind == MissionKind::Mission && !u.items.is_empty() {
                // Home: it has its own.
                u.items.remove(0);
            }
            let what = match u.kind {
                MissionKind::Mission => "Flight plan received",
                MissionKind::Fence => "Fence received",
                MissionKind::Rally => "Rally points received",
            };
            self.keep(u.kind, u.items);
            self.answer(mission_type, MavMissionResult::MAV_MISSION_ACCEPTED);
            self.say(6, what);
        }
    }

    fn keep(&mut self, kind: MissionKind, items: Vec<MissionItem>) {
        match kind {
            MissionKind::Mission => self.plane.set_mission(items),
            MissionKind::Fence => self.fence = items,
            MissionKind::Rally => self.rally = items,
        }
    }

    fn item(&mut self, i: &apm::MISSION_ITEM_INT_DATA) {
        let item = item_from_int(i);
        // Terrain altitudes are taken as above home: it has no terrain.
        let alt = if item.frame == 0 { item.z } else { self.plane.home.2 + item.z };
        match (i.current, &mut self.upload) {
            // Fly To Here, and Change Alt.
            (2, _) => {
                self.plane.fly_to((item.x, item.y), alt);
                self.beat();
                self.answer(i.mission_type, MavMissionResult::MAV_MISSION_ACCEPTED);
            }
            (3, _) => {
                self.plane.change_altitude(alt);
                self.answer(i.mission_type, MavMissionResult::MAV_MISSION_ACCEPTED);
            }
            (_, Some(u)) if usize::from(i.seq) == u.items.len() && mav_type(u.kind) == i.mission_type => {
                u.items.push(item);
                self.ask_on();
            }
            _ => self.answer(i.mission_type, MavMissionResult::MAV_MISSION_INVALID_SEQUENCE),
        }
    }

    // ---- parameters

    /// `changed`: not as part of the list.
    fn send_param(&mut self, i: usize, changed: bool) {
        let Some((name, value, param_type)) = self.params.at(i) else { return };
        self.out.push_back(MavMessage::PARAM_VALUE(apm::PARAM_VALUE_DATA {
            param_value: crate::params::encode_value(Firmware::ArduPlane, value, param_type),
            param_count: self.params.len() as u16,
            param_index: if changed { u16::MAX } else { i as u16 },
            param_id: name.into(),
            param_type,
        }));
    }

    /// As the file MCS reads them from, with their defaults.
    fn publish_params(&mut self) {
        self.files.put("@PARAM/param.pck?withdefaults=1", self.params.packed());
    }
}

fn heartbeat(p: &Plane) -> MavMessage {
    let mut base_mode = apm::MavModeFlag::MAV_MODE_FLAG_CUSTOM_MODE_ENABLED;
    if p.armed {
        base_mode |= apm::MavModeFlag::MAV_MODE_FLAG_SAFETY_ARMED;
    }
    MavMessage::HEARTBEAT(apm::HEARTBEAT_DATA {
        custom_mode: p.mode,
        mavtype: apm::MavType::MAV_TYPE_FIXED_WING,
        autopilot: apm::MavAutopilot::MAV_AUTOPILOT_ARDUPILOTMEGA,
        base_mode,
        system_status: if p.armed {
            apm::MavState::MAV_STATE_ACTIVE
        } else {
            apm::MavState::MAV_STATE_STANDBY
        },
        mavlink_version: 3,
    })
}

fn kind_of(t: MavMissionType) -> Option<MissionKind> {
    [MissionKind::Mission, MissionKind::Fence, MissionKind::Rally]
        .into_iter()
        .find(|k| mav_type(*k) == t)
}

fn e7(degrees: f64) -> i32 {
    (degrees * 1e7).round() as i32
}

/// Two aircraft near Meigs Field, each on its circle, as its ADS-B receiver has them.
fn traffic(time: f64) -> impl Iterator<Item = apm::ADSB_VEHICLE_DATA> {
    use apm::AdsbEmitterType as E;
    use apm::AdsbFlags as F;
    // Address, callsign, kind, center, radius (m; below 0: counter-clockwise), m/s, m AMSL.
    let fleet: [(u32, &str, E, (f64, f64), f64, f64, f64); 2] = [
        (0xA1_B2C3, "N43RM", E::ADSB_EMITTER_TYPE_LIGHT, (41.88, -87.58), 2500.0, 50.0, 600.0),
        (0xA4_D5E6, "N44HC", E::ADSB_EMITTER_TYPE_ROTOCRAFT, (41.845, -87.625), -900.0, 30.0, 300.0),
    ];
    fleet.into_iter().map(move |(icao, callsign, emitter_type, center, radius, speed, alt)| {
        let angle = (time * speed / radius).to_degrees();
        let (lat, lon) = moved(center.0, center.1, angle, radius.abs());
        apm::ADSB_VEHICLE_DATA {
            ICAO_address: icao,
            lat: e7(lat),
            lon: e7(lon),
            altitude: (alt * 1000.0) as i32,
            heading: ((angle + 90.0 * radius.signum()).rem_euclid(360.0) * 100.0) as u16,
            hor_velocity: (speed * 100.0) as u16,
            flags: F::ADSB_FLAGS_VALID_COORDS
                | F::ADSB_FLAGS_VALID_ALTITUDE
                | F::ADSB_FLAGS_VALID_HEADING
                | F::ADSB_FLAGS_VALID_VELOCITY
                | F::ADSB_FLAGS_VERTICAL_VELOCITY_VALID
                | F::ADSB_FLAGS_VALID_CALLSIGN
                | F::ADSB_FLAGS_VALID_SQUAWK
                | F::ADSB_FLAGS_SIMULATED,
            squawk: 1200,
            altitude_type: apm::AdsbAltitudeType::ADSB_ALTITUDE_TYPE_GEOMETRIC,
            callsign: callsign.into(),
            emitter_type,
            ..Default::default()
        }
    })
}

#[cfg(test)]
mod tests;
