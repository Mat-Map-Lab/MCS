//! Missions: download/upload over the MAVLink mission protocol
//! (https://mavlink.io/en/services/mission.html). The data model is `mcs_mission`'s.
//!
//! ArduPilot stores **home as item 0** of the mission; PX4 doesn't. [`Mission`] keeps home
//! separate so the UI and `.waypoints` files see the same thing for both stacks.
//!
//! The same protocol moves the **geofence** and **rally points** ([`MissionKind`]): separate
//! lists on the vehicle, selected by `mission_type`, with no home item.
//!
//! Transfers run on the caller's thread (use a worker thread) and talk to the link through a
//! [`Subscription`], with per-step timeouts and retries for lossy radio links. Each is an `async fn`
//! for a browser's page, which has no threads, and a function that waits (`crate::wait`).

// MISSION_ITEM / MISSION_REQUEST (float versions) are deprecated upstream but still sent by older
// firmware; we answer them so uploads work with old autopilots.
#![allow(deprecated)]

use std::time::{Duration, Instant};

use mavlink::MavHeader;
use mavlink::dialects::ardupilotmega::{self as apm, MavCmd, MavFrame, MavMessage, MavMissionResult, MavMissionType};
use num_traits::FromPrimitive;

use crate::hub::{Hub, Subscription};
use crate::modes::Firmware;
use crate::wait::{finish, pause};

pub use mcs_mission::{Mission, MissionItem, MissionKind};

/// The MAVLink `mission_type` of a list.
pub fn mav_type(kind: MissionKind) -> MavMissionType {
    match kind {
        MissionKind::Mission => MavMissionType::MAV_MISSION_TYPE_MISSION,
        MissionKind::Fence => MavMissionType::MAV_MISSION_TYPE_FENCE,
        MissionKind::Rally => MavMissionType::MAV_MISSION_TYPE_RALLY,
    }
}

/// Progress callback: (done, total).
pub type Progress<'a> = &'a (dyn Fn(usize, usize) + Sync);

const STEP_TIMEOUT: Duration = Duration::from_millis(1500);
const RETRIES: u32 = 5;
/// An upload ends when the vehicle asks for nothing new for this long.
const UPLOAD_STALL: Duration = Duration::from_millis(1500 * (RETRIES as u64 + 1));
/// Items a fast upload sends ahead of the vehicle's requests (as many as Mission Planner's Write Fast).
const FAST_WINDOW: u16 = 10;
/// A repeated request this soon after its item went out crossed it on the way: not answered again.
const MIN_REPEAT: Duration = Duration::from_millis(200);

/// Frames whose x/y are latitude/longitude * 1e7 in MISSION_ITEM_INT.
fn is_global(frame: u8) -> bool {
    matches!(frame, 0 | 3 | 5 | 6 | 10 | 11)
}

/// `*_INT` frame variants mean the same thing as the plain ones; normalize for the UI/files.
fn normalize_frame(frame: u8) -> u8 {
    match frame {
        5 => 0,
        6 => 3,
        11 => 10,
        f => f,
    }
}

pub(crate) fn item_from_int(m: &apm::MISSION_ITEM_INT_DATA) -> MissionItem {
    let frame = normalize_frame(m.frame as u8);
    let (x, y) = if is_global(frame) {
        (m.x as f64 / 1e7, m.y as f64 / 1e7)
    } else {
        (m.x as f64, m.y as f64)
    };
    MissionItem {
        command: m.command as u16,
        frame,
        param1: m.param1 as f64,
        param2: m.param2 as f64,
        param3: m.param3 as f64,
        param4: m.param4 as f64,
        x,
        y,
        z: m.z as f64,
        autocontinue: m.autocontinue != 0,
    }
}

pub(crate) fn item_from_float(m: &apm::MISSION_ITEM_DATA) -> MissionItem {
    MissionItem {
        command: m.command as u16,
        frame: normalize_frame(m.frame as u8),
        param1: m.param1 as f64,
        param2: m.param2 as f64,
        param3: m.param3 as f64,
        param4: m.param4 as f64,
        x: m.x as f64,
        y: m.y as f64,
        z: m.z as f64,
        autocontinue: m.autocontinue != 0,
    }
}

pub(crate) fn to_int_msg(item: &MissionItem, seq: u16, sysid: u8, compid: u8, kind: MissionKind) -> Result<MavMessage, String> {
    let command = MavCmd::from_u16(item.command).ok_or_else(|| format!("item {seq}: command {} is not supported", item.command))?;
    let frame = MavFrame::from_u8(item.frame).ok_or_else(|| format!("item {seq}: frame {} is not supported", item.frame))?;
    let (x, y) = if is_global(item.frame) {
        ((item.x * 1e7).round() as i32, (item.y * 1e7).round() as i32)
    } else {
        (item.x.round() as i32, item.y.round() as i32)
    };
    Ok(MavMessage::MISSION_ITEM_INT(apm::MISSION_ITEM_INT_DATA {
        param1: item.param1 as f32,
        param2: item.param2 as f32,
        param3: item.param3 as f32,
        param4: item.param4 as f32,
        x,
        y,
        z: item.z as f32,
        seq,
        command,
        target_system: sysid,
        target_component: compid,
        frame,
        current: 0,
        autocontinue: item.autocontinue as u8,
        mission_type: mav_type(kind),
    }))
}

/// Send `request` on link `link`, then wait for a reply `accept` recognizes; retry on timeout.
async fn request<T>(
    hub: &Hub,
    link: u64,
    sub: &Subscription,
    what: &str,
    request: &MavMessage,
    accept: impl Fn(&MavMessage) -> Option<T>,
) -> Result<T, String> {
    for _ in 0..RETRIES {
        hub.send_on(link, request)?;
        let deadline = Instant::now() + STEP_TIMEOUT;
        while let Some(left) = deadline.checked_duration_since(Instant::now()) {
            let Some((_, msg)) = sub.next(left).await else { break };
            if let Some(v) = accept(&msg) {
                return Ok(v);
            }
        }
    }
    Err(format!("no reply from vehicle ({what})"))
}

/// Not an answer to another ground station, which the vehicle may share its link with (the GCS relay,
/// a radio network): it must not pass for ours. A target of 0 is everyone.
pub(crate) fn is_for_us(m: &MavMessage) -> bool {
    let to = match m {
        MavMessage::MISSION_COUNT(m) => m.target_system,
        MavMessage::MISSION_ITEM_INT(m) => m.target_system,
        MavMessage::MISSION_ITEM(m) => m.target_system,
        MavMessage::MISSION_REQUEST_INT(m) => m.target_system,
        MavMessage::MISSION_REQUEST(m) => m.target_system,
        MavMessage::MISSION_ACK(m) => m.target_system,
        MavMessage::COMMAND_ACK(m) => m.target_system,
        _ => return true,
    };
    to == 0 || to == crate::link::gcs_sysid()
}

fn from_vehicle(sysid: u8) -> impl Fn(&MavHeader, &MavMessage) -> bool + Send + 'static {
    move |h, m| {
        h.system_id == sysid as u32
            && is_for_us(m)
            && matches!(
                m,
                MavMessage::MISSION_COUNT(_)
                    | MavMessage::MISSION_ITEM_INT(_)
                    | MavMessage::MISSION_ITEM(_)
                    | MavMessage::MISSION_REQUEST_INT(_)
                    | MavMessage::MISSION_REQUEST(_)
                    | MavMessage::MISSION_ACK(_)
            )
    }
}

/// ArduPilot answers `current = 3` with "accepted" on every vehicle, but only Plane acts on it: Copter,
/// Rover, Sub and Blimp have GCS_MAVLINK's empty `handle_change_alt_request` (libraries/GCS_MAVLink/GCS.h
/// and GCS_Common.cpp, 4.5 to 4.7). PX4 takes mission items only during an upload (mavlink_mission.cpp).
pub fn takes_altitude_change(fw: Firmware) -> bool {
    fw == Firmware::ArduPlane
}

/// Change the altitude the vehicle is flying to, without changing where it goes (Mission Planner's
/// "Change Alt"): ArduPilot reads a MISSION_ITEM with `current = 3` as "new target altitude
/// only" (the current waypoint / loiter / guided target). Only ArduPlane does it
/// ([`takes_altitude_change`]); others are refused here. `frame` is the altitude frame
/// (3 relative to home, 0 above mean sea level, 10 above terrain); `alt` in meters. Waits for
/// the vehicle's MISSION_ACK. Don't call it during a mission transfer (it answers with a
/// MISSION_ACK too).
pub fn change_altitude(hub: &Hub, sysid: u8, alt: f32, frame: u8) -> Result<(), String> {
    finish(change_altitude_async(hub, sysid, alt, frame))
}

/// [`change_altitude`], awaited.
pub async fn change_altitude_async(hub: &Hub, sysid: u8, alt: f32, frame: u8) -> Result<(), String> {
    if !matches!(frame, 0 | 3 | 10) {
        return Err(format!("altitude frame {frame} is not supported"));
    }
    let link = hub.link_id();
    let (compid, fw) = hub.vehicle_target(sysid)?;
    if !takes_altitude_change(fw) {
        return Err(format!("only ArduPlane changes its altitude this way (this one is {fw:?})"));
    }
    let sub = hub.subscribe(from_vehicle(sysid));
    let msg = MavMessage::MISSION_ITEM_INT(apm::MISSION_ITEM_INT_DATA {
        seq: 0,
        command: MavCmd::MAV_CMD_NAV_WAYPOINT,
        frame: MavFrame::from_u8(frame).unwrap_or(MavFrame::MAV_FRAME_GLOBAL_RELATIVE_ALT),
        current: 3, // "altitude change only"
        autocontinue: 1,
        z: alt,
        target_system: sysid,
        target_component: compid,
        mission_type: MavMissionType::MAV_MISSION_TYPE_MISSION,
        ..Default::default()
    });
    let result = request(hub, link, &sub, "change altitude", &msg, |m| match m {
        MavMessage::MISSION_ACK(a) if a.mission_type == MavMissionType::MAV_MISSION_TYPE_MISSION => Some(a.mavtype),
        _ => None,
    })
    .await?;
    if result == MavMissionResult::MAV_MISSION_ACCEPTED {
        Ok(())
    } else {
        Err(format!("the vehicle refused the altitude change ({result:?})"))
    }
}

/// How long the vehicle has to report Guided after being asked to switch ("Fly To Here").
const MODE_SWITCH_TIMEOUT: Duration = Duration::from_secs(3);

/// Fly to a point and hold there (Mission Planner's "Fly To Here" / "Fly To Here Alt"). ArduPilot
/// only takes a guided target in Guided mode, so the vehicle is switched to Guided first (if it
/// isn't already) and MCS waits until its heartbeat reports it. Then the point goes as a
/// MISSION_ITEM with `current = 2` ("guided mode target"). Plane circles the point (loiter
/// radius), Copter hovers over it, Rover and Sub hold there. `alt` in meters in `frame` (3
/// relative to home, 0 above mean sea level, 10 above terrain). Waits for the vehicle's
/// MISSION_ACK. Don't call it during a mission transfer (it answers with a MISSION_ACK too).
/// Returns the Guided mode number (the DATA map shows the point while the vehicle stays in it).
pub fn fly_to(hub: &Hub, sysid: u8, lat: f64, lon: f64, alt: f32, frame: u8) -> Result<u32, String> {
    finish(fly_to_async(hub, sysid, lat, lon, alt, frame))
}

/// [`fly_to`], awaited.
pub async fn fly_to_async(hub: &Hub, sysid: u8, lat: f64, lon: f64, alt: f32, frame: u8) -> Result<u32, String> {
    if !matches!(frame, 0 | 3 | 10) {
        return Err(format!("altitude frame {frame} is not supported"));
    }
    if !(lat.is_finite() && lon.is_finite() && alt.is_finite() && lat.abs() <= 90.0 && lon.abs() <= 180.0) {
        return Err(format!("{lat}, {lon} at {alt} m is not a position to fly to"));
    }
    let link = hub.link_id();
    let (compid, fw) = hub.vehicle_target(sysid)?;
    let guided = crate::modes::guided_mode(fw).ok_or_else(|| format!("Fly To Here works with ArduPilot vehicles only for now (this one is {fw:?})"))?;
    let mode_now = || hub.vehicle_snapshot(sysid).map(|v| v.mode_num);
    if mode_now() != Some(guided) {
        hub.set_mode_on(link, sysid, guided)?;
        let deadline = Instant::now() + MODE_SWITCH_TIMEOUT;
        while mode_now() != Some(guided) {
            if hub.link_id() != link {
                return Err("the link changed; no point was sent".into());
            }
            if Instant::now() >= deadline {
                let still = hub.vehicle_snapshot(sysid).map(|v| v.mode_name).unwrap_or_default();
                return Err(format!("the vehicle didn't switch to Guided (still in {still}); no point was sent"));
            }
            pause(Duration::from_millis(50)).await;
        }
    }
    let sub = hub.subscribe(from_vehicle(sysid));
    let msg = MavMessage::MISSION_ITEM_INT(apm::MISSION_ITEM_INT_DATA {
        seq: 0,
        command: MavCmd::MAV_CMD_NAV_WAYPOINT,
        frame: MavFrame::from_u8(frame).unwrap_or(MavFrame::MAV_FRAME_GLOBAL_RELATIVE_ALT),
        current: 2, // "guided mode target"
        autocontinue: 1,
        x: (lat * 1e7).round() as i32,
        y: (lon * 1e7).round() as i32,
        z: alt,
        target_system: sysid,
        target_component: compid,
        mission_type: MavMissionType::MAV_MISSION_TYPE_MISSION,
        ..Default::default()
    });
    let result = request(hub, link, &sub, "fly to", &msg, |m| match m {
        MavMessage::MISSION_ACK(a) if a.mission_type == MavMissionType::MAV_MISSION_TYPE_MISSION => Some(a.mavtype),
        _ => None,
    })
    .await?;
    if result == MavMissionResult::MAV_MISSION_ACCEPTED {
        Ok(guided)
    } else {
        Err(format!("the vehicle refused the point ({result:?})"))
    }
}

/// Read the mission, fence or rally list stored on the vehicle. While a telemetry log plays: the
/// list the log shows the vehicle had at the moment shown (empty when the log has none).
pub fn download(hub: &Hub, sysid: u8, kind: MissionKind, progress: Progress) -> Result<Mission, String> {
    finish(download_async(hub, sysid, kind, progress))
}

/// [`download`], awaited.
pub async fn download_async(hub: &Hub, sysid: u8, kind: MissionKind, progress: Progress<'_>) -> Result<Mission, String> {
    let link = hub.link_id();
    let (compid, fw) = hub.vehicle_target(sysid)?;
    let epoch = hub.sources_epoch();
    if let Some(player) = hub.playback() {
        let mission = player.mission(sysid, kind);
        if kind == MissionKind::Mission {
            hub.remember_mission(sysid, mission.items.iter().map(|i| i.command).collect());
        }
        if kind == MissionKind::Fence {
            hub.remember_fence(epoch, sysid, &mission.items);
        }
        return Ok(mission);
    }
    let sub = hub.subscribe(from_vehicle(sysid));
    let mt = mav_type(kind);
    let is_kind = |t: MavMissionType| t == mt;

    let list = MavMessage::MISSION_REQUEST_LIST(apm::MISSION_REQUEST_LIST_DATA {
        target_system: sysid,
        target_component: compid,
        mission_type: mt,
    });
    let count = request(hub, link, &sub, &format!("{} count", kind.noun()), &list, |m| match m {
        MavMessage::MISSION_COUNT(c) if is_kind(c.mission_type) => Some(Ok(c.count)),
        // Firmware without fence/rally support over this protocol says so instead of a count.
        MavMessage::MISSION_ACK(a) if is_kind(a.mission_type) && a.mavtype != MavMissionResult::MAV_MISSION_ACCEPTED => Some(Err(format!(
            "vehicle refused to send its {}: {}",
            kind.noun(),
            format!("{:?}", a.mavtype).trim_start_matches("MAV_MISSION_")
        ))),
        _ => None,
    })
    .await??;
    progress(0, count as usize);

    let mut items = Vec::with_capacity(count as usize);
    for seq in 0..count {
        let req = MavMessage::MISSION_REQUEST_INT(apm::MISSION_REQUEST_INT_DATA {
            seq,
            target_system: sysid,
            target_component: compid,
            mission_type: mt,
        });
        let item = request(hub, link, &sub, &format!("item {seq} of {count}"), &req, |m| match m {
            MavMessage::MISSION_ITEM_INT(i) if i.seq == seq && is_kind(i.mission_type) => Some(item_from_int(i)),
            MavMessage::MISSION_ITEM(i) if i.seq == seq && is_kind(i.mission_type) => Some(item_from_float(i)),
            _ => None,
        })
        .await?;
        items.push(item);
        progress(seq as usize + 1, count as usize);
    }

    let done = MavMessage::MISSION_ACK(apm::MISSION_ACK_DATA {
        target_system: sysid,
        target_component: compid,
        mavtype: MavMissionResult::MAV_MISSION_ACCEPTED,
        mission_type: mt,
        opaque_id: 0,
    });
    hub.send_on(link, &done)?;

    // Only ArduPilot's mission list has home as item 0.
    let home = if kind == MissionKind::Mission && fw != Firmware::Px4 && !items.is_empty() {
        Some(items.remove(0))
    } else {
        None
    };
    // A plan numbers DO_JUMP targets as ArduPilot does, on every vehicle.
    if kind == MissionKind::Mission && fw == Firmware::Px4 {
        mcs_mission::jumps_from_px4(&mut items);
    }
    if kind == MissionKind::Mission {
        hub.remember_mission(sysid, items.iter().map(|i| i.command).collect());
    }
    if kind == MissionKind::Fence {
        hub.remember_fence(epoch, sysid, &items);
    }
    Ok(Mission { home, items })
}

/// Replace the vehicle's mission, fence or rally list: each item sent when the vehicle asks for it.
pub fn upload(hub: &Hub, sysid: u8, kind: MissionKind, mission: &Mission, progress: Progress) -> Result<(), String> {
    finish(upload_async(hub, sysid, kind, mission, false, progress))
}

/// [`upload`] with items sent ahead of the vehicle's requests, for links with a long delay or that
/// lose the vehicle's messages (Mission Planner's Write Fast; unlike it, for every list, and done
/// only when the vehicle confirms the whole list). The vehicle takes items in order only, so after
/// a lost one it goes back to the item the vehicle wants, with fewer ahead for a while.
pub fn upload_fast(hub: &Hub, sysid: u8, kind: MissionKind, mission: &Mission, progress: Progress) -> Result<(), String> {
    finish(upload_async(hub, sysid, kind, mission, true, progress))
}

/// [`upload`] or, when `fast`, [`upload_fast`], awaited.
pub async fn upload_async(hub: &Hub, sysid: u8, kind: MissionKind, mission: &Mission, fast: bool, progress: Progress<'_>) -> Result<(), String> {
    let ahead = if fast { FAST_WINDOW } else { 1 };
    let (link, epoch) = (hub.link_id(), hub.sources_epoch());
    upload_list(hub, link, sysid, kind, mission, ahead, progress).await?;
    if hub.link_id() != link {
        return Err("the link changed".into()); // what is remembered now is of another vehicle
    }
    if kind == MissionKind::Mission {
        hub.remember_mission(sysid, mission.items.iter().map(|i| i.command).collect());
    }
    if kind == MissionKind::Fence {
        hub.remember_fence(epoch, sysid, &mission.items);
    }
    Ok(())
}

/// Only on link `link`: another one may have another vehicle with the same id.
async fn upload_list(hub: &Hub, link: u64, sysid: u8, kind: MissionKind, mission: &Mission, ahead: u16, progress: Progress<'_>) -> Result<(), String> {
    let (compid, fw) = hub.vehicle_target(sysid)?;
    let mt = mav_type(kind);
    let is_kind = |t: MavMissionType| t == mt;

    let mut list: Vec<MissionItem> = Vec::with_capacity(mission.items.len() + 1);
    // ArduPilot expects home as item 0 of the mission (it is overwritten by the vehicle's real
    // home). Fence and rally lists have no home item.
    if kind == MissionKind::Mission && fw != Firmware::Px4 {
        let home = mission.home.clone().unwrap_or_else(|| {
            let h = hub.vehicle_home(sysid).unwrap_or_default();
            MissionItem::home(h.lat, h.lon, h.alt)
        });
        list.push(home);
    }
    list.extend(mission.items.iter().cloned().map(|mut it| {
        // Fence points have no altitude and must use a global (lat/lon) frame.
        if kind == MissionKind::Fence {
            it.frame = MavFrame::MAV_FRAME_GLOBAL as u8;
        }
        it
    }));
    // A plan numbers DO_JUMP targets as ArduPilot does (first row 1); PX4 has no home item.
    if kind == MissionKind::Mission && fw == Firmware::Px4 {
        mcs_mission::jumps_to_px4(&mut list);
    }
    let count = u16::try_from(list.len()).map_err(|_| format!("{} too long", kind.noun()))?;
    // Encode (and so validate) everything before touching the vehicle's list.
    let msgs = list
        .iter()
        .zip(0..)
        .map(|(item, seq)| to_int_msg(item, seq, sysid, compid, kind))
        .collect::<Result<Vec<_>, _>>()?;

    let sub = hub.subscribe(from_vehicle(sysid));
    let count_msg = MavMessage::MISSION_COUNT(apm::MISSION_COUNT_DATA {
        count,
        target_system: sysid,
        target_component: compid,
        mission_type: mt,
        opaque_id: 0,
    });
    hub.send_on(link, &count_msg)?;
    progress(0, count as usize);

    let mut items = ItemSender::new(hub, link, &msgs, ahead);
    let mut last_sent = Instant::now();
    let mut last_progress = Instant::now();
    // The last item was sent again after a silence: the vehicle's final answer may have been lost.
    let mut end_repeated = false;
    loop {
        if last_progress.elapsed() >= UPLOAD_STALL {
            return Err(match items.wanted {
                None => "vehicle did not respond to the upload".into(),
                Some(s) => format!("upload stalled at item {s} of {count}"),
            });
        }
        let Some((_, msg)) = sub.next(STEP_TIMEOUT.saturating_sub(last_sent.elapsed())).await else {
            match items.wanted {
                None => hub.send_on(link, &count_msg)?,
                Some(seq) => {
                    end_repeated |= seq + 1 == count;
                    items.go_back(seq)?;
                }
            }
            last_sent = Instant::now();
            continue;
        };
        let seq = match &msg {
            MavMessage::MISSION_REQUEST_INT(r) if is_kind(r.mission_type) => r.seq,
            MavMessage::MISSION_REQUEST(r) if is_kind(r.mission_type) => r.seq,
            MavMessage::MISSION_ACK(a) if is_kind(a.mission_type) => match a.mavtype {
                MavMissionResult::MAV_MISSION_ACCEPTED => {
                    progress(count as usize, count as usize);
                    return Ok(());
                }
                // An item it didn't expect (one sent twice, or the ones after a lost one): it
                // skipped that item and still wants the one it asked for.
                MavMissionResult::MAV_MISSION_INVALID_SEQUENCE => {
                    if items.out_of_order()? {
                        last_sent = Instant::now();
                    }
                    continue;
                }
                refused => {
                    let hint = match refused {
                        // Seen when uploading right after boot, before mission storage is ready.
                        MavMissionResult::MAV_MISSION_NO_SPACE => " (too many items for the vehicle, or it is still starting up; wait a few seconds and retry)",
                        // What ArduPilot answers to an item once it has the whole list.
                        MavMissionResult::MAV_MISSION_ERROR if end_repeated => {
                            " (it may already have all of it, its confirmation lost on the way; read it back to check)"
                        }
                        _ => "",
                    };
                    return Err(format!(
                        "vehicle rejected the {}: {}{hint}",
                        kind.noun(),
                        format!("{refused:?}").trim_start_matches("MAV_MISSION_")
                    ));
                }
            },
            _ => continue,
        };
        if seq >= count {
            return Err(format!("vehicle asked for item {seq} but the mission has {count}"));
        }
        if items.wanted != Some(seq) {
            last_progress = Instant::now();
        }
        if items.requested(seq)? {
            last_sent = Instant::now();
        }
        progress(seq as usize + 1, count as usize);
    }
}

/// Sends an upload's items: the one the vehicle wants, and up to `max_window - 1` after it.
/// Always MISSION_ITEM_INT, even to the old MISSION_REQUEST (as the spec requires): the float
/// MISSION_ITEM loses ~1 m of position precision.
struct ItemSender<'a> {
    hub: &'a Hub,
    link: u64,
    msgs: &'a [MavMessage],
    max_window: u16,
    window: u16,
    /// The item the vehicle last asked for.
    wanted: Option<u16>,
    /// The next item to send.
    next: u16,
    /// When each item last went out, and whether it went out more than once.
    sent: Vec<Option<(Instant, bool)>>,
    /// How long the vehicle's request for the next item takes to come after an item.
    round_trip: Duration,
    /// The wanted item was already sent again for this one's INVALID_SEQUENCE.
    went_back_for: Option<u16>,
}

impl<'a> ItemSender<'a> {
    fn new(hub: &'a Hub, link: u64, msgs: &'a [MavMessage], max_window: u16) -> Self {
        Self {
            hub,
            link,
            msgs,
            max_window,
            window: max_window,
            wanted: None,
            next: 0,
            sent: vec![None; msgs.len()],
            round_trip: Duration::ZERO,
            went_back_for: None,
        }
    }

    /// The vehicle asked for `seq`. False: nothing sent (its item is on the way, or the window is).
    fn requested(&mut self, seq: u16) -> Result<bool, String> {
        match self.wanted {
            Some(w) if seq == w => {
                // ArduPilot repeats a request after 1 s, PX4 after 0.25 s, however long the link
                // takes: only an item out for longer than a round trip was lost.
                let patience = (self.round_trip * 3 / 2).clamp(MIN_REPEAT, STEP_TIMEOUT);
                if self.sent.get(seq as usize).copied().flatten().is_some_and(|(at, _)| at.elapsed() < patience) {
                    return Ok(false);
                }
                self.go_back(seq)?;
                return Ok(true);
            }
            Some(w) if seq > w => {
                if let Some((at, false)) = self.sent.get(seq as usize - 1).copied().flatten() {
                    self.round_trip = at.elapsed();
                }
                self.window = (self.window + 1).min(self.max_window);
                self.next = self.next.max(seq);
            }
            // The first request, or the vehicle started over (it got a second MISSION_COUNT).
            _ => {
                self.next = seq;
                self.went_back_for = None;
            }
        }
        self.wanted = Some(seq);
        self.fill()
    }

    /// The vehicle got an item it didn't expect. Sending ahead, that means the wanted one was
    /// lost: send again from there, once. One at a time, it was only a repeat.
    fn out_of_order(&mut self) -> Result<bool, String> {
        match self.wanted {
            Some(w) if self.max_window > 1 && self.went_back_for != Some(w) => {
                self.went_back_for = Some(w);
                self.go_back(w)?;
                Ok(true)
            }
            _ => Ok(false),
        }
    }

    /// Send again from `seq` on, fewer ahead.
    fn go_back(&mut self, seq: u16) -> Result<(), String> {
        self.window = (self.window / 2).max(1);
        self.next = seq;
        self.fill().map(|_| ())
    }

    fn fill(&mut self) -> Result<bool, String> {
        let end = (self.wanted.unwrap_or(0) as usize + self.window as usize).min(self.msgs.len());
        let from = self.next as usize;
        for i in from..end {
            let (Some(msg), Some(sent)) = (self.msgs.get(i), self.sent.get_mut(i)) else {
                break;
            };
            self.hub.send_on(self.link, msg)?;
            *sent = Some((Instant::now(), sent.is_some()));
        }
        self.next = self.next.max(end as u16);
        Ok(from < end)
    }
}

// ---------------------------------------------------------------- from a telemetry log
/// The lists a telemetry log (.tlog) saw move between the vehicle and a ground station: for each,
/// the last complete transfer (MISSION_COUNT, then every item). None: no complete one.
#[derive(Debug, Default, PartialEq)]
pub struct TlogMissions {
    pub mission: Option<Mission>,
    pub fence: Option<Mission>,
    pub rally: Option<Mission>,
}

fn kind_of_type(t: MavMissionType) -> Option<MissionKind> {
    match t {
        MavMissionType::MAV_MISSION_TYPE_MISSION => Some(MissionKind::Mission),
        MavMissionType::MAV_MISSION_TYPE_FENCE => Some(MissionKind::Fence),
        MavMissionType::MAV_MISSION_TYPE_RALLY => Some(MissionKind::Rally),
        _ => None,
    }
}

/// The messages a transfer of `m` as `kind` carries (MISSION_COUNT, then each MISSION_ITEM_INT;
/// ArduPilot's home first as item 0), to vehicle 1: for tests and for logs made to order.
pub fn transfer_messages(m: &Mission, kind: MissionKind) -> Result<Vec<MavMessage>, String> {
    let items: Vec<&MissionItem> = m.home.iter().filter(|_| kind == MissionKind::Mission).chain(&m.items).collect();
    let mut out = vec![MavMessage::MISSION_COUNT(apm::MISSION_COUNT_DATA {
        count: items.len() as u16,
        target_system: 1,
        target_component: 1,
        mission_type: mav_type(kind),
        opaque_id: 0,
    })];
    for (seq, it) in items.into_iter().enumerate() {
        out.push(to_int_msg(it, seq as u16, 1, 1, kind)?);
    }
    Ok(out)
}

/// The lists transferred in a telemetry log's bytes ([`crate::tlog`]'s format). A transfer is
/// one conversation: its items come from the system and component that sent MISSION_COUNT, to
/// the one it named (a log can hold several vehicles and ground stations). ArduPilot's mission
/// item 0 is home; a mission whose vehicle says it is PX4 (its HEARTBEAT) has no home item.
pub fn from_tlog(data: &[u8]) -> TlogMissions {
    struct Transfer {
        /// Sender and target (system, component) of the MISSION_COUNT.
        from: (u8, u8),
        to: (u8, u8),
        items: Vec<Option<MissionItem>>,
    }
    let mut open: [Option<Transfer>; 3] = [None, None, None];
    // Each complete list, with the systems at both ends of its transfer: which one is the
    // vehicle is decided after the whole log is read (its HEARTBEAT can come later).
    let mut done: [Option<(Vec<MissionItem>, u8, u8)>; 3] = [None, None, None];
    fn of<T>([mission, fence, rally]: &mut [Option<T>; 3], k: MissionKind) -> &mut Option<T> {
        match k {
            MissionKind::Mission => mission,
            MissionKind::Fence => fence,
            MissionKind::Rally => rally,
        }
    }
    // Each vehicle's autopilot, from its HEARTBEAT (ground stations say INVALID).
    let mut autopilot: std::collections::HashMap<u8, apm::MavAutopilot> = std::collections::HashMap::new();
    for f in crate::tlog::frames(data) {
        let from = (f.header.system_id as u8, f.header.component_id);
        let (t, seq, to, item) = match f.msg {
            Some(MavMessage::HEARTBEAT(h)) => {
                if h.autopilot != apm::MavAutopilot::MAV_AUTOPILOT_INVALID {
                    autopilot.insert(from.0, h.autopilot);
                }
                continue;
            }
            Some(MavMessage::MISSION_COUNT(c)) => {
                if let Some(k) = kind_of_type(c.mission_type) {
                    let tr = Transfer {
                        from,
                        to: (c.target_system, c.target_component),
                        items: vec![None; c.count as usize],
                    };
                    if c.count == 0 {
                        *of(&mut open, k) = None;
                        *of(&mut done, k) = Some((Vec::new(), tr.from.0, tr.to.0));
                    } else {
                        *of(&mut open, k) = Some(tr);
                    }
                }
                continue;
            }
            Some(MavMessage::MISSION_ITEM_INT(m)) => (m.mission_type, m.seq, (m.target_system, m.target_component), item_from_int(&m)),
            Some(MavMessage::MISSION_ITEM(m)) => (m.mission_type, m.seq, (m.target_system, m.target_component), item_from_float(&m)),
            _ => continue,
        };
        let Some(k) = kind_of_type(t) else { continue };
        let Some(tr) = of(&mut open, k).as_mut().filter(|tr| tr.from == from && tr.to == to) else {
            continue;
        };
        if let Some(slot) = tr.items.get_mut(seq as usize) {
            *slot = Some(item);
        }
        if tr.items.iter().all(Option::is_some)
            && let Some(tr) = of(&mut open, k).take()
        {
            *of(&mut done, k) = Some((tr.items.into_iter().flatten().collect(), tr.from.0, tr.to.0));
        }
    }
    let list = |got: Option<(Vec<MissionItem>, u8, u8)>, kind: MissionKind| {
        got.map(|(mut items, from, to)| {
            // The vehicle: the end that sent a vehicle's HEARTBEAT anywhere in the log.
            let vehicle = if autopilot.contains_key(&from) { from } else { to };
            let px4 = autopilot.get(&vehicle) == Some(&apm::MavAutopilot::MAV_AUTOPILOT_PX4);
            let home = (kind == MissionKind::Mission && !px4 && !items.is_empty()).then(|| items.remove(0));
            if kind == MissionKind::Mission && px4 {
                mcs_mission::jumps_from_px4(&mut items);
            }
            Mission { home, items }
        })
    };
    let [m, fe, r] = done;
    TlogMissions {
        mission: list(m, MissionKind::Mission),
        fence: list(fe, MissionKind::Fence),
        rally: list(r, MissionKind::Rally),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missions_come_back_from_a_telemetry_log() {
        let h = MavHeader {
            system_id: 1,
            component_id: 1,
            sequence: 0,
        };
        let item = |seq: u16, t: MavMissionType, command: u16, lat: f64| {
            to_int_msg(
                &MissionItem {
                    command,
                    frame: if command >= 5000 { 0 } else { 3 },
                    param1: 0.0,
                    param2: 0.0,
                    param3: 0.0,
                    param4: 0.0,
                    x: lat,
                    y: 149.0,
                    z: 50.0,
                    autocontinue: true,
                },
                seq,
                1,
                1,
                kind_of_type(t).unwrap(),
            )
            .map(|m| {
                if let MavMessage::MISSION_ITEM_INT(mut d) = m {
                    d.mission_type = t;
                    MavMessage::MISSION_ITEM_INT(d)
                } else {
                    m
                }
            })
            .unwrap()
        };
        let count = |n: u16, t: MavMissionType| {
            MavMessage::MISSION_COUNT(apm::MISSION_COUNT_DATA {
                count: n,
                target_system: 1,
                target_component: 1,
                mission_type: t,
                opaque_id: 0,
            })
        };
        let mt = MavMissionType::MAV_MISSION_TYPE_MISSION;
        let ft = MavMissionType::MAV_MISSION_TYPE_FENCE;
        let mut log = Vec::new();
        let mut t = 0;
        let mut rec = |m: MavMessage| {
            t += 1000;
            log.extend(crate::tlog::encode(t, &h, &m));
        };
        // A mission of home + 2, then a second transfer cut short: the first is the last complete.
        rec(count(3, mt));
        for (s, lat) in [(0, -35.0), (1, -35.1), (2, -35.2)] {
            rec(item(s, mt, 16, lat));
        }
        rec(count(3, mt));
        rec(item(0, mt, 16, -36.0));
        // A fence of three vertices, items arriving out of order (a resent request).
        rec(count(3, ft));
        for s in [0, 2, 1] {
            rec(item(s, ft, 5001, -35.0 - s as f64 / 100.0));
        }
        let got = from_tlog(&log);
        let m = got.mission.unwrap();
        assert!((m.home.unwrap().x + 35.0).abs() < 1e-6);
        assert_eq!(m.items.len(), 2);
        assert_eq!(got.fence.unwrap().items.len(), 3);
        assert_eq!(got.rally, None);
    }

    #[test]
    fn a_telemetry_log_keeps_each_conversation_apart() {
        let item = |seq: u16, lat: f64| {
            to_int_msg(
                &MissionItem {
                    command: 16,
                    frame: 3,
                    param1: 0.0,
                    param2: 0.0,
                    param3: 0.0,
                    param4: 0.0,
                    x: lat,
                    y: 149.0,
                    z: 50.0,
                    autocontinue: true,
                },
                seq,
                1,
                1,
                MissionKind::Mission,
            )
            .unwrap()
        };
        let count = |n: u16| {
            MavMessage::MISSION_COUNT(apm::MISSION_COUNT_DATA {
                count: n,
                target_system: 1,
                target_component: 1,
                mission_type: MavMissionType::MAV_MISSION_TYPE_MISSION,
                opaque_id: 0,
            })
        };
        let heartbeat = |autopilot| {
            MavMessage::HEARTBEAT(apm::HEARTBEAT_DATA {
                autopilot,
                ..Default::default()
            })
        };
        let gcs = MavHeader {
            system_id: 255,
            component_id: 190,
            sequence: 0,
        };
        let other = MavHeader {
            system_id: 7,
            component_id: 1,
            sequence: 0,
        };
        let vehicle = MavHeader {
            system_id: 1,
            component_id: 1,
            sequence: 0,
        };
        let mut log = Vec::new();
        let mut t = 0;
        let mut rec = |h: &MavHeader, m: MavMessage| {
            t += 1000;
            log.extend(crate::tlog::encode(t, h, &m));
        };
        rec(&vehicle, heartbeat(apm::MavAutopilot::MAV_AUTOPILOT_ARDUPILOTMEGA));
        rec(&gcs, heartbeat(apm::MavAutopilot::MAV_AUTOPILOT_INVALID));
        // An upload from the ground station: home + 1. Another system's item 1 in between is
        // not part of it.
        rec(&gcs, count(2));
        rec(&gcs, item(0, -35.0));
        rec(&other, item(1, -40.0));
        rec(&gcs, item(1, -35.1));
        // Another system says it is PX4: the ArduPilot vehicle's home stays home.
        rec(&other, heartbeat(apm::MavAutopilot::MAV_AUTOPILOT_PX4));
        let m = from_tlog(&log).mission.unwrap();
        assert!((m.home.unwrap().x + 35.0).abs() < 1e-6);
        assert_eq!(m.items.len(), 1);
        assert!((m.items[0].x + 35.1).abs() < 1e-6);
    }

    #[test]
    fn a_px4_vehicle_is_known_by_a_heartbeat_after_its_transfer() {
        // A download from a PX4 vehicle (no home item) logged before its first HEARTBEAT: a
        // waypoint, then a jump to it (PX4's item 0).
        let gcs = MavHeader {
            system_id: 255,
            component_id: 190,
            sequence: 0,
        };
        let vehicle = MavHeader {
            system_id: 1,
            component_id: 1,
            sequence: 0,
        };
        let wp = MissionItem {
            command: 16,
            frame: 3,
            param1: 0.0,
            param2: 0.0,
            param3: 0.0,
            param4: 0.0,
            x: -35.0,
            y: 149.0,
            z: 50.0,
            autocontinue: true,
        };
        let jump = MissionItem {
            command: mcs_mission::DO_JUMP,
            frame: 2,
            param1: 0.0,
            param2: 1.0,
            x: 0.0,
            y: 0.0,
            z: 0.0,
            ..wp.clone()
        };
        let mut log = Vec::new();
        let mut t = 0;
        let mut rec = |h: &MavHeader, m: MavMessage| {
            t += 1000;
            log.extend(crate::tlog::encode(t, h, &m));
        };
        rec(
            &gcs,
            MavMessage::HEARTBEAT(apm::HEARTBEAT_DATA {
                autopilot: apm::MavAutopilot::MAV_AUTOPILOT_INVALID,
                ..Default::default()
            }),
        );
        let mt = MavMissionType::MAV_MISSION_TYPE_MISSION;
        rec(
            &vehicle,
            MavMessage::MISSION_COUNT(apm::MISSION_COUNT_DATA {
                count: 2,
                target_system: 255,
                target_component: 190,
                mission_type: mt,
                opaque_id: 0,
            }),
        );
        rec(&vehicle, to_int_msg(&wp, 0, 255, 190, MissionKind::Mission).unwrap());
        rec(&vehicle, to_int_msg(&jump, 1, 255, 190, MissionKind::Mission).unwrap());
        rec(
            &vehicle,
            MavMessage::HEARTBEAT(apm::HEARTBEAT_DATA {
                autopilot: apm::MavAutopilot::MAV_AUTOPILOT_PX4,
                ..Default::default()
            }),
        );
        let m = from_tlog(&log).mission.unwrap();
        assert_eq!(m.home, None, "PX4's first item is a waypoint, not home");
        assert_eq!(m.items.len(), 2);
        assert_eq!(m.items[1].param1, 1.0, "the jump names the plan's first row");
    }

    #[test]
    fn int_conversion_round_trips_positions_and_params() {
        let wp = MissionItem {
            command: 16,
            frame: 3,
            param1: 2.0,
            param2: 0.0,
            param3: 0.0,
            param4: 0.0,
            x: -35.3632621,
            y: 149.1652374,
            z: 100.0,
            autocontinue: true,
        };
        let MavMessage::MISSION_ITEM_INT(m) = to_int_msg(&wp, 3, 1, 1, MissionKind::Mission).unwrap() else {
            panic!()
        };
        assert_eq!(m.x, -353632621);
        assert_eq!(item_from_int(&m), wp);

        // DO_JUMP: non-positional, x/y are raw params.
        let jump = MissionItem {
            command: 177,
            frame: 2,
            param1: 2.0,
            param2: 3.0,
            x: 0.0,
            y: 0.0,
            ..wp
        };
        let MavMessage::MISSION_ITEM_INT(m) = to_int_msg(&jump, 4, 1, 1, MissionKind::Mission).unwrap() else {
            panic!()
        };
        assert_eq!(item_from_int(&m), jump);
    }

    #[test]
    fn int_frames_are_normalized() {
        let MavMessage::MISSION_ITEM_INT(mut m) = to_int_msg(&MissionItem::home(1.0, 2.0, 3.0), 0, 1, 1, MissionKind::Mission).unwrap() else {
            panic!()
        };
        m.frame = MavFrame::MAV_FRAME_GLOBAL_RELATIVE_ALT_INT;
        assert_eq!(item_from_int(&m).frame, 3);
    }

    /// The catalog (mcs-mission, which has no MAVLink dialect) offers only real MAVLink commands.
    #[test]
    fn catalog_commands_are_mavlink_commands() {
        for c in mcs_mission::mission_commands::catalog().commands {
            assert!(MavCmd::from_u16(c.id).is_some(), "{} ({}) is not a MAVLink command", c.name, c.id);
        }
    }

    #[test]
    fn unknown_command_is_rejected_before_sending() {
        let bad = MissionItem {
            command: 65000,
            ..MissionItem::home(0.0, 0.0, 0.0)
        };
        assert!(to_int_msg(&bad, 0, 1, 1, MissionKind::Mission).is_err());
    }
}
