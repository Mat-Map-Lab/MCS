//! Dev tool: print what is stored ON the vehicle (mission, fence, rally) exactly as it reports it:
//! raw MAVLink values in the vehicle's units (metres, m/s), no MCS UI involved. Useful to check
//! what MCS uploaded from a second connection while MCS stays connected.
//!
//!   cargo run -p mcs-vehicle --example vehicle_lists [host:port]
//!
//! Default 127.0.0.1:5762 (ArduPilot SITL's second MAVLink port; MCS uses 5760).

use std::time::{Duration, Instant};

use mcs_vehicle::hub::Hub;
use mcs_vehicle::link::LinkConfig;
use mcs_vehicle::mission::{self, MissionItem, MissionKind};

fn main() {
    let target = std::env::args().nth(1).unwrap_or_else(|| "127.0.0.1:5762".into());
    let (host, port) = target.rsplit_once(':').expect("host:port");
    let cfg = LinkConfig::TcpOut { host: host.into(), port: port.parse().expect("port") };
    let hub = Hub::new(|_| {});
    hub.connect(cfg).expect("connect");
    let deadline = Instant::now() + Duration::from_secs(20);
    let sysid = loop {
        if let Some(v) = hub.snapshot().vehicles.first() {
            break v.sysid;
        }
        assert!(Instant::now() < deadline, "no heartbeat from {target}");
        std::thread::sleep(Duration::from_millis(200));
    };
    println!("vehicle sysid {sysid} at {target}");
    let row = |i: usize, it: &MissionItem| {
        println!(
            "  {i:>2} cmd {:>5} frame {:>2}  p1 {:>12.6} p2 {:>12.6} p3 {:>12.6} p4 {:>12.6}  x {:>12.7} y {:>12.7} z {:>12.6}",
            it.command, it.frame, it.param1, it.param2, it.param3, it.param4, it.x, it.y, it.z
        )
    };
    for kind in [MissionKind::Mission, MissionKind::Fence, MissionKind::Rally] {
        match mission::download(&hub, sysid, kind, &|_, _| {}) {
            Ok(m) => {
                println!("{kind:?}: {} items", m.items.len());
                if let Some(h) = &m.home {
                    print!("  home");
                    row(0, h);
                }
                for (i, it) in m.items.iter().enumerate() {
                    row(i + 1, it);
                }
            }
            Err(e) => println!("{kind:?}: download failed: {e}"),
        }
    }
    hub.disconnect();
}
