//! The GCS relay on loopback: secondaries are plain sockets on 127.0.0.1, the vehicle link is a
//! closure that records what would be sent to the vehicle.

use super::*;
use std::io::Read;

type Sent = Arc<Mutex<Vec<(MavHeader, MavMessage)>>>;
type Notes = Arc<Mutex<Vec<(u8, String)>>>;

fn relay() -> (Relay, Sent, Notes) {
    let sent: Sent = Arc::default();
    let notes: Notes = Arc::default();
    let (s, n) = (sent.clone(), notes.clone());
    let relay = Relay::new(
        Arc::new(move |h, m| {
            s.lock().unwrap().push((*h, m.clone()));
            Ok(())
        }),
        Arc::new(move |sev, text| n.lock().unwrap().push((sev, text))),
    );
    (relay, sent, notes)
}

fn endpoint(id: &str, transport: RelayTransport, access: RelayAccess, answer_reads: bool) -> RelayEndpoint {
    RelayEndpoint {
        id: id.into(),
        enabled: true,
        transport,
        access,
        answer_reads,
        allowed_ips: Vec::new(),
    }
}

fn udp_server() -> RelayTransport {
    RelayTransport::UdpServer { port: 0, local_only: true }
}

/// Start one endpoint; returns the port it listens on.
fn start(relay: &Relay, ep: RelayEndpoint) -> u16 {
    let status = relay
        .configure(&RelayConfig {
            enabled: true,
            endpoints: vec![ep],
        })
        .unwrap();
    let ep = &status.endpoints[0];
    assert!(ep.running, "endpoint did not open: {:?}", ep.error);
    ep.local_port.unwrap_or(0)
}

fn wait_until(mut f: impl FnMut() -> bool) -> bool {
    let end = Instant::now() + Duration::from_secs(5);
    while Instant::now() < end {
        if f() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    false
}

/// A secondary ground station on UDP.
struct Gcs {
    socket: UdpSocket,
    to: SocketAddr,
    sysid: u8,
}

impl Gcs {
    fn connect(port: u16, sysid: u8) -> Gcs {
        let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
        socket.set_read_timeout(Some(Duration::from_millis(100))).unwrap();
        let gcs = Gcs {
            socket,
            to: SocketAddr::from(([127, 0, 0, 1], port)),
            sysid,
        };
        gcs.send(&gcs_heartbeat());
        gcs
    }

    fn send(&self, m: &MavMessage) {
        let mut buf = Vec::new();
        mavlink::write_v2_msg(
            &mut buf,
            MavHeader {
                system_id: self.sysid.into(),
                component_id: 190,
                sequence: 0,
            },
            m,
        )
        .unwrap();
        self.socket.send_to(&buf, self.to).unwrap();
    }

    /// Everything that arrives within `wait`.
    fn recv_for(&self, wait: Duration) -> Vec<(MavHeader, MavMessage)> {
        let end = Instant::now() + wait;
        let mut got = Vec::new();
        let mut buf = vec![0u8; 65536];
        while Instant::now() < end {
            if let Ok(n) = self.socket.recv(&mut buf) {
                let mut r = MavlinkReader::new(&buf[..n]);
                while let Ok(x) = r.read_any_message::<MavMessage>() {
                    got.push(x);
                }
            }
        }
        got
    }

    /// The first message `f` picks, within a few seconds.
    fn recv_until<T>(&self, mut f: impl FnMut(&MavHeader, &MavMessage) -> Option<T>) -> Option<T> {
        let end = Instant::now() + Duration::from_secs(5);
        let mut buf = vec![0u8; 65536];
        while Instant::now() < end {
            if let Ok(n) = self.socket.recv(&mut buf) {
                let mut r = MavlinkReader::new(&buf[..n]);
                while let Ok((h, m)) = r.read_any_message::<MavMessage>() {
                    if let Some(t) = f(&h, &m) {
                        return Some(t);
                    }
                }
            }
        }
        None
    }
}

fn gcs_heartbeat() -> MavMessage {
    MavMessage::HEARTBEAT(apm::HEARTBEAT_DATA {
        mavtype: apm::MavType::MAV_TYPE_GCS,
        autopilot: apm::MavAutopilot::MAV_AUTOPILOT_INVALID,
        ..Default::default()
    })
}

fn vehicle_header(seq: u8) -> MavHeader {
    MavHeader {
        system_id: 1,
        component_id: 1,
        sequence: seq,
    }
}

/// What MCS sends under (system 255, component 190).
fn mcs_header() -> MavHeader {
    MavHeader {
        system_id: 255,
        component_id: 190,
        sequence: 0,
    }
}

/// The vehicle (sysid 1) is heard: its heartbeat makes it known to the cache.
fn vehicle_heard(relay: &Relay) {
    relay.from_vehicle(
        &vehicle_header(0),
        &MavMessage::HEARTBEAT(apm::HEARTBEAT_DATA {
            mavtype: apm::MavType::MAV_TYPE_FIXED_WING,
            autopilot: apm::MavAutopilot::MAV_AUTOPILOT_ARDUPILOTMEGA,
            ..Default::default()
        }),
    );
}

fn arm() -> MavMessage {
    MavMessage::COMMAND_LONG(apm::COMMAND_LONG_DATA {
        command: MavCmd::MAV_CMD_COMPONENT_ARM_DISARM,
        param1: 1.0,
        target_system: 1,
        target_component: 1,
        ..Default::default()
    })
}

fn param(name: &str, index: u16, count: u16, value: f32) -> MavMessage {
    MavMessage::PARAM_VALUE(apm::PARAM_VALUE_DATA {
        param_value: value,
        param_count: count,
        param_index: index,
        param_id: name.into(),
        param_type: apm::MavParamType::MAV_PARAM_TYPE_REAL32,
    })
}

fn item(seq: u16, lat: i32, mission_type: apm::MavMissionType) -> apm::MISSION_ITEM_INT_DATA {
    apm::MISSION_ITEM_INT_DATA {
        seq,
        x: lat,
        y: -870_000_000,
        z: 100.0,
        command: MavCmd::MAV_CMD_NAV_WAYPOINT,
        frame: apm::MavFrame::MAV_FRAME_GLOBAL_RELATIVE_ALT_INT,
        target_system: 255,
        target_component: 190,
        mission_type,
        ..Default::default()
    }
}

/// The client is known to the endpoint (its first heartbeat arrived).
fn registered(relay: &Relay) -> bool {
    wait_until(|| relay.status().endpoints[0].clients.iter().any(|c| c.sysid.is_some()))
}

#[test]
fn monitor_gets_the_vehicles_telemetry_and_its_commands_are_kept_from_the_vehicle() {
    let (relay, sent, _) = relay();
    let port = start(&relay, endpoint("a", udp_server(), RelayAccess::Monitor, true));
    let gcs = Gcs::connect(port, 200);
    assert!(registered(&relay));
    vehicle_heard(&relay);
    relay.from_vehicle(
        &vehicle_header(1),
        &MavMessage::ATTITUDE(apm::ATTITUDE_DATA {
            roll: 0.25,
            ..Default::default()
        }),
    );
    let roll = gcs.recv_until(|h, m| match m {
        MavMessage::ATTITUDE(a) if h.system_id == 1 && h.component_id == 1 => Some(a.roll),
        _ => None,
    });
    assert_eq!(roll, Some(0.25), "telemetry reaches the secondary with the vehicle's ids");

    gcs.send(&arm());
    let ack = gcs.recv_until(|_, m| match m {
        MavMessage::COMMAND_ACK(a) => Some((a.command, a.result, a.target_system)),
        _ => None,
    });
    assert_eq!(
        ack,
        Some((MavCmd::MAV_CMD_COMPONENT_ARM_DISARM, apm::MavResult::MAV_RESULT_DENIED, 200)),
        "refused at once"
    );
    let text = gcs.recv_until(|_, m| match m {
        MavMessage::STATUSTEXT(t) => Some(t.text.to_str().unwrap_or("").to_string()),
        _ => None,
    });
    assert!(text.unwrap_or_default().contains("monitor only"));
    assert!(sent.lock().unwrap().is_empty(), "nothing went to the vehicle");
    assert_eq!(relay.status().endpoints[0].clients[0].blocked, 1);
}

#[test]
fn control_sends_a_secondarys_messages_under_its_own_ids() {
    let (relay, sent, _) = relay();
    let port = start(&relay, endpoint("a", udp_server(), RelayAccess::Control, true));
    let gcs = Gcs::connect(port, 200);
    assert!(registered(&relay));
    gcs.send(&arm());
    assert!(wait_until(|| sent
        .lock()
        .unwrap()
        .iter()
        .any(|(_, m)| matches!(m, MavMessage::COMMAND_LONG(_)))));
    let sent = sent.lock().unwrap();
    let (h, _) = sent.iter().find(|(_, m)| matches!(m, MavMessage::COMMAND_LONG(_))).unwrap();
    assert_eq!((h.system_id, h.component_id), (200, 190));
}

#[test]
fn access_changes_apply_without_dropping_the_secondary() {
    let (relay, sent, _) = relay();
    let mut ep = endpoint("a", udp_server(), RelayAccess::Monitor, false);
    let port = start(&relay, ep.clone());
    let gcs = Gcs::connect(port, 200);
    assert!(registered(&relay));
    gcs.send(&arm());
    assert!(wait_until(|| relay.status().endpoints[0].clients[0].blocked == 1));
    ep.access = RelayAccess::Control;
    relay
        .configure(&RelayConfig {
            enabled: true,
            endpoints: vec![ep],
        })
        .unwrap();
    assert_eq!(relay.status().endpoints[0].clients.len(), 1, "the secondary stays connected");
    gcs.send(&arm());
    assert!(wait_until(|| !sent.lock().unwrap().is_empty()));
}

#[test]
fn a_parameter_list_mcs_heard_answers_a_secondary_without_asking_the_vehicle() {
    let (relay, sent, _) = relay();
    let port = start(&relay, endpoint("a", udp_server(), RelayAccess::Monitor, true));
    let gcs = Gcs::connect(port, 200);
    assert!(registered(&relay));
    vehicle_heard(&relay);
    let list = MavMessage::PARAM_REQUEST_LIST(apm::PARAM_REQUEST_LIST_DATA {
        target_system: 1,
        target_component: 1,
    });

    // Only part of the list heard: not answered (and not asked of the vehicle).
    relay.from_vehicle(&vehicle_header(1), &param("A", 0, 3, 1.0));
    gcs.recv_for(Duration::from_millis(200));
    gcs.send(&list);
    let got = gcs.recv_for(Duration::from_millis(500));
    assert!(!got.iter().any(|(_, m)| matches!(m, MavMessage::PARAM_VALUE(_))));
    assert!(
        got.iter()
            .any(|(_, m)| matches!(m, MavMessage::STATUSTEXT(t) if t.text.to_str().unwrap_or("").contains("params")))
    );

    relay.from_vehicle(&vehicle_header(2), &param("B", 1, 3, 2.0));
    relay.from_vehicle(&vehicle_header(3), &param("C", 2, 3, 3.0));
    // A value changed afterwards (an answer to a set has no index): the list carries it.
    relay.from_vehicle(&vehicle_header(4), &param("B", u16::MAX, 3, 5.0));
    gcs.recv_for(Duration::from_millis(200));
    gcs.send(&list);
    let mut values = Vec::new();
    gcs.recv_until(|h, m| {
        if let MavMessage::PARAM_VALUE(p) = m {
            assert_eq!((h.system_id, h.component_id), (1, 1));
            values.push((id_str(&p.param_id), p.param_value));
        }
        (values.len() == 3).then_some(())
    });
    assert_eq!(values, [("A".to_string(), 1.0), ("B".to_string(), 5.0), ("C".to_string(), 3.0)]);

    // One by name.
    gcs.send(&MavMessage::PARAM_REQUEST_READ(apm::PARAM_REQUEST_READ_DATA {
        param_index: -1,
        target_system: 1,
        target_component: 1,
        param_id: "C".into(),
    }));
    let c = gcs.recv_until(|_, m| match m {
        MavMessage::PARAM_VALUE(p) if p.param_index == 2 => Some(p.param_value),
        _ => None,
    });
    assert_eq!(c, Some(3.0));
    assert!(sent.lock().unwrap().is_empty());
}

/// What a watching web browser reads: what MCS heard, with no endpoint open.
#[test]
fn what_mcs_heard_is_known_without_an_endpoint() {
    use apm::MavMissionType as T;
    let (relay, sent, _) = relay();
    assert_eq!(relay.known_param(0, "A"), None, "no vehicle yet");
    vehicle_heard(&relay);
    relay.from_vehicle(&vehicle_header(1), &param("A", 0, 2, 1.5));
    assert_eq!(relay.known_param(1, "A").map(|p| p.param_value), Some(1.5));
    assert_eq!(relay.known_param(0, "A").map(|p| p.param_value), Some(1.5), "0: the vehicle heard");
    assert_eq!(relay.known_param(1, "B"), None);
    assert_eq!(relay.known_list(1, T::MAV_MISSION_TYPE_MISSION), None);
    relay.from_vehicle(
        &vehicle_header(2),
        &MavMessage::MISSION_COUNT(apm::MISSION_COUNT_DATA {
            count: 1,
            mission_type: T::MAV_MISSION_TYPE_MISSION,
            ..Default::default()
        }),
    );
    assert_eq!(relay.known_list(1, T::MAV_MISSION_TYPE_MISSION), None, "not complete");
    relay.from_vehicle(
        &vehicle_header(3),
        &MavMessage::MISSION_ITEM_INT(item(0, 410_000_000, T::MAV_MISSION_TYPE_MISSION)),
    );
    assert_eq!(relay.known_list(1, T::MAV_MISSION_TYPE_MISSION).map(|l| l[0].x), Some(410_000_000));
    assert_eq!(relay.known_list(1, T::MAV_MISSION_TYPE_FENCE), None);
    assert!(sent.lock().unwrap().is_empty(), "the vehicle is never asked");
}

#[test]
fn a_blocked_parameter_change_gets_the_vehicles_value_back() {
    let (relay, sent, _) = relay();
    let port = start(&relay, endpoint("a", udp_server(), RelayAccess::Monitor, true));
    let gcs = Gcs::connect(port, 200);
    assert!(registered(&relay));
    vehicle_heard(&relay);
    relay.from_vehicle(&vehicle_header(1), &param("A", 0, 1, 1.0));
    // The vehicle's own PARAM_VALUE is forwarded first: take it, so only the answer is left.
    let forwarded = gcs.recv_until(|_, m| match m {
        MavMessage::PARAM_VALUE(p) => Some(p.param_value),
        _ => None,
    });
    assert_eq!(forwarded, Some(1.0));
    gcs.recv_for(Duration::from_millis(200));
    gcs.send(&MavMessage::PARAM_SET(apm::PARAM_SET_DATA {
        param_value: 9.0,
        target_system: 1,
        target_component: 1,
        param_id: "A".into(),
        param_type: apm::MavParamType::MAV_PARAM_TYPE_REAL32,
    }));
    let v = gcs.recv_until(|_, m| match m {
        MavMessage::PARAM_VALUE(p) => Some(p.param_value),
        _ => None,
    });
    assert_eq!(v, Some(1.0), "the refused set is answered with the vehicle's value");
    assert!(sent.lock().unwrap().is_empty());
}

#[test]
fn missions_read_or_written_by_mcs_answer_a_secondary() {
    use apm::MavMissionType as T;
    let (relay, sent, _) = relay();
    let port = start(&relay, endpoint("a", udp_server(), RelayAccess::Monitor, true));
    let gcs = Gcs::connect(port, 200);
    assert!(registered(&relay));
    vehicle_heard(&relay);
    let count_of = |gcs: &Gcs, mission_type: T| {
        gcs.recv_for(Duration::from_millis(100));
        gcs.send(&MavMessage::MISSION_REQUEST_LIST(apm::MISSION_REQUEST_LIST_DATA {
            target_system: 1,
            target_component: 1,
            mission_type,
        }));
        gcs.recv_until(|_, m| match m {
            MavMessage::MISSION_COUNT(c) if c.mission_type == mission_type => Some(c.count),
            _ => None,
        })
    };

    // MCS downloads the mission: the vehicle's count and items go by.
    relay.from_vehicle(
        &vehicle_header(1),
        &MavMessage::MISSION_COUNT(apm::MISSION_COUNT_DATA {
            count: 2,
            mission_type: T::MAV_MISSION_TYPE_MISSION,
            ..Default::default()
        }),
    );
    relay.from_vehicle(
        &vehicle_header(2),
        &MavMessage::MISSION_ITEM_INT(item(0, 410_000_000, T::MAV_MISSION_TYPE_MISSION)),
    );
    relay.from_vehicle(
        &vehicle_header(3),
        &MavMessage::MISSION_ITEM_INT(item(1, 411_000_000, T::MAV_MISSION_TYPE_MISSION)),
    );
    assert_eq!(count_of(&gcs, T::MAV_MISSION_TYPE_MISSION), Some(2));
    gcs.send(&MavMessage::MISSION_REQUEST_INT(apm::MISSION_REQUEST_INT_DATA {
        seq: 1,
        target_system: 1,
        target_component: 1,
        mission_type: T::MAV_MISSION_TYPE_MISSION,
    }));
    let got = gcs.recv_until(|_, m| match m {
        MavMessage::MISSION_ITEM_INT(i) => Some((i.seq, i.x, i.target_system)),
        _ => None,
    });
    assert_eq!(got, Some((1, 411_000_000, 200)), "addressed to the secondary");
    // The older float request gets degrees.
    gcs.send(&MavMessage::MISSION_REQUEST(apm::MISSION_REQUEST_DATA {
        seq: 0,
        target_system: 1,
        target_component: 1,
        mission_type: T::MAV_MISSION_TYPE_MISSION,
    }));
    let lat = gcs.recv_until(|_, m| match m {
        MavMessage::MISSION_ITEM(i) => Some(i.x),
        _ => None,
    });
    assert!((lat.unwrap() - 41.0).abs() < 1e-5);

    // MCS writes a fence: known once the vehicle accepts it, not before.
    relay.from_ground(
        &mcs_header(),
        &MavMessage::MISSION_COUNT(apm::MISSION_COUNT_DATA {
            count: 1,
            target_system: 1,
            mission_type: T::MAV_MISSION_TYPE_FENCE,
            ..Default::default()
        }),
    );
    let mut fence = item(0, 420_000_000, T::MAV_MISSION_TYPE_FENCE);
    fence.target_system = 1;
    relay.from_ground(&mcs_header(), &MavMessage::MISSION_ITEM_INT(fence));
    gcs.recv_for(Duration::from_millis(100));
    gcs.send(&MavMessage::MISSION_REQUEST_LIST(apm::MISSION_REQUEST_LIST_DATA {
        target_system: 1,
        target_component: 1,
        mission_type: T::MAV_MISSION_TYPE_FENCE,
    }));
    assert!(
        !gcs.recv_for(Duration::from_millis(400))
            .iter()
            .any(|(_, m)| matches!(m, MavMessage::MISSION_COUNT(_)))
    );
    relay.from_vehicle(
        &vehicle_header(4),
        &MavMessage::MISSION_ACK(apm::MISSION_ACK_DATA {
            target_system: 255,
            target_component: 190,
            mission_type: T::MAV_MISSION_TYPE_FENCE,
            ..Default::default()
        }),
    );
    assert_eq!(count_of(&gcs, T::MAV_MISSION_TYPE_FENCE), Some(1));

    // Cleared rally points: an empty list.
    relay.from_ground(
        &mcs_header(),
        &MavMessage::MISSION_CLEAR_ALL(apm::MISSION_CLEAR_ALL_DATA {
            target_system: 1,
            target_component: 1,
            mission_type: T::MAV_MISSION_TYPE_RALLY,
        }),
    );
    relay.from_vehicle(
        &vehicle_header(5),
        &MavMessage::MISSION_ACK(apm::MISSION_ACK_DATA {
            target_system: 255,
            target_component: 190,
            mission_type: T::MAV_MISSION_TYPE_RALLY,
            ..Default::default()
        }),
    );
    assert_eq!(count_of(&gcs, T::MAV_MISSION_TYPE_RALLY), Some(0));

    // The link closes: nothing is known any more.
    relay.clear();
    vehicle_heard(&relay);
    gcs.recv_for(Duration::from_millis(100));
    gcs.send(&MavMessage::MISSION_REQUEST_LIST(apm::MISSION_REQUEST_LIST_DATA {
        target_system: 1,
        target_component: 1,
        mission_type: T::MAV_MISSION_TYPE_MISSION,
    }));
    assert!(
        !gcs.recv_for(Duration::from_millis(400))
            .iter()
            .any(|(_, m)| matches!(m, MavMessage::MISSION_COUNT(_)))
    );
    assert!(sent.lock().unwrap().is_empty());
}

#[test]
fn a_request_for_a_message_mcs_has_is_answered_with_it() {
    let (relay, sent, _) = relay();
    let port = start(&relay, endpoint("a", udp_server(), RelayAccess::Control, true));
    let gcs = Gcs::connect(port, 200);
    assert!(registered(&relay));
    vehicle_heard(&relay);
    relay.from_vehicle(
        &vehicle_header(1),
        &MavMessage::AUTOPILOT_VERSION(apm::AUTOPILOT_VERSION_DATA {
            flight_sw_version: 0x0406_0000,
            ..Default::default()
        }),
    );
    gcs.recv_for(Duration::from_millis(100));
    gcs.send(&MavMessage::COMMAND_LONG(apm::COMMAND_LONG_DATA {
        command: MavCmd::MAV_CMD_REQUEST_MESSAGE,
        param1: apm::AUTOPILOT_VERSION_DATA::ID as f32,
        target_system: 1,
        target_component: 1,
        ..Default::default()
    }));
    let v = gcs.recv_until(|_, m| match m {
        MavMessage::AUTOPILOT_VERSION(v) => Some(v.flight_sw_version),
        _ => None,
    });
    assert_eq!(v, Some(0x0406_0000));
    // One MCS doesn't have goes to the vehicle (control).
    gcs.send(&MavMessage::COMMAND_LONG(apm::COMMAND_LONG_DATA {
        command: MavCmd::MAV_CMD_REQUEST_MESSAGE,
        param1: apm::CAMERA_INFORMATION_DATA::ID as f32,
        target_system: 1,
        target_component: 1,
        ..Default::default()
    }));
    assert!(wait_until(|| sent
        .lock()
        .unwrap()
        .iter()
        .any(|(_, m)| matches!(m, MavMessage::COMMAND_LONG(_)))));
}

#[test]
fn a_secondary_with_mcss_system_id_is_flagged_and_announced_when_it_has_control() {
    let (relay, _, notes) = relay();
    let port = start(&relay, endpoint("a", udp_server(), RelayAccess::Monitor, true));
    let gcs = Gcs::connect(port, gcs_sysid());
    assert!(registered(&relay));
    assert!(relay.status().endpoints[0].clients[0].same_sysid_as_mcs);
    assert!(!notes.lock().unwrap().iter().any(|(sev, _)| *sev == 4), "monitor: shown, not announced");

    let mut ep = endpoint("a", RelayTransport::UdpServer { port, local_only: true }, RelayAccess::Control, true);
    relay
        .configure(&RelayConfig {
            enabled: true,
            endpoints: vec![ep.clone()],
        })
        .unwrap();
    let gcs2 = Gcs::connect(port, gcs_sysid());
    assert!(wait_until(|| notes
        .lock()
        .unwrap()
        .iter()
        .any(|(sev, t)| *sev == 4 && t.contains("system id 255"))));
    gcs2.send(&gcs_heartbeat());
    gcs.send(&gcs_heartbeat());
    std::thread::sleep(Duration::from_millis(200));
    let warnings = notes.lock().unwrap().iter().filter(|(sev, _)| *sev == 4).count();
    assert_eq!(warnings, 2, "once per ground station");
    ep.enabled = false;
    relay
        .configure(&RelayConfig {
            enabled: true,
            endpoints: vec![ep],
        })
        .unwrap();
}

#[test]
fn answers_take_sequence_numbers_of_their_own_so_no_packet_looks_lost() {
    let (relay, _, _) = relay();
    let port = start(&relay, endpoint("a", udp_server(), RelayAccess::Monitor, true));
    let gcs = Gcs::connect(port, 200);
    assert!(registered(&relay));
    vehicle_heard(&relay);
    relay.from_vehicle(&vehicle_header(10), &param("A", 0, 1, 1.0));
    gcs.send(&MavMessage::PARAM_REQUEST_READ(apm::PARAM_REQUEST_READ_DATA {
        param_index: 0,
        target_system: 1,
        target_component: 1,
        ..Default::default()
    }));
    assert!(wait_until(|| relay.status().endpoints[0].clients[0].answered == 1));
    std::thread::sleep(Duration::from_millis(100));
    relay.from_vehicle(&vehicle_header(11), &MavMessage::ATTITUDE(apm::ATTITUDE_DATA::default()));
    relay.from_vehicle(&vehicle_header(13), &MavMessage::ATTITUDE(apm::ATTITUDE_DATA::default())); // 12 lost upstream
    let mut seqs = Vec::new();
    gcs.recv_until(|h, m| {
        if h.system_id == 1 && !matches!(m, MavMessage::HEARTBEAT(_)) {
            seqs.push(h.sequence);
        }
        (seqs.len() == 4).then_some(())
    });
    assert_eq!(
        seqs,
        [10, 11, 12, 14],
        "the answer is 11; the vehicle's 11 and 13 follow, the gap upstream still shows"
    );
}

#[test]
fn tcp_server_serves_clients_and_can_disconnect_one() {
    let (relay, _, _) = relay();
    let port = start(
        &relay,
        endpoint("t", RelayTransport::TcpServer { port: 0, local_only: true }, RelayAccess::Monitor, true),
    );
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream.set_read_timeout(Some(Duration::from_millis(100))).unwrap();
    assert!(wait_until(|| relay.status().endpoints[0].clients.len() == 1));
    relay.from_vehicle(
        &vehicle_header(1),
        &MavMessage::ATTITUDE(apm::ATTITUDE_DATA {
            pitch: 0.5,
            ..Default::default()
        }),
    );
    let mut reader = MavlinkReader::new(stream.try_clone().unwrap());
    let end = Instant::now() + Duration::from_secs(5);
    let mut pitch = None;
    while pitch.is_none() && Instant::now() < end {
        if let Ok((_, MavMessage::ATTITUDE(a))) = reader.read_any_message::<MavMessage>() {
            pitch = Some(a.pitch);
        }
    }
    assert_eq!(pitch, Some(0.5));

    let id = relay.status().endpoints[0].clients[0].id;
    relay.kick("t", id).unwrap();
    assert!(relay.status().endpoints[0].clients.is_empty());
    let mut buf = [0u8; 64];
    let closed = wait_until(|| matches!(stream.read(&mut buf), Ok(0)));
    assert!(closed, "the connection was closed");
    // Its address stays out until the endpoint opens again.
    let _again = TcpStream::connect(("127.0.0.1", port)).unwrap();
    std::thread::sleep(Duration::from_millis(400));
    assert!(relay.status().endpoints[0].clients.is_empty());
}

#[test]
fn udp_client_endpoint_sends_to_its_address_and_hears_only_it() {
    let (relay, sent, _) = relay();
    let gcs_socket = UdpSocket::bind("127.0.0.1:0").unwrap();
    gcs_socket.set_read_timeout(Some(Duration::from_millis(100))).unwrap();
    let gcs_port = gcs_socket.local_addr().unwrap().port();
    start(
        &relay,
        endpoint(
            "u",
            RelayTransport::UdpClient {
                host: "127.0.0.1".into(),
                port: gcs_port,
            },
            RelayAccess::Control,
            false,
        ),
    );
    relay.from_vehicle(
        &vehicle_header(1),
        &MavMessage::ATTITUDE(apm::ATTITUDE_DATA {
            yaw: 1.5,
            ..Default::default()
        }),
    );
    let mut buf = vec![0u8; 65536];
    let end = Instant::now() + Duration::from_secs(5);
    let mut from = None;
    while from.is_none() && Instant::now() < end {
        if let Ok((n, addr)) = gcs_socket.recv_from(&mut buf)
            && let Ok((_, MavMessage::ATTITUDE(a))) = MavlinkReader::new(&buf[..n]).read_any_message::<MavMessage>()
        {
            assert_eq!(a.yaw, 1.5);
            from = Some(addr);
        }
    }
    let relay_addr = from.expect("the stream reached the address");
    let gcs = Gcs {
        socket: gcs_socket,
        to: relay_addr,
        sysid: 200,
    };
    gcs.send(&arm());
    assert!(wait_until(|| !sent.lock().unwrap().is_empty()), "its commands reach the vehicle (control)");
}

#[test]
fn allowed_addresses_keep_others_out() {
    let (relay, _, _) = relay();
    let mut ep = endpoint("a", udp_server(), RelayAccess::Monitor, true);
    ep.allowed_ips = vec!["10.9.8.7".into()];
    let port = start(&relay, ep);
    let _gcs = Gcs::connect(port, 200);
    std::thread::sleep(Duration::from_millis(300));
    assert!(relay.status().endpoints[0].clients.is_empty());

    let mut bad = endpoint("b", udp_server(), RelayAccess::Monitor, true);
    bad.allowed_ips = vec!["not an address".into()];
    assert!(
        relay
            .configure(&RelayConfig {
                enabled: true,
                endpoints: vec![bad]
            })
            .unwrap_err()
            .contains("not an IP address")
    );
}

#[test]
fn a_port_in_use_is_reported_and_tried_again_on_the_next_configure() {
    let (relay, _, notes) = relay();
    let taken = UdpSocket::bind("127.0.0.1:0").unwrap();
    let port = taken.local_addr().unwrap().port();
    let ep = endpoint("a", RelayTransport::UdpServer { port, local_only: true }, RelayAccess::Monitor, true);
    let config = RelayConfig {
        enabled: true,
        endpoints: vec![ep],
    };
    let status = relay.configure(&config).unwrap();
    assert!(!status.endpoints[0].running);
    assert!(
        status.endpoints[0].error.as_deref().unwrap_or("").contains("in use"),
        "{:?}",
        status.endpoints[0].error
    );
    assert!(notes.lock().unwrap().iter().any(|(_, t)| t.contains("could not open")));
    drop(taken);
    assert!(relay.configure(&config).unwrap().endpoints[0].running);
    // Off: nothing runs.
    assert!(relay.configure(&RelayConfig { enabled: false, ..config }).unwrap().endpoints.is_empty());
}

fn param_data(name: &str, index: u16, count: u16, value: f32) -> apm::PARAM_VALUE_DATA {
    match param(name, index, count, value) {
        MavMessage::PARAM_VALUE(p) => p,
        _ => unreachable!(),
    }
}

/// The parameter values a secondary gets for a list request, in order, until `n` arrive.
fn list_values(gcs: &Gcs, n: usize) -> Vec<(String, f32)> {
    gcs.recv_for(Duration::from_millis(100));
    gcs.send(&MavMessage::PARAM_REQUEST_LIST(apm::PARAM_REQUEST_LIST_DATA {
        target_system: 1,
        target_component: 1,
    }));
    let mut values = Vec::new();
    gcs.recv_until(|_, m| {
        if let MavMessage::PARAM_VALUE(p) = m {
            values.push((id_str(&p.param_id), p.param_value));
        }
        (values.len() == n).then_some(())
    });
    values
}

#[test]
fn parameters_mcs_read_by_ftp_answer_a_secondary_and_later_changes_update_them() {
    let (relay, sent, _) = relay();
    let port = start(&relay, endpoint("a", udp_server(), RelayAccess::Monitor, true));
    let gcs = Gcs::connect(port, 200);
    assert!(registered(&relay));
    vehicle_heard(&relay);
    relay.params_read(1, 1, vec![param_data("A", 0, 2, 1.0), param_data("B", 1, 2, 2.0)]);
    assert_eq!(list_values(&gcs, 2), [("A".to_string(), 1.0), ("B".to_string(), 2.0)]);
    // A change the vehicle reports (its own index, which FTP's order needn't match): by name.
    relay.from_vehicle(&vehicle_header(1), &param("B", 7, 2, 5.0));
    assert_eq!(list_values(&gcs, 2), [("A".to_string(), 1.0), ("B".to_string(), 5.0)]);
    assert!(sent.lock().unwrap().is_empty());
}

#[test]
fn a_parameter_list_being_sent_stops_when_the_link_closes() {
    let (relay, _, _) = relay();
    let port = start(&relay, endpoint("a", udp_server(), RelayAccess::Monitor, true));
    let gcs = Gcs::connect(port, 200);
    assert!(registered(&relay));
    vehicle_heard(&relay);
    const N: u16 = 1500;
    relay.params_read(1, 1, (0..N).map(|i| param_data(&format!("P{i}"), i, N, i as f32)).collect());
    gcs.recv_for(Duration::from_millis(100));
    gcs.send(&MavMessage::PARAM_REQUEST_LIST(apm::PARAM_REQUEST_LIST_DATA {
        target_system: 1,
        target_component: 1,
    }));
    let first = gcs.recv_until(|_, m| matches!(m, MavMessage::PARAM_VALUE(_)).then_some(()));
    assert!(first.is_some());
    relay.clear();
    let after: usize = gcs
        .recv_for(Duration::from_millis(300))
        .iter()
        .filter(|(_, m)| matches!(m, MavMessage::PARAM_VALUE(_)))
        .count();
    assert!(after < N as usize - 1, "the rest of the old link's list is dropped ({after} came)");
    let later = gcs
        .recv_for(Duration::from_millis(300))
        .iter()
        .filter(|(_, m)| matches!(m, MavMessage::PARAM_VALUE(_)))
        .count();
    assert_eq!(later, 0);
}

#[test]
fn a_new_allowed_address_list_disconnects_who_it_leaves_out() {
    let (relay, _, notes) = relay();
    let mut ep = endpoint("a", udp_server(), RelayAccess::Monitor, true);
    let port = start(&relay, ep.clone());
    let _gcs = Gcs::connect(port, 200);
    assert!(registered(&relay));
    // Same transport: the endpoint stays open and checks who it has against the new list.
    ep.allowed_ips = vec!["10.9.8.7".into()];
    relay
        .configure(&RelayConfig {
            enabled: true,
            endpoints: vec![ep.clone()],
        })
        .unwrap();
    assert!(relay.status().endpoints[0].clients.is_empty());
    assert!(notes.lock().unwrap().iter().any(|(_, t)| t.contains("no longer allowed")));
    // A list that isn't valid never keeps the relay from being turned off.
    ep.allowed_ips = vec!["not an address".into()];
    assert!(
        relay
            .configure(&RelayConfig {
                enabled: false,
                endpoints: vec![ep.clone()]
            })
            .unwrap()
            .endpoints
            .is_empty()
    );
    ep.enabled = false;
    assert!(
        relay
            .configure(&RelayConfig {
                enabled: true,
                endpoints: vec![ep]
            })
            .is_ok()
    );
}

#[test]
fn a_mission_count_that_contradicts_the_known_list_withdraws_it() {
    use apm::MavMissionType as T;
    let (relay, _, _) = relay();
    let port = start(&relay, endpoint("a", udp_server(), RelayAccess::Monitor, true));
    let gcs = Gcs::connect(port, 200);
    assert!(registered(&relay));
    vehicle_heard(&relay);
    let count = |gcs: &Gcs| {
        gcs.recv_for(Duration::from_millis(100));
        gcs.send(&MavMessage::MISSION_REQUEST_LIST(apm::MISSION_REQUEST_LIST_DATA {
            target_system: 1,
            target_component: 1,
            mission_type: T::MAV_MISSION_TYPE_MISSION,
        }));
        gcs.recv_for(Duration::from_millis(400)).iter().find_map(|(_, m)| match m {
            MavMessage::MISSION_COUNT(c) => Some(c.count),
            _ => None,
        })
    };
    relay.from_vehicle(
        &vehicle_header(1),
        &MavMessage::MISSION_COUNT(apm::MISSION_COUNT_DATA {
            count: 1,
            mission_type: T::MAV_MISSION_TYPE_MISSION,
            ..Default::default()
        }),
    );
    relay.from_vehicle(
        &vehicle_header(2),
        &MavMessage::MISSION_ITEM_INT(item(0, 410_000_000, T::MAV_MISSION_TYPE_MISSION)),
    );
    assert_eq!(count(&gcs), Some(1));
    // Another station reads a list of 3: the old one of 1 is no longer the vehicle's.
    relay.from_vehicle(
        &vehicle_header(3),
        &MavMessage::MISSION_COUNT(apm::MISSION_COUNT_DATA {
            count: 3,
            mission_type: T::MAV_MISSION_TYPE_MISSION,
            ..Default::default()
        }),
    );
    assert_eq!(count(&gcs), None);
}

#[test]
fn only_the_ack_to_the_uploading_station_makes_its_mission_known() {
    use apm::MavMissionType as T;
    let (relay, _, _) = relay();
    let port = start(&relay, endpoint("a", udp_server(), RelayAccess::Monitor, true));
    let gcs = Gcs::connect(port, 200);
    assert!(registered(&relay));
    vehicle_heard(&relay);
    let fence = |gcs: &Gcs| {
        gcs.recv_for(Duration::from_millis(100));
        gcs.send(&MavMessage::MISSION_REQUEST_LIST(apm::MISSION_REQUEST_LIST_DATA {
            target_system: 1,
            target_component: 1,
            mission_type: T::MAV_MISSION_TYPE_FENCE,
        }));
        gcs.recv_for(Duration::from_millis(400)).iter().find_map(|(_, m)| match m {
            MavMessage::MISSION_COUNT(c) => Some(c.count),
            _ => None,
        })
    };
    relay.from_ground(
        &mcs_header(),
        &MavMessage::MISSION_COUNT(apm::MISSION_COUNT_DATA {
            count: 1,
            target_system: 1,
            mission_type: T::MAV_MISSION_TYPE_FENCE,
            ..Default::default()
        }),
    );
    let mut point = item(0, 420_000_000, T::MAV_MISSION_TYPE_FENCE);
    point.target_system = 1;
    // An item from another station isn't part of MCS's upload.
    relay.from_ground(
        &MavHeader {
            system_id: 200,
            component_id: 190,
            sequence: 0,
        },
        &MavMessage::MISSION_ITEM_INT(point.clone()),
    );
    relay.from_ground(&mcs_header(), &MavMessage::MISSION_ITEM_INT(point));
    // The vehicle accepts another station's operation: MCS's upload is still waiting.
    relay.from_vehicle(
        &vehicle_header(1),
        &MavMessage::MISSION_ACK(apm::MISSION_ACK_DATA {
            target_system: 200,
            target_component: 190,
            mission_type: T::MAV_MISSION_TYPE_FENCE,
            ..Default::default()
        }),
    );
    assert_eq!(fence(&gcs), None);
    relay.from_vehicle(
        &vehicle_header(2),
        &MavMessage::MISSION_ACK(apm::MISSION_ACK_DATA {
            target_system: 255,
            target_component: 190,
            mission_type: T::MAV_MISSION_TYPE_FENCE,
            ..Default::default()
        }),
    );
    assert_eq!(fence(&gcs), Some(1));
}
