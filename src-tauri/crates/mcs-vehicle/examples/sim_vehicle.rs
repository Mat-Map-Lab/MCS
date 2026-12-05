//! A tiny fake vehicle for developing MCS without hardware or SITL.
//!
//! It flies a circle, answers arm/disarm and mode changes, and sends status text.
//!
//!   cargo run -p mcs-vehicle --example sim_vehicle                 (ArduPlane, to 127.0.0.1:14550)
//!   cargo run -p mcs-vehicle --example sim_vehicle -- copter 2      (ArduCopter, system id 2)
//!
//! Set MCS_SIM_ARMED=1 to start armed and flying. In MCS connect with "UDP" port 14550. For real flight-dynamics testing use ArduPilot SITL.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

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
        pending_text: vec![(apm::MavSeverity::MAV_SEVERITY_INFO, "MCS sim vehicle ready".into())],
    }));
    println!(
        "sim {} sysid {sysid} sending to {target}",
        if copter { "ArduCopter" } else { "ArduPlane" }
    );

    // Command handler thread.
    {
        let conn = conn.clone();
        let sim = sim.clone();
        std::thread::spawn(move || {
            loop {
                let Ok((_h, msg)) = conn.recv() else {
                    // udpout has no peer until we send; avoid a hot loop.
                    std::thread::sleep(Duration::from_millis(20));
                    continue;
                };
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
            for (severity, text) in texts {
                send(MavMessage::STATUSTEXT(apm::STATUSTEXT_DATA {
                    severity,
                    text: text.as_str().into(),
                    ..Default::default()
                }));
            }
        }

        tick += 1;
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn header(sysid: u32) -> MavHeader {
    MavHeader { system_id: sysid, component_id: 1, sequence: 0 }
}
