//! Mission / fence / rally upload + download against a fake ArduPilot-style vehicle that
//! implements the vehicle side of the MAVLink mission protocol, with one list per
//! `mission_type` (and drops some requests to exercise retries).

mod common;

use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::{fake_vehicle, listen, wait_for};
use mcs_vehicle::hub::Hub;
use mcs_vehicle::mavlink::dialects::ardupilotmega::{self as apm, MavMessage, MavMissionResult, MavMissionType};
use mcs_vehicle::mavlink::{MavConnection, MavHeader};
use mcs_vehicle::mission::{self, Mission, MissionItem, MissionKind};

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
    let h = MavHeader {
        system_id: SYSID as u32,
        component_id: 1,
        sequence: 0,
    };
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
    let hub = Hub::new(|_| {});
    let port = listen(&hub);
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
            MissionItem {
                command: 22,
                param1: 15.0,
                x: 0.0,
                y: 0.0,
                ..wp(0.0, 0.0, 40.0)
            },
            wp(-35.359, 149.164, 100.0),
            wp(-35.361, 149.170, 100.0),
            MissionItem {
                command: 177,
                frame: 2,
                param1: 2.0,
                param2: 3.0,
                ..wp(0.0, 0.0, 0.0)
            },
            MissionItem {
                command: 20,
                frame: 2,
                ..wp(0.0, 0.0, 0.0)
            },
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

/// A transfer asked for on a link that is no longer the open one sends nothing (the same system
/// id on the new link may be another vehicle).
#[test]
fn a_transfer_for_a_link_no_longer_open_sends_nothing() {
    let (hub, lists) = setup();
    let gone = hub.link_id().wrapping_add(1);
    let mission = Mission {
        home: Some(MissionItem::home(-35.36, 149.16, 584.0)),
        items: vec![wp(-35.359, 149.164, 100.0)],
    };
    let err = mission::upload_on(&hub, gone, SYSID, MissionKind::Mission, &mission, &|_, _| {}).unwrap_err();
    assert!(err.contains("link changed"), "{err}");
    assert!(
        mission::download_on(&hub, gone, SYSID, MissionKind::Mission, &|_, _| {})
            .unwrap_err()
            .contains("link changed")
    );
    std::thread::sleep(Duration::from_millis(300));
    assert!(
        !lists.lock().unwrap().contains_key(&(MavMissionType::MAV_MISSION_TYPE_MISSION as u8)),
        "nothing reached the vehicle"
    );
    // On its own link, as before.
    mission::upload_on(&hub, hub.link_id(), SYSID, MissionKind::Mission, &mission, &|_, _| {}).unwrap();
}

#[test]
fn fence_and_rally_are_separate_lists_without_home() {
    let (hub, lists) = setup();
    let vertex = |lat, lon| MissionItem {
        command: 5001,
        frame: 0,
        param1: 3.0,
        ..wp(lat, lon, 0.0)
    };
    let fence = Mission {
        home: None,
        items: vec![
            vertex(-35.36, 149.16),
            vertex(-35.37, 149.17),
            // Sent with a relative frame by mistake: fence points always go up as global.
            MissionItem {
                frame: 3,
                ..vertex(-35.36, 149.18)
            },
            MissionItem {
                command: 5004,
                frame: 0,
                param1: 50.0,
                ..wp(-35.365, 149.165, 0.0)
            },
        ],
    };
    let rally = Mission {
        home: None,
        items: vec![MissionItem {
            command: 5100,
            ..wp(-35.35, 149.15, 80.0)
        }],
    };
    let mission = Mission {
        home: Some(MissionItem::home(-35.3632621, 149.1652374, 584.0)),
        items: vec![wp(-35.359, 149.164, 100.0)],
    };

    mission::upload(&hub, SYSID, MissionKind::Mission, &mission, &|_, _| {}).unwrap();
    mission::upload(&hub, SYSID, MissionKind::Fence, &fence, &|_, _| {}).unwrap();
    mission::upload(&hub, SYSID, MissionKind::Rally, &rally, &|_, _| {}).unwrap();
    {
        let l = lists.lock().unwrap();
        // No home item in the fence/rally lists; every fence point global.
        assert_eq!(l[&(MavMissionType::MAV_MISSION_TYPE_FENCE as u8)].len(), 4);
        assert!(
            l[&(MavMissionType::MAV_MISSION_TYPE_FENCE as u8)]
                .iter()
                .all(|i| i.frame == apm::MavFrame::MAV_FRAME_GLOBAL)
        );
        assert_eq!(l[&(MavMissionType::MAV_MISSION_TYPE_RALLY as u8)].len(), 1);
        assert_eq!(l[&(MavMissionType::MAV_MISSION_TYPE_MISSION as u8)].len(), 2, "mission untouched by the others");
    }

    let fence_back = mission::download(&hub, SYSID, MissionKind::Fence, &|_, _| {}).unwrap();
    let expected = Mission {
        items: fence.items.iter().map(|i| MissionItem { frame: 0, ..i.clone() }).collect(),
        ..fence.clone()
    };
    assert_eq!(fence_back, expected);
    assert_eq!(mission::download(&hub, SYSID, MissionKind::Rally, &|_, _| {}).unwrap(), rally);
    assert_eq!(mission::download(&hub, SYSID, MissionKind::Mission, &|_, _| {}).unwrap(), mission);
}

#[test]
fn download_from_silent_vehicle_times_out_cleanly() {
    let hub = Hub::new(|_| {});
    let port = listen(&hub);
    // A vehicle that only sends heartbeats and never answers mission requests.
    let conn = fake_vehicle(port);
    let h = MavHeader {
        system_id: SYSID as u32,
        component_id: 1,
        sequence: 0,
    };
    let _ = conn.send(&h, &heartbeat());
    assert!(wait_for(Duration::from_secs(3), || hub.vehicle_target(SYSID).is_ok()));
    let err = mission::download(&hub, SYSID, MissionKind::Mission, &|_, _| {}).unwrap_err();
    assert!(err.contains("no reply"), "{err}");
}

/// A session is recorded as a telemetry log, filed under its vehicle when the link closes, and
/// plays back through a Hub as if the vehicle were there: the vehicle appears, the mission read
/// is answered from the log (what was uploaded in the session), and nothing can be sent.
#[test]
fn a_recorded_session_plays_back() {
    let dir = std::env::temp_dir().join(format!("mcs-tlog-loopback-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let hub = Hub::new(|_| {});
    hub.set_log_dir(Some(dir.clone()));
    let port = listen(&hub);
    let lists: Lists = Arc::new(Mutex::new(HashMap::new()));
    run_fake_vehicle(port, lists);
    assert!(wait_for(Duration::from_secs(3), || hub.vehicle_target(SYSID).is_ok()), "vehicle not found");
    let recording = hub.recording().expect("recording");
    assert_eq!(recording.parent(), Some(dir.as_path()));
    let mission = Mission {
        home: Some(MissionItem::home(-35.36, 149.16, 584.0)),
        items: vec![wp(-35.359, 149.164, 100.0), wp(-35.361, 149.17, 120.0)],
    };
    mission::upload(&hub, SYSID, MissionKind::Mission, &mission, &|_, _| {}).unwrap();
    std::thread::sleep(Duration::from_millis(300)); // a few more heartbeats
    hub.disconnect();
    assert!(hub.recording().is_none());

    // Filed under the vehicle type and system id, as Mission Planner does.
    let folder = dir.join("QUADROTOR").join(SYSID.to_string());
    let log = std::fs::read_dir(&folder)
        .unwrap()
        .next()
        .expect("a log in the vehicle's folder")
        .unwrap()
        .path();
    assert_eq!(log.file_name(), recording.file_name());

    let player = Hub::new(|_| {});
    player
        .connect(mcs_vehicle::link::LinkConfig::Tlog {
            path: log.display().to_string(),
        })
        .unwrap();
    assert!(player.link_status().playback);
    assert!(
        wait_for(Duration::from_secs(5), || player.vehicle_target(SYSID).is_ok()),
        "the recorded vehicle never appeared"
    );
    let back = mission::download(&player, SYSID, MissionKind::Mission, &|_, _| {}).unwrap();
    assert_eq!(back, mission);
    let refused = player.arm(SYSID, true, false).unwrap_err();
    assert!(refused.contains("telemetry log"), "{refused}");
    // Paused, the vehicle stays connected (its heartbeat's age is counted in the log's time).
    player.playback().unwrap().set_playing(false);
    std::thread::sleep(Duration::from_millis(3500));
    assert!(player.snapshot().vehicles.iter().all(|v| v.connected));
    player.disconnect();
    assert!(player.playback().is_none());
    let _ = std::fs::remove_dir_all(&dir);
}
