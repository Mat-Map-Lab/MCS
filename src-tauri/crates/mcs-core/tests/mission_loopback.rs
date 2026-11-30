//! Mission upload + download against a fake ArduPilot-style vehicle that implements the vehicle
//! side of the MAVLink mission protocol (and drops some requests to exercise retries).

mod common;

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::{fake_vehicle, free_port, gcs_config, wait_for};
use mcs_core::hub::Hub;
use mcs_core::mavlink::dialects::ardupilotmega::{self as apm, MavMessage, MavMissionResult, MavMissionType};
use mcs_core::mavlink::{MavConnection, MavHeader};
use mcs_core::mission::{self, Mission, MissionItem};

const SYSID: u8 = 3;

fn heartbeat() -> MavMessage {
    MavMessage::HEARTBEAT(apm::HEARTBEAT_DATA {
        custom_mode: 0,
        mavtype: apm::MavType::MAV_TYPE_QUADROTOR,
        autopilot: apm::MavAutopilot::MAV_AUTOPILOT_ARDUPILOTMEGA,
        base_mode: apm::MavModeFlag::MAV_MODE_FLAG_CUSTOM_MODE_ENABLED,
        system_status: apm::MavState::MAV_STATE_STANDBY,
        mavlink_version: 3,
    })
}

/// Vehicle side: stores MISSION_ITEM_INTs it is sent and serves them back.
fn run_fake_vehicle(port: u16, store: Arc<Mutex<Vec<apm::MISSION_ITEM_INT_DATA>>>) {
    let conn = Arc::new(fake_vehicle(port));
    let h = MavHeader { system_id: SYSID as u32, component_id: 1, sequence: 0 };
    {
        let conn = conn.clone();
        std::thread::spawn(move || {
            loop {
                let _ = conn.send(&h, &heartbeat());
                std::thread::sleep(Duration::from_millis(200));
            }
        });
    }
    std::thread::spawn(move || {
        let mut expecting = 0u16;
        let mut upload_count = 0u16;
        let dropped = AtomicU32::new(0);
        loop {
            let Ok((_, msg)) = conn.recv() else { continue };
            let reply = |m: MavMessage| {
                let _ = conn.send(&h, &m);
            };
            match msg {
                // --- download
                MavMessage::MISSION_REQUEST_LIST(_) => reply(MavMessage::MISSION_COUNT(apm::MISSION_COUNT_DATA {
                    count: store.lock().unwrap().len() as u16,
                    target_system: 255,
                    target_component: 190,
                    ..Default::default()
                })),
                MavMessage::MISSION_REQUEST_INT(r) => {
                    // Ignore the first request for item 1 once: the GCS must retry.
                    if r.seq == 1 && dropped.fetch_add(1, Ordering::Relaxed) == 0 {
                        continue;
                    }
                    if let Some(item) = store.lock().unwrap().get(r.seq as usize) {
                        reply(MavMessage::MISSION_ITEM_INT(item.clone()));
                    }
                }
                // --- upload
                MavMessage::MISSION_COUNT(c) => {
                    upload_count = c.count;
                    expecting = 0;
                    store.lock().unwrap().clear();
                    reply(MavMessage::MISSION_REQUEST_INT(apm::MISSION_REQUEST_INT_DATA {
                        seq: 0,
                        target_system: 255,
                        target_component: 190,
                        mission_type: MavMissionType::MAV_MISSION_TYPE_MISSION,
                    }));
                }
                MavMessage::MISSION_ITEM_INT(i) if i.seq == expecting => {
                    store.lock().unwrap().push(i);
                    expecting += 1;
                    if expecting < upload_count {
                        reply(MavMessage::MISSION_REQUEST_INT(apm::MISSION_REQUEST_INT_DATA {
                            seq: expecting,
                            target_system: 255,
                            target_component: 190,
                            mission_type: MavMissionType::MAV_MISSION_TYPE_MISSION,
                        }));
                    } else {
                        reply(MavMessage::MISSION_ACK(apm::MISSION_ACK_DATA {
                            target_system: 255,
                            target_component: 190,
                            mavtype: MavMissionResult::MAV_MISSION_ACCEPTED,
                            ..Default::default()
                        }));
                    }
                }
                _ => {}
            }
        }
    });
}

fn wp(lat: f64, lon: f64, alt: f64) -> MissionItem {
    MissionItem {
        command: 16,
        frame: 3,
        param1: 0.0,
        param2: 0.0,
        param3: 0.0,
        param4: 0.0,
        x: lat,
        y: lon,
        z: alt,
        autocontinue: true,
    }
}

#[test]
fn upload_then_download_round_trips() {
    let port = free_port();
    let hub = Hub::new(|_| {});
    hub.connect(gcs_config(port)).unwrap();
    let store = Arc::new(Mutex::new(Vec::new()));
    run_fake_vehicle(port, store.clone());
    assert!(wait_for(Duration::from_secs(3), || hub.vehicle_target(SYSID).is_ok()), "vehicle not found");

    let mission = Mission {
        home: Some(MissionItem::home(-35.3632621, 149.1652374, 584.0)),
        items: vec![
            MissionItem { command: 22, param1: 15.0, x: 0.0, y: 0.0, ..wp(0.0, 0.0, 40.0) },
            wp(-35.359, 149.164, 100.0),
            wp(-35.361, 149.170, 100.0),
            MissionItem { command: 177, frame: 2, param1: 2.0, param2: 3.0, ..wp(0.0, 0.0, 0.0) },
            MissionItem { command: 20, frame: 2, ..wp(0.0, 0.0, 0.0) },
        ],
    };

    let last_progress = Mutex::new((0, 0));
    mission::upload(&hub, SYSID, &mission, &|d, t| *last_progress.lock().unwrap() = (d, t)).unwrap();
    assert_eq!(*last_progress.lock().unwrap(), (6, 6));
    // ArduPilot layout on the vehicle: home + 5 items.
    assert_eq!(store.lock().unwrap().len(), 6);
    assert_eq!(store.lock().unwrap()[0].x, -353632621);

    let back = mission::download(&hub, SYSID, &|_, _| {}).unwrap();
    assert_eq!(back, mission);
}

#[test]
fn download_from_silent_vehicle_times_out_cleanly() {
    let port = free_port();
    let hub = Hub::new(|_| {});
    hub.connect(gcs_config(port)).unwrap();
    // A vehicle that only sends heartbeats and never answers mission requests.
    let conn = fake_vehicle(port);
    let h = MavHeader { system_id: SYSID as u32, component_id: 1, sequence: 0 };
    let _ = conn.send(&h, &heartbeat());
    assert!(wait_for(Duration::from_secs(3), || hub.vehicle_target(SYSID).is_ok()));
    let err = mission::download(&hub, SYSID, &|_, _| {}).unwrap_err();
    assert!(err.contains("no reply"), "{err}");
}
