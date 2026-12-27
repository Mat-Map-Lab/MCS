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
    relay.received(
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
    relay.received(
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
    relay.received(&vehicle_header(1), &param("A", 0, 3, 1.0));
    gcs.recv_for(Duration::from_millis(200));
    gcs.send(&list);
    let got = gcs.recv_for(Duration::from_millis(500));
    assert!(!got.iter().any(|(_, m)| matches!(m, MavMessage::PARAM_VALUE(_))));
    assert!(
        got.iter()
            .any(|(_, m)| matches!(m, MavMessage::STATUSTEXT(t) if t.text.to_str().unwrap_or("").contains("params")))
    );

    relay.received(&vehicle_header(2), &param("B", 1, 3, 2.0));
    relay.received(&vehicle_header(3), &param("C", 2, 3, 3.0));
    // A value changed afterwards (an answer to a set has no index): the list carries it.
    relay.received(&vehicle_header(4), &param("B", u16::MAX, 3, 5.0));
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

#[test]
fn a_blocked_parameter_change_gets_the_vehicles_value_back() {
    let (relay, sent, _) = relay();
    let port = start(&relay, endpoint("a", udp_server(), RelayAccess::Monitor, true));
    let gcs = Gcs::connect(port, 200);
    assert!(registered(&relay));
    vehicle_heard(&relay);
    relay.received(&vehicle_header(1), &param("A", 0, 1, 1.0));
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
    relay.received(
        &vehicle_header(1),
        &MavMessage::MISSION_COUNT(apm::MISSION_COUNT_DATA {
            count: 2,
            mission_type: T::MAV_MISSION_TYPE_MISSION,
            ..Default::default()
        }),
    );
    relay.received(
        &vehicle_header(2),
        &MavMessage::MISSION_ITEM_INT(item(0, 410_000_000, T::MAV_MISSION_TYPE_MISSION)),
    );
    relay.received(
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
    relay.sent(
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
    relay.sent(&mcs_header(), &MavMessage::MISSION_ITEM_INT(fence));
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
    relay.received(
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
    relay.sent(
        &mcs_header(),
        &MavMessage::MISSION_CLEAR_ALL(apm::MISSION_CLEAR_ALL_DATA {
            target_system: 1,
            target_component: 1,
            mission_type: T::MAV_MISSION_TYPE_RALLY,
        }),
    );
    relay.received(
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
    relay.cleared();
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
    relay.received(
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
    relay.received(&vehicle_header(10), &param("A", 0, 1, 1.0));
    gcs.send(&MavMessage::PARAM_REQUEST_READ(apm::PARAM_REQUEST_READ_DATA {
        param_index: 0,
        target_system: 1,
        target_component: 1,
        ..Default::default()
    }));
    assert!(wait_until(|| relay.status().endpoints[0].clients[0].answered == 1));
    std::thread::sleep(Duration::from_millis(100));
    relay.received(&vehicle_header(11), &MavMessage::ATTITUDE(apm::ATTITUDE_DATA::default()));
    relay.received(&vehicle_header(13), &MavMessage::ATTITUDE(apm::ATTITUDE_DATA::default())); // 12 lost upstream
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
    relay.received(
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
    relay.received(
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
    relay.received(&vehicle_header(1), &param("B", 7, 2, 5.0));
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
    relay.cleared();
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
    relay.received(
        &vehicle_header(1),
        &MavMessage::MISSION_COUNT(apm::MISSION_COUNT_DATA {
            count: 1,
            mission_type: T::MAV_MISSION_TYPE_MISSION,
            ..Default::default()
        }),
    );
    relay.received(
        &vehicle_header(2),
        &MavMessage::MISSION_ITEM_INT(item(0, 410_000_000, T::MAV_MISSION_TYPE_MISSION)),
    );
    assert_eq!(count(&gcs), Some(1));
    // Another station reads a list of 3: the old one of 1 is no longer the vehicle's.
    relay.received(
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
    relay.sent(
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
    relay.sent(
        &MavHeader {
            system_id: 200,
            component_id: 190,
            sequence: 0,
        },
        &MavMessage::MISSION_ITEM_INT(point.clone()),
    );
    relay.sent(&mcs_header(), &MavMessage::MISSION_ITEM_INT(point));
    // The vehicle accepts another station's operation: MCS's upload is still waiting.
    relay.received(
        &vehicle_header(1),
        &MavMessage::MISSION_ACK(apm::MISSION_ACK_DATA {
            target_system: 200,
            target_component: 190,
            mission_type: T::MAV_MISSION_TYPE_FENCE,
            ..Default::default()
        }),
    );
    assert_eq!(fence(&gcs), None);
    relay.received(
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

// ------------------------------------------------------------------ web browsers

static PAGE: &[PageFile] = &[
    PageFile {
        name: "index.html",
        br: &[139, 3, 128, 116, 104, 101, 32, 112, 97, 103, 101, 3],
    },
    PageFile {
        name: "mcs-1.wasm",
        br: &[27, 10, 0, 248, 165, 65, 202, 208, 232, 68, 41, 129, 197, 9],
    },
];

fn web() -> RelayTransport {
    RelayTransport::Web { port: 0, local_only: true }
}

trait Wired: Read + Write {}
impl<T: Read + Write> Wired for T {}

thread_local! {
    /// The fingerprint this test's browsers trust; None: plain HTTP.
    static TRUSTED: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

/// From here on this test's endpoints for this PC are encrypted too.
fn encrypt(relay: &Relay) {
    relay.core.always_encrypted.store(true, Ordering::Relaxed);
}

/// Start a web browser endpoint, and trust its certificate if it has one.
fn start_web(relay: &Relay, ep: RelayEndpoint) -> u16 {
    let port = start(relay, ep);
    TRUSTED.set(relay.status().endpoints[0].fingerprint.clone());
    port
}

/// The address a browser shows.
fn own(port: u16) -> String {
    let s = if TRUSTED.with_borrow(Option::is_some) { "s" } else { "" };
    format!("http{s}://127.0.0.1:{port}")
}

/// Trusts the one certificate with this fingerprint, as a user who compared it.
#[derive(Debug)]
struct Pinned(String, rustls::crypto::CryptoProvider);

impl rustls::client::danger::ServerCertVerifier for Pinned {
    fn verify_server_cert(
        &self,
        cert: &rustls::pki_types::CertificateDer<'_>,
        _: &[rustls::pki_types::CertificateDer<'_>],
        _: &rustls::pki_types::ServerName<'_>,
        _: &[u8],
        _: rustls::pki_types::UnixTime,
    ) -> Result<rustls::client::danger::ServerCertVerified, rustls::Error> {
        let hash = aws_lc_rs::digest::digest(&aws_lc_rs::digest::SHA256, cert);
        let of = hash.as_ref().iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(":");
        if of == self.0 {
            Ok(rustls::client::danger::ServerCertVerified::assertion())
        } else {
            Err(rustls::Error::General("another certificate".into()))
        }
    }

    fn verify_tls12_signature(
        &self,
        _: &[u8],
        _: &rustls::pki_types::CertificateDer<'_>,
        _: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        Err(rustls::Error::General("TLS 1.2".into()))
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &rustls::pki_types::CertificateDer<'_>,
        dss: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(message, cert, dss, &self.1.signature_verification_algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
        self.1.signature_verification_algorithms.supported_schemes()
    }
}

fn connect(port: u16, timeout: Duration) -> Box<dyn Wired> {
    let tcp = TcpStream::connect(("127.0.0.1", port)).unwrap();
    tcp.set_read_timeout(Some(timeout)).unwrap();
    let Some(trusted) = TRUSTED.with_borrow(Clone::clone) else {
        return Box::new(tcp);
    };
    let provider = rustls::crypto::aws_lc_rs::default_provider();
    let config = rustls::ClientConfig::builder_with_provider(Arc::new(provider.clone()))
        .with_safe_default_protocol_versions()
        .unwrap()
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(Pinned(trusted, provider)))
        .with_no_client_auth();
    let tls = rustls::ClientConnection::new(Arc::new(config), "127.0.0.1".try_into().unwrap()).unwrap();
    Box::new(rustls::StreamOwned::new(tls, tcp))
}

/// One request of a browser's; the whole answer.
fn ask(port: u16, method: &str, path: &str, origin: &str, cookie: &str, body: &str) -> String {
    let mut s = connect(port, Duration::from_secs(5));
    let n = body.len();
    let request = format!("{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nOrigin: {origin}\r\nCookie: {cookie}\r\nContent-Length: {n}\r\n\r\n{body}");
    s.write_all(request.as_bytes()).unwrap();
    let mut got = Vec::new();
    s.read_to_end(&mut got).unwrap();
    String::from_utf8_lossy(&got).into_owned()
}

/// Paired with the code MCS shows: the browser's cookie.
fn pair(relay: &Relay, port: u16) -> String {
    let code = relay.status().endpoints[0].pairing_code.clone().unwrap();
    let a = ask(port, "POST", "/pair", &own(port), "", &format!("code={code}"));
    assert!(a.starts_with("HTTP/1.1 303 ") && a.contains("HttpOnly; SameSite=Strict"), "{a}");
    let cookie = a.split("Set-Cookie: ").nth(1).unwrap();
    cookie.split(';').next().unwrap().to_string()
}

/// A page's link.
struct Page {
    tcp: Box<dyn Wired>,
    raw: Vec<u8>,
}

impl Page {
    fn open(port: u16, origin: &str, cookie: &str) -> Result<Page, String> {
        let mut tcp = connect(port, Duration::from_millis(100));
        let key = "dGhlIHNhbXBsZSBub25jZQ==";
        let head = format!(
            "GET /link HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nOrigin: {origin}\r\nCookie: {cookie}\r\nUpgrade: websocket\r\nSec-WebSocket-Key: {key}\r\n\r\n"
        );
        tcp.write_all(head.as_bytes()).unwrap();
        let mut p = Page { tcp, raw: Vec::new() };
        let mut end = None;
        assert!(wait_until(|| {
            p.fill();
            end = p.raw.windows(4).position(|w| w == b"\r\n\r\n");
            end.is_some()
        }));
        let head: Vec<u8> = p.raw.drain(..end.unwrap() + 4).collect();
        let head = String::from_utf8(head).unwrap();
        if !head.starts_with("HTTP/1.1 101 ") {
            return Err(head);
        }
        assert!(head.contains("s3pPLMBiTxaQ9kYGzzhZRbK+xOo="), "{head}");
        Ok(p)
    }

    /// False: closed.
    fn fill(&mut self) -> bool {
        let mut buf = [0; 4096];
        match self.tcp.read(&mut buf) {
            Ok(0) => false,
            Ok(n) => {
                self.raw.extend_from_slice(&buf[..n]);
                true
            }
            Err(e) => matches!(e.kind(), io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock),
        }
    }

    /// The next message, its kind first; None: closed, or nothing for seconds.
    fn next(&mut self) -> Option<(u8, Vec<u8>)> {
        let end = Instant::now() + Duration::from_secs(5);
        while Instant::now() < end {
            if let [kind, n, rest @ ..] = self.raw.as_slice() {
                let (n, at) = if *n == 126 && rest.len() >= 2 {
                    (usize::from(rest[0]) << 8 | usize::from(rest[1]), 4)
                } else {
                    (usize::from(*n), 2)
                };
                if self.raw.len() >= at + n && n != 126 {
                    let found = (*kind & 0x0f, self.raw[at..at + n].to_vec());
                    self.raw.drain(..at + n);
                    return Some(found);
                }
            }
            if !self.fill() {
                return None;
            }
        }
        None
    }

    fn said(&mut self) -> Option<Said> {
        loop {
            match self.next()? {
                (1, text) => return serde_json::from_slice(&text).ok(),
                (8, _) => return None,
                _ => {}
            }
        }
    }

    fn heard(&mut self) -> Option<(MavHeader, MavMessage)> {
        loop {
            match self.next()? {
                (2, bytes) => return MavlinkReader::new(bytes.as_slice()).read_any_message().ok(),
                (8, _) => return None,
                _ => {}
            }
        }
    }

    /// As system `sysid`, or so it says.
    fn send(&mut self, sysid: u8, m: &MavMessage) {
        let mut bytes = Vec::new();
        mavlink::write_v2_msg(
            &mut bytes,
            MavHeader {
                system_id: sysid.into(),
                component_id: 190,
                sequence: 0,
            },
            m,
        )
        .unwrap();
        // Masked with zeros: allowed, and as it was.
        let mut frame = vec![0x82, 0x80 | bytes.len() as u8, 0, 0, 0, 0];
        frame.extend(bytes);
        self.tcp.write_all(&frame).unwrap();
    }
}

#[test]
fn a_browser_gets_the_page_only_with_the_code() {
    let (relay, _, notes) = relay();
    the_page_only_with_the_code(&relay, &notes);
}

#[test]
fn a_browser_gets_the_page_encrypted() {
    let (relay, _, notes) = relay();
    encrypt(&relay);
    the_page_only_with_the_code(&relay, &notes);
}

fn the_page_only_with_the_code(relay: &Relay, notes: &Notes) {
    let port = start_web(relay, endpoint("w", web(), RelayAccess::Control, true));
    let own = own(port);
    let get = |path: &str, cookie: &str| ask(port, "GET", path, &own, cookie, "");
    assert!(get("/", "").contains("pairing code"));
    assert!(get("/mcs-1.wasm", "").starts_with("HTTP/1.1 403 "));
    assert!(ask(port, "POST", "/pair", &own, "", "code=nothing").starts_with("HTTP/1.1 403 "));
    let code = relay.status().endpoints[0].pairing_code.clone().unwrap();
    let elsewhere = ask(port, "POST", "/pair", "http://bad.example", "", &format!("code={code}"));
    assert!(elsewhere.starts_with("HTTP/1.1 403 ") && !elsewhere.contains("Set-Cookie"), "{elsewhere}");

    let cookie = pair(relay, port);
    assert!(get("/", &cookie).starts_with("HTTP/1.1 503 "), "built without a page");
    relay.set_page(PAGE);
    let page = get("/", &cookie);
    assert!(
        !page.contains("Content-Encoding") && page.contains("X-Frame-Options: DENY") && page.ends_with("the page"),
        "{page}"
    );
    let program = get("/mcs-1.wasm", &cookie);
    assert!(
        program.contains("application/wasm") && program.contains("immutable") && program.ends_with("the program"),
        "{program}"
    );
    let request = format!("GET / HTTP/1.1\r\nHost: x\r\nAccept-Encoding: gzip, br\r\nCookie: {cookie}\r\n\r\n");
    let mut s = connect(port, Duration::from_secs(5));
    s.write_all(request.as_bytes()).unwrap();
    let mut packed = Vec::new();
    s.read_to_end(&mut packed).unwrap();
    assert!(String::from_utf8_lossy(&packed).contains("Content-Encoding: br\r\n") && packed.ends_with(PAGE[0].br));
    assert!(get("/../Cargo.toml", &cookie).starts_with("HTTP/1.1 404 "));

    // The descriptions of a vehicle's parameters: for a paired browser, of a vehicle MCS has them for.
    assert!(get("/param-docs/1", &cookie).starts_with("HTTP/1.1 404 "), "none given");
    relay.set_param_docs(Arc::new(|sysid| (sysid == 1).then(|| b"{\"of\":1}".to_vec())));
    assert!(get("/param-docs/1", "").starts_with("HTTP/1.1 403 "));
    let docs = get("/param-docs/1", &cookie);
    assert!(docs.contains("application/json") && docs.ends_with("{\"of\":1}"), "{docs}");
    for other in ["2", "256", "", "../1"] {
        assert!(get(&format!("/param-docs/{other}"), &cookie).starts_with("HTTP/1.1 404 "), "{other}");
    }

    for _ in 0..5 {
        ask(port, "POST", "/pair", &own, "", "code=0");
    }
    assert_ne!(relay.status().endpoints[0].pairing_code.as_deref(), Some(code.as_str()));
    // Said just after the browser has its answer.
    let said = || notes.lock().unwrap().iter().any(|n| n.1.contains("wrong pairing codes"));
    assert!(wait_until(said));
}

#[test]
fn a_browser_is_a_ground_station_with_an_id_of_its_own() {
    let (relay, sent, _) = relay();
    a_browser_is_a_ground_station(&relay, &sent);
}

#[test]
fn a_browser_is_a_ground_station_over_an_encrypted_link_too() {
    let (relay, sent, _) = relay();
    encrypt(&relay);
    a_browser_is_a_ground_station(&relay, &sent);
}

fn a_browser_is_a_ground_station(relay: &Relay, sent: &Sent) {
    let monitor = endpoint("w", web(), RelayAccess::Monitor, true);
    let port = start_web(relay, monitor.clone());
    let own = own(port);
    vehicle_heard(relay);

    assert_eq!(Page::open(port, &own, "").unwrap().said(), Some(Said::Unpaired));
    let cookie = pair(relay, port);
    assert!(Page::open(port, "http://bad.example", &cookie).is_err(), "another website's page");

    let id = |p: &mut Page| match p.said() {
        Some(Said::Station { sysid, access, .. }) => (sysid, access),
        other => panic!("{other:?}"),
    };
    let (mut a, mut b) = (Page::open(port, &own, &cookie).unwrap(), Page::open(port, &own, &cookie).unwrap());
    let (of_a, of_b) = (id(&mut a), id(&mut b));
    assert_eq!((of_a.1, of_b.1), (RelayAccess::Monitor, RelayAccess::Monitor));
    assert!(
        of_a.0 != of_b.0 && ![1, gcs_sysid()].contains(&of_a.0) && of_b.0 != gcs_sysid(),
        "{of_a:?} {of_b:?}"
    );
    let a_id = of_a.0;
    assert!(wait_until(|| relay.status().endpoints[0].clients.len() == 2));

    vehicle_heard(relay);
    assert!(matches!(a.heard(), Some((h, MavMessage::HEARTBEAT(_))) if h.system_id == 1));

    // Watching: refused at once, and nothing reaches the vehicle.
    a.send(a_id, &gcs_heartbeat());
    a.send(a_id, &arm());
    let refused = loop {
        match a.heard() {
            Some((_, MavMessage::COMMAND_ACK(k))) => break k,
            Some(_) => {}
            None => panic!("no answer"),
        }
    };
    assert_eq!(refused.result, apm::MavResult::MAV_RESULT_DENIED);
    assert!(sent.lock().unwrap().is_empty());

    // With control its commands go out, under its own id whatever it writes; its heartbeat never.
    let control = RelayEndpoint {
        access: RelayAccess::Control,
        ..monitor.clone()
    };
    relay
        .configure(&RelayConfig {
            enabled: true,
            endpoints: vec![control],
        })
        .unwrap();
    assert!(wait_until(|| id(&mut a) == (a_id, RelayAccess::Control)), "the page is told");
    a.send(gcs_sysid(), &gcs_heartbeat());
    a.send(gcs_sysid(), &arm());
    assert!(wait_until(|| !sent.lock().unwrap().is_empty()));
    {
        let sent = sent.lock().unwrap();
        assert!(
            matches!(sent.as_slice(), [(h, MavMessage::COMMAND_LONG(_))] if h.system_id == u32::from(a_id)),
            "{sent:?}"
        );
    }

    // Taken back: at once.
    relay
        .configure(&RelayConfig {
            enabled: true,
            endpoints: vec![monitor],
        })
        .unwrap();
    a.send(a_id, &arm());
    assert!(!wait_until_for(Duration::from_millis(400), || sent.lock().unwrap().len() > 1));

    // Disconnected: neither its link nor its session goes on.
    let of = relay.status().endpoints[0].clients[0].id;
    relay.kick("w", of).unwrap();
    assert!(wait_until(|| a.next().is_none_or(|m| m.0 == 8)));
    assert!(TcpStream::connect(("127.0.0.1", port)).is_err() || Page::open_refused(port, &own, &cookie));
}

#[test]
fn a_browser_never_gets_the_id_of_a_ground_station_already_heard() {
    let (relay, _, _) = relay();
    let port = start_web(&relay, endpoint("w", web(), RelayAccess::Monitor, true));
    relay.core.heard.lock().unwrap().insert(254);
    let cookie = pair(&relay, port);
    let mut p = Page::open(port, &own(port), &cookie).unwrap();
    assert!(matches!(p.said(), Some(Said::Station { sysid: 253, .. })));

    // One is still given when every id was heard.
    relay.core.heard.lock().unwrap().extend(200..=254);
    let mut p = Page::open(port, &own(port), &cookie).unwrap();
    assert!(matches!(p.said(), Some(Said::Station { sysid: 254, .. })));
}

#[test]
fn a_ground_stations_id_is_noted() {
    let (relay, _, _) = relay();
    let port = start(&relay, endpoint("a", udp_server(), RelayAccess::Monitor, true));
    let _gcs = Gcs::connect(port, 254);
    assert!(wait_until(|| relay.core.heard.lock().unwrap().contains(&254)));
}

#[test]
fn a_page_learns_that_the_vehicles_link_changed_and_that_mcs_is_there() {
    let (relay, _, _) = relay();
    let port = start_web(&relay, endpoint("w", web(), RelayAccess::Monitor, true));
    let cookie = pair(&relay, port);
    let mut p = Page::open(port, &own(port), &cookie).unwrap();
    let epoch = |s| match s {
        Some(Said::Station { epoch, .. }) => epoch,
        other => panic!("{other:?}"),
    };
    let first = epoch(p.said());
    assert_eq!(epoch(p.said()), first, "said again without any telemetry");
    relay.cleared();
    assert!(wait_until(|| epoch(p.said()) != first));
    drop(relay);
    assert!(wait_until(|| p.next().is_none()), "the endpoint closed");
}

#[test]
fn a_page_never_gets_the_old_links_telemetry_after_the_new_links_epoch() {
    let (relay, _, _) = relay();
    let port = start_web(&relay, endpoint("w", web(), RelayAccess::Monitor, true));
    let cookie = pair(&relay, port);
    let mut p = Page::open(port, &own(port), &cookie).unwrap();
    let Some(Said::Station { epoch: first, .. }) = p.said() else {
        panic!("no station")
    };
    assert!(wait_until(|| relay.status().endpoints[0].clients.len() == 1));
    let from = |system_id| MavHeader {
        system_id,
        ..vehicle_header(0)
    };
    // More than the writer sends at once: some still wait when the link changes.
    for _ in 0..1500 {
        relay.received(&from(1), &gcs_heartbeat());
    }
    relay.cleared();
    relay.received(&from(2), &gcs_heartbeat());
    let mut now = first;
    loop {
        match p.next() {
            Some((1, text)) => {
                if let Ok(Said::Station { epoch, .. }) = serde_json::from_slice(&text) {
                    now = epoch;
                }
            }
            Some((2, bytes)) => {
                let (h, _) = MavlinkReader::new(bytes.as_slice()).read_any_message::<MavMessage>().unwrap();
                assert_eq!(h.system_id == 2, now != first, "system {} in epoch {now}", h.system_id);
                if h.system_id == 2 {
                    break;
                }
            }
            other => panic!("{other:?}"),
        }
    }
}

#[test]
fn an_encrypted_endpoint_speaks_nothing_else() {
    let (relay, _, _) = relay();
    encrypt(&relay);
    let port = start_web(&relay, endpoint("w", web(), RelayAccess::Monitor, true));
    let cookie = pair(&relay, port);
    assert!(cookie.starts_with("__Host-"), "{cookie}");
    let http = format!("http://127.0.0.1:{port}");
    assert!(Page::open(port, &http, &cookie).is_err(), "a page that wasn't encrypted");

    let trusted = TRUSTED.take();
    let to = ask(port, "GET", "/x?y", &http, &cookie, "");
    assert!(
        to.starts_with("HTTP/1.1 307 ") && to.contains(&format!("Location: https://127.0.0.1:{port}/x\r\n")),
        "{to}"
    );
    let code = relay.status().endpoints[0].pairing_code.clone().unwrap();
    let paired = ask(port, "POST", "/pair", &http, "", &format!("code={code}"));
    assert!(paired.starts_with("HTTP/1.1 400 ") && !paired.contains("Set-Cookie"), "{paired}");

    // Another certificate isn't taken for this one's.
    TRUSTED.set(trusted.map(|t| t.replace(':', "-")));
    let mut other = connect(port, Duration::from_secs(5));
    assert!(other.write_all(b"GET / HTTP/1.1\r\n\r\n").and_then(|()| other.read(&mut [0; 9])).is_err());
}

#[test]
fn a_connection_that_never_says_anything_holds_up_no_closing() {
    let (relay, _, _) = relay();
    encrypt(&relay);
    let port = start_web(&relay, endpoint("w", web(), RelayAccess::Monitor, true));
    let silent = TcpStream::connect(("127.0.0.1", port)).unwrap();
    let mut begun = TcpStream::connect(("127.0.0.1", port)).unwrap();
    begun.write_all(&[0x16, 3, 1]).unwrap();
    std::thread::sleep(Duration::from_millis(100));
    let at = Instant::now();
    drop(relay);
    assert!(at.elapsed() < Duration::from_secs(4), "{:?}", at.elapsed());
    drop((silent, begun));
}

fn wait_until_for(time: Duration, mut f: impl FnMut() -> bool) -> bool {
    let end = Instant::now() + time;
    while Instant::now() < end {
        if f() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    false
}

impl Page {
    /// Closed without an answer: its address is kept out.
    fn open_refused(port: u16, origin: &str, cookie: &str) -> bool {
        let Ok(mut s) = TcpStream::connect(("127.0.0.1", port)) else { return true };
        let _ = s.set_read_timeout(Some(Duration::from_secs(5)));
        let _ = write!(s, "GET / HTTP/1.1\r\nHost: x\r\nOrigin: {origin}\r\nCookie: {cookie}\r\n\r\n");
        let mut got = Vec::new();
        let _ = s.read_to_end(&mut got);
        got.is_empty()
    }
}
