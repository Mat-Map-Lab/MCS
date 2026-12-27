//! A fake ArduPilot vehicle with parameters, for trying the VEHICLE pages without hardware (the
//! crates' `sim_vehicle` has none). It answers over MAVFTP and the list protocol, keeps what is
//! written, and sends health, batteries, servo outputs and PID_TUNING.
//!
//!   cargo run --example param_vehicle -- 127.0.0.1:14760 [plane|copter] [params.txt] [--armed] [--slow]
//!
//! params.txt: `NAME value [default]` lines (floats have a point). `--slow`: 20 parameters a second, no MAVFTP.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use mcs_vehicle::ftp::{self, Packet};
use mcs_vehicle::ftp_fake::FakeFtp;
use mcs_vehicle::mavlink::dialects::ardupilotmega::{self as apm, MavCmd, MavMessage, MavModeFlag, MavParamType, MavSeverity};
use mcs_vehicle::mavlink::{Connectable, MavConnection, MavHeader, UdpConfig, UdpMode};

#[derive(Clone)]
pub struct P {
    pub name: String,
    pub value: f32,
    pub default: f32,
    pub float: bool,
}

pub struct Fake {
    pub target: String,
    pub sysid: u8,
    pub copter: bool,
    pub params: Vec<P>,
    pub armed: bool,
    pub slow: bool,
}

pub fn parse(text: &str) -> Vec<P> {
    let line = |l: &str| {
        let mut w = l.split_whitespace();
        let (name, value) = (w.next()?, w.next()?);
        let v = value.parse().ok()?;
        Some(P {
            name: name.into(),
            value: v,
            default: w.next().and_then(|d| d.parse().ok()).unwrap_or(v),
            float: value.contains('.'),
        })
    };
    text.lines().filter_map(line).collect()
}

/// A few of ArduPlane's, enough for the pages to say something.
pub const FEW: &str = "ARMING_CHECK 1\nBATT_CAPACITY 5200 3300\nBATT_FS_LOW_ACT 0\nBATT_LOW_VOLT 0.0\nBATT_MONITOR 4 0\nCOMPASS_ENABLE 1\n\
    FENCE_ENABLE 0\nFENCE_OPTIONS 1\nRTL_ALTITUDE 100.0\nRTL_RADIUS 0\nSERVO1_FUNCTION 4\nSERVO1_MAX 1900\nSERVO1_MIN 1100\nSERVO1_REVERSED 0\nSERVO1_TRIM 1500";

/// AP_Filesystem's packed list, with defaults.
fn pck(params: &[P]) -> Vec<u8> {
    let n = (params.len() as u16).to_le_bytes();
    let mut out = vec![0x1c, 0x67, n[0], n[1], n[0], n[1]];
    for p in params {
        let other = p.value != p.default;
        out.push(if p.float { 4 } else { 3 } | u8::from(other) << 4);
        out.push(((p.name.len() - 1) as u8) << 4);
        out.extend(p.name.as_bytes());
        for v in [Some(p.value), other.then_some(p.default)].into_iter().flatten() {
            out.extend(if p.float { v.to_le_bytes() } else { (v as i32).to_le_bytes() });
        }
    }
    out
}

struct State {
    params: Vec<P>,
    armed: bool,
    mode: u32,
    texts: Vec<(MavSeverity, String)>,
}

impl State {
    fn get(&self, name: &str) -> f32 {
        self.params.iter().find(|p| p.name == name).map_or(0.0, |p| p.value)
    }

    fn message(&self, i: usize) -> MavMessage {
        let p = &self.params[i];
        MavMessage::PARAM_VALUE(apm::PARAM_VALUE_DATA {
            param_value: p.value,
            param_count: self.params.len() as u16,
            param_index: i as u16,
            param_id: p.name.as_str().into(),
            param_type: if p.float {
                MavParamType::MAV_PARAM_TYPE_REAL32
            } else {
                MavParamType::MAV_PARAM_TYPE_INT32
            },
        })
    }
}

/// Never returns.
pub fn run(f: Fake) {
    let sock = std::net::UdpSocket::bind("127.0.0.1:0").expect("bind");
    sock.connect(&f.target).expect("target");
    sock.set_read_timeout(Some(Duration::from_millis(100))).expect("timeout");
    let mut conn = UdpConfig::from_socket(sock, UdpMode::Udpout)
        .and_then(|c| c.connect::<MavMessage>())
        .expect("open udp");
    conn.set_allow_recv_any_version(true);
    let conn = Arc::new(conn);
    let h = MavHeader {
        system_id: f.sysid.into(),
        component_id: 1,
        sequence: 0,
    };
    let state = Arc::new(Mutex::new(State {
        params: f.params,
        armed: f.armed,
        mode: if f.copter { 0 } else { 5 },
        texts: Vec::new(),
    }));
    let (answers, st) = (conn.clone(), state.clone());
    std::thread::spawn(move || answer(&*answers, h, &st, f.slow));
    let start = Instant::now();
    let mut tick = 0_u64;
    loop {
        let t = start.elapsed().as_secs_f32();
        let send = |m| drop(conn.send(&h, &m));
        let mut s = state.lock().unwrap();
        for (severity, text) in std::mem::take(&mut s.texts) {
            send(MavMessage::STATUSTEXT(apm::STATUSTEXT_DATA {
                severity,
                text: text.as_str().into(),
                ..Default::default()
            }));
        }
        let wave = |k: f32| (t * k).sin();
        send(MavMessage::ATTITUDE(apm::ATTITUDE_DATA {
            roll: 0.3 * wave(0.8),
            pitch: 0.1 * wave(0.5),
            ..Default::default()
        }));
        let us = |k: f32| (1500.0 + 300.0 * wave(k)) as u16;
        send(MavMessage::SERVO_OUTPUT_RAW(apm::SERVO_OUTPUT_RAW_DATA {
            servo1_raw: us(0.8),
            servo2_raw: us(0.5),
            servo3_raw: if s.armed { us(0.2) } else { 1000 },
            servo4_raw: us(0.3),
            servo5_raw: 1500,
            servo6_raw: 1500,
            servo7_raw: 1500,
            servo8_raw: 1500,
            ..Default::default()
        }));
        for axis in 1..=6_u8 {
            if s.get("GCS_PID_MASK") as u32 & (1 << (axis - 1)) != 0
                && let Some(axis_id) = num(axis)
            {
                let k = 0.4 + f32::from(axis) * 0.3;
                send(MavMessage::PID_TUNING(apm::PID_TUNING_DATA {
                    desired: 20.0 * wave(k),
                    achieved: 19.0 * (t * k - 0.25).sin(),
                    P: 0.1 * wave(k),
                    I: 0.02 * wave(k * 0.3),
                    D: 0.01 * wave(k * 2.0),
                    FF: 0.05 * wave(k),
                    axis: axis_id,
                    ..Default::default()
                }));
            }
        }
        if tick.is_multiple_of(10) {
            slow_messages(&s, f.copter, t).into_iter().for_each(send);
        }
        drop(s);
        tick += 1;
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn num(axis: u8) -> Option<apm::PidTuningAxis> {
    use apm::PidTuningAxis as A;
    [
        A::PID_TUNING_ROLL,
        A::PID_TUNING_PITCH,
        A::PID_TUNING_YAW,
        A::PID_TUNING_ACCZ,
        A::PID_TUNING_STEER,
        A::PID_TUNING_LANDING,
    ]
    .into_iter()
    .find(|a| *a as u8 == axis)
}

fn slow_messages(s: &State, copter: bool, t: f32) -> Vec<MavMessage> {
    use apm::{EkfStatusFlags as E, MavState, MavSysStatusSensor as H};
    let mut base_mode = MavModeFlag::MAV_MODE_FLAG_CUSTOM_MODE_ENABLED;
    if s.armed {
        base_mode |= MavModeFlag::MAV_MODE_FLAG_SAFETY_ARMED;
    }
    let sensors = H::MAV_SYS_STATUS_PREARM_CHECK | H::MAV_SYS_STATUS_SENSOR_MOTOR_OUTPUTS;
    let mut volts = [u16::MAX; 10];
    volts[0] = 15_800 - (t * 2.0) as u16;
    vec![
        MavMessage::HEARTBEAT(apm::HEARTBEAT_DATA {
            custom_mode: s.mode,
            mavtype: if copter {
                apm::MavType::MAV_TYPE_QUADROTOR
            } else {
                apm::MavType::MAV_TYPE_FIXED_WING
            },
            autopilot: apm::MavAutopilot::MAV_AUTOPILOT_ARDUPILOTMEGA,
            base_mode,
            system_status: if s.armed { MavState::MAV_STATE_ACTIVE } else { MavState::MAV_STATE_STANDBY },
            mavlink_version: 3,
        }),
        MavMessage::AUTOPILOT_VERSION(apm::AUTOPILOT_VERSION_DATA {
            flight_sw_version: 4 << 24 | 7 << 16 | 1 << 8 | 255,
            ..Default::default()
        }),
        MavMessage::SYS_STATUS(apm::SYS_STATUS_DATA {
            onboard_control_sensors_present: sensors,
            onboard_control_sensors_enabled: sensors,
            onboard_control_sensors_health: H::MAV_SYS_STATUS_SENSOR_MOTOR_OUTPUTS,
            voltage_battery: volts[0],
            current_battery: 1240,
            battery_remaining: 81,
            ..Default::default()
        }),
        MavMessage::BATTERY_STATUS(apm::BATTERY_STATUS_DATA {
            current_consumed: 912,
            current_battery: 1240,
            voltages: volts,
            battery_remaining: 81,
            temperature: i16::MAX,
            ..Default::default()
        }),
        MavMessage::VIBRATION(apm::VIBRATION_DATA {
            vibration_x: 8.0,
            vibration_y: 6.5,
            vibration_z: 34.0,
            ..Default::default()
        }),
        MavMessage::EKF_STATUS_REPORT(apm::EKF_STATUS_REPORT_DATA {
            velocity_variance: 0.05,
            pos_horiz_variance: 0.1,
            pos_vert_variance: 0.08,
            compass_variance: 0.52,
            terrain_alt_variance: 0.0,
            flags: E::EKF_ATTITUDE | E::EKF_VELOCITY_HORIZ | E::EKF_VELOCITY_VERT | E::EKF_POS_HORIZ_REL | E::EKF_POS_HORIZ_ABS | E::EKF_POS_VERT_ABS,
            ..Default::default()
        }),
    ]
}

/// "Not supported", to any MAVFTP request.
fn refusal(request: &[u8; 251]) -> [u8; 251] {
    let r = Packet::decode(request);
    Packet {
        seq: r.seq.wrapping_add(1),
        session: r.session,
        opcode: ftp::NAK,
        req_opcode: r.opcode,
        data: vec![ftp::ERR_UNKNOWN_COMMAND],
        ..Default::default()
    }
    .encode()
}

fn answer(conn: &dyn MavConnection<MavMessage>, h: MavHeader, state: &Mutex<State>, slow: bool) {
    let mut ftp = FakeFtp::default();
    let send = |m| drop(conn.send(&h, &m));
    let name = |id: &mcs_vehicle::mavlink::types::CharArray<16>| id.to_str().unwrap_or("").trim_end_matches('\0').to_string();
    loop {
        let Ok((_, msg)) = conn.recv() else {
            std::thread::sleep(Duration::from_millis(20));
            continue;
        };
        match msg {
            MavMessage::PARAM_REQUEST_LIST(r) if r.target_component == 1 => {
                let all = state.lock().unwrap().params.len();
                for i in 0..all {
                    let m = state.lock().unwrap().message(i);
                    send(m);
                    std::thread::sleep(Duration::from_millis(if slow { 50 } else { 1 }));
                }
            }
            MavMessage::PARAM_REQUEST_READ(r) if r.target_component == 1 => {
                let s = state.lock().unwrap();
                let wanted = name(&r.param_id);
                let i = usize::try_from(r.param_index).ok().or_else(|| s.params.iter().position(|p| p.name == wanted));
                if let Some(i) = i.filter(|i| *i < s.params.len()) {
                    send(s.message(i));
                }
            }
            MavMessage::PARAM_SET(p) if p.target_component == 1 => {
                let mut s = state.lock().unwrap();
                let wanted = name(&p.param_id);
                if let Some(i) = s.params.iter().position(|x| x.name == wanted) {
                    // One it refuses, to see that said.
                    if wanted != "RTL_RADIUS" || p.param_value <= 1000.0 {
                        s.params[i].value = p.param_value;
                    }
                    println!("{wanted} = {}", s.params[i].value);
                    send(s.message(i));
                }
            }
            MavMessage::FILE_TRANSFER_PROTOCOL(f) if f.target_component == 1 => {
                ftp.put("@PARAM/param.pck?withdefaults=1", pck(&state.lock().unwrap().params));
                // Slow, it refuses: with no answer MCS asks for 10 s before it reads the list.
                let answers = if slow { vec![refusal(&f.payload)] } else { ftp.handle(&f.payload) };
                for payload in answers {
                    send(MavMessage::FILE_TRANSFER_PROTOCOL(apm::FILE_TRANSFER_PROTOCOL_DATA {
                        target_network: 0,
                        target_system: 255,
                        target_component: 190,
                        payload,
                    }));
                }
            }
            MavMessage::COMMAND_LONG(c) => {
                println!("{:?} {} {} {}", c.command, c.param1, c.param2, c.param3);
                let mut s = state.lock().unwrap();
                match c.command {
                    MavCmd::MAV_CMD_COMPONENT_ARM_DISARM => s.armed = c.param1 > 0.5,
                    MavCmd::MAV_CMD_DO_SET_MODE => s.mode = c.param2 as u32,
                    MavCmd::MAV_CMD_RUN_PREARM_CHECKS => {
                        s.texts.push((MavSeverity::MAV_SEVERITY_CRITICAL, "PreArm: Compass not calibrated".into()));
                        s.texts.push((MavSeverity::MAV_SEVERITY_CRITICAL, "PreArm: GPS 1: Bad fix".into()));
                    }
                    MavCmd::MAV_CMD_PREFLIGHT_REBOOT_SHUTDOWN => s.texts.push((MavSeverity::MAV_SEVERITY_INFO, "Rebooting".into())),
                    _ => {}
                }
                drop(s);
                send(MavMessage::COMMAND_ACK(apm::COMMAND_ACK_DATA {
                    command: c.command,
                    result: apm::MavResult::MAV_RESULT_ACCEPTED,
                    ..Default::default()
                }));
            }
            _ => {}
        }
    }
}

#[allow(dead_code)] // The tests take the rest of this file.
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |n: &str| args.iter().any(|a| a == n);
    let target = args.first().cloned().unwrap_or_else(|| "127.0.0.1:14760".into());
    let file = args.iter().skip(1).find(|a| a.contains('.'));
    let text = file.map_or_else(|| FEW.into(), |f| std::fs::read_to_string(f).expect("the parameter file"));
    run(Fake {
        target,
        sysid: 1,
        copter: has("copter"),
        params: parse(&text),
        armed: has("--armed"),
        slow: has("--slow"),
    });
}
