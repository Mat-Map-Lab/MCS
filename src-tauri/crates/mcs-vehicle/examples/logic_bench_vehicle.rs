//! Benchmark vehicle for logic functions: measures how long a GCS takes from the moment a
//! telemetry value crosses a threshold to the moment the command a logic function sends for it
//! arrives at the vehicle.
//!
//!   cargo run --release -p mcs-vehicle --example logic_bench_vehicle -- <gcs port> <trials> [rate Hz] [label]
//!
//! Fake ArduPlane (sysid 1) sending HEARTBEAT 1 Hz and SYS_STATUS at `rate` (default 10 Hz, a
//! typical ArduPilot stream rate) to 127.0.0.1:<gcs port>. Battery left idles at 99 %. Trial k sets
//! it to b = (k % RULES) + 1 and waits for COMMAND_LONG DO_SET_SERVO with param1 = b (the GCS has
//! RULES functions "battery left between b-0.5 and b+0.5 -> set servo b to 1500"). Then back to
//! 99 % and a random 500-750 ms pause, so trials don't lock to the GCS's timers and no rule is
//! reused within its 30 s repeat guard. Prints every latency and a summary line.

use std::sync::atomic::{AtomicI8, Ordering};
use std::sync::mpsc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use mcs_vehicle::mavlink::dialects::ardupilotmega::{self as apm, MavCmd, MavMessage, MavModeFlag};
use mcs_vehicle::mavlink::{Connectable, MavConnection, MavHeader, UdpConfig, UdpMode};

pub const RULES: u32 = 60;
const IDLE: i8 = 99;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let port: u16 = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(14561);
    let trials: u32 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(100);
    let rate: f64 = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(10.0);
    let label = args.get(4).cloned().unwrap_or_else(|| "run".into());

    let sock = std::net::UdpSocket::bind("127.0.0.1:0").expect("bind");
    sock.connect(("127.0.0.1", port)).expect("connect");
    sock.set_read_timeout(Some(Duration::from_millis(20))).unwrap();
    let mut conn = UdpConfig::from_socket(sock, UdpMode::Udpout).and_then(|c| c.connect::<MavMessage>()).expect("udp");
    conn.set_allow_recv_any_version(true);
    let conn = Arc::new(conn);
    let battery = Arc::new(AtomicI8::new(IDLE));
    let mut seq = 0u8;
    let header = move |seq: &mut u8| {
        *seq = seq.wrapping_add(1);
        MavHeader { system_id: 1, component_id: 1, sequence: *seq }
    };

    // Servo commands as they arrive: (servo number, arrival time).
    let (tx, rx) = mpsc::channel::<(u32, Instant)>();
    {
        let conn = conn.clone();
        std::thread::spawn(move || {
            let mut seq = 100u8;
            loop {
                let Ok((_, msg)) = conn.recv() else { continue };
                if let MavMessage::COMMAND_LONG(c) = msg {
                    let now = Instant::now();
                    if c.command == MavCmd::MAV_CMD_DO_SET_SERVO {
                        let _ = tx.send((c.param1.round() as u32, now));
                    }
                    let ack = MavMessage::COMMAND_ACK(apm::COMMAND_ACK_DATA {
                        command: c.command,
                        result: apm::MavResult::MAV_RESULT_ACCEPTED,
                        ..Default::default()
                    });
                    seq = seq.wrapping_add(1);
                    let _ = conn.send(&MavHeader { system_id: 1, component_id: 1, sequence: seq }, &ack);
                }
            }
        });
    }

    let sys_status = |b: i8| {
        MavMessage::SYS_STATUS(apm::SYS_STATUS_DATA {
            voltage_battery: 12_600,
            current_battery: 150,
            battery_remaining: b,
            ..Default::default()
        })
    };
    let heartbeat = MavMessage::HEARTBEAT(apm::HEARTBEAT_DATA {
        custom_mode: 10,
        mavtype: apm::MavType::MAV_TYPE_FIXED_WING,
        autopilot: apm::MavAutopilot::MAV_AUTOPILOT_ARDUPILOTMEGA,
        base_mode: MavModeFlag::MAV_MODE_FLAG_CUSTOM_MODE_ENABLED,
        system_status: apm::MavState::MAV_STATE_ACTIVE,
        mavlink_version: 3,
    });

    // Telemetry stream thread.
    {
        let conn = conn.clone();
        let battery = battery.clone();
        let mut seq = 0u8;
        std::thread::spawn(move || {
            let period = Duration::from_secs_f64(1.0 / rate);
            let mut last_hb = Instant::now() - Duration::from_secs(2);
            loop {
                if last_hb.elapsed() >= Duration::from_secs(1) {
                    let _ = conn.send(&header(&mut seq), &heartbeat);
                    last_hb = Instant::now();
                }
                let _ = conn.send(&header(&mut seq), &sys_status(battery.load(Ordering::Relaxed)));
                std::thread::sleep(period);
            }
        });
    }

    // Let the GCS find us and settle.
    eprintln!("[{label}] streaming to 127.0.0.1:{port}; warming up 5 s");
    std::thread::sleep(Duration::from_secs(5));
    while rx.try_recv().is_ok() {}

    let mut rng = 0x2545F4914F6CDD1Du64;
    let mut rand = move || {
        rng ^= rng << 13;
        rng ^= rng >> 7;
        rng ^= rng << 17;
        rng
    };
    let mut lat: Vec<f64> = Vec::new();
    let mut misses = 0u32;
    let start = Instant::now();
    for k in 0..trials {
        let b = (k % RULES + 1) as i8;
        battery.store(b, Ordering::Relaxed);
        // Send the crossing at once (as if this sample just arrived), timestamp it.
        let t0 = Instant::now();
        let _ = conn.send(&header(&mut seq), &sys_status(b));
        let deadline = t0 + Duration::from_secs(5);
        let mut got = None;
        while let Some(left) = deadline.checked_duration_since(Instant::now()) {
            match rx.recv_timeout(left) {
                Ok((servo, at)) if servo == b as u32 => {
                    got = Some(at.duration_since(t0));
                    break;
                }
                Ok(_) => {} // a late answer to an earlier trial
                Err(_) => break,
            }
        }
        match got {
            Some(d) => {
                let ms = d.as_secs_f64() * 1000.0;
                println!("{label},{k},{:.1},{ms:.2}", start.elapsed().as_secs_f64());
                lat.push(ms);
            }
            None => {
                println!("{label},{k},{:.1},MISS", start.elapsed().as_secs_f64());
                misses += 1;
            }
        }
        battery.store(IDLE, Ordering::Relaxed);
        let _ = conn.send(&header(&mut seq), &sys_status(IDLE));
        std::thread::sleep(Duration::from_millis(500 + rand() % 250));
    }

    lat.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let pct = |p: f64| if lat.is_empty() { f64::NAN } else { lat[((lat.len() - 1) as f64 * p).round() as usize] };
    let mean = lat.iter().sum::<f64>() / lat.len().max(1) as f64;
    println!(
        "SUMMARY [{label}] n={} miss={misses} min={:.1} median={:.1} mean={mean:.1} p95={:.1} p99={:.1} max={:.1} ms",
        lat.len(),
        pct(0.0),
        pct(0.5),
        pct(0.95),
        pct(0.99),
        pct(1.0)
    );
}
