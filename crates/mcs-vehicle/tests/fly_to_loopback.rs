//! "Fly To Here" against a fake ArduPlane on loopback: the vehicle is switched to Guided first
//! (and MCS waits for its heartbeat to say so), then gets the point as a guided target
//! (MISSION_ITEM_INT, current = 2), which it acknowledges.

mod common;

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::{fake_vehicle, listen, wait_for};
use mcs_vehicle::hub::Hub;
use mcs_vehicle::mavlink::dialects::ardupilotmega::{self as apm, MavCmd, MavMessage, MavMissionResult};
use mcs_vehicle::mavlink::{MavConnection, MavHeader};
use mcs_vehicle::mission;

const SYSID: u8 = 4;
const PLANE_FBWA: u32 = 5;
const PLANE_GUIDED: u32 = 15;

/// What the fake vehicle was sent, in order.
#[derive(Debug, Clone, PartialEq)]
enum Got {
    SetMode(u32),
    Current(u16),
    Target { lat: i32, lon: i32, alt: f32, frame: u8, current: u8 },
}

struct Fake {
    got: Arc<Mutex<Vec<Got>>>,
    mode: Arc<AtomicU32>,
}

/// An ArduPlane in `mode`; with `obeys` false it ignores mode changes (as when a mode is refused).
fn fake_plane(hub: &Hub, mode: u32, obeys: bool) -> Fake {
    fake(hub, mode, obeys, apm::MavType::MAV_TYPE_FIXED_WING)
}

#[allow(deprecated)] // MISSION_SET_CURRENT: as in Hub::set_mission_current
fn fake(hub: &Hub, mode: u32, obeys: bool, mavtype: apm::MavType) -> Fake {
    let port = listen(hub);
    let conn = Arc::new(fake_vehicle(port));
    let h = MavHeader {
        system_id: SYSID as u32,
        component_id: 1,
        sequence: 0,
    };
    let got = Arc::new(Mutex::new(Vec::new()));
    let mode = Arc::new(AtomicU32::new(mode));
    let stop = Arc::new(AtomicBool::new(false));
    {
        let (conn, mode) = (conn.clone(), mode.clone());
        std::thread::spawn(move || {
            loop {
                let _ = conn.send(
                    &h,
                    &MavMessage::HEARTBEAT(apm::HEARTBEAT_DATA {
                        custom_mode: mode.load(Ordering::SeqCst),
                        mavtype,
                        autopilot: apm::MavAutopilot::MAV_AUTOPILOT_ARDUPILOTMEGA,
                        base_mode: apm::MavModeFlag::MAV_MODE_FLAG_CUSTOM_MODE_ENABLED,
                        system_status: apm::MavState::MAV_STATE_ACTIVE,
                        mavlink_version: 3,
                    }),
                );
                std::thread::sleep(Duration::from_millis(100));
            }
        });
    }
    {
        let (got, mode) = (got.clone(), mode.clone());
        std::thread::spawn(move || {
            while !stop.load(Ordering::Relaxed) {
                let Ok((_, msg)) = conn.recv() else { continue };
                match msg {
                    MavMessage::COMMAND_LONG(c) if c.command == MavCmd::MAV_CMD_DO_SET_MODE => {
                        got.lock().unwrap().push(Got::SetMode(c.param2 as u32));
                        if obeys {
                            mode.store(c.param2 as u32, Ordering::SeqCst);
                        }
                    }
                    MavMessage::MISSION_SET_CURRENT(m) => got.lock().unwrap().push(Got::Current(m.seq)),
                    MavMessage::MISSION_ITEM_INT(i) if matches!(i.current, 2 | 3) => {
                        got.lock().unwrap().push(Got::Target {
                            lat: i.x,
                            lon: i.y,
                            alt: i.z,
                            frame: i.frame as u8,
                            current: i.current,
                        });
                        // ArduPlane takes a guided target only in Guided.
                        let ok = i.current == 3 || mode.load(Ordering::SeqCst) == PLANE_GUIDED;
                        let _ = conn.send(
                            &h,
                            &MavMessage::MISSION_ACK(apm::MISSION_ACK_DATA {
                                target_system: 255,
                                target_component: 190,
                                mavtype: if ok {
                                    MavMissionResult::MAV_MISSION_ACCEPTED
                                } else {
                                    MavMissionResult::MAV_MISSION_ERROR
                                },
                                ..Default::default()
                            }),
                        );
                    }
                    _ => {}
                }
            }
        });
    }
    assert!(
        wait_for(Duration::from_secs(3), || hub
            .vehicle_snapshot(SYSID)
            .is_some_and(|v| v.mode_num == mode.load(Ordering::SeqCst))),
        "vehicle not found"
    );
    Fake { got, mode }
}

#[test]
fn switches_to_guided_first_then_sends_the_point() {
    let hub = Hub::new(|_| {});
    let fake = fake_plane(&hub, PLANE_FBWA, true);
    assert_eq!(mission::fly_to(&hub, SYSID, -35.3632621, 149.1652374, 120.0, 3), Ok(PLANE_GUIDED));
    assert_eq!(
        *fake.got.lock().unwrap(),
        vec![
            Got::SetMode(PLANE_GUIDED),
            Got::Target {
                lat: -353632621,
                lon: 1491652374,
                alt: 120.0,
                frame: 3,
                current: 2
            },
        ]
    );
    assert_eq!(fake.mode.load(Ordering::SeqCst), PLANE_GUIDED);
}

/// Item 0 also starts the DO_JUMP counters over on ArduPilot; the mode is left alone.
#[test]
fn restarting_a_mission_asks_for_item_0_and_nothing_else() {
    let hub = Hub::new(|_| {});
    let fake = fake_plane(&hub, PLANE_FBWA, true);
    hub.restart_mission(SYSID).unwrap();
    assert!(wait_for(Duration::from_secs(3), || !fake.got.lock().unwrap().is_empty()));
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(*fake.got.lock().unwrap(), [Got::Current(0)]);
}

#[test]
fn already_in_guided_sends_only_the_point_in_the_chosen_frame() {
    let hub = Hub::new(|_| {});
    let fake = fake_plane(&hub, PLANE_GUIDED, true);
    assert_eq!(mission::fly_to(&hub, SYSID, 51.5, -0.1, 300.0, 0), Ok(PLANE_GUIDED));
    assert_eq!(
        *fake.got.lock().unwrap(),
        vec![Got::Target {
            lat: 515000000,
            lon: -1000000,
            alt: 300.0,
            frame: 0,
            current: 2
        }]
    );
}

#[test]
fn no_point_is_sent_when_the_vehicle_stays_out_of_guided() {
    let hub = Hub::new(|_| {});
    let fake = fake_plane(&hub, PLANE_FBWA, false);
    let err = mission::fly_to(&hub, SYSID, -35.36, 149.16, 100.0, 3).unwrap_err();
    assert!(err.contains("didn't switch to Guided") && err.contains("FBWA"), "{err}");
    assert_eq!(*fake.got.lock().unwrap(), vec![Got::SetMode(PLANE_GUIDED)]);
}

#[test]
fn bad_input_is_refused_before_anything_is_sent() {
    let hub = Hub::new(|_| {});
    let fake = fake_plane(&hub, PLANE_FBWA, true);
    assert!(mission::fly_to(&hub, SYSID, 95.0, 0.0, 100.0, 3).is_err());
    assert!(mission::fly_to(&hub, SYSID, 0.0, 0.0, f32::NAN, 3).is_err());
    assert!(mission::fly_to(&hub, SYSID, 0.0, 0.0, 100.0, 6).unwrap_err().contains("frame 6"));
    std::thread::sleep(Duration::from_millis(200));
    assert!(fake.got.lock().unwrap().is_empty());
}

/// A copter, rover or sub would answer "accepted" and do nothing.
#[test]
fn only_a_plane_is_sent_a_new_altitude() {
    let hub = Hub::new(|_| {});
    let plane = fake_plane(&hub, PLANE_FBWA, true);
    assert_eq!(mission::change_altitude(&hub, SYSID, 80.0, 3), Ok(()));
    assert_eq!(
        *plane.got.lock().unwrap(),
        vec![Got::Target {
            lat: 0,
            lon: 0,
            alt: 80.0,
            frame: 3,
            current: 3
        }]
    );

    for mavtype in [
        apm::MavType::MAV_TYPE_QUADROTOR,
        apm::MavType::MAV_TYPE_GROUND_ROVER,
        apm::MavType::MAV_TYPE_SUBMARINE,
    ] {
        let hub = Hub::new(|_| {});
        let other = fake(&hub, 0, true, mavtype);
        assert!(mission::change_altitude(&hub, SYSID, 80.0, 3).unwrap_err().contains("only ArduPlane"));
        std::thread::sleep(Duration::from_millis(200));
        assert!(other.got.lock().unwrap().is_empty(), "{mavtype:?}");
    }
}
