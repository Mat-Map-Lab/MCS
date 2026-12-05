//! Prototype of a Rust-side logic engine, for benchmarking against the UI engine (src/logic/engine.ts).
//! NOT the real engine: just enough to measure what moving evaluation next to the Hub would give.
//!
//!   cargo run --release -p mcs-vehicle --example logic_bench_rust -- <port> [poll|event] [rules]
//!
//! Listens on 127.0.0.1:<port> with a real Hub. Holds the same functions the benchmark installs in
//! the UI (logic_bench_vehicle.rs): rule b = "battery left between b-0.5 and b+0.5 -> DO_SET_SERVO b
//! 1500", with the same once-per-activation and 30 s repeat guard. Two designs:
//!   event: a logic thread woken by every telemetry message the Hub receives (after the Hub has
//!          applied it), evaluates all rules on that vehicle state.
//!   poll:  a logic thread evaluating every 100 ms (like the UI's timers, but not throttled).

use std::collections::HashMap;
use std::time::{Duration, Instant};

use mcs_vehicle::hub::Hub;
use mcs_vehicle::link::LinkConfig;
use mcs_vehicle::mavlink::dialects::ardupilotmega::{MavCmd, MavMessage};

struct Rule {
    lo: f32,
    hi: f32,
    servo: f32,
    active: bool,
    last_run: Option<Instant>,
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let port: u16 = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(14562);
    let event = args.get(2).is_none_or(|s| s == "event");
    let n: u32 = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(60);

    let hub = Hub::new(|_| {});
    hub.connect(LinkConfig::UdpIn { port, local_only: true }).expect("listen");
    let mut rules: Vec<Rule> = (1..=n)
        .map(|b| Rule { lo: b as f32 - 0.5, hi: b as f32 + 0.5, servo: b as f32, active: false, last_run: None })
        .collect();
    eprintln!("rust logic prototype ({}) on 127.0.0.1:{port}, {n} rules", if event { "event" } else { "poll 100 ms" });

    let sub = hub.subscribe(|_, m| !matches!(m, MavMessage::COMMAND_ACK(_)));
    let mut seen_version = 0u64;
    let mut eval_ns: Vec<u128> = Vec::new();
    let mut last_report = Instant::now();
    loop {
        if event {
            if sub.recv_timeout(Duration::from_millis(250)).is_none() {
                continue;
            }
            // The subscription fires just before the Hub applies the message: wait for it.
            let spin = Instant::now();
            while hub.snapshot().version == seen_version && spin.elapsed() < Duration::from_millis(2) {
                std::thread::yield_now();
            }
        } else {
            std::thread::sleep(Duration::from_millis(100));
            while sub.recv_timeout(Duration::ZERO).is_some() {}
        }
        let t = Instant::now();
        let snap = hub.snapshot();
        seen_version = snap.version;
        let Some(v) = snap.vehicles.iter().find(|v| v.connected) else { continue };
        let batt = v.battery_remaining as f32;
        let mut sends: HashMap<u8, Vec<f32>> = HashMap::new();
        for r in rules.iter_mut() {
            let now_active = batt >= r.lo && batt <= r.hi;
            if now_active && !r.active && r.last_run.is_none_or(|t| t.elapsed() >= Duration::from_secs(30)) {
                r.last_run = Some(Instant::now());
                sends.entry(v.sysid).or_default().push(r.servo);
            }
            r.active = now_active;
        }
        eval_ns.push(t.elapsed().as_nanos());
        for (sysid, servos) in sends {
            for s in servos {
                let _ = hub.command_long(sysid, MavCmd::MAV_CMD_DO_SET_SERVO, [s, 1500.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
            }
        }
        if last_report.elapsed() > Duration::from_secs(30) && !eval_ns.is_empty() {
            eval_ns.sort();
            eprintln!(
                "eval (snapshot + {n} rules): median {:.1} us, max {:.1} us over {} passes",
                eval_ns[eval_ns.len() / 2] as f64 / 1e3,
                *eval_ns.last().unwrap() as f64 / 1e3,
                eval_ns.len()
            );
            eval_ns.clear();
            last_report = Instant::now();
        }
    }
}
