//! Write a made-up flight log, for trying REVIEW without one of a real vehicle:
//! `cargo run --example fake_log -- out.bin minutes hz`; an out.tlog or out.ulg is a plane circling
//! at Meigs Field.

use mcs_ulog::synth::{Value as V, Writer};
use mcs_vehicle::mavlink::MavHeader;
use mcs_vehicle::mavlink::dialects::ardupilotmega::{self as apm, MavMessage, MavSeverity};
use mcs_vehicle::tlog::encode;

/// Where the plane is after `t` seconds: latitude, longitude, height above home, heading (rad).
fn circle(t: f64) -> (f64, f64, f64, f64) {
    let (turn, r) = (t * 0.06, 0.004);
    (
        41.8594 + r * turn.sin(),
        -87.6085 + r / 0.745 * turn.cos(),
        100.0 + 30.0 * (t * 0.05).sin(),
        (-turn).rem_euclid(std::f64::consts::TAU),
    )
}

fn tlog(seconds: f64, hz: f64) -> Vec<u8> {
    let mut out = Vec::new();
    let mut put = |t: f64, msg: MavMessage| {
        let header = MavHeader {
            system_id: 1,
            component_id: 1,
            sequence: 0,
        };
        out.extend(encode(1_760_000_000_000_000 + (t * 1e6) as u64, &header, &msg));
    };
    for i in 0..(seconds * hz) as u32 {
        let t = f64::from(i) / hz;
        let (lat, lon, up, heading) = circle(t);
        if i % hz as u32 == 0 {
            put(
                t,
                MavMessage::HEARTBEAT(apm::HEARTBEAT_DATA {
                    mavtype: apm::MavType::MAV_TYPE_FIXED_WING,
                    autopilot: apm::MavAutopilot::MAV_AUTOPILOT_ARDUPILOTMEGA,
                    base_mode: apm::MavModeFlag::MAV_MODE_FLAG_SAFETY_ARMED | apm::MavModeFlag::MAV_MODE_FLAG_CUSTOM_MODE_ENABLED,
                    custom_mode: if t < seconds / 2.0 { 10 } else { 12 },
                    mavlink_version: 3,
                    ..Default::default()
                }),
            );
        }
        if i % (hz * 20.0) as u32 == 0 {
            put(
                t,
                MavMessage::STATUSTEXT(apm::STATUSTEXT_DATA {
                    severity: if i == 0 {
                        MavSeverity::MAV_SEVERITY_INFO
                    } else {
                        MavSeverity::MAV_SEVERITY_WARNING
                    },
                    text: format!("Made-up message at {t:.0} s").as_str().into(),
                    ..Default::default()
                }),
            );
        }
        put(
            t,
            MavMessage::GLOBAL_POSITION_INT(apm::GLOBAL_POSITION_INT_DATA {
                time_boot_ms: (t * 1e3) as u32,
                lat: (lat * 1e7) as i32,
                lon: (lon * 1e7) as i32,
                alt: ((up + 180.0) * 1e3) as i32,
                relative_alt: (up * 1e3) as i32,
                hdg: (heading.to_degrees() * 100.0) as u16,
                vx: (2670.0 * (t * 0.06).cos()) as i16,
                vy: (-2670.0 * (t * 0.06).sin()) as i16,
                vz: (-150.0 * (t * 0.05).cos()) as i16,
            }),
        );
        put(
            t,
            MavMessage::ATTITUDE(apm::ATTITUDE_DATA {
                time_boot_ms: (t * 1e3) as u32,
                roll: -0.35 + 0.05 * (t * 0.9).sin() as f32,
                pitch: 0.05 * (t * 0.4).cos() as f32,
                yaw: heading as f32,
                ..Default::default()
            }),
        );
    }
    out
}

fn ulog(seconds: f64, hz: f64) -> Vec<u8> {
    const START: u64 = 1_000_000;
    let mut w = Writer::new(START, 0, 0);
    w.info_text("sys_name", "PX4");
    w.param("MC_ROLL_P", V::F(6.5));
    w.param("COM_RC_LOSS_T", V::F(0.5));
    w.format("vehicle_global_position:uint64_t timestamp;double lat;double lon;float alt;");
    w.format("sensor_gps:uint64_t timestamp;int32_t lat;int32_t lon;int32_t alt;uint8_t fix_type;");
    w.format("battery_status:uint64_t timestamp;float voltage_v;float current_a;");
    let (position, gps, battery) = (
        w.subscribe("vehicle_global_position", 0),
        w.subscribe("sensor_gps", 0),
        w.subscribe("battery_status", 0),
    );
    for i in 0..(seconds * hz) as u32 {
        let t = f64::from(i) / hz;
        let (lat, lon, up, _) = circle(t);
        let at = START + (t * 1e6) as u64;
        w.data(position, &[V::U64(at), V::D(lat), V::D(lon), V::F(up as f32 + 180.0)]);
        w.data(battery, &[V::U64(at), V::F(16.8 - t as f32 * 0.01), V::F(12.0 + (t as f32).sin())]);
        if i % (hz / 5.0).max(1.0) as u32 == 0 {
            let degrees = |v: f64| V::I32((v * 1e7) as i32);
            w.data(
                gps,
                &[V::U64(at), degrees(lat), degrees(lon + 2e-5), V::I32(((up + 181.0) * 1e3) as i32), V::U8(3)],
            );
        }
        if i % (hz * 20.0) as u32 == 0 {
            w.text(4, at, &format!("Made-up message at {t:.0} s"));
        }
    }
    w.finish()
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let number = |i: usize| args.get(i).and_then(|s| s.parse::<f64>().ok());
    let (Some(path), Some(minutes), Some(hz)) = (args.first(), number(1), number(2).filter(|hz| *hz >= 1.0)) else {
        eprintln!("fake_log out.bin|out.tlog|out.ulg minutes hz");
        return;
    };
    let bytes = match path.rsplit('.').next() {
        Some("tlog") => tlog(minutes * 60.0, hz),
        Some("ulg") => ulog(minutes * 60.0, hz),
        _ => mcs::review::synth::log(minutes * 60.0, hz as u32),
    };
    match std::fs::write(path, &bytes) {
        Ok(()) => println!("{path}: {:.1} MB, {:.0} attitudes", bytes.len() as f64 / 1e6, minutes * 60.0 * hz),
        Err(e) => eprintln!("{path}: {e}"),
    }
}
