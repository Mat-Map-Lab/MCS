//! A fake plane on this PC that keeps a mission, a fence and rally points as ArduPilot does (item 0
//! of the mission is home), to try the Mission panel's Read and Write and what the maps show.
//!
//!   cargo run --example mission_vehicle -- 127.0.0.1:14770 [plan.mission] [--armed] [--slow]
//!
//! The file's lists are what it holds at first. `--slow`: a radio link's delays.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use mcs_mission::missionfile::{LoadedFile, PlanFile, PlanRow, parse_any};
use mcs_mission::{Mission, MissionKind};
use mcs_vehicle::mavlink::dialects::ardupilotmega::{self as apm, MavMessage, MavMissionType, MavModeFlag};
use mcs_vehicle::mavlink::{Connectable, MavConnection, MavHeader, UdpConfig, UdpMode};
use mcs_vehicle::mission::transfer_messages;

type Items = Vec<apm::MISSION_ITEM_INT_DATA>;

fn stored(p: &PlanFile, kind: MissionKind) -> Items {
    let rows: &[PlanRow] = match kind {
        MissionKind::Mission => &p.mission,
        MissionKind::Fence => &p.fence,
        MissionKind::Rally => &p.rally,
    };
    let m = Mission {
        home: p.home.as_ref().map(|h| h.item.clone()),
        items: rows.iter().map(|r| r.item.clone()).collect(),
    };
    let all = transfer_messages(&m, kind).expect("a list MAVLink can carry");
    let item = |m| if let MavMessage::MISSION_ITEM_INT(i) = m { Some(i) } else { None };
    all.into_iter().filter_map(item).collect()
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |flag: &str| args.iter().any(|a| a == flag);
    let plain: Vec<&String> = args.iter().filter(|a| !a.starts_with("--")).collect();
    let target = plain.first().expect("where to send: 127.0.0.1:PORT");
    let plan = match plain.get(1).map(|f| parse_any(&std::fs::read_to_string(f).expect("the plan"))) {
        Some(Ok(LoadedFile::Plan { plan, .. })) => plan,
        None => PlanFile::default(),
        _ => panic!("not a .mission file"),
    };
    let home = plan.home.as_ref().map_or((41.0, -87.0, 180.0), |h| (h.item.x, h.item.y, h.item.z));
    let sock = std::net::UdpSocket::bind("127.0.0.1:0").expect("bind");
    sock.connect(target).expect("target");
    sock.set_read_timeout(Some(Duration::from_millis(50))).expect("timeout");
    let config = UdpConfig::from_socket(sock, UdpMode::Udpout);
    let conn = Arc::new(config.and_then(|c| c.connect::<MavMessage>()).expect("open udp"));
    let h = MavHeader {
        system_id: 1,
        component_id: 1,
        sequence: 0,
    };
    let answers = conn.clone();
    let delay = Duration::from_millis(if has("--slow") { 250 } else { 0 });
    let lists = [
        (MavMissionType::MAV_MISSION_TYPE_MISSION, stored(&plan, MissionKind::Mission)),
        (MavMissionType::MAV_MISSION_TYPE_FENCE, stored(&plan, MissionKind::Fence)),
        (MavMissionType::MAV_MISSION_TYPE_RALLY, stored(&plan, MissionKind::Rally)),
    ];
    std::thread::spawn(move || answer(&*answers, h, lists.into_iter().map(|(t, l)| (t as u8, l)).collect(), delay));
    fly(&*conn, h, home, has("--armed"));
}

/// The mission protocol's vehicle side; other commands are shown.
#[allow(deprecated)] // MCS sends some of these messages: older vehicles know no others.
fn answer(conn: &dyn MavConnection<MavMessage>, h: MavHeader, mut lists: BTreeMap<u8, Items>, delay: Duration) {
    let mut coming: (u8, usize, Items) = (0, 0, Vec::new());
    loop {
        let Ok((from, msg)) = conn.recv() else { continue };
        // To the ground station that asked, as ArduPilot does.
        let (target_system, target_component) = (from.system_id as u8, from.component_id);
        let ask = |seq: usize, mission_type| {
            MavMessage::MISSION_REQUEST_INT(apm::MISSION_REQUEST_INT_DATA {
                seq: seq as u16,
                target_system,
                target_component,
                mission_type,
            })
        };
        let done = |mission_type| {
            MavMessage::MISSION_ACK(apm::MISSION_ACK_DATA {
                target_system,
                target_component,
                mavtype: apm::MavMissionResult::MAV_MISSION_ACCEPTED,
                mission_type,
                ..Default::default()
            })
        };
        let accepted = |command| MavMessage::COMMAND_ACK(apm::COMMAND_ACK_DATA { command, ..Default::default() });
        let answer = match msg {
            MavMessage::MISSION_REQUEST_LIST(r) => MavMessage::MISSION_COUNT(apm::MISSION_COUNT_DATA {
                count: lists.get(&(r.mission_type as u8)).map_or(0, |l| l.len() as u16),
                target_system,
                target_component,
                mission_type: r.mission_type,
                ..Default::default()
            }),
            MavMessage::MISSION_REQUEST_INT(r) => match lists.get(&(r.mission_type as u8)).and_then(|l| l.get(usize::from(r.seq))) {
                Some(i) => MavMessage::MISSION_ITEM_INT(apm::MISSION_ITEM_INT_DATA {
                    target_system,
                    target_component,
                    ..i.clone()
                }),
                None => continue,
            },
            MavMessage::MISSION_CLEAR_ALL(c) => {
                lists.insert(c.mission_type as u8, Vec::new());
                done(c.mission_type)
            }
            MavMessage::MISSION_COUNT(c) if c.count == 0 => {
                lists.insert(c.mission_type as u8, Vec::new());
                done(c.mission_type)
            }
            MavMessage::MISSION_COUNT(c) => {
                coming = (c.mission_type as u8, usize::from(c.count), Vec::new());
                ask(0, c.mission_type)
            }
            // Not of a list: go there (2) or to that altitude (3).
            MavMessage::MISSION_ITEM_INT(i) if i.current > 1 => {
                println!("item with current {}: {} {} {} {:?}", i.current, i.x, i.y, i.z, i.frame);
                done(i.mission_type)
            }
            MavMessage::MISSION_ITEM(i) if i.current > 1 => {
                println!("item with current {}: {} {} {} {:?}", i.current, i.x, i.y, i.z, i.frame);
                done(i.mission_type)
            }
            MavMessage::MISSION_ITEM_INT(i) if usize::from(i.seq) == coming.2.len() && i.mission_type as u8 == coming.0 => {
                let kind = i.mission_type;
                coming.2.push(i);
                if coming.2.len() < coming.1 {
                    ask(coming.2.len(), kind)
                } else {
                    println!("stored {} items of list {}", coming.1, coming.0);
                    lists.insert(coming.0, std::mem::take(&mut coming.2));
                    done(kind)
                }
            }
            // Whatever it is told to do is shown, and accepted.
            MavMessage::COMMAND_LONG(c) => {
                let p = [c.param1, c.param2, c.param3, c.param4, c.param5, c.param6, c.param7];
                println!("{:?} {p:?}", c.command);
                accepted(c.command)
            }
            MavMessage::COMMAND_INT(c) => {
                let p = [c.param1, c.param2, c.param3, c.param4];
                println!("{:?} {p:?} {} {} {} {:?}", c.command, c.x, c.y, c.z, c.frame);
                accepted(c.command)
            }
            MavMessage::HEARTBEAT(_)
            | MavMessage::FILE_TRANSFER_PROTOCOL(_)
            | MavMessage::MISSION_ACK(_)
            | MavMessage::REQUEST_DATA_STREAM(_)
            | MavMessage::PARAM_REQUEST_LIST(_)
            | MavMessage::PARAM_REQUEST_READ(_) => continue,
            other => {
                println!("{other:?}");
                continue;
            }
        };
        std::thread::sleep(delay);
        let _ = conn.send(&h, &answer);
    }
}

/// Round home, for ever.
fn fly(conn: &dyn MavConnection<MavMessage>, h: MavHeader, (lat, lon, alt): (f64, f64, f64), armed: bool) {
    let start = Instant::now();
    let mut base_mode = MavModeFlag::MAV_MODE_FLAG_CUSTOM_MODE_ENABLED;
    if armed {
        base_mode |= MavModeFlag::MAV_MODE_FLAG_SAFETY_ARMED;
    }
    let e7 = |deg: f64| (deg * 1e7).round() as i32;
    let mut tick = 0_u64;
    loop {
        let a = start.elapsed().as_secs_f64() * 0.05;
        let send = |m| drop(conn.send(&h, &m));
        let up = if armed { 80_000 } else { 0 };
        let round = if armed { 0.003 } else { 0.0 };
        send(MavMessage::GLOBAL_POSITION_INT(apm::GLOBAL_POSITION_INT_DATA {
            time_boot_ms: start.elapsed().as_millis() as u32,
            lat: e7(lat + round * a.cos()),
            lon: e7(lon + round / lat.to_radians().cos() * a.sin()),
            alt: (alt * 1000.0) as i32 + up,
            relative_alt: up,
            hdg: ((a.to_degrees() + 90.0).rem_euclid(360.0) * 100.0) as u16,
            ..Default::default()
        }));
        if tick.is_multiple_of(5) {
            send(MavMessage::HEARTBEAT(apm::HEARTBEAT_DATA {
                custom_mode: if armed { 10 } else { 0 },
                mavtype: apm::MavType::MAV_TYPE_FIXED_WING,
                autopilot: apm::MavAutopilot::MAV_AUTOPILOT_ARDUPILOTMEGA,
                base_mode,
                system_status: apm::MavState::MAV_STATE_ACTIVE,
                mavlink_version: 3,
            }));
            send(MavMessage::HOME_POSITION(apm::HOME_POSITION_DATA {
                latitude: e7(lat),
                longitude: e7(lon),
                altitude: (alt * 1000.0) as i32,
                ..Default::default()
            }));
            send(MavMessage::MISSION_CURRENT(apm::MISSION_CURRENT_DATA { seq: 3, ..Default::default() }));
        }
        tick += 1;
        std::thread::sleep(Duration::from_millis(200));
    }
}
