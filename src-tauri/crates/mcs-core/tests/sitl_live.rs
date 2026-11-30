//! Live test against real ArduPilot SITL (downloads it on first run, needs internet).
//! Ignored by default:  cargo test -p mcs-core --test sitl_live -- --ignored --nocapture

use std::time::{Duration, Instant};

use mcs_core::hub::Hub;
use mcs_core::link::LinkConfig;
use mcs_core::mission::{self, Mission, MissionItem};
use mcs_core::modes::Firmware;
use mcs_core::sitl::{SITL_TCP_PORT, Sitl, SitlChannel, SitlOptions, SitlVehicle};
use mcs_core::srtm::Srtm;

fn item(command: u16, frame: u8, p: [f64; 4], x: f64, y: f64, z: f64) -> MissionItem {
    MissionItem { command, frame, param1: p[0], param2: p[1], param3: p[2], param4: p[3], x, y, z, autocontinue: true }
}

#[test]
#[ignore]
fn real_arduplane_mission_round_trip() {
    let sitl = Sitl::new(Sitl::default_root());
    let srtm = Srtm::new(std::env::temp_dir().join("mcs-no-srtm"));
    let opts = SitlOptions {
        vehicle: SitlVehicle::Plane,
        channel: SitlChannel::Stable,
        home_lat: -35.363261,
        home_lon: 149.165230,
        home_alt: Some(584.0),
        heading: 0.0,
        speedup: 1,
        wipe: true,
        update: false,
    };
    sitl.start(&opts, &srtm, &|e| println!("sitl: {e:?}")).expect("start sitl");

    let hub = Hub::new(|e| {
        if let mcs_core::hub::HubEvent::StatusText(s) = e {
            println!("vehicle: {}", s.text);
        }
    });
    let cfg = LinkConfig::TcpOut { host: "127.0.0.1".into(), port: SITL_TCP_PORT };
    let deadline = Instant::now() + Duration::from_secs(60);
    while hub.connect(cfg.clone()).is_err() {
        assert!(sitl.is_running(), "SITL exited:\n{}", sitl.log_tail(opts.vehicle, 20));
        assert!(Instant::now() < deadline, "SITL never listened on 5760");
        std::thread::sleep(Duration::from_millis(500));
    }
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        if let Ok((_, fw)) = hub.vehicle_target(1) {
            assert_eq!(fw, Firmware::ArduPlane);
            break;
        }
        assert!(Instant::now() < deadline, "no heartbeat from SITL");
        std::thread::sleep(Duration::from_millis(200));
    }
    println!("connected to ArduPlane SITL; waiting for it to finish booting (GPS fix)");
    let deadline = Instant::now() + Duration::from_secs(90);
    while !hub.snapshot().vehicles.iter().any(|v| v.sysid == 1 && v.gps_fix >= 3) {
        assert!(Instant::now() < deadline, "SITL never got a GPS fix");
        std::thread::sleep(Duration::from_millis(500));
    }
    println!("SITL booted");

    let mission = Mission {
        home: Some(MissionItem::home(-35.363261, 149.165230, 584.0)),
        items: vec![
            item(22, 3, [15.0, 0.0, 0.0, 0.0], 0.0, 0.0, 60.0),            // TAKEOFF pitch 15
            item(16, 3, [0.0, 0.0, 0.0, 0.0], -35.359, 149.164, 100.0),    // WAYPOINT
            item(16, 3, [0.0, 0.0, 0.0, 0.0], -35.361, 149.170, 120.0),    // WAYPOINT
            item(18, 3, [2.0, 0.0, 80.0, 1.0], -35.365, 149.168, 110.0),   // LOITER_TURNS 2 turns r80
            item(177, 3, [2.0, 3.0, 0.0, 0.0], 0.0, 0.0, 0.0),             // DO_JUMP to 2, 3 times
            item(178, 3, [0.0, 22.0, -1.0, 0.0], 0.0, 0.0, 0.0),           // DO_CHANGE_SPEED 22 m/s
            item(20, 3, [0.0; 4], 0.0, 0.0, 0.0),                          // RTL
        ],
    };
    mission::upload(&hub, 1, &mission, &|d, t| println!("upload {d}/{t}")).expect("upload");
    let back = mission::download(&hub, 1, &|d, t| println!("download {d}/{t}")).expect("download");

    // The vehicle replaces item 0 with its real home, so compare the mission items only.
    assert_eq!(back.items.len(), mission.items.len());
    for (i, (a, b)) in mission.items.iter().zip(&back.items).enumerate() {
        assert_eq!(a.command, b.command, "item {} command", i + 1);
        for (pa, pb, n) in [(a.param1, b.param1, 1), (a.param2, b.param2, 2), (a.param3, b.param3, 3), (a.param4, b.param4, 4)] {
            assert!((pa - pb).abs() < 1e-4, "item {} P{n}: sent {pa}, vehicle has {pb}", i + 1);
        }
        assert!((a.x - b.x).abs() < 1e-7 && (a.y - b.y).abs() < 1e-7, "item {} position", i + 1);
        assert!((a.z - b.z).abs() < 1e-3, "item {} alt", i + 1);
    }
    println!("ArduPlane returned the mission unchanged ({} items)", back.items.len());

    hub.disconnect();
    sitl.stop();
}
