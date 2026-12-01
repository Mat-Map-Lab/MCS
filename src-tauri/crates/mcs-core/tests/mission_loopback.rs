//! Mission / fence / rally upload + download against a fake ArduPilot-style vehicle that
//! implements the vehicle side of the MAVLink mission protocol, with one list per
//! `mission_type` (and drops some requests to exercise retries).

mod common;

use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::{fake_vehicle, free_port, gcs_config, wait_for};
use mcs_core::hub::Hub;
use mcs_core::mavlink::dialects::ardupilotmega::{self as apm, MavMessage, MavMissionResult, MavMissionType};
use mcs_core::mavlink::{MavConnection, MavHeader};
use mcs_core::mission::{self, Mission, MissionItem, MissionKind};

const SYSID: u8 = 3;

/// The vehicle's lists, by mission_type.
type Lists = Arc<Mutex<HashMap<u8, Vec<apm::MISSION_ITEM_INT_DATA>>>>;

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

/// Vehicle side: stores the MISSION_ITEM_INTs it is sent (per list) and serves them back.
fn run_fake_vehicle(port: u16, lists: Lists) {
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
        let mut upload_type = MavMissionType::MAV_MISSION_TYPE_MISSION;
        let dropped = AtomicU32::new(0);
        loop {
            let Ok((_, msg)) = conn.recv() else { continue };
            let reply = |m: MavMessage| {
                let _ = conn.send(&h, &m);
            };
            match msg {
                // --- download
                MavMessage::MISSION_REQUEST_LIST(r) => reply(MavMessage::MISSION_COUNT(apm::MISSION_COUNT_DATA {
                    count: lists.lock().unwrap().get(&(r.mission_type as u8)).map_or(0, |l| l.len()) as u16,
                    target_system: 255,
                    target_component: 190,
                    mission_type: r.mission_type,
                    ..Default::default()
                })),
                MavMessage::MISSION_REQUEST_INT(r) => {
                    // Ignore the first request for item 1 once: the GCS must retry.
                    if r.seq == 1 && dropped.fetch_add(1, Ordering::Relaxed) == 0 {
                        continue;
                    }
                    if let Some(item) = lists.lock().unwrap().get(&(r.mission_type as u8)).and_then(|l| l.get(r.seq as usize)) {
                        reply(MavMessage::MISSION_ITEM_INT(item.clone()));
                    }
                }
                // --- upload
                MavMessage::MISSION_COUNT(c) => {
                    upload_count = c.count;
                    upload_type = c.mission_type;
                    expecting = 0;
                    lists.lock().unwrap().insert(c.mission_type as u8, Vec::new());
                    reply(MavMessage::MISSION_REQUEST_INT(apm::MISSION_REQUEST_INT_DATA {
                        seq: 0,
                        target_system: 255,
                        target_component: 190,
                        mission_type: upload_type,
                    }));
                }
                MavMessage::MISSION_ITEM_INT(i) if i.seq == expecting && i.mission_type == upload_type => {
                    lists.lock().unwrap().get_mut(&(upload_type as u8)).unwrap().push(i);
                    expecting += 1;
                    if expecting < upload_count {
                        reply(MavMessage::MISSION_REQUEST_INT(apm::MISSION_REQUEST_INT_DATA {
                            seq: expecting,
                            target_system: 255,
                            target_component: 190,
                            mission_type: upload_type,
                        }));
                    } else {
                        reply(MavMessage::MISSION_ACK(apm::MISSION_ACK_DATA {
                            target_system: 255,
                            target_component: 190,
                            mavtype: MavMissionResult::MAV_MISSION_ACCEPTED,
                            mission_type: upload_type,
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

fn setup() -> (Hub, Lists) {
    let port = free_port();
    let hub = Hub::new(|_| {});
    hub.connect(gcs_config(port)).unwrap();
    let lists: Lists = Arc::new(Mutex::new(HashMap::new()));
    run_fake_vehicle(port, lists.clone());
    assert!(wait_for(Duration::from_secs(3), || hub.vehicle_target(SYSID).is_ok()), "vehicle not found");
    (hub, lists)
}

#[test]
fn upload_then_download_round_trips() {
    let (hub, lists) = setup();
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
    mission::upload(&hub, SYSID, MissionKind::Mission, &mission, &|d, t| *last_progress.lock().unwrap() = (d, t)).unwrap();
    assert_eq!(*last_progress.lock().unwrap(), (6, 6));
    // ArduPilot layout on the vehicle: home + 5 items.
    let stored = lists.lock().unwrap()[&(MavMissionType::MAV_MISSION_TYPE_MISSION as u8)].clone();
    assert_eq!(stored.len(), 6);
    assert_eq!(stored[0].x, -353632621);

    let back = mission::download(&hub, SYSID, MissionKind::Mission, &|_, _| {}).unwrap();
    assert_eq!(back, mission);
}

#[test]
fn fence_and_rally_are_separate_lists_without_home() {
    let (hub, lists) = setup();
    let vertex = |lat, lon| MissionItem { command: 5001, frame: 0, param1: 3.0, ..wp(lat, lon, 0.0) };
    let fence = Mission {
        home: None,
        items: vec![
            vertex(-35.36, 149.16),
            vertex(-35.37, 149.17),
            // Sent with a relative frame by mistake: fence points always go up as global.
            MissionItem { frame: 3, ..vertex(-35.36, 149.18) },
            MissionItem { command: 5004, frame: 0, param1: 50.0, ..wp(-35.365, 149.165, 0.0) },
        ],
    };
    let rally = Mission { home: None, items: vec![MissionItem { command: 5100, ..wp(-35.35, 149.15, 80.0) }] };
    let mission = Mission { home: Some(MissionItem::home(-35.3632621, 149.1652374, 584.0)), items: vec![wp(-35.359, 149.164, 100.0)] };

    mission::upload(&hub, SYSID, MissionKind::Mission, &mission, &|_, _| {}).unwrap();
    mission::upload(&hub, SYSID, MissionKind::Fence, &fence, &|_, _| {}).unwrap();
    mission::upload(&hub, SYSID, MissionKind::Rally, &rally, &|_, _| {}).unwrap();
    {
        let l = lists.lock().unwrap();
        // No home item in the fence/rally lists; every fence point global.
        assert_eq!(l[&(MavMissionType::MAV_MISSION_TYPE_FENCE as u8)].len(), 4);
        assert!(l[&(MavMissionType::MAV_MISSION_TYPE_FENCE as u8)].iter().all(|i| i.frame == apm::MavFrame::MAV_FRAME_GLOBAL));
        assert_eq!(l[&(MavMissionType::MAV_MISSION_TYPE_RALLY as u8)].len(), 1);
        assert_eq!(l[&(MavMissionType::MAV_MISSION_TYPE_MISSION as u8)].len(), 2, "mission untouched by the others");
    }

    let fence_back = mission::download(&hub, SYSID, MissionKind::Fence, &|_, _| {}).unwrap();
    let expected = Mission { items: fence.items.iter().map(|i| MissionItem { frame: 0, ..i.clone() }).collect(), ..fence.clone() };
    assert_eq!(fence_back, expected);
    assert_eq!(mission::download(&hub, SYSID, MissionKind::Rally, &|_, _| {}).unwrap(), rally);
    assert_eq!(mission::download(&hub, SYSID, MissionKind::Mission, &|_, _| {}).unwrap(), mission);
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
    let err = mission::download(&hub, SYSID, MissionKind::Mission, &|_, _| {}).unwrap_err();
    assert!(err.contains("no reply"), "{err}");
}
