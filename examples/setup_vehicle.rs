//! A fake ArduPilot vehicle for the VEHICLE pages that act on hardware, for their tests and for
//! trying them without any: it has parameters, calibrates its accelerometers and compasses, tests
//! motors as ArduPilot does (arms for it, stops at its end), and sends RC input.
//!
//!   cargo run --example setup_vehicle -- 127.0.0.1:14780 [plane|copter] [params.txt] [--armed] [--calibrating]

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use mcs_vehicle::ftp_fake::FakeFtp;
use mcs_vehicle::mavlink::dialects::ardupilotmega::{self as apm, MavCmd, MavMessage, MavModeFlag, MavParamType};
use mcs_vehicle::mavlink::{MavHeader, MavlinkReader, MavlinkVersion, write_versioned_msg};

pub struct Test {
    /// The outputs driven: motor, throttle or µs.
    pub on: Vec<(u8, f32)>,
    pub until: Instant,
}

/// The vehicle, as the tests see and change it.
pub struct World {
    pub copter: bool,
    pub params: Vec<(String, f32, bool)>,
    pub armed: bool,
    /// Degrees.
    pub attitude: [f32; 2],
    /// ATTITUDE stops, the rest goes on.
    pub no_attitude: bool,
    pub rc: [u16; 16],
    /// The outputs, µs.
    pub servo: [u16; 8],
    /// The motor test running.
    pub test: Option<Test>,
    /// Every command, in order, with its parameters.
    pub commands: Vec<(MavCmd, [f32; 7])>,
    /// Every parameter set, in order.
    pub sets: Vec<(String, f32)>,
    /// Commands get no answer.
    pub mute: bool,
    /// Commands are refused.
    pub refuses: bool,
    /// Stays armed, whatever ends.
    pub stuck: bool,
    /// Heartbeats stop.
    pub silent: bool,
    /// Radio streams asked for, Hz.
    pub rc_rate: Vec<u16>,
    /// The compass calibration: how far, %; saves by itself.
    pub mag: Option<(f32, bool)>,
    /// The accelerometer calibration waits for this position (1 to 6).
    accel: Option<u8>,
    pub stop: bool,
}

pub fn parse(text: &str) -> Vec<(String, f32, bool)> {
    let line = |l: &str| {
        let mut w = l.split_whitespace();
        let (name, value) = (w.next()?, w.next()?);
        Some((name.to_string(), value.parse().ok()?, value.contains('.')))
    };
    text.lines().filter_map(line).collect()
}

impl World {
    pub fn new(copter: bool, params: &str) -> Self {
        let mut rc = [0; 16];
        rc[..8].copy_from_slice(&[1500, 1500, 1100, 1500, 1300, 1900, 1100, 1500]);
        Self {
            copter,
            params: parse(params),
            armed: false,
            attitude: [0.0; 2],
            no_attitude: false,
            rc,
            servo: [0; 8],
            test: None,
            commands: Vec::new(),
            sets: Vec::new(),
            mute: false,
            refuses: false,
            stuck: false,
            silent: false,
            rc_rate: Vec::new(),
            mag: None,
            accel: None,
            stop: false,
        }
    }

    pub fn param(&self, name: &str) -> Option<f32> {
        self.params.iter().find(|p| p.0 == name).map(|p| p.1)
    }

    /// AP_Filesystem's packed list.
    fn pck(&self) -> Vec<u8> {
        let n = (self.params.len() as u16).to_le_bytes();
        let mut out = vec![0x1c, 0x67, n[0], n[1], n[0], n[1]];
        for (name, value, float) in &self.params {
            out.push(if *float { 4 } else { 3 });
            out.push(((name.len() - 1) as u8) << 4);
            out.extend(name.as_bytes());
            out.extend(if *float { value.to_le_bytes() } else { (*value as i32).to_le_bytes() });
        }
        out
    }

    fn param_message(&self, i: usize) -> MavMessage {
        let (name, value, float) = &self.params[i];
        MavMessage::PARAM_VALUE(apm::PARAM_VALUE_DATA {
            param_value: *value,
            param_count: self.params.len() as u16,
            param_index: i as u16,
            param_id: name.as_str().into(),
            param_type: if *float {
                MavParamType::MAV_PARAM_TYPE_REAL32
            } else {
                MavParamType::MAV_PARAM_TYPE_INT32
            },
        })
    }

    fn command(&mut self, command: MavCmd, p: [f32; 7]) {
        match command {
            // As ArduCopter's motor_test.cpp: a new test while one runs replaces its values and
            // leaves the other motors as they were; its end stops all of them and disarms.
            MavCmd::MAV_CMD_DO_MOTOR_TEST => {
                let until = Instant::now() + Duration::from_secs_f32(p[3] * p[4].max(1.0));
                let mut on = self.test.take().map_or(Vec::new(), |t| t.on);
                on.retain(|m| m.0 != p[0] as u8);
                on.push((p[0] as u8, p[2]));
                self.test = Some(Test { on, until });
                self.armed = true;
            }
            MavCmd::MAV_CMD_COMPONENT_ARM_DISARM => self.armed = p[0] == 1.0,
            MavCmd::MAV_CMD_PREFLIGHT_CALIBRATION if p[4] == 1.0 => self.accel = Some(1),
            MavCmd::MAV_CMD_DO_START_MAG_CAL => self.mag = Some((0.0, p[2] == 1.0)),
            MavCmd::MAV_CMD_DO_CANCEL_MAG_CAL | MavCmd::MAV_CMD_DO_ACCEPT_MAG_CAL => self.mag = None,
            _ => {}
        }
    }
}

fn accel_message(position: f32) -> MavMessage {
    MavMessage::COMMAND_LONG(apm::COMMAND_LONG_DATA {
        command: MavCmd::MAV_CMD_ACCELCAL_VEHICLE_POS,
        param1: position,
        target_system: 255,
        target_component: 190,
        ..Default::default()
    })
}

fn mag_messages(percent: f32, autosave: bool) -> Vec<MavMessage> {
    let mut mask = [0; 10];
    (0..(percent * 0.8) as usize).for_each(|i| mask[i / 8] |= 1 << (i % 8));
    let one = |id: u8| {
        if percent < 100.0 {
            return MavMessage::MAG_CAL_PROGRESS(apm::MAG_CAL_PROGRESS_DATA {
                compass_id: id,
                cal_mask: 3,
                cal_status: apm::MagCalStatus::MAG_CAL_RUNNING_STEP_ONE,
                attempt: 1,
                completion_pct: percent as u8,
                completion_mask: mask,
                ..Default::default()
            });
        }
        MavMessage::MAG_CAL_REPORT(apm::MAG_CAL_REPORT_DATA {
            compass_id: id,
            cal_mask: 3,
            cal_status: apm::MagCalStatus::MAG_CAL_SUCCESS,
            autosaved: autosave.into(),
            fitness: 6.2 + 5.0 * f32::from(id),
            ofs_x: 35.0,
            ofs_y: -120.0,
            ofs_z: 14.0,
            ..Default::default()
        })
    };
    vec![one(0), one(1)]
}

/// Until `World::stop`; sends to `target`.
pub fn run(target: &str, world: &Mutex<World>) {
    let socket = std::net::UdpSocket::bind("127.0.0.1:0").expect("bind");
    socket.connect(target).expect("target");
    socket.set_read_timeout(Some(Duration::from_millis(10))).expect("timeout");
    let send = |m: MavMessage| {
        let header = MavHeader {
            system_id: 1,
            component_id: 1,
            sequence: 0,
        };
        let mut frame = Vec::new();
        if write_versioned_msg(&mut frame, MavlinkVersion::V2, header, &m).is_ok() {
            let _ = socket.send(&frame);
        }
    };
    let mut ftp = FakeFtp::default();
    let (mut beat, mut fast) = (None::<Instant>, None::<Instant>);
    let mut buf = [0; 2048];
    let due = |last: &mut Option<Instant>, every: u64| {
        let due = last.is_none_or(|t| t.elapsed() >= Duration::from_millis(every));
        if due {
            *last = Some(Instant::now());
        }
        due
    };
    loop {
        let mut w = world.lock().unwrap();
        if w.stop {
            return;
        }
        if w.test.as_ref().is_some_and(|t| Instant::now() >= t.until) {
            (w.test, w.armed) = (None, w.stuck);
        }
        if !w.silent && due(&mut beat, 200) {
            send(heartbeat(&w));
        }
        if !w.silent && due(&mut fast, 50) {
            stream(&w).into_iter().for_each(&send);
            if let Some((done, autosave)) = w.mag {
                mag_messages(done, autosave).into_iter().for_each(&send);
                w.mag = Some(((done + 5.0).min(100.0), autosave));
            }
        }
        drop(w);
        let Ok(n) = socket.recv(&mut buf) else { continue };
        let Ok((_, m)) = MavlinkReader::new(&buf[..n]).read_any_message::<MavMessage>() else {
            continue;
        };
        answer(&mut world.lock().unwrap(), &mut ftp, m, &send);
    }
}

fn heartbeat(w: &World) -> MavMessage {
    let mut base_mode = MavModeFlag::MAV_MODE_FLAG_CUSTOM_MODE_ENABLED;
    if w.armed {
        base_mode |= MavModeFlag::MAV_MODE_FLAG_SAFETY_ARMED;
    }
    MavMessage::HEARTBEAT(apm::HEARTBEAT_DATA {
        custom_mode: 0,
        mavtype: if w.copter {
            apm::MavType::MAV_TYPE_QUADROTOR
        } else {
            apm::MavType::MAV_TYPE_FIXED_WING
        },
        autopilot: apm::MavAutopilot::MAV_AUTOPILOT_ARDUPILOTMEGA,
        base_mode,
        system_status: apm::MavState::MAV_STATE_STANDBY,
        mavlink_version: 3,
    })
}

fn stream(w: &World) -> Vec<MavMessage> {
    let r = &w.rc;
    let mut all = vec![
        MavMessage::ATTITUDE(apm::ATTITUDE_DATA {
            roll: w.attitude[0].to_radians(),
            pitch: w.attitude[1].to_radians(),
            ..Default::default()
        }),
        MavMessage::RC_CHANNELS(apm::RC_CHANNELS_DATA {
            chancount: if r[0] == 0 { 0 } else { 8 },
            chan1_raw: r[0],
            chan2_raw: r[1],
            chan3_raw: r[2],
            chan4_raw: r[3],
            chan5_raw: r[4],
            chan6_raw: r[5],
            chan7_raw: r[6],
            chan8_raw: r[7],
            ..Default::default()
        }),
        MavMessage::SERVO_OUTPUT_RAW(apm::SERVO_OUTPUT_RAW_DATA {
            servo1_raw: w.servo[0],
            servo2_raw: w.servo[1],
            servo3_raw: w.servo[2],
            servo4_raw: w.servo[3],
            ..Default::default()
        }),
        MavMessage::GPS_RAW_INT(apm::GPS_RAW_INT_DATA {
            fix_type: apm::GpsFixType::GPS_FIX_TYPE_3D_FIX,
            lat: 418_594_300,
            lon: -876_086_900,
            satellites_visible: 14,
            ..Default::default()
        }),
        MavMessage::RAW_IMU(apm::RAW_IMU_DATA {
            xmag: 210,
            ymag: -80,
            zmag: 420,
            ..Default::default()
        }),
        MavMessage::SCALED_IMU2(apm::SCALED_IMU2_DATA {
            xmag: 60,
            ymag: -80,
            zmag: 90,
            ..Default::default()
        }),
    ];
    if w.no_attitude {
        all.retain(|m| !matches!(m, MavMessage::ATTITUDE(_)));
    }
    if w.accel.is_some_and(|p| p == 1) {
        all.push(accel_message(1.0));
    }
    all
}

#[allow(deprecated)] // REQUEST_DATA_STREAM: what MCS asks ArduPilot with.
fn answer(w: &mut World, ftp: &mut FakeFtp, m: MavMessage, send: &dyn Fn(MavMessage)) {
    let name = |id: &mcs_vehicle::mavlink::types::CharArray<16>| id.to_str().unwrap_or("").trim_end_matches('\0').to_string();
    match m {
        MavMessage::PARAM_REQUEST_LIST(r) if r.target_component == 1 => (0..w.params.len()).for_each(|i| send(w.param_message(i))),
        MavMessage::PARAM_REQUEST_READ(r) if r.target_component == 1 => {
            let wanted = name(&r.param_id);
            let i = usize::try_from(r.param_index).ok().or_else(|| w.params.iter().position(|p| p.0 == wanted));
            if let Some(i) = i.filter(|i| *i < w.params.len()) {
                send(w.param_message(i));
            }
        }
        MavMessage::PARAM_SET(p) if p.target_component == 1 => {
            let wanted = name(&p.param_id);
            if let Some(i) = w.params.iter().position(|x| x.0 == wanted) {
                w.params[i].1 = p.param_value;
                w.sets.push((wanted, p.param_value));
                send(w.param_message(i));
            }
        }
        MavMessage::FILE_TRANSFER_PROTOCOL(f) if f.target_component == 1 => {
            ftp.put("@PARAM/param.pck?withdefaults=1", w.pck());
            for payload in ftp.handle(&f.payload) {
                send(MavMessage::FILE_TRANSFER_PROTOCOL(apm::FILE_TRANSFER_PROTOCOL_DATA {
                    target_network: 0,
                    target_system: 255,
                    target_component: 190,
                    payload,
                }));
            }
        }
        MavMessage::REQUEST_DATA_STREAM(r) if r.req_stream_id == apm::MavDataStream::MAV_DATA_STREAM_RC_CHANNELS => {
            w.rc_rate.push(r.req_message_rate);
        }
        MavMessage::COMMAND_LONG(c) => {
            let p = [c.param1, c.param2, c.param3, c.param4, c.param5, c.param6, c.param7];
            // What MCS asks for by itself on connect isn't the pages'.
            if !matches!(
                c.command,
                MavCmd::MAV_CMD_REQUEST_MESSAGE | MavCmd::MAV_CMD_SET_MESSAGE_INTERVAL | MavCmd::MAV_CMD_REQUEST_AUTOPILOT_CAPABILITIES
            ) {
                w.commands.push((c.command, p));
            }
            if !w.refuses {
                w.command(c.command, p);
            }
            if !w.mute {
                let result = if w.refuses {
                    apm::MavResult::MAV_RESULT_DENIED
                } else {
                    apm::MavResult::MAV_RESULT_ACCEPTED
                };
                send(MavMessage::COMMAND_ACK(apm::COMMAND_ACK_DATA {
                    command: c.command,
                    result,
                    ..Default::default()
                }));
            }
            // "Done" at the position asked for: the next one, or success.
            if c.command == MavCmd::MAV_CMD_ACCELCAL_VEHICLE_POS && w.accel == Some(p[0] as u8) {
                w.accel = Some(p[0] as u8 + 1).filter(|n| *n <= 6);
                send(accel_message(w.accel.map_or(16_777_215.0, f32::from)));
            }
        }
        _ => {}
    }
}

#[allow(dead_code)] // The tests take the rest of this file.
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |n: &str| args.iter().any(|a| a == n);
    let target = args.first().cloned().unwrap_or_else(|| "127.0.0.1:14780".into());
    let file = args.iter().skip(1).find(|a| a.contains('.'));
    let text = file.map_or_else(String::new, |f| std::fs::read_to_string(f).expect("the parameter file"));
    let mut world = World::new(!has("plane"), &text);
    world.armed = has("--armed");
    if has("--calibrating") {
        (world.accel, world.mag) = (Some(1), Some((0.0, false)));
    }
    let world = Arc::new(Mutex::new(world));
    let w = world.clone();
    std::thread::spawn(move || {
        let start = Instant::now();
        loop {
            let t = start.elapsed().as_secs_f32();
            let mut w = w.lock().unwrap();
            for (i, k) in [0.9_f32, 0.7, 0.4, 0.5].into_iter().enumerate() {
                w.rc[i] = (1500.0 + 380.0 * (t * k).sin()) as u16;
                w.servo[i] = w.rc[i];
            }
            drop(w);
            std::thread::sleep(Duration::from_millis(50));
        }
    });
    run(&target, &world);
}
