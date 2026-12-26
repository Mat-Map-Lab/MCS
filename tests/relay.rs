//! SETTINGS > GCS Relay with a fake vehicle and another ground station, all on 127.0.0.1.

#[path = "../crates/mcs-vehicle/tests/common/mod.rs"]
mod common;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::{fake_vehicle, listen, wait_for};
use mcs::services::relay::runner::{Keep, Runner};
use mcs_vehicle::hub::Hub;
use mcs_vehicle::mavlink::dialects::ardupilotmega::{self as apm, MavCmd, MavMessage};
use mcs_vehicle::mavlink::{MavConnection, MavHeader};
use mcs_vehicle::relay::{Relay, RelayAccess, RelayConfig, RelayEndpoint, RelayTransport};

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

#[derive(Clone, Default)]
struct Kept(Arc<Mutex<RelayConfig>>);

impl Keep for Kept {
    fn load(&self) -> RelayConfig {
        self.0.lock().unwrap().clone()
    }

    fn save(&self, config: &RelayConfig) {
        *self.0.lock().unwrap() = config.clone();
    }
}

fn config(access: RelayAccess) -> RelayConfig {
    RelayConfig {
        enabled: true,
        endpoints: vec![RelayEndpoint {
            id: "e1".into(),
            enabled: true,
            transport: RelayTransport::UdpServer { port: 0, local_only: true },
            access,
            answer_reads: true,
            allowed_ips: vec!["127.0.0.1".into()],
        }],
    }
}

fn settle(r: &Runner) {
    assert!(wait_for(Duration::from_secs(5), || r.settled()), "the settings never took effect");
}

#[test]
fn another_ground_station_watches_and_commands_only_when_allowed() {
    let hub = Arc::new(Hub::new(|_| {}));
    let relay = Relay::attach(&hub);
    let vehicle = fake_vehicle(listen(&hub));
    let kept = Kept(Arc::new(Mutex::new(config(RelayAccess::Monitor))));
    // As at start: the saved endpoint opens by itself.
    let runner = Runner::start(hub.clone(), relay.clone(), kept.clone(), || {});
    settle(&runner);
    let port = || relay.status().endpoints.first().and_then(|e| e.local_port);
    let opened = port().expect("the endpoint is open");
    let gcs = fake_vehicle(opened);

    let watching = wait_for(Duration::from_secs(5), || {
        let _ = vehicle.send(&VEHICLE, &heartbeat());
        let _ = gcs.send(&OTHER_GCS, &heartbeat());
        matches!(gcs.recv(), Ok((h, MavMessage::HEARTBEAT(_))) if h.system_id == 1)
    });
    assert!(watching, "it never saw the vehicle");

    let arms = |tries: Duration| {
        let arm = MavMessage::COMMAND_LONG(apm::COMMAND_LONG_DATA {
            command: MavCmd::MAV_CMD_COMPONENT_ARM_DISARM,
            param1: 1.0,
            target_system: 1,
            target_component: 1,
            ..Default::default()
        });
        wait_for(tries, || {
            let _ = gcs.send(&OTHER_GCS, &arm);
            matches!(vehicle.recv(), Ok((h, MavMessage::COMMAND_LONG(c)))
                if h.system_id == 200 && c.command == MavCmd::MAV_CMD_COMPONENT_ARM_DISARM)
        })
    };
    assert!(!arms(Duration::from_millis(600)), "a watching ground station armed the vehicle");
    let blocked = relay.status().endpoints[0].clients[0].blocked;
    assert!(blocked > 0);

    runner.set(config(RelayAccess::Control));
    settle(&runner);
    assert!(arms(Duration::from_secs(5)), "with control its command never arrived");

    // Refused: what ran goes on, on the same port, and is what is saved and shown.
    let mut bad = config(RelayAccess::Monitor);
    bad.endpoints[0].allowed_ips = vec!["my-pc".into()];
    runner.set(bad);
    settle(&runner);
    assert_eq!(runner.error().as_deref(), Some("my-pc is not an IP address"));
    assert_eq!(runner.config(), Some(config(RelayAccess::Control)));
    assert_eq!(kept.load(), config(RelayAccess::Control));
    assert_eq!(port(), Some(opened));
    assert!(arms(Duration::from_secs(5)), "the refused change closed the endpoint");

    let id = relay.status().endpoints[0].clients[0].id;
    runner.kick("e1", id);
    assert!(wait_for(Duration::from_secs(5), || relay.status().endpoints[0].clients.is_empty()));

    runner.set(RelayConfig::default());
    settle(&runner);
    assert!(relay.status().endpoints.is_empty() && runner.error().is_none());
}

#[test]
fn nothing_opens_while_it_is_off() {
    let hub = Arc::new(Hub::new(|_| {}));
    let relay = Relay::attach(&hub);
    let mut off = config(RelayAccess::Control);
    off.enabled = false;
    let runner = Runner::start(hub.clone(), relay.clone(), Kept(Arc::new(Mutex::new(off.clone()))), || {});
    settle(&runner);
    assert!(relay.status().endpoints.is_empty());
    assert_eq!(runner.config(), Some(off));
}
