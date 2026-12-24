//! Live test against real ArduPilot SITL (downloads it on first run, needs internet).
//! Ignored by default:  cargo test -p mcs-vehicle --test sitl_live -- --ignored --nocapture

use std::time::{Duration, Instant};

use mcs_vehicle::hub::Hub;
use mcs_vehicle::link::LinkConfig;
use mcs_vehicle::mission::{self, Mission, MissionItem};
use mcs_vehicle::modes::Firmware;
use mcs_vehicle::sitl::{SITL_TCP_PORT, Sitl, SitlChannel, SitlOptions, SitlVehicle};

fn item(command: u16, frame: u8, p: [f64; 4], x: f64, y: f64, z: f64) -> MissionItem {
    MissionItem {
        command,
        frame,
        param1: p[0],
        param2: p[1],
        param3: p[2],
        param4: p[3],
        x,
        y,
        z,
        autocontinue: true,
    }
}

#[test]
#[ignore]
fn real_arduplane_mission_round_trip() {
    let sitl = Sitl::new(Sitl::default_root());
    let opts = SitlOptions {
        vehicle: SitlVehicle::Plane,
        frame: None,
        channel: SitlChannel::Stable,
        home_lat: -35.363261,
        home_lon: 149.165230,
        home_alt: Some(584.0),
        heading: 0.0,
        speedup: 1,
        wipe: true,
        update: false,
        custom_binary: None,
        params_file: None,
        extra_args: String::new(),
    };
    sitl.start(&opts, &|_, _| None, &|e| println!("sitl: {e:?}")).expect("start sitl");

    let hub = Hub::new(|e| {
        if let mcs_vehicle::hub::HubEvent::StatusText(s) = e {
            println!("vehicle: {}", s.text);
        }
    });
    let cfg = LinkConfig::TcpOut {
        host: "127.0.0.1".into(),
        port: SITL_TCP_PORT,
    };
    let deadline = Instant::now() + Duration::from_secs(60);
    while hub.connect(cfg.clone()).is_err() {
        assert!(sitl.is_running(), "SITL exited:\n{}", sitl.log_tail(&opts, 20));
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
            item(22, 3, [15.0, 0.0, 0.0, 0.0], 0.0, 0.0, 60.0),          // TAKEOFF pitch 15
            item(16, 3, [0.0, 0.0, 0.0, 0.0], -35.359, 149.164, 100.0),  // WAYPOINT
            item(16, 3, [0.0, 0.0, 0.0, 0.0], -35.361, 149.170, 120.0),  // WAYPOINT
            item(18, 3, [2.0, 0.0, 80.0, 1.0], -35.365, 149.168, 110.0), // LOITER_TURNS 2 turns r80
            item(177, 3, [2.0, 3.0, 0.0, 0.0], 0.0, 0.0, 0.0),           // DO_JUMP to 2, 3 times
            item(178, 3, [0.0, 22.0, -1.0, 0.0], 0.0, 0.0, 0.0),         // DO_CHANGE_SPEED 22 m/s
            item(20, 3, [0.0; 4], 0.0, 0.0, 0.0),                        // RTL
        ],
    };
    // Write, then Write Fast with more items than it sends ahead.
    let mut longer = mission.clone();
    longer
        .items
        .extend((0..60).map(|i| item(16, 3, [0.0; 4], -35.36 + i as f64 / 1e4, 149.16, 100.0)));
    for (mission, fast) in [(&mission, false), (&longer, true)] {
        let upload = if fast { mission::upload_fast } else { mission::upload };
        upload(&hub, 1, mission::MissionKind::Mission, mission, &|d, t| println!("upload {d}/{t}")).expect("upload");
        let back = mission::download(&hub, 1, mission::MissionKind::Mission, &|d, t| println!("download {d}/{t}")).expect("download");

        // The vehicle replaces item 0 with its real home, so compare the mission items only.
        assert_eq!(back.items.len(), mission.items.len());
        for (i, (a, b)) in mission.items.iter().zip(&back.items).enumerate() {
            assert_eq!(a.command, b.command, "item {} command", i + 1);
            for (pa, pb, n) in [
                (a.param1, b.param1, 1),
                (a.param2, b.param2, 2),
                (a.param3, b.param3, 3),
                (a.param4, b.param4, 4),
            ] {
                assert!((pa - pb).abs() < 1e-4, "item {} P{n}: sent {pa}, vehicle has {pb}", i + 1);
            }
            assert!((a.x - b.x).abs() < 1e-7 && (a.y - b.y).abs() < 1e-7, "item {} position", i + 1);
            assert!((a.z - b.z).abs() < 1e-3, "item {} alt", i + 1);
        }
        println!("ArduPlane returned the mission unchanged ({} items, fast: {fast})", back.items.len());
    }

    hub.disconnect();
    sitl.stop();
}

/// Starts ArduPlane SITL at a position and waits until it has booted (GPS fix).
fn start_plane(lat: f64, lon: f64, alt: f64) -> (Sitl, Hub) {
    let sitl = Sitl::new(Sitl::default_root());
    let opts = SitlOptions {
        vehicle: SitlVehicle::Plane,
        frame: None,
        channel: SitlChannel::Stable,
        home_lat: lat,
        home_lon: lon,
        home_alt: Some(alt),
        heading: 0.0,
        speedup: 1,
        wipe: true,
        update: false,
        custom_binary: None,
        params_file: None,
        extra_args: String::new(),
    };
    sitl.start(&opts, &|_, _| None, &|e| println!("sitl: {e:?}")).expect("start sitl");
    let hub = Hub::new(|e| {
        if let mcs_vehicle::hub::HubEvent::StatusText(s) = e {
            println!("vehicle: {}", s.text);
        }
    });
    let cfg = LinkConfig::TcpOut {
        host: "127.0.0.1".into(),
        port: SITL_TCP_PORT,
    };
    let deadline = Instant::now() + Duration::from_secs(60);
    while hub.connect(cfg.clone()).is_err() {
        assert!(sitl.is_running(), "SITL exited:\n{}", sitl.log_tail(&opts, 20));
        assert!(Instant::now() < deadline, "SITL never listened on 5760");
        std::thread::sleep(Duration::from_millis(500));
    }
    let deadline = Instant::now() + Duration::from_secs(90);
    while !hub.snapshot().vehicles.iter().any(|v| v.sysid == 1 && v.gps_fix >= 3) {
        assert!(Instant::now() < deadline, "SITL never got a GPS fix");
        std::thread::sleep(Duration::from_millis(500));
    }
    println!("SITL booted");
    (sitl, hub)
}

/// Fence (polygons, circle, return point) and rally points: ArduPlane must accept them and
/// give back the same thing. Uses the Meigs Field stadium polygon from samples/ when it
/// is there, else the same corners typed in.
#[test]
#[ignore]
fn real_arduplane_fence_and_rally_round_trip() {
    let kmz = concat!(env!("CARGO_MANIFEST_DIR"), "/../../samples/Meigs Field Geofence Polygon.kmz");
    let corners: Vec<[f64; 2]> = match std::fs::read(kmz).map_err(|e| e.to_string()).and_then(|b| mcs_vehicle::kml::parse_bytes(&b)) {
        Ok(shapes) => {
            println!("using {kmz}: {shapes:?}");
            match shapes.into_iter().find_map(|s| match s {
                mcs_vehicle::kml::Shape::Polygon { outer, .. } => Some(outer),
                _ => None,
            }) {
                Some(outer) => outer,
                None => panic!("no polygon in {kmz}"),
            }
        }
        Err(e) => {
            println!("{kmz}: {e}; using built-in corners");
            vec![
                [41.86175525, -87.60908778],
                [41.86253385, -87.60762835],
                [41.86334937, -87.60773862],
                [41.86303041, -87.60950979],
            ]
        }
    };
    let (sitl, hub) = start_plane(41.8594297, -87.6086867, 181.0);

    let n = corners.len() as f64;
    let mut items: Vec<MissionItem> = corners.iter().map(|c| item(5001, 0, [n, 0.0, 0.0, 0.0], c[0], c[1], 0.0)).collect();
    // A small exclusion triangle inside, an exclusion circle and the return point.
    items.extend([
        item(5002, 0, [3.0, 0.0, 0.0, 0.0], 41.8625, -87.6085, 0.0),
        item(5002, 0, [3.0, 0.0, 0.0, 0.0], 41.8627, -87.6082, 0.0),
        item(5002, 0, [3.0, 0.0, 0.0, 0.0], 41.8624, -87.6081, 0.0),
        item(5004, 0, [40.0, 0.0, 0.0, 0.0], 41.8620, -87.6090, 0.0),
        item(5000, 0, [0.0; 4], 41.8600, -87.6088, 0.0),
    ]);
    let fence = Mission { home: None, items };
    let rally = Mission {
        home: None,
        items: vec![
            item(5100, 3, [0.0; 4], 41.8580, -87.6080, 80.0),
            item(5100, 3, [0.0; 4], 41.8650, -87.6070, 100.0),
        ],
    };

    mission::upload(&hub, 1, mission::MissionKind::Fence, &fence, &|d, t| println!("fence upload {d}/{t}")).expect("fence upload");
    mission::upload(&hub, 1, mission::MissionKind::Rally, &rally, &|d, t| println!("rally upload {d}/{t}")).expect("rally upload");
    let fence_back = mission::download(&hub, 1, mission::MissionKind::Fence, &|_, _| {}).expect("fence download");
    let rally_back = mission::download(&hub, 1, mission::MissionKind::Rally, &|_, _| {}).expect("rally download");
    sitl.stop();

    let close = |a: &MissionItem, b: &MissionItem| (a.x - b.x).abs() < 2e-7 && (a.y - b.y).abs() < 2e-7;
    assert_eq!(fence_back.items.len(), fence.items.len(), "{fence_back:?}");
    for (a, b) in fence.items.iter().zip(&fence_back.items) {
        assert_eq!(a.command, b.command, "{b:?}");
        assert!(close(a, b), "position changed: {a:?} → {b:?}");
        if a.command != 5000 {
            assert_eq!(a.param1, b.param1, "vertex count / radius changed: {b:?}");
        }
    }
    assert_eq!(rally_back.items.len(), 2, "{rally_back:?}");
    for (a, b) in rally.items.iter().zip(&rally_back.items) {
        assert_eq!(b.command, 5100);
        assert!(close(a, b), "rally position changed: {a:?} → {b:?}");
        assert!((a.z - b.z).abs() < 0.5, "rally altitude changed: {a:?} → {b:?}");
    }
    println!("fence back: {:?}\nrally back: {:?}", fence_back.items, rally_back.items);
}

/// "Go to item" (Actions panel Execute / Previous / Next): ArduPlane must make the item current
/// and report it back in MISSION_CURRENT.
#[test]
#[ignore]
fn real_arduplane_set_current_item() {
    let (sitl, hub) = start_plane(41.8594297, -87.6086867, 181.0);
    let mission = Mission {
        home: Some(MissionItem::home(41.8594297, -87.6086867, 181.0)),
        items: vec![
            item(22, 3, [15.0, 0.0, 0.0, 0.0], 0.0, 0.0, 60.0),
            item(16, 3, [0.0; 4], 41.862, -87.607, 100.0),
            item(31, 3, [0.0, 200.0, 0.0, 0.0], 41.864, -87.606, 150.0),
            item(16, 3, [0.0; 4], 41.861, -87.605, 100.0),
        ],
    };
    mission::upload(&hub, 1, mission::MissionKind::Mission, &mission, &|_, _| {}).expect("upload");
    let current = || hub.snapshot().vehicles.iter().find(|v| v.sysid == 1).map(|v| v.current_wp);
    for seq in [3u16, 2, 4] {
        hub.set_mission_current(1, seq).expect("send");
        let deadline = Instant::now() + Duration::from_secs(5);
        while current() != Some(seq) {
            assert!(Instant::now() < deadline, "vehicle didn't switch to item {seq} (current {:?})", current());
            std::thread::sleep(Duration::from_millis(100));
        }
        println!("current item is now {seq}");
    }
    sitl.stop();
}

/// VEHICLE setup calibrations against real ArduCopter SITL: each command's answer, the accelerometer
/// calibration's first positions, compass calibration progress, battery and compass readings.
/// SITL doesn't turn over, so the six-position calibration isn't expected to succeed: this checks
/// the protocol (positions asked for and taken), not the result.
#[test]
#[ignore]
fn real_arducopter_calibrations() {
    use mcs_vehicle::calibration::{AccelCalStep, SetupCommand};
    let sitl = Sitl::new(Sitl::default_root());
    let opts = SitlOptions {
        vehicle: SitlVehicle::Copter,
        frame: None,
        channel: SitlChannel::Stable,
        home_lat: -35.363261,
        home_lon: 149.165230,
        home_alt: Some(584.0),
        heading: 0.0,
        speedup: 1,
        wipe: true,
        update: false,
        custom_binary: None,
        params_file: None,
        extra_args: String::new(),
    };
    sitl.start(&opts, &|_, _| None, &|e| println!("sitl: {e:?}")).expect("start sitl");
    let hub = Hub::new(|e| {
        if let mcs_vehicle::hub::HubEvent::StatusText(s) = e {
            println!("vehicle: {}", s.text);
        }
    });
    let cfg = LinkConfig::TcpOut {
        host: "127.0.0.1".into(),
        port: SITL_TCP_PORT,
    };
    let deadline = Instant::now() + Duration::from_secs(60);
    while hub.connect(cfg.clone()).is_err() {
        assert!(sitl.is_running(), "SITL exited:\n{}", sitl.log_tail(&opts, 20));
        assert!(Instant::now() < deadline, "SITL never listened on 5760");
        std::thread::sleep(Duration::from_millis(500));
    }
    let wait = |what: &str, secs: u64, f: &dyn Fn(&mcs_vehicle::vehicle::VehicleState) -> bool| {
        let deadline = Instant::now() + Duration::from_secs(secs);
        loop {
            if let Some(v) = hub.vehicle_snapshot(1).filter(|v| f(v)) {
                return v;
            }
            assert!(Instant::now() < deadline, "timed out waiting for {what}");
            std::thread::sleep(Duration::from_millis(200));
        }
    };
    wait("GPS fix", 120, &|v| v.gps_fix >= 3);
    println!("SITL booted");

    let v = wait("battery and compass readings", 20, &|v| {
        !v.batteries.is_empty() && v.mag_field.first().is_some_and(|&f| f > 0.0)
    });
    println!("batteries {:?}\ncompass field {:?} T", v.batteries, v.mag_field);
    assert!(v.batteries[0].voltage > 5.0);

    let run = |c: SetupCommand| {
        let r = hub.setup_command(1, c);
        println!("{c:?} -> {r:?}");
        r
    };
    assert_eq!(run(SetupCommand::RcFast { fast: true }), Ok("accepted".into()));
    assert_eq!(run(SetupCommand::Gyro), Ok("accepted".into()));
    assert_eq!(run(SetupCommand::Level), Ok("accepted".into()));
    assert_eq!(run(SetupCommand::Baro), Ok("accepted".into()));

    assert_eq!(run(SetupCommand::AccelFull), Ok("accepted".into()));
    let v = wait("the first accelerometer position", 15, &|v| {
        matches!(v.accel_cal, Some(AccelCalStep::Place { .. }))
    });
    let Some(AccelCalStep::Place { position }) = v.accel_cal else {
        unreachable!()
    };
    println!("asked for {position:?}");
    assert_eq!(run(SetupCommand::AccelPosition { position }), Ok("accepted".into()));
    let v = wait("the next step", 30, &|v| {
        v.accel_cal != Some(AccelCalStep::Place { position }) && v.accel_cal != Some(AccelCalStep::Sampling { position })
    });
    println!("then {:?}", v.accel_cal);
    let Some(next @ AccelCalStep::Place { .. }) = v.accel_cal else {
        panic!("expected the next position, got {:?}", v.accel_cal)
    };
    // ArduPilot waits for each position as long as it takes (no timeout), and a second start is
    // "accepted" but carries on where it was: only a reboot abandons it (the page says so).
    assert_eq!(run(SetupCommand::AccelFull), Ok("accepted".into()));
    wait("the same position asked again", 15, &|v| v.accel_cal == Some(next));

    assert_eq!(
        run(SetupCommand::CompassStart {
            autosave: true,
            retry: false,
            delay: 0
        }),
        Ok("accepted".into())
    );
    let v = wait("compass calibration progress", 15, &|v| !v.mag_cal.is_empty());
    println!("compass calibration: {:?}", v.mag_cal);
    assert_eq!(run(SetupCommand::CompassCancel), Ok("accepted".into()));

    assert_eq!(run(SetupCommand::CompassFromHeading { heading: 0.0 }), Ok("accepted".into()));
    assert_eq!(run(SetupCommand::RcFast { fast: false }), Ok("accepted".into()));
    assert_eq!(run(SetupCommand::Reboot), Ok("accepted".into()));
    sitl.stop();
}

/// Terrain: ArduPlane with terrain on (its default) and an empty terrain folder asks MCS for the
/// blocks around it. While MCS can't answer (offline) the area is listed and the vehicle lacks
/// the blocks; once it can, the vehicle loads them and reports MCS's ground height under it
/// (a slope, so a block put in the wrong place shows).
/// Runs as instance 3 (TCP 5790) at Meigs Field from a fresh folder of its own (so the terrain
/// folder is empty and a SITL the user runs is never touched), reusing the downloaded or
/// bundled ArduPlane.
#[test]
#[ignore]
fn real_arduplane_loads_terrain_from_mcs() {
    use mcs_vehicle::terrain::{GroundHeight, TerrainGap};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    let root = std::env::temp_dir().join(format!("mcs-sitl-terrain-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let sitl = Sitl::new(root.clone()).with_bundled(Sitl::default_root().join("PlaneStable"));
    let opts = SitlOptions {
        vehicle: SitlVehicle::Plane,
        frame: None,
        channel: SitlChannel::Stable,
        home_lat: 41.85943,
        home_lon: -87.608687,
        home_alt: Some(150.0),
        heading: 0.0,
        speedup: 1,
        wipe: true,
        update: false,
        custom_binary: None,
        params_file: None,
        extra_args: "-I3".into(),
    };
    sitl.start(&opts, &|_, _| None, &|e| println!("sitl: {e:?}")).expect("start sitl");

    let online = Arc::new(AtomicBool::new(false));
    let hub = Hub::new(|e| match e {
        mcs_vehicle::hub::HubEvent::StatusText(s) => println!("vehicle: {}", s.text),
        mcs_vehicle::hub::HubEvent::GcsMessage(s) => println!("mcs: {}", s.text),
        _ => {}
    });
    let flag = online.clone();
    // A steep slope, different north and east (0.09 m/m north, 0.36 m/m east): a block put in
    // the wrong place gives the wrong height under the vehicle.
    let slope = |lat: f64, lon: f64| 150.0 + (lat - 41.85) * 10_000.0 + (lon + 87.6) * 30_000.0;
    hub.set_terrain_source(Some(Arc::new(move |lat, lon| {
        if flag.load(Ordering::Relaxed) {
            GroundHeight::Height(slope(lat, lon))
        } else {
            GroundHeight::Unavailable {
                area: "N41W088".into(),
                gap: TerrainGap::Offline,
            }
        }
    })));
    let cfg = LinkConfig::TcpOut {
        host: "127.0.0.1".into(),
        port: SITL_TCP_PORT + 30,
    };
    let deadline = Instant::now() + Duration::from_secs(60);
    while hub.connect(cfg.clone()).is_err() {
        assert!(sitl.is_running(), "SITL exited:\n{}", sitl.log_tail(&opts, 20));
        assert!(Instant::now() < deadline, "SITL never listened on 5790");
        std::thread::sleep(Duration::from_millis(500));
    }
    let wait = |what: &str, secs: u64, ok: &dyn Fn(&mcs_vehicle::vehicle::VehicleState) -> bool| {
        let deadline = Instant::now() + Duration::from_secs(secs);
        loop {
            if let Some(v) = hub.vehicle_snapshot(1) {
                if ok(&v) {
                    return v;
                }
            }
            assert!(
                Instant::now() < deadline,
                "{what}: {:?} / {:?}",
                hub.vehicle_snapshot(1).and_then(|v| v.terrain),
                hub.vehicle_snapshot(1).and_then(|v| v.terrain_supply)
            );
            std::thread::sleep(Duration::from_millis(500));
        }
    };

    // Offline: the vehicle asks, MCS lists the area, nothing loads.
    let v = wait("offline: terrain requested and the area listed", 120, &|v| {
        v.terrain_supply
            .as_ref()
            .is_some_and(|s| s.areas.iter().any(|a| a.name == "N41W088" && a.gap == TerrainGap::Offline))
            && v.terrain.is_some_and(|t| t.pending > 0)
    });
    println!("offline: {:?}", v.terrain);
    assert_eq!(v.terrain_supply.unwrap().blocks_sent, 0);

    // Online: the vehicle loads the blocks and reports MCS's ground under it.
    online.store(true, Ordering::Relaxed);
    let v = wait("online: terrain loaded under the vehicle", 120, &|v| {
        v.gps_fix >= 3 && v.terrain.is_some_and(|t| t.pending == 0 && t.terrain_height.is_some())
    });
    let t = v.terrain.unwrap();
    println!("online: {t:?}, sent {}", v.terrain_supply.as_ref().unwrap().blocks_sent);
    let expected = slope(v.lat, v.lon);
    assert!(
        (t.terrain_height.unwrap() as f64 - expected).abs() < 1.5,
        "{t:?}, expected {expected:.1} at {}, {}",
        v.lat,
        v.lon
    );
    assert_eq!(t.spacing, 100);

    hub.disconnect();
    sitl.stop();
    let _ = std::fs::remove_dir_all(&root);
}

/// The HUD airspeed source (AIR / SYN / NO SRC) against real ArduPlane: the SITL airspeed sensor in
/// use, then ARSPD_USE 0 (NO SRC: TECS_SYNAIRSPEED is 0, asked for by MCS on its own), then
/// TECS_SYNAIRSPEED 1 (SYN), then the sensor back (AIR). Instance 3 (TCP 5790) at Meigs Field,
/// in a folder of its own, as the terrain test.
#[test]
#[ignore]
fn real_arduplane_airspeed_source() {
    use mcs_vehicle::params;
    use mcs_vehicle::vehicle::AirspeedSource;

    let root = std::env::temp_dir().join(format!("mcs-sitl-airspeed-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let sitl = Sitl::new(root.clone()).with_bundled(Sitl::default_root().join("PlaneStable"));
    let opts = SitlOptions {
        vehicle: SitlVehicle::Plane,
        frame: None,
        channel: SitlChannel::Stable,
        home_lat: 41.85943,
        home_lon: -87.608687,
        home_alt: Some(181.0),
        heading: 0.0,
        speedup: 1,
        wipe: true,
        update: false,
        custom_binary: None,
        params_file: None,
        extra_args: "-I3".into(),
    };
    sitl.start(&opts, &|_, _| None, &|e| println!("sitl: {e:?}")).expect("start sitl");
    let hub = Hub::new(|_| {});
    let cfg = LinkConfig::TcpOut {
        host: "127.0.0.1".into(),
        port: SITL_TCP_PORT + 30,
    };
    let deadline = Instant::now() + Duration::from_secs(60);
    while hub.connect(cfg.clone()).is_err() {
        assert!(sitl.is_running(), "SITL exited:\n{}", sitl.log_tail(&opts, 20));
        assert!(Instant::now() < deadline, "SITL never listened on 5790");
        std::thread::sleep(Duration::from_millis(500));
    }
    let wait = |what: &str, want: AirspeedSource| {
        let deadline = Instant::now() + Duration::from_secs(60);
        loop {
            let got = hub.vehicle_snapshot(1).and_then(|v| v.airspeed_source);
            if got == Some(want) {
                println!("{what}: {got:?}");
                return;
            }
            assert!(Instant::now() < deadline, "{what}: {got:?}, wanted {want:?}");
            std::thread::sleep(Duration::from_millis(250));
        }
    };
    let set = |name: &str, value: f64| {
        let (_, ptype) = params::read_one(&hub, 1, name).expect(name);
        let got = params::set(&hub, hub.link_id(), 1, None, name, value, ptype).expect(name);
        assert_eq!(got, value, "{name}");
    };

    wait("SITL airspeed sensor", AirspeedSource::Sensor);
    set("ARSPD_USE", 0.0);
    wait("ARSPD_USE 0, TECS_SYNAIRSPEED 0", AirspeedSource::None);
    set("TECS_SYNAIRSPEED", 1.0);
    wait("TECS_SYNAIRSPEED 1", AirspeedSource::Synthetic);
    set("ARSPD_USE", 1.0);
    wait("ARSPD_USE 1", AirspeedSource::Sensor);

    hub.disconnect();
    sitl.stop();
    let _ = std::fs::remove_dir_all(&root);
}

/// Joystick: real ArduRover takes MCS's RC_CHANNELS_OVERRIDE (RC_CHANNELS shows channel 3 at the
/// sent PWM), and the release (0 on chan1-8, what the joystick sends when it stops) hands the
/// channel back to the radio at once, well before RC_OVERRIDE_TIME (3 s) would. Instance 3 (TCP
/// 5790) at Meigs Field from a fresh folder, reusing the downloaded or bundled ArduRover.
#[test]
#[ignore]
fn real_ardurover_takes_rc_overrides_and_their_release() {
    let root = std::env::temp_dir().join(format!("mcs-sitl-joystick-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let sitl = Sitl::new(root.clone()).with_bundled(Sitl::default_root().join("RoverStable"));
    let opts = SitlOptions {
        vehicle: SitlVehicle::Rover,
        frame: None,
        channel: SitlChannel::Stable,
        home_lat: 41.85943,
        home_lon: -87.608687,
        home_alt: Some(180.0),
        heading: 0.0,
        speedup: 1,
        wipe: true,
        update: false,
        custom_binary: None,
        params_file: None,
        extra_args: "-I3".into(),
    };
    sitl.start(&opts, &|_, _| None, &|e| println!("sitl: {e:?}")).expect("start sitl");
    let hub = Hub::new(|_| {});
    let cfg = LinkConfig::TcpOut {
        host: "127.0.0.1".into(),
        port: SITL_TCP_PORT + 30,
    };
    let deadline = Instant::now() + Duration::from_secs(60);
    while hub.connect(cfg.clone()).is_err() {
        assert!(sitl.is_running(), "SITL exited:\n{}", sitl.log_tail(&opts, 20));
        assert!(Instant::now() < deadline, "SITL never listened on 5790");
        std::thread::sleep(Duration::from_millis(500));
    }
    let ch3 = || hub.vehicle_snapshot(1).and_then(|v| v.rc_channels.get(2).copied()).unwrap_or(0);
    let deadline = Instant::now() + Duration::from_secs(60);
    while ch3() == 0 {
        assert!(Instant::now() < deadline, "no RC_CHANNELS from the vehicle");
        std::thread::sleep(Duration::from_millis(200));
    }
    let radio = ch3();
    let link = hub.link_id();
    let pwm = if radio > 1700 { 1300 } else { 1800 };
    let mut sent = [0u16; 8];
    sent[2] = pwm;

    // Sticks at 25 Hz until the vehicle reports them.
    let deadline = Instant::now() + Duration::from_secs(10);
    while ch3() != pwm {
        hub.rc_override(link, 1, sent, false).expect("send override");
        assert!(Instant::now() < deadline, "channel 3 stayed {} (radio {radio}), never {pwm}", ch3());
        std::thread::sleep(Duration::from_millis(40));
    }
    println!("override taken: channel 3 {radio} -> {pwm}");

    // The release: channel 3 is the radio's again well inside RC_OVERRIDE_TIME.
    let released = Instant::now();
    for _ in 0..3 {
        hub.rc_override(link, 1, [0; 8], true).expect("send release");
        std::thread::sleep(Duration::from_millis(40));
    }
    while ch3() == pwm {
        assert!(
            released.elapsed() < Duration::from_millis(1500),
            "still {pwm} {:?} after the release",
            released.elapsed()
        );
        std::thread::sleep(Duration::from_millis(50));
    }
    println!("released after {:?}: channel 3 {}", released.elapsed(), ch3());
    // A send on another link (a reconnect) is refused, so the joystick stops.
    assert_eq!(hub.rc_override(link + 1, 1, sent, false), Err("the link changed".into()));

    hub.disconnect();
    sitl.stop();
    let _ = std::fs::remove_dir_all(&root);
}
