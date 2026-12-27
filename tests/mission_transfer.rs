//! The Waypoints panel's Write and Read against a fake vehicle on this PC (127.0.0.1) that keeps
//! the mission it is sent.

#[path = "../crates/mcs-vehicle/tests/common/mod.rs"]
mod common;

use std::sync::Arc;
use std::time::Duration;

use common::{fake_vehicle, listen, wait_for};
use eframe::egui::Context;
use mcs::actions::Commands;
use mcs::messages::Inbox;
use mcs::mission_ui::MissionPanel;
use mcs::plan::Plan;
use mcs_mission::MissionKind::Mission as MISSION;
use mcs_vehicle::hub::Hub;
use mcs_vehicle::mavlink::dialects::ardupilotmega::{self as apm, MavMessage, MavMissionResult, MavMissionType};
use mcs_vehicle::mavlink::{MavConnection, MavHeader};

const SYSID: u8 = 3;

fn run_fake_vehicle(port: u16) {
    let conn = Arc::new(fake_vehicle(port));
    let h = MavHeader {
        system_id: SYSID.into(),
        component_id: 1,
        sequence: 0,
    };
    let beat = conn.clone();
    std::thread::spawn(move || {
        loop {
            let _ = beat.send(
                &h,
                &MavMessage::HEARTBEAT(apm::HEARTBEAT_DATA {
                    custom_mode: 0,
                    mavtype: apm::MavType::MAV_TYPE_FIXED_WING,
                    autopilot: apm::MavAutopilot::MAV_AUTOPILOT_ARDUPILOTMEGA,
                    base_mode: apm::MavModeFlag::MAV_MODE_FLAG_CUSTOM_MODE_ENABLED,
                    system_status: apm::MavState::MAV_STATE_STANDBY,
                    mavlink_version: 3,
                }),
            );
            std::thread::sleep(Duration::from_millis(200));
        }
    });
    std::thread::spawn(move || {
        let mut items: Vec<apm::MISSION_ITEM_INT_DATA> = Vec::new();
        let mut count = 0;
        let mission_type = MavMissionType::MAV_MISSION_TYPE_MISSION;
        let (target_system, target_component) = (255, 190);
        loop {
            let Ok((_, msg)) = conn.recv() else { continue };
            let next = |seq: usize| {
                MavMessage::MISSION_REQUEST_INT(apm::MISSION_REQUEST_INT_DATA {
                    seq: seq as u16,
                    target_system,
                    target_component,
                    mission_type,
                })
            };
            let answer = match msg {
                MavMessage::MISSION_REQUEST_LIST(_) => MavMessage::MISSION_COUNT(apm::MISSION_COUNT_DATA {
                    count: items.len() as u16,
                    target_system,
                    target_component,
                    mission_type,
                    ..Default::default()
                }),
                MavMessage::MISSION_REQUEST_INT(r) => match items.get(r.seq as usize) {
                    Some(i) => MavMessage::MISSION_ITEM_INT(apm::MISSION_ITEM_INT_DATA {
                        target_system,
                        target_component,
                        ..i.clone()
                    }),
                    None => continue,
                },
                MavMessage::MISSION_COUNT(c) => {
                    count = c.count as usize;
                    items.clear();
                    next(0)
                }
                MavMessage::MISSION_ITEM_INT(i) if i.seq as usize == items.len() => {
                    items.push(i);
                    if items.len() < count {
                        next(items.len())
                    } else {
                        MavMessage::MISSION_ACK(apm::MISSION_ACK_DATA {
                            target_system,
                            target_component,
                            mavtype: MavMissionResult::MAV_MISSION_ACCEPTED,
                            mission_type,
                            ..Default::default()
                        })
                    }
                }
                _ => continue,
            };
            let _ = conn.send(&h, &answer);
        }
    });
}

#[test]
fn a_mission_is_written_and_read_back() {
    let hub = Arc::new(Hub::new(|_| {}));
    let commands = Commands {
        hub: hub.clone(),
        inbox: Inbox::default(),
        transfer: mcs::transfer::Transfer::default(),
    };
    let port = listen(&hub);
    run_fake_vehicle(port);
    assert!(wait_for(Duration::from_secs(5), || hub.vehicle_target(SYSID).is_ok()), "vehicle not found");

    let ctx = Context::default();
    let mut plan = Plan::default();
    plan.set_home(41.0, -87.0, Some(180.0), None);
    for i in 0..5 {
        plan.add_waypoint(41.01 + 0.01 * f64::from(i), -87.0, true);
    }
    plan.set_command(MISSION, plan.uid(4), 21, None); // NAV_LAND
    let mut panel = MissionPanel::default();
    let mut run = |plan: &mut Plan, start: &dyn Fn(&mut MissionPanel, &Plan)| {
        start(&mut panel, plan);
        assert!(panel.is_moving());
        assert!(wait_for(Duration::from_secs(10), || {
            panel.poll(plan, &commands, None);
            !panel.is_moving()
        }));
    };
    run(&mut plan, &|p, plan| p.write(plan, &commands, SYSID, MISSION, false, &ctx));

    let mut back = Plan::default();
    run(&mut back, &|p, _| p.read(&commands, SYSID, MISSION, &ctx));
    let rows = |p: &Plan| p.rows().iter().map(|r| (r.item.command, r.item.frame, r.item.z)).collect::<Vec<_>>();
    assert_eq!(rows(&back), rows(&plan));
    for (a, b) in back.rows().iter().zip(plan.rows()) {
        assert!((a.item.x - b.item.x).abs() < 1e-6 && (a.item.y - b.item.y).abs() < 1e-6);
    }
}
