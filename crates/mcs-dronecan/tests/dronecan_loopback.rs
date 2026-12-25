//! DroneCAN session against fake nodes on an in-memory bus (no hardware, no sockets).

use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use mcs_dronecan::fake::FakeNode;
use mcs_dronecan::iface::loopback_pair;
use mcs_dronecan::session::{CanHealth, CanLogLevel, CanMode, CanParamValue, CanTransferKind, CanUpdatePhase, Session, SessionOptions};
use mcs_dronecan::update;

fn session(dna: bool) -> (Session, mcs_dronecan::iface::Loopback) {
    let (ours, theirs) = loopback_pair();
    let s = Session::start(
        Box::new(ours),
        SessionOptions {
            local_node: 127,
            dna,
            log_file: None,
            description: "test".into(),
        },
    )
    .unwrap();
    (s, theirs)
}

fn wait_for(what: &str, secs: u64, mut f: impl FnMut() -> bool) {
    let until = Instant::now() + Duration::from_secs(secs);
    while !f() {
        assert!(Instant::now() < until, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn finds_a_node_and_its_info() {
    let (s, bus) = session(false);
    let _node = FakeNode::start(bus, 42, 0, "org.ardupilot.FakeGPS");
    wait_for("node info", 5, || s.state().nodes.iter().any(|n| n.name.is_some()));
    let st = s.state();
    let n = &st.nodes[0];
    assert_eq!(n.id, 42);
    assert_eq!(n.name.as_deref(), Some("org.ardupilot.FakeGPS"));
    assert_eq!(n.health, CanHealth::Ok);
    assert_eq!(n.mode, CanMode::Operational);
    assert!(n.online);
    assert_eq!(n.hw_version.as_deref(), Some("2.1"));
    assert_eq!(n.sw_version.as_deref(), Some("1.6.abcdef01"));
    assert_eq!(n.sw_crc.as_deref(), Some("1111222233334444"));
    assert_eq!(n.unique_id.as_deref(), Some("42424242424242424242424242424242"));
    // The debug message, and the inspector's view of what was heard.
    wait_for("log message", 3, || !s.state().log.is_empty());
    let log = &s.state().log[0];
    assert_eq!(
        (log.node, log.level, log.source.as_str(), log.text.as_str()),
        (42, CanLogLevel::Warning, "fake", "hello")
    );
    let entries = s.inspector();
    assert!(
        entries
            .iter()
            .any(|e| e.node == 42 && e.type_name == "uavcan.protocol.NodeStatus" && e.count >= 1)
    );
    let ns = s.inspect(42, "uavcan.protocol.NodeStatus", CanTransferKind::Message).unwrap();
    let health = ns.fields.iter().find(|f| f.name == "health").unwrap();
    assert_eq!(health.value.as_deref(), Some("0 (OK)"));
    assert!(!ns.recent.is_empty());
    s.stop();
}

#[test]
fn parameters_read_set_save_erase() {
    let (s, bus) = session(false);
    let node = FakeNode::start(bus, 42, 0, "fake");
    wait_for("node", 5, || !s.state().nodes.is_empty());
    let cancel = AtomicBool::new(false);
    let params = s.read_params(42, &cancel).unwrap();
    let names: Vec<&str> = params.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["CAN_NODE", "GPS_TYPE", "MAG_SCALE", "LED_ON", "SERIAL_NAME"]);
    let mag = &params[2];
    assert_eq!(mag.value, CanParamValue::Real(1.5));
    assert_eq!(mag.default, CanParamValue::Real(1.0));
    assert_eq!(params[1].max, Some(100.0));
    assert_eq!(params[4].value, CanParamValue::String("gps".into()));
    assert_eq!(params[3].value, CanParamValue::Boolean(true));

    let p = s.set_param(42, "GPS_TYPE", &CanParamValue::Integer(17)).unwrap();
    assert_eq!(p.value, CanParamValue::Integer(17));
    // The node clamps: its answer is what MCS reports.
    assert_eq!(
        s.set_param(42, "GPS_TYPE", &CanParamValue::Integer(500)).unwrap().value,
        CanParamValue::Integer(100)
    );
    assert_eq!(
        s.set_param(42, "SERIAL_NAME", &CanParamValue::String("rover".into())).unwrap().value,
        CanParamValue::String("rover".into())
    );
    assert!(s.set_param(42, "NOPE", &CanParamValue::Integer(1)).is_err());

    s.param_opcode(42, 0).unwrap();
    assert_eq!(node.log.lock().unwrap().saved, 1);
    s.param_opcode(42, 1).unwrap();
    assert_eq!(node.log.lock().unwrap().erased, 1);
    assert_eq!(node.params.lock().unwrap()[1].value, CanParamValue::Integer(1));

    s.restart(42).unwrap();
    assert_eq!(node.log.lock().unwrap().restarts, 1);
    s.stop();
}

#[test]
fn allocates_a_node_id() {
    let (s, bus) = session(true);
    let node = FakeNode::start(bus, 0, 77, "fake");
    wait_for("allocation", 5, || node.log.lock().unwrap().node_id != 0);
    assert_eq!(node.log.lock().unwrap().node_id, 77);
    wait_for("allocated node on the bus", 5, || s.state().nodes.iter().any(|n| n.id == 77));
    s.stop();
}

#[test]
fn firmware_update() {
    let (s, bus) = session(false);
    let node = FakeNode::start(bus, 42, 0, "fake");
    wait_for("node info", 5, || s.state().nodes.iter().any(|n| n.name.is_some()));
    // A 2,000-byte image with an app descriptor (its CRC differs from the node's).
    let mut image: Vec<u8> = (0..2000u32).map(|i| (i * 7) as u8).collect();
    image[100..108].copy_from_slice(&[0x40, 0xa2, 0xe4, 0xf1, 0x64, 0x68, 0x91, 0x06]);
    image[108..116].copy_from_slice(&0x0102_0304_0506_0708u64.to_le_bytes());
    let image = Arc::new(image);
    let cancel = AtomicBool::new(false);
    update::run(&s, 42, image.clone(), "fw.bin", &cancel).unwrap();
    assert_eq!(node.log.lock().unwrap().firmware.as_deref(), Some(&image[..]));
    let u = s.state().update.unwrap();
    assert_eq!(u.phase, CanUpdatePhase::Done);
    assert_eq!((u.sent, u.total), (2000, 2000));
    // The node now runs it: the same image again is skipped.
    wait_for("new CRC", 5, || s.node(42).is_some_and(|(_, crc)| crc == Some(0x0102_0304_0506_0708)));
    update::run(&s, 42, image, "fw.bin", &cancel).unwrap();
    assert_eq!(s.state().update.unwrap().phase, CanUpdatePhase::AlreadyCurrent);
    s.stop();
}

#[test]
fn log_file_has_slcan_lines() {
    let (ours, bus) = loopback_pair();
    let dir = std::env::temp_dir().join(format!("mcs-dronecan-log-{}", std::process::id()));
    let path = dir.join("test.can");
    let s = Session::start(
        Box::new(ours),
        SessionOptions {
            local_node: 127,
            dna: false,
            log_file: Some(path.clone()),
            description: "test".into(),
        },
    )
    .unwrap();
    let _node = FakeNode::start(bus, 42, 0, "fake");
    wait_for("node", 5, || !s.state().nodes.is_empty());
    std::thread::sleep(Duration::from_millis(1100)); // one NodeStatus of our own
    s.stop();
    let text = std::fs::read_to_string(&path).unwrap();
    let lines: Vec<&str> = text.split('\r').filter(|l| !l.is_empty()).collect();
    assert!(lines.iter().all(|l| l.starts_with('T')), "{lines:?}");
    // Ours (source 127 = 7F) and the node's (42 = 2A) NodeStatus (341 = 0x155).
    assert!(lines.iter().any(|l| l[1..9].ends_with("01557F")));
    assert!(lines.iter().any(|l| l[1..9].ends_with("01552A")));
    let _ = std::fs::remove_dir_all(dir);
}

#[path = "../../mcs-vehicle/tests/common/mod.rs"]
mod common;

/// MAVLink CAN end to end: a fake autopilot on 127.0.0.1 answers CAN_FORWARD and passes CAN_FRAMEs
/// of its bus 1 to and from a fake node. MCS finds the node and reads its parameters through it;
/// closing stops forwarding (CAN_FORWARD 0) and clears the filter.
#[test]
fn mavlink_can_through_a_fake_autopilot() {
    use std::sync::Mutex;

    use mcs_dronecan::iface::{CanPort, MavCan};
    use mcs_dronecan::transfer::CanFrame;
    use mcs_vehicle::hub::Hub;
    use mcs_vehicle::mavlink::dialects::ardupilotmega::{self as apm, MavCmd, MavMessage};
    use mcs_vehicle::mavlink::{MavConnection, MavHeader};

    let hub = Arc::new(Hub::new(|_| {}));
    let port = common::listen(&hub);
    let vehicle = Arc::new(common::fake_vehicle(port));
    let h = MavHeader {
        system_id: 3,
        component_id: 1,
        sequence: 0,
    };
    let (bridge, node_end) = loopback_pair();
    let bridge = Arc::new(bridge);
    let _node = FakeNode::start(node_end, 42, 0, "org.ardupilot.FakeGPS");
    // What the autopilot was asked: CAN_FORWARD bus numbers, filter operations.
    let forwards: Arc<Mutex<Vec<f32>>> = Arc::default();
    let filters: Arc<Mutex<Vec<(u8, u8)>>> = Arc::default();
    let done = Arc::new(AtomicBool::new(false));
    // Heartbeats, and the node's frames up to MCS as CAN_FRAME (bus 0 = CAN1).
    {
        let (vehicle, bridge, done) = (vehicle.clone(), bridge.clone(), done.clone());
        std::thread::spawn(move || {
            let mut beat = Instant::now() - Duration::from_secs(1);
            while !done.load(std::sync::atomic::Ordering::Relaxed) {
                if beat.elapsed() > Duration::from_millis(200) {
                    beat = Instant::now();
                    let _ = vehicle.send(
                        &h,
                        &MavMessage::HEARTBEAT(apm::HEARTBEAT_DATA {
                            mavtype: apm::MavType::MAV_TYPE_QUADROTOR,
                            autopilot: apm::MavAutopilot::MAV_AUTOPILOT_ARDUPILOTMEGA,
                            mavlink_version: 3,
                            ..Default::default()
                        }),
                    );
                }
                if let Ok(Some(f)) = bridge.recv(Duration::from_millis(20)) {
                    let mut data = [0u8; 8];
                    data[..f.data.len()].copy_from_slice(&f.data);
                    let _ = vehicle.send(
                        &h,
                        &MavMessage::CAN_FRAME(apm::CAN_FRAME_DATA {
                            id: f.id | 0x8000_0000,
                            bus: 0,
                            len: f.data.len() as u8,
                            data,
                            target_system: 255,
                            target_component: 0,
                        }),
                    );
                }
            }
        });
    }
    // Commands and MCS's frames down to the node.
    {
        let (vehicle, bridge, forwards, filters, done) = (vehicle.clone(), bridge.clone(), forwards.clone(), filters.clone(), done.clone());
        std::thread::spawn(move || {
            while !done.load(std::sync::atomic::Ordering::Relaxed) {
                match vehicle.recv() {
                    Ok((_, MavMessage::COMMAND_LONG(c))) if c.command == MavCmd::MAV_CMD_CAN_FORWARD => {
                        forwards.lock().unwrap().push(c.param1);
                        let _ = vehicle.send(
                            &h,
                            &MavMessage::COMMAND_ACK(apm::COMMAND_ACK_DATA {
                                command: c.command,
                                result: apm::MavResult::MAV_RESULT_ACCEPTED,
                                ..Default::default()
                            }),
                        );
                    }
                    Ok((_, MavMessage::CAN_FRAME(f))) if f.bus == 0 => {
                        let _ = bridge.send(&CanFrame {
                            id: f.id & 0x1FFF_FFFF,
                            data: f.data[..f.len as usize].to_vec(),
                            fd: false,
                        });
                    }
                    Ok((_, MavMessage::CAN_FILTER_MODIFY(m))) => filters.lock().unwrap().push((m.bus, m.num_ids)),
                    _ => {}
                }
            }
        });
    }
    wait_for("the fake autopilot", 5, || hub.vehicle_ids().contains(&3));

    let mavcan = Arc::new(MavCan::start(hub.clone(), 3, 1).unwrap());
    let s = Session::start(
        Box::new(mavcan.clone()),
        SessionOptions {
            local_node: 127,
            dna: false,
            log_file: None,
            description: "MAVLink CAN1".into(),
        },
    )
    .unwrap();
    wait_for("the node's info through MAVLink", 8, || {
        s.state().nodes.iter().any(|n| n.id == 42 && n.name.is_some())
    });
    let params = s.read_params(42, &AtomicBool::new(false)).unwrap();
    assert_eq!(params.len(), 5);
    assert_eq!(
        s.set_param(42, "GPS_TYPE", &CanParamValue::Integer(9)).unwrap().value,
        CanParamValue::Integer(9)
    );
    mavcan.set_filter(Some(&[341, 1063])).unwrap();
    // Forwarding is renewed every second.
    wait_for("a CAN_FORWARD renewal", 4, || forwards.lock().unwrap().len() >= 2);
    s.stop();
    wait_for("forwarding stopped", 3, || forwards.lock().unwrap().last() == Some(&0.0));
    assert!(forwards.lock().unwrap().iter().all(|b| *b == 1.0 || *b == 0.0));
    wait_for("the filter cleared", 3, || filters.lock().unwrap().last() == Some(&(1, 0)));
    assert_eq!(filters.lock().unwrap()[0], (1, 2));
    done.store(true, std::sync::atomic::Ordering::Relaxed);
    hub.disconnect();
}
