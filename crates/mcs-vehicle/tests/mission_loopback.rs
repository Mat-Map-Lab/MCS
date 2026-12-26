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

/// Vehicle side: stores the MISSION_ITEM_INTs it is sent (per list) and serves them back. `shared`:
/// it answers another ground station (254) too, each time just before MCS.
fn run_fake_vehicle(port: u16, lists: Lists, shared: bool) {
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
            if shared {
                answer_another(&reply, &msg);
            }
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
                        reply(MavMessage::MISSION_ITEM_INT(apm::MISSION_ITEM_INT_DATA {
                            target_system: 255,
                            target_component: 190,
                            ..item.clone()
                        }));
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

/// What could pass for the answer to MCS's `msg`, but is for ground station 254.
fn answer_another(reply: &dyn Fn(MavMessage), msg: &MavMessage) {
    let ack = |mavtype, mission_type| {
        MavMessage::MISSION_ACK(apm::MISSION_ACK_DATA {
            target_system: 254,
            target_component: 190,
            mavtype,
            mission_type,
            ..Default::default()
        })
    };
    match msg {
        MavMessage::MISSION_REQUEST_LIST(r) => reply(MavMessage::MISSION_COUNT(apm::MISSION_COUNT_DATA {
            count: 1,
            target_system: 254,
            target_component: 190,
            mission_type: r.mission_type,
            ..Default::default()
        })),
        MavMessage::MISSION_REQUEST_INT(r) => reply(MavMessage::MISSION_ITEM_INT(apm::MISSION_ITEM_INT_DATA {
            seq: r.seq,
            x: 10_000_000,
            target_system: 254,
            target_component: 190,
            mission_type: r.mission_type,
            ..Default::default()
        })),
        // Its Fly To Here was taken.
        MavMessage::MISSION_COUNT(c) => reply(ack(MavMissionResult::MAV_MISSION_ACCEPTED, c.mission_type)),
        // Its own upload was refused.
        MavMessage::MISSION_ITEM_INT(i) => reply(ack(MavMissionResult::MAV_MISSION_DENIED, i.mission_type)),
        _ => {}
    }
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
    setup_shared(false)
}

fn setup_shared(shared: bool) -> (Hub, Lists) {
    let hub = Hub::new(|_| {});
    let port = listen(&hub);
    let lists: Lists = Arc::new(Mutex::new(HashMap::new()));
    run_fake_vehicle(port, lists.clone(), shared);
    assert!(wait_for(Duration::from_secs(3), || hub.vehicle_target(SYSID).is_ok()), "vehicle not found");
    (hub, lists)
}

#[test]
fn answers_to_another_ground_station_are_not_taken_for_ours() {
    let (hub, lists) = setup_shared(true);
    let mission = Mission {
        home: Some(MissionItem::home(-35.363, 149.165, 584.0)),
        items: vec![wp(-35.359, 149.164, 100.0), wp(-35.361, 149.170, 100.0), wp(-35.365, 149.172, 90.0)],
    };
    for upload in [mission::upload, mission::upload_fast] {
        lists.lock().unwrap().clear();
        upload(&hub, SYSID, MissionKind::Mission, &mission, &|_, _| {}).unwrap();
        let stored = lists.lock().unwrap()[&(MavMissionType::MAV_MISSION_TYPE_MISSION as u8)].len();
        assert_eq!(stored, 4, "written means that the vehicle has all of it");
    }
    let back = mission::download(&hub, SYSID, MissionKind::Mission, &|_, _| {}).unwrap();
    assert_eq!(back, mission);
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
    run_fake_vehicle(port, lists, false);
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

// ---------------------------------------------------------------- uploads over poor links

/// The link to [`run_strict_vehicle`]: what it does to a message, by item and by how many times
/// that item (or the request for it) went out before.
#[derive(Clone, Copy)]
struct Radio {
    /// Each way.
    delay: Duration,
    loses_item: fn(u16, u32) -> bool,
    loses_request: fn(u16, u32) -> bool,
}

const CLEAR: Radio = Radio {
    delay: Duration::ZERO,
    loses_item: |_, _| false,
    loses_request: |_, _| false,
};

#[derive(Default)]
struct Seen {
    stored: Vec<apm::MISSION_ITEM_INT_DATA>,
    /// INVALID_SEQUENCE answers.
    refused: u32,
    /// Requests repeated because the item didn't come.
    repeated: u32,
}

/// A vehicle that takes an upload as ArduPilot does (GCS_MAVLink/MissionItemProtocol.cpp): items in
/// order only, INVALID_SEQUENCE for any other, its request repeated each second.
fn run_strict_vehicle(port: u16, radio: Radio) -> Arc<Mutex<Seen>> {
    use std::collections::VecDeque;
    use std::time::Instant;
    const MISSION: MavMissionType = MavMissionType::MAV_MISSION_TYPE_MISSION;
    let seen = Arc::new(Mutex::new(Seen::default()));
    let out = seen.clone();
    let conn = Arc::new(fake_vehicle(port));
    let h = MavHeader {
        system_id: SYSID as u32,
        component_id: 1,
        sequence: 0,
    };
    let arrived: Arc<Mutex<VecDeque<(Instant, MavMessage)>>> = Arc::default();
    {
        let (conn, arrived) = (conn.clone(), arrived.clone());
        std::thread::spawn(move || {
            loop {
                if let Ok((_, m)) = conn.recv() {
                    arrived.lock().unwrap().push_back((Instant::now() + radio.delay, m));
                }
            }
        });
    }
    std::thread::spawn(move || {
        let mut leaving: VecDeque<(Instant, MavMessage)> = VecDeque::new();
        let (mut items_sent, mut requests_sent) = (HashMap::<u16, u32>::new(), HashMap::<u16, u32>::new());
        let (mut count, mut want, mut receiving) = (0u16, 0u16, false);
        let mut asked = Instant::now();
        let mut beat = Instant::now();
        let nth = |seen: &mut HashMap<u16, u32>, seq: u16| {
            let n = seen.entry(seq).or_default();
            *n += 1;
            *n - 1
        };
        let ack = |result| {
            MavMessage::MISSION_ACK(apm::MISSION_ACK_DATA {
                target_system: 255,
                target_component: 190,
                mavtype: result,
                mission_type: MISSION,
                ..Default::default()
            })
        };
        loop {
            let now = Instant::now();
            if now >= beat {
                let _ = conn.send(&h, &heartbeat());
                beat = now + Duration::from_millis(200);
            }
            while leaving.front().is_some_and(|(at, _)| *at <= now) {
                let _ = conn.send(&h, &leaving.pop_front().unwrap().1);
            }
            let mut answer = Vec::new();
            let mut ask = false;
            let msg = {
                let mut a = arrived.lock().unwrap();
                if a.front().is_some_and(|(at, _)| *at <= now) {
                    a.pop_front().map(|(_, m)| m)
                } else {
                    None
                }
            };
            let idle = msg.is_none();
            match msg {
                Some(MavMessage::MISSION_COUNT(c)) => {
                    (count, want, receiving, ask) = (c.count, 0, true, true);
                    out.lock().unwrap().stored.clear();
                }
                Some(MavMessage::MISSION_ITEM_INT(i)) if !(radio.loses_item)(i.seq, nth(&mut items_sent, i.seq)) => {
                    if !receiving {
                        answer.push(ack(MavMissionResult::MAV_MISSION_ERROR));
                    } else if i.seq != want {
                        out.lock().unwrap().refused += 1;
                        answer.push(ack(MavMissionResult::MAV_MISSION_INVALID_SEQUENCE));
                    } else {
                        out.lock().unwrap().stored.push(i);
                        want += 1;
                        if want == count {
                            receiving = false;
                            answer.push(ack(MavMissionResult::MAV_MISSION_ACCEPTED));
                        } else {
                            ask = true;
                        }
                    }
                }
                _ => {}
            }
            if receiving && !ask && asked.elapsed() > Duration::from_secs(1) {
                out.lock().unwrap().repeated += 1;
                ask = true;
            }
            if ask {
                asked = now;
                if !(radio.loses_request)(want, nth(&mut requests_sent, want)) {
                    answer.push(MavMessage::MISSION_REQUEST_INT(apm::MISSION_REQUEST_INT_DATA {
                        seq: want,
                        target_system: 255,
                        target_component: 190,
                        mission_type: MISSION,
                    }));
                }
            }
            leaving.extend(answer.into_iter().map(|m| (now + radio.delay, m)));
            if idle {
                std::thread::sleep(Duration::from_millis(1));
            }
        }
    });
    seen
}

type Upload = fn(&Hub, u8, MissionKind, &Mission, mission::Progress) -> Result<(), String>;

/// Upload `n` waypoints (and home) over `radio`: the vehicle must end up with exactly those.
fn upload_over(radio: Radio, n: usize, upload: Upload) -> Arc<Mutex<Seen>> {
    let hub = Hub::new(|_| {});
    let port = listen(&hub);
    let seen = run_strict_vehicle(port, radio);
    assert!(wait_for(Duration::from_secs(3), || hub.vehicle_target(SYSID).is_ok()), "vehicle not found");
    let mission = Mission {
        home: Some(MissionItem::home(-35.3632621, 149.1652374, 584.0)),
        items: (0..n).map(|i| wp(-35.0 - i as f64 / 1000.0, 149.0, 100.0)).collect(),
    };
    upload(&hub, SYSID, MissionKind::Mission, &mission, &|_, _| {}).unwrap();
    {
        let s = seen.lock().unwrap();
        assert_eq!(s.stored.iter().map(|i| i.seq as usize).collect::<Vec<_>>(), (0..=n).collect::<Vec<_>>());
        for (i, it) in s.stored[1..].iter().enumerate() {
            assert_eq!(it.x, (mission.items[i].x * 1e7).round() as i32, "item {}", i + 1);
        }
    }
    seen
}

/// Seen on a Cube Orange: an item reached the vehicle twice, it answered the second with
/// INVALID_SEQUENCE and went on asking for the next, and MCS had given up. Here the round trip is
/// longer than the vehicle's patience, so it asks again for items already on the way.
#[test]
fn an_item_the_vehicle_got_twice_does_not_end_the_upload() {
    let seen = upload_over(
        Radio {
            delay: Duration::from_millis(600),
            ..CLEAR
        },
        4,
        mission::upload,
    );
    assert!(seen.lock().unwrap().refused > 0, "no item came twice: this tests nothing");
}

#[test]
fn a_fast_upload_does_not_need_every_request() {
    // Only every tenth request gets through the first time: one at a time, each of the others
    // costs a repeat.
    let radio = Radio {
        loses_request: |seq, nth| nth == 0 && seq % 10 != 0,
        ..CLEAR
    };
    let seen = upload_over(radio, 40, mission::upload_fast);
    assert_eq!(seen.lock().unwrap().repeated, 0);
    let seen = upload_over(radio, 2, mission::upload);
    assert_eq!(seen.lock().unwrap().repeated, 2);
}

#[test]
fn a_fast_upload_sends_lost_items_again() {
    // Lost once, one lost twice, and the last one.
    let radio = Radio {
        delay: Duration::from_millis(50),
        loses_item: |seq, nth| (matches!(seq, 3 | 4 | 17 | 30) && nth == 0) || (seq == 11 && nth < 2),
        ..CLEAR
    };
    let seen = upload_over(radio, 30, mission::upload_fast);
    assert!(seen.lock().unwrap().refused > 0);
}

#[test]
fn a_fast_upload_survives_loss_and_delay_both_ways() {
    let radio = Radio {
        delay: Duration::from_millis(700),
        loses_item: |seq, nth| nth == 0 && seq % 7 == 2,
        loses_request: |seq, nth| nth == 0 && seq % 5 == 1,
    };
    upload_over(radio, 25, mission::upload_fast);
}

#[test]
fn an_upload_the_vehicle_never_takes_ends_with_an_error() {
    let hub = Hub::new(|_| {});
    let port = listen(&hub);
    let _seen = run_strict_vehicle(
        port,
        Radio {
            loses_item: |seq, _| seq == 2,
            ..CLEAR
        },
    );
    assert!(wait_for(Duration::from_secs(3), || hub.vehicle_target(SYSID).is_ok()));
    let mission = Mission {
        home: None,
        items: (0..5).map(|_| wp(-35.0, 149.0, 100.0)).collect(),
    };
    let err = mission::upload_fast(&hub, SYSID, MissionKind::Mission, &mission, &|_, _| {}).unwrap_err();
    assert!(err.contains("stalled at item 2"), "{err}");
}

#[test]
fn an_upload_never_goes_on_with_another_links_vehicle() {
    let (hub, first) = setup();
    let second: Lists = Arc::default();
    let mission = Mission {
        home: None,
        items: (0..6).map(|i| wp(47.0 + f64::from(i) * 0.01, 8.0, 50.0)).collect(),
    };
    // Midway, a vehicle with the same system id on another link.
    let result = mission::upload(&hub, SYSID, MissionKind::Mission, &mission, &|sent, _| {
        if sent == 3 && second.lock().unwrap().is_empty() {
            run_fake_vehicle(listen(&hub), second.clone(), false);
            assert!(
                wait_for(Duration::from_secs(3), || hub.vehicle_target(SYSID).is_ok()),
                "second vehicle not found"
            );
        }
    });
    assert_eq!(result, Err("the link changed".into()));
    assert!(second.lock().unwrap().is_empty(), "the second vehicle was sent something");
    assert!(first.lock().unwrap()[&0].len() < mission.items.len());
}

#[test]
fn a_mode_change_never_goes_to_another_links_vehicle() {
    let (hub, _) = setup();
    let old = hub.link_id();
    let conn = fake_vehicle(listen(&hub));
    let h = MavHeader {
        system_id: SYSID as u32,
        component_id: 1,
        sequence: 0,
    };
    let found = wait_for(Duration::from_secs(3), || {
        let _ = conn.send(&h, &heartbeat());
        hub.vehicle_target(SYSID).is_ok()
    });
    assert!(found, "second vehicle not found");
    assert_eq!(hub.set_mode_on(old, SYSID, 4), Err("the link changed".into()));
    assert_eq!(hub.set_mode_on(hub.link_id(), SYSID, 5), Ok(()));
    // The first one it hears is the second one sent.
    let mut mode = None;
    wait_for(Duration::from_secs(3), || {
        if let Ok((_, MavMessage::COMMAND_LONG(c))) = conn.recv()
            && c.command == apm::MavCmd::MAV_CMD_DO_SET_MODE
        {
            mode = Some(c.param2);
        }
        mode.is_some()
    });
    assert_eq!(mode, Some(5.0));
}
