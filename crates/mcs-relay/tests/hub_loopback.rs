//! The relay on a real Hub, with a fake vehicle on 127.0.0.1: what the Hub tells its LinkTap.

#[path = "../../mcs-vehicle/tests/common/mod.rs"]
mod common;

use std::net::TcpListener;
use std::time::Duration;

use common::{fake_vehicle, listen, wait_for};
use mcs_relay::{Relay, RelayAccess, RelayConfig, RelayEndpoint, RelayTransport};
use mcs_vehicle::hub::Hub;
use mcs_vehicle::mavlink::dialects::ardupilotmega::{self as apm, MavMessage};
use mcs_vehicle::mavlink::{Connection, MavConnection, MavHeader};

const VEHICLE: MavHeader = header(1, 1);
const OTHER_GCS: MavHeader = header(200, 190);

const fn header(system_id: u32, component_id: u8) -> MavHeader {
    MavHeader {
        system_id,
        component_id,
        sequence: 0,
    }
}

fn heartbeat() -> MavMessage {
    MavMessage::HEARTBEAT(apm::HEARTBEAT_DATA {
        mavtype: apm::MavType::MAV_TYPE_FIXED_WING,
        autopilot: apm::MavAutopilot::MAV_AUTOPILOT_ARDUPILOTMEGA,
        mavlink_version: 3,
        ..Default::default()
    })
}

/// Open one endpoint; the port it listens on.
fn open(relay: &Relay, transport: RelayTransport) -> u16 {
    let status = relay
        .configure(&RelayConfig {
            enabled: true,
            endpoints: vec![RelayEndpoint {
                id: "e1".into(),
                enabled: true,
                transport,
                access: RelayAccess::Monitor,
                answer_reads: true,
                allowed_ips: Vec::new(),
            }],
        })
        .unwrap();
    status.endpoints[0].local_port.expect("the endpoint is open")
}

#[test]
fn the_relays_ports_close_with_the_hub_though_the_relay_is_still_held() {
    let hub = Hub::new(|_| {});
    let relay = Relay::attach(&hub);
    let port = open(&relay, RelayTransport::TcpServer { port: 0, local_only: true });
    assert!(TcpListener::bind(("127.0.0.1", port)).is_err(), "the relay has the port");
    drop(hub);
    assert!(relay.status().endpoints.is_empty());
    assert!(TcpListener::bind(("127.0.0.1", port)).is_ok(), "the port is free again");
}

#[test]
fn the_link_is_shared_with_one_listener_only() {
    let hub = Hub::new(|_| {});
    let first = Relay::attach(&hub);
    let second = Relay::attach(&hub);
    let vehicle = fake_vehicle(listen(&hub));
    let (heard, deaf) = (
        fake_vehicle(open(&first, RelayTransport::UdpServer { port: 0, local_only: true })),
        fake_vehicle(open(&second, RelayTransport::UdpServer { port: 0, local_only: true })),
    );
    let sees = |gcs: &Connection<MavMessage>, tries: Duration| {
        wait_for(tries, || {
            let _ = vehicle.send(&VEHICLE, &heartbeat());
            let _ = gcs.send(&OTHER_GCS, &heartbeat());
            matches!(gcs.recv(), Ok((h, MavMessage::HEARTBEAT(_))) if h.system_id == 1)
        })
    };
    assert!(sees(&heard, Duration::from_secs(5)), "the first hears the vehicle");
    assert!(!sees(&deaf, Duration::from_millis(600)), "the second doesn't");
}
