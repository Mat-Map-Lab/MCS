//! A tiny fake vehicle for developing MCS without hardware or SITL.
//!
//! It flies a circle, answers arm/disarm and mode changes, and sends status text and ADS-B traffic
//! (from an ADS-B receiver component, 156, that has two parameters of its own). It has three IMUs,
//! the third with an X gyro that drifts (DATA > Gyro / Accel). Its autopilot
//! serves an in-memory SD card over MAVLink FTP (`ftp_fake`: logs, a script, @SYS reports), and
//! onboard logs over the log messages (`log_fake`; MCS_SIM_LOG=<file.bin> adds a real one). Its
//! CAN bus 1 has two fake DroneCAN nodes (`dronecan::fake`), forwarded over MAVLink as
//! ArduPilot does (MAV_CMD_CAN_FORWARD, CAN_FRAME): VEHICLE > DroneCAN, MAVLink CAN1.
//!
//!   cargo run -p mcs-vehicle --example sim_vehicle                 (ArduPlane, to 127.0.0.1:14550)
//!   cargo run -p mcs-vehicle --example sim_vehicle -- copter 2      (ArduCopter, system id 2)
//!
//! Set MCS_SIM_ARMED=1 to start armed and flying. In MCS connect with "UDP" port 14550. For real flight-dynamics testing use ArduPilot SITL.
//! MCS_SIM_RECORD=<file> writes every message it receives (but heartbeats) to the file, one line
//! each, as it arrives: what the end-to-end tests check MCS sent (e2e/driver/vehicle.ts).

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use mcs_vehicle::dronecan::fake::FakeNode;
use mcs_vehicle::dronecan::iface::{CanPort, Loopback, loopback_pair};
use mcs_vehicle::dronecan::transfer::CanFrame;
use mcs_vehicle::mavlink::dialects::ardupilotmega::{self as apm, MavCmd, MavMessage, MavModeFlag};
use mcs_vehicle::mavlink::{Connectable, MavConnection, MavHeader, UdpConfig, UdpMode};

struct Sim {
    armed: bool,
    mode: u32,
    copter: bool,
    pending_text: Vec<(apm::MavSeverity, String)>,
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let copter = args.get(1).is_some_and(|a| a == "copter");
    let sysid: u32 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(1);
    let target = std::env::var("MCS_SIM_TARGET").unwrap_or_else(|_| "127.0.0.1:14550".into());

    // Bind to loopback when the GCS is on this PC: no Windows Firewall prompt.
    let local = target.starts_with("127.") || target.starts_with("localhost");
    let sock = std::net::UdpSocket::bind(if local { "127.0.0.1:0" } else { "0.0.0.0:0" }).expect("bind");
    sock.connect(&target).expect("resolve target");
    sock.set_read_timeout(Some(Duration::from_millis(100))).unwrap();
    let mut conn = UdpConfig::from_socket(sock, UdpMode::Udpout)
        .and_then(|c| c.connect::<MavMessage>())
        .expect("open udp");
    conn.set_allow_recv_any_version(true);
    let conn = Arc::new(conn);
    let sim = Arc::new(Mutex::new(Sim {
        armed: std::env::var_os("MCS_SIM_ARMED").is_some(),
        mode: if copter { 0 } else { 5 }, // Stabilize / FBWA
        copter,
        pending_text: Vec::new(),
    }));
    println!("sim {} sysid {sysid} sending to {target}", if copter { "ArduCopter" } else { "ArduPlane" });

    let adsb_params = Mutex::new(vec![("ADSB_SQUAWK", 1200.0), ("ADSB_EMIT_TYPE", 14.0)]);
    let mut files = sd_card();
    let logs = Arc::new(Mutex::new(onboard_logs()));
    {
        // Some 250 kB/s, as a Cube on USB.
        let (conn, logs) = (conn.clone(), logs.clone());
        std::thread::spawn(move || {
            loop {
                for _ in 0..14 {
                    let mut logs = logs.lock().unwrap();
                    let Some(m) = logs.send() else { break };
                    let _ = conn.send(&header(sysid), &m);
                }
                std::thread::sleep(Duration::from_millis(5));
            }
        });
    }

    // CAN bus 1: two DroneCAN nodes, forwarded while the GCS keeps asking (ArduPilot stops 5 s
    // after the last MAV_CMD_CAN_FORWARD).
    let mut bus: Vec<Loopback> = Vec::new();
    let mut _nodes = Vec::new();
    for (id, name) in [(10, "org.ardupilot.sim_gps"), (11, "org.ardupilot.sim_compass")] {
        let (ours, theirs) = loopback_pair();
        _nodes.push(FakeNode::start(theirs, id, 0, name));
        bus.push(ours);
    }
    let bus = Arc::new(bus);
    let forward_until = Arc::new(AtomicU64::new(0));
    let clock = Instant::now();
    let now_ms = move || clock.elapsed().as_millis() as u64;
    {
        let (conn, bus, forward_until) = (conn.clone(), bus.clone(), forward_until.clone());
        std::thread::spawn(move || {
            loop {
                for (i, port) in bus.iter().enumerate() {
                    let Ok(Some(f)) = port.recv(Duration::from_millis(5)) else { continue };
                    // The nodes hear each other, as on a real bus.
                    for (j, other) in bus.iter().enumerate() {
                        if j != i {
                            let _ = other.send(&f);
                        }
                    }
                    if now_ms() < forward_until.load(Ordering::Relaxed) && f.data.len() <= 8 {
                        let mut data = [0u8; 8];
                        data[..f.data.len()].copy_from_slice(&f.data);
                        let m = apm::CAN_FRAME_DATA {
                            id: f.id | 0x8000_0000,
                            bus: 0,
                            len: f.data.len() as u8,
                            data,
                            target_system: 0,
                            target_component: 0,
                        };
                        let _ = conn.send(&header(sysid), &MavMessage::CAN_FRAME(m));
                    }
                }
            }
        });
    }

    // Command handler thread.
    {
        let conn = conn.clone();
        let sim = sim.clone();
        let mut record = std::env::var_os("MCS_SIM_RECORD").map(|f| match std::fs::File::create(&f) {
            Ok(file) => file,
            Err(e) => {
                eprintln!("MCS_SIM_RECORD: can't create {}: {e}", f.to_string_lossy());
                std::process::exit(2);
            }
        });
        std::thread::spawn(move || {
            let mut greeted = false;
            loop {
                let Ok((_h, msg)) = conn.recv() else {
                    // udpout has no peer until we send; avoid a hot loop.
                    std::thread::sleep(Duration::from_millis(20));
                    continue;
                };
                // Say hello once a ground station is there to hear it (sent before, it is lost).
                if !greeted {
                    greeted = true;
                    sim.lock()
                        .unwrap()
                        .pending_text
                        .push((apm::MavSeverity::MAV_SEVERITY_INFO, "MCS sim vehicle ready".into()));
                }
                if let Some(f) = record.as_mut()
                    && !matches!(msg, MavMessage::HEARTBEAT(_))
                {
                    use std::io::Write;
                    let _ = writeln!(f, "{msg:?}");
                }
                answer_adsb_params(&*conn, sysid, &adsb_params, &msg);
                if let MavMessage::CAN_FRAME(f) = &msg
                    && f.target_system as u32 == sysid
                    && f.bus == 0
                {
                    let frame = CanFrame {
                        id: f.id & 0x1FFF_FFFF,
                        data: f.data[..(f.len as usize).min(8)].to_vec(),
                        fd: false,
                    };
                    for port in bus.iter() {
                        let _ = port.send(&frame);
                    }
                }
                if !sim.lock().unwrap().armed {
                    let mut logs = logs.lock().unwrap();
                    for m in logs.handle(&msg) {
                        let _ = conn.send(&header(sysid), &m);
                    }
                }
                if let MavMessage::FILE_TRANSFER_PROTOCOL(f) = &msg
                    && f.target_system as u32 == sysid
                    && f.target_component == 1
                {
                    for payload in files.handle(&f.payload) {
                        let reply = apm::FILE_TRANSFER_PROTOCOL_DATA {
                            target_network: 0,
                            target_system: 255,
                            target_component: 190,
                            payload,
                        };
                        let _ = conn.send(&header(sysid), &MavMessage::FILE_TRANSFER_PROTOCOL(reply));
                    }
                }
                if let MavMessage::COMMAND_LONG(c) = msg {
                    if c.target_system as u32 != sysid {
                        continue;
                    }
                    let mut s = sim.lock().unwrap();
                    let result = match c.command {
                        MavCmd::MAV_CMD_COMPONENT_ARM_DISARM => {
                            s.armed = c.param1 > 0.5;
                            let t = if s.armed { "Arming motors" } else { "Disarming motors" };
                            s.pending_text.push((apm::MavSeverity::MAV_SEVERITY_INFO, t.into()));
                            apm::MavResult::MAV_RESULT_ACCEPTED
                        }
                        MavCmd::MAV_CMD_DO_SET_MODE => {
                            s.mode = c.param2 as u32;
                            apm::MavResult::MAV_RESULT_ACCEPTED
                        }
                        // Only CAN bus 1 exists; 0 stops forwarding.
                        MavCmd::MAV_CMD_CAN_FORWARD if c.param1 == 0.0 || c.param1 == 1.0 => {
                            forward_until.store(if c.param1 == 1.0 { now_ms() + 5000 } else { 0 }, Ordering::Relaxed);
                            apm::MavResult::MAV_RESULT_ACCEPTED
                        }
                        MavCmd::MAV_CMD_CAN_FORWARD => apm::MavResult::MAV_RESULT_FAILED,
                        _ => apm::MavResult::MAV_RESULT_UNSUPPORTED,
                    };
                    drop(s);
                    let ack = MavMessage::COMMAND_ACK(apm::COMMAND_ACK_DATA {
                        command: c.command,
                        result,
                        ..Default::default()
                    });
                    let _ = conn.send(&header(sysid), &ack);
                }
            }
        });
    }

    // Home: the former Meigs Field, Chicago (MCS's default location; ground ~181 m AMSL).
    let (home_lat, home_lon, home_alt) = (41.859430_f64, -87.608687_f64, 181.0_f32);
    let start = Instant::now();
    let mut tick: u64 = 0;
    loop {
        let t = start.elapsed().as_secs_f32();
        let (armed, mode, texts) = {
            let mut s = sim.lock().unwrap();
            (s.armed, s.mode, std::mem::take(&mut s.pending_text))
        };
        let flying = armed;
        // 250 m radius circle, ~60 s per lap, while armed.
        let ang = if flying { t * 2.0 * std::f32::consts::PI / 60.0 } else { 0.0 };
        let radius_m = if flying { 250.0 } else { 0.0 };
        let north = radius_m * ang.cos() - radius_m;
        let east = radius_m * ang.sin();
        let lat = home_lat + (north as f64) / 111_320.0;
        let lon = home_lon + (east as f64) / (111_320.0 * home_lat.to_radians().cos());
        let rel_alt = if flying { 100.0 + 5.0 * (t * 0.3).sin() } else { 0.0 };
        let heading = ((ang.to_degrees() + 90.0) % 360.0 + 360.0) % 360.0;
        let roll = if flying { -25.0f32 + 3.0 * (t * 1.7).sin() } else { 0.0 };
        let pitch = if flying { 3.0 + 2.0 * (t * 0.9).sin() } else { 0.0 };
        let speed = if flying { 26.0 } else { 0.0 };

        let h = header(sysid);
        let send = |m: MavMessage| {
            let _ = conn.send(&h, &m);
        };

        // 10 Hz: attitude + HUD
        send(MavMessage::ATTITUDE(apm::ATTITUDE_DATA {
            time_boot_ms: (t * 1000.0) as u32,
            roll: roll.to_radians(),
            pitch: pitch.to_radians(),
            yaw: heading.to_radians(),
            ..Default::default()
        }));
        send(MavMessage::VFR_HUD(apm::VFR_HUD_DATA {
            airspeed: speed + 1.5 * (t * 0.5).sin(),
            groundspeed: speed,
            alt: home_alt + rel_alt,
            climb: if flying { 1.5 * (t * 0.3).cos() } else { 0.0 },
            heading: heading as i16,
            throttle: if flying { 55 } else { 0 },
        }));

        // Three IMUs shaken by the flight, in mG and mrad/s. The third's X gyro drifts 1 °/s a minute.
        let shake = |k: f32| if flying { 30.0 * (t * 37.0 * k).sin() } else { 2.0 * (t * 11.0 * k).sin() };
        let drift = 0.29 * t;
        send(MavMessage::RAW_IMU(apm::RAW_IMU_DATA {
            xacc: shake(1.0) as i16,
            yacc: shake(1.3) as i16,
            zacc: -1000 + shake(1.7) as i16,
            xgyro: shake(0.7) as i16,
            ygyro: shake(0.9) as i16,
            zgyro: shake(1.1) as i16,
            ..Default::default()
        }));
        send(MavMessage::SCALED_IMU2(apm::SCALED_IMU2_DATA {
            xacc: 5 + shake(1.1) as i16,
            yacc: shake(1.2) as i16,
            zacc: -995 + shake(1.6) as i16,
            xgyro: 2 + shake(0.8) as i16,
            ygyro: shake(1.0) as i16,
            zgyro: shake(1.2) as i16,
            ..Default::default()
        }));
        send(MavMessage::SCALED_IMU3(apm::SCALED_IMU3_DATA {
            xacc: shake(1.2) as i16,
            yacc: 8 + shake(1.4) as i16,
            zacc: -1004 + shake(1.5) as i16,
            xgyro: (drift + shake(0.75)) as i16,
            ygyro: shake(0.95) as i16,
            zgyro: shake(1.15) as i16,
            ..Default::default()
        }));

        if tick % 2 == 0 {
            send(MavMessage::GLOBAL_POSITION_INT(apm::GLOBAL_POSITION_INT_DATA {
                time_boot_ms: (t * 1000.0) as u32,
                lat: (lat * 1e7) as i32,
                lon: (lon * 1e7) as i32,
                alt: ((home_alt + rel_alt) * 1000.0) as i32,
                relative_alt: (rel_alt * 1000.0) as i32,
                hdg: (heading * 100.0) as u16,
                ..Default::default()
            }));
            send(MavMessage::NAV_CONTROLLER_OUTPUT(apm::NAV_CONTROLLER_OUTPUT_DATA {
                nav_roll: if flying { -25.0 } else { 0.0 },
                nav_pitch: if flying { 3.0 + 2.0 * (t * 0.9 + 0.4).sin() } else { 0.0 },
                nav_bearing: heading as i16,
                target_bearing: heading as i16,
                wp_dist: if flying { 180 } else { 0 },
                ..Default::default()
            }));
        }

        if tick % 10 == 0 {
            let copter = sim.lock().unwrap().copter;
            let mut base = MavModeFlag::MAV_MODE_FLAG_CUSTOM_MODE_ENABLED;
            if armed {
                base |= MavModeFlag::MAV_MODE_FLAG_SAFETY_ARMED;
            }
            send(MavMessage::HEARTBEAT(apm::HEARTBEAT_DATA {
                custom_mode: mode,
                mavtype: if copter {
                    apm::MavType::MAV_TYPE_QUADROTOR
                } else {
                    apm::MavType::MAV_TYPE_FIXED_WING
                },
                autopilot: apm::MavAutopilot::MAV_AUTOPILOT_ARDUPILOTMEGA,
                base_mode: base,
                system_status: if armed {
                    apm::MavState::MAV_STATE_ACTIVE
                } else {
                    apm::MavState::MAV_STATE_STANDBY
                },
                mavlink_version: 3,
            }));
            let used = (t / 600.0).min(0.6);
            send(MavMessage::SYS_STATUS(apm::SYS_STATUS_DATA {
                voltage_battery: ((16.8 - 3.0 * used) * 1000.0) as u16,
                current_battery: if armed { 1850 } else { 40 },
                battery_remaining: (100.0 * (1.0 - used)) as i8,
                ..Default::default()
            }));
            send(MavMessage::GPS_RAW_INT(apm::GPS_RAW_INT_DATA {
                lat: (lat * 1e7) as i32,
                lon: (lon * 1e7) as i32,
                alt: ((home_alt + rel_alt) * 1000.0) as i32,
                eph: 80,
                epv: 120,
                fix_type: apm::GpsFixType::GPS_FIX_TYPE_3D_FIX,
                satellites_visible: 17,
                ..Default::default()
            }));
            send(MavMessage::HOME_POSITION(apm::HOME_POSITION_DATA {
                latitude: (home_lat * 1e7) as i32,
                longitude: (home_lon * 1e7) as i32,
                altitude: (home_alt * 1000.0) as i32,
                ..Default::default()
            }));
            // ADS-B traffic around home, from the vehicle's receiver (its own component).
            let _ = conn.send(
                &adsb_header(sysid),
                &MavMessage::HEARTBEAT(apm::HEARTBEAT_DATA {
                    mavtype: apm::MavType::MAV_TYPE_ADSB,
                    autopilot: apm::MavAutopilot::MAV_AUTOPILOT_INVALID,
                    system_status: apm::MavState::MAV_STATE_ACTIVE,
                    mavlink_version: 3,
                    ..Default::default()
                }),
            );
            for a in traffic(t, home_lat, home_lon, home_alt) {
                let _ = conn.send(&adsb_header(sysid), &MavMessage::ADSB_VEHICLE(a));
            }
        }
        // Every tick: the texts were taken from the queue on this one.
        for (severity, text) in texts {
            send(MavMessage::STATUSTEXT(apm::STATUSTEXT_DATA {
                severity,
                text: text.as_str().into(),
                ..Default::default()
            }));
        }

        tick += 1;
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// A few made-up aircraft near home (ADSB_VEHICLE, flagged simulated): an airliner crossing high,
/// a light aircraft and a helicopter circling, a glider, a drone and one squawking 7700.
fn traffic(t: f32, home_lat: f64, home_lon: f64, home_alt: f32) -> Vec<apm::ADSB_VEHICLE_DATA> {
    use apm::{AdsbAltitudeType, AdsbEmitterType as E, AdsbFlags};
    // (ICAO, callsign, type, start north / east m, heading °, speed m/s, circle radius m (0 = straight), alt AMSL m, climb m/s, squawk)
    let fleet: [(u32, &str, E, f32, f32, f32, f32, f32, f32, f32, u16); 6] = [
        (
            0xA46D4E,
            "UAL1523",
            E::ADSB_EMITTER_TYPE_LARGE,
            -9000.0,
            -6000.0,
            40.0,
            210.0,
            0.0,
            3200.0,
            0.0,
            4521,
        ),
        (
            0xA1B2C3,
            "N172SP",
            E::ADSB_EMITTER_TYPE_LIGHT,
            1500.0,
            800.0,
            0.0,
            50.0,
            1200.0,
            600.0,
            0.0,
            1200,
        ),
        (
            0xACDC01,
            "CHI3",
            E::ADSB_EMITTER_TYPE_ROTOCRAFT,
            -1200.0,
            -900.0,
            0.0,
            35.0,
            500.0,
            350.0,
            0.0,
            1200,
        ),
        (
            0xA0F1E2,
            "N88GL",
            E::ADSB_EMITTER_TYPE_GLIDER,
            3000.0,
            -2500.0,
            0.0,
            25.0,
            300.0,
            1400.0,
            1.2,
            1200,
        ),
        (0xADF00D, "", E::ADSB_EMITTER_TYPE_UAV, 600.0, -400.0, 0.0, 15.0, 150.0, 250.0, 0.0, 0),
        (
            0xA77000,
            "N700EM",
            E::ADSB_EMITTER_TYPE_SMALL,
            -4000.0,
            5000.0,
            315.0,
            70.0,
            0.0,
            1800.0,
            -4.0,
            7700,
        ),
    ];
    let m_per_deg_lon = 111_320.0 * home_lat.to_radians().cos();
    fleet
        .iter()
        .map(|&(icao, callsign, kind, n0, e0, hdg0, speed, radius, alt, climb, squawk)| {
            let (north, east, heading) = if radius > 0.0 {
                // Clockwise circle around the start point.
                let ang = t * speed / radius;
                (n0 + radius * ang.cos(), e0 + radius * ang.sin(), (ang.to_degrees() + 90.0).rem_euclid(360.0))
            } else {
                // Straight line, starting over after 10 minutes.
                let d = speed * (t % 600.0);
                (n0 + d * hdg0.to_radians().cos(), e0 + d * hdg0.to_radians().sin(), hdg0)
            };
            let alt = alt + home_alt + climb * (t % 120.0);
            let mut flags = AdsbFlags::ADSB_FLAGS_VALID_COORDS
                | AdsbFlags::ADSB_FLAGS_VALID_ALTITUDE
                | AdsbFlags::ADSB_FLAGS_VALID_HEADING
                | AdsbFlags::ADSB_FLAGS_VALID_VELOCITY
                | AdsbFlags::ADSB_FLAGS_VERTICAL_VELOCITY_VALID
                | AdsbFlags::ADSB_FLAGS_SIMULATED;
            if !callsign.is_empty() {
                flags |= AdsbFlags::ADSB_FLAGS_VALID_CALLSIGN;
            }
            if squawk != 0 {
                flags |= AdsbFlags::ADSB_FLAGS_VALID_SQUAWK;
            }
            apm::ADSB_VEHICLE_DATA {
                ICAO_address: icao,
                lat: ((home_lat + north as f64 / 111_320.0) * 1e7) as i32,
                lon: ((home_lon + east as f64 / m_per_deg_lon) * 1e7) as i32,
                altitude: (alt * 1000.0) as i32,
                heading: (heading * 100.0) as u16,
                hor_velocity: (speed * 100.0) as u16,
                ver_velocity: (climb * 100.0) as i16,
                flags,
                squawk,
                altitude_type: AdsbAltitudeType::ADSB_ALTITUDE_TYPE_GEOMETRIC,
                callsign: callsign.into(),
                emitter_type: kind,
                tslc: 0,
            }
        })
        .collect()
}

fn header(sysid: u32) -> MavHeader {
    MavHeader {
        system_id: sysid,
        component_id: 1,
        sequence: 0,
    }
}

/// The fake ADS-B receiver: a component of its own (MAV_COMP_ID_ADSB) on the vehicle's system,
/// with a heartbeat and a few parameters (the connection bar's vehicle list, VEHICLE).
const ADSB_COMPID: u8 = 156;

fn adsb_header(sysid: u32) -> MavHeader {
    MavHeader {
        system_id: sysid,
        component_id: ADSB_COMPID,
        sequence: 0,
    }
}

/// The receiver's answer to a parameter request: PARAM_VALUE for `index`.
fn adsb_param(params: &[(&str, f32)], index: usize) -> MavMessage {
    let (name, value) = params[index];
    MavMessage::PARAM_VALUE(apm::PARAM_VALUE_DATA {
        param_value: value,
        param_count: params.len() as u16,
        param_index: index as u16,
        param_id: name.into(),
        param_type: apm::MavParamType::MAV_PARAM_TYPE_INT32,
    })
}

/// The logs its log messages list: three of filler, then the file MCS_SIM_LOG names.
fn onboard_logs() -> mcs_vehicle::log_fake::FakeLogs {
    use mcs_vehicle::log_fake::FakeLog;
    let filler = |kb: u32| (0..kb * 1024).map(|b| (b * 31) as u8).collect::<Vec<u8>>();
    let mut logs: Vec<FakeLog> = [(412, 0), (18_300, 1_796_550_000), (96, 1_796_560_000)]
        .map(|(kb, time_utc)| FakeLog { data: filler(kb), time_utc })
        .into();
    if let Some(data) = std::env::var_os("MCS_SIM_LOG").and_then(|p| std::fs::read(p).ok()) {
        logs.push(FakeLog { data, time_utc: 1_796_738_602 });
    }
    mcs_vehicle::log_fake::FakeLogs::new(logs)
}

/// What the autopilot's MAVLink FTP serves: a few flight logs, a Lua script, @SYS reports.
fn sd_card() -> mcs_vehicle::ftp_fake::FakeFtp {
    let mut fs = mcs_vehicle::ftp_fake::FakeFtp::default();
    for (i, kb) in [(1, 412), (2, 1830), (3, 96)] {
        let data: Vec<u8> = (0..kb * 1024u32).map(|b| (b * 31 + i) as u8).collect();
        fs.put(&format!("/APM/LOGS/{i:08}.BIN"), data);
    }
    fs.put(
        "/APM/LOGS/LASTLOG.TXT",
        b"3
"
        .to_vec(),
    );
    fs.put(
        "/APM/scripts/hello.lua",
        b"-- MCS sim vehicle
function update()
  gcs:send_text(6, \"hello from Lua\")
  return update, 10000
end
return update()
"
        .to_vec(),
    );
    fs.dirs.insert("/APM/terrain".into());
    fs.put(
        "@SYS/uarts.txt",
        b"UARTV1
SERIAL0 OTG1  TX=  12034 RX=    880 TXBD= 115200 RXBD= 115200
SERIAL1 UART7 TX=   9921 RX=    112 TXBD=  57600 RXBD=  57600
"
        .to_vec(),
    );
    fs.put(
        "@SYS/tasks.txt",
        b"TasksV1
"
        .to_vec(),
    );
    fs
}

/// Parameter requests to the receiver (PARAM_REQUEST_LIST / _READ, PARAM_SET).
fn answer_adsb_params(conn: &impl MavConnection<MavMessage>, sysid: u32, params: &Mutex<Vec<(&'static str, f32)>>, msg: &MavMessage) {
    let h = adsb_header(sysid);
    let mut params = params.lock().unwrap();
    match msg {
        MavMessage::PARAM_REQUEST_LIST(r) if r.target_system as u32 == sysid && r.target_component == ADSB_COMPID => {
            for i in 0..params.len() {
                let _ = conn.send(&h, &adsb_param(&params, i));
            }
        }
        MavMessage::PARAM_REQUEST_READ(r) if r.target_system as u32 == sysid && r.target_component == ADSB_COMPID => {
            let name = r.param_id.to_str().unwrap_or("").trim_end_matches('\0').to_string();
            let i = if r.param_index >= 0 {
                Some(r.param_index as usize)
            } else {
                params.iter().position(|(n, _)| *n == name)
            };
            if let Some(i) = i.filter(|&i| i < params.len()) {
                let _ = conn.send(&h, &adsb_param(&params, i));
            }
        }
        MavMessage::PARAM_SET(p) if p.target_system as u32 == sysid && p.target_component == ADSB_COMPID => {
            let name = p.param_id.to_str().unwrap_or("").trim_end_matches('\0').to_string();
            if let Some(i) = params.iter().position(|(n, _)| *n == name) {
                params[i].1 = p.param_value;
                let _ = conn.send(&h, &adsb_param(&params, i));
            }
        }
        _ => {}
    }
}
