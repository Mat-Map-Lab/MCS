//! QGroundControl `.plan` files: read into a plan, and written from one. Format from
//! <https://docs.qgroundcontrol.com/master/en/qgc-dev-guide/file_formats/plan.html> (plan version
//! 1, mission version 2, geoFence version 2, rallyPoints version 3; version-2 rally points, plain
//! `[lat, lon, alt]` relative to home, are read too).
//!
//! Where the doc is silent we say so here and in the warnings:
//! - Altitude modes (`globalPlanAltitudeMode`, `AltitudeMode`): their values aren't documented.
//!   On read each item's MAVLink `frame` decides. On write the plan's is the doc's example (1),
//!   and each item's follows its `frame`, as QGroundControl's `AltitudeFrame` enum numbers them
//!   (QGroundControlQmlGlobal.h: 1 relative, 2 absolute, 4 terrain): QGroundControl takes an
//!   item's mode from the file over its frame, and 0 ("mixed") is not a mode an item can have.
//! - `cruiseSpeed` / `hoverSpeed` are required, MCS plans have none: the doc's example values.
//! - A fence circle's radius has no unit in the doc: meters, as MAVLink's fence commands.
//! - A complex item (survey, corridor scan) is read as the items it made
//!   (`TransectStyleComplexItem.Items`); its settings are QGC's, not ours. One without them is
//!   skipped, with a warning.
//! - A DO_JUMP's target (param 1) is a `doJumpId` in the file: it is turned into the target row's
//!   number as a plan counts it (the first row is 1, on every firmware: [`crate::jumps_from_px4`]),
//!   whatever the file's `firmwareType`. Export writes each row's doJumpId as its row number, so
//!   the target is written as it is.
//!
//! Lossy on write (warned): MCS surveys become their rows, locks and overlays aren't kept, and a
//! fence return point (5000) has no place in the format.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::MissionItem;
use crate::missionfile::{PlanFile, PlanRow};

const FENCE_RETURN: u16 = 5000;
const FENCE_POLY_INCLUSION: u16 = 5001;
const FENCE_POLY_EXCLUSION: u16 = 5002;
const FENCE_CIRCLE_INCLUSION: u16 = 5003;
const FENCE_CIRCLE_EXCLUSION: u16 = 5004;
const RALLY: u16 = 5100;
/// MAV_FRAME_GLOBAL: fence items' frame.
const FRAME_GLOBAL: u8 = 0;
/// MAV_FRAME_GLOBAL_RELATIVE_ALT.
const FRAME_RELATIVE: u8 = 3;
/// MAV_FRAME_GLOBAL_TERRAIN_ALT.
const FRAME_TERRAIN: u8 = 10;

/// The vehicle a `.plan` file is written for (its `vehicleType` and `firmwareType`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct QgcVehicle {
    pub family: QgcFamily,
    /// PX4 rather than ArduPilot.
    pub px4: bool,
}

/// The kind of vehicle, as MCS's planning family (catalog.ts `Family`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "lowercase")]
pub enum QgcFamily {
    Plane,
    Copter,
    Rover,
    Sub,
}

impl QgcVehicle {
    /// MAV_TYPE (mavlink.io common message set): FIXED_WING 1, QUADROTOR 2, GROUND_ROVER 10,
    /// SUBMARINE 12.
    fn mav_type(self) -> u8 {
        match self.family {
            QgcFamily::Plane => 1,
            QgcFamily::Copter => 2,
            QgcFamily::Rover => 10,
            QgcFamily::Sub => 12,
        }
    }
    /// MAV_AUTOPILOT: ARDUPILOTMEGA 3, PX4 12.
    fn autopilot(self) -> u8 {
        if self.px4 { 12 } else { 3 }
    }
}

/// Whether this JSON is a QGroundControl plan.
pub fn is_qgc_plan(v: &Value) -> bool {
    v.get("fileType").and_then(Value::as_str) == Some("Plan")
}

fn num(v: &Value) -> f64 {
    v.as_f64().unwrap_or(f64::NAN)
}

fn latlon(v: &Value) -> Option<(f64, f64)> {
    let a = v.as_array()?;
    Some((a.first()?.as_f64()?, a.get(1)?.as_f64()?))
}

/// A SimpleItem (or an item inside a complex one) as a mission item.
fn simple_item(v: &Value) -> Result<MissionItem, String> {
    let command = v.get("command").and_then(Value::as_u64).ok_or("an item without a command")? as u16;
    let frame = v.get("frame").and_then(Value::as_u64).unwrap_or(FRAME_RELATIVE as u64) as u8;
    let p: Vec<f64> = v
        .get("params")
        .and_then(Value::as_array)
        .map(|a| a.iter().map(num).collect())
        .unwrap_or_default();
    let at = |i: usize| p.get(i).copied().unwrap_or(0.0);
    Ok(MissionItem {
        command,
        frame,
        param1: at(0),
        param2: at(1),
        param3: at(2),
        param4: at(3),
        x: at(4),
        y: at(5),
        z: at(6),
        autocontinue: v.get("autoContinue").and_then(Value::as_bool).unwrap_or(true),
    })
}

use crate::DO_JUMP;

/// An item's QGroundControl altitude mode for its MAVLink frame: MAV_FRAME_GLOBAL (0, or its
/// `_INT` twin 5) absolute (2), MAV_FRAME_GLOBAL_TERRAIN_ALT (10, or 11) terrain (4), anything
/// else relative (1), as QGroundControl itself maps a frame it reads from a vehicle.
fn altitude_mode(frame: u8) -> u8 {
    match frame {
        FRAME_GLOBAL | 5 => 2,
        FRAME_TERRAIN | 11 => 4,
        _ => 1,
    }
}

fn row(item: MissionItem) -> PlanRow {
    PlanRow::plain(item)
}

fn fence_item(command: u16, p1: f64, lat: f64, lon: f64) -> MissionItem {
    MissionItem {
        command,
        frame: FRAME_GLOBAL,
        param1: p1,
        param2: 0.0,
        param3: 0.0,
        param4: 0.0,
        x: lat,
        y: lon,
        z: 0.0,
        autocontinue: true,
    }
}

/// A `.plan` file's text: the plan in it, and what couldn't be brought over.
pub fn parse(text: &str) -> Result<(PlanFile, Vec<String>), String> {
    let v: Value = serde_json::from_str(text).map_err(|e| format!("not a QGroundControl plan: {e}"))?;
    if !is_qgc_plan(&v) {
        return Err("not a QGroundControl plan (no \"fileType\": \"Plan\")".into());
    }
    let mut warn = Vec::new();
    let mut plan = PlanFile::default();

    let mission = v.get("mission").cloned().unwrap_or(Value::Null);
    if let Some(h) = mission.get("plannedHomePosition").and_then(Value::as_array)
        && let (Some(lat), Some(lon)) = (h.first().and_then(Value::as_f64), h.get(1).and_then(Value::as_f64))
    {
        plan.home = Some(row(MissionItem::home(lat, lon, h.get(2).and_then(Value::as_f64).unwrap_or(0.0))));
    }
    // Each row's doJumpId, for the DO_JUMP targets.
    let mut jump_ids: Vec<Option<u64>> = Vec::new();
    let jump_id = |v: &Value| v.get("doJumpId").and_then(Value::as_u64);
    for (i, it) in mission.get("items").and_then(Value::as_array).into_iter().flatten().enumerate() {
        match it.get("type").and_then(Value::as_str) {
            Some("SimpleItem") => {
                plan.mission.push(row(simple_item(it).map_err(|e| format!("mission item {}: {e}", i + 1))?));
                jump_ids.push(jump_id(it));
            }
            Some("ComplexItem") => {
                let kind = it.get("complexItemType").and_then(Value::as_str).unwrap_or("?");
                let made = it.get("TransectStyleComplexItem").and_then(|t| t.get("Items")).and_then(Value::as_array);
                match made {
                    Some(items) if !items.is_empty() => {
                        for m in items {
                            plan.mission.push(row(simple_item(m).map_err(|e| format!("{kind} (item {}): {e}", i + 1))?));
                            jump_ids.push(jump_id(m));
                        }
                        warn.push(format!(
                            "The {kind} (item {}) came in as the {} waypoints and commands QGroundControl made for it.",
                            i + 1,
                            items.len()
                        ));
                    }
                    _ => warn.push(format!("The {kind} (item {}) was skipped: the file has no items made for it.", i + 1)),
                }
            }
            other => warn.push(format!(
                "Mission item {} ({}) was skipped: not a kind MCS knows.",
                i + 1,
                other.unwrap_or("no type")
            )),
        }
    }
    for r in plan.mission.iter_mut().filter(|r| r.item.command == DO_JUMP) {
        let id = r.item.param1;
        match jump_ids.iter().position(|j| j.is_some_and(|j| j as f64 == id)) {
            Some(k) => r.item.param1 = (k + 1) as f64,
            None => warn.push(format!("A DO_JUMP to item {id}, which isn't in the file, was kept as written: check it.")),
        }
    }

    let fence = v.get("geoFence").cloned().unwrap_or(Value::Null);
    for p in fence.get("polygons").and_then(Value::as_array).into_iter().flatten() {
        let inclusion = p.get("inclusion").and_then(Value::as_bool).unwrap_or(true);
        let pts: Vec<(f64, f64)> = p.get("polygon").and_then(Value::as_array).into_iter().flatten().filter_map(latlon).collect();
        if pts.len() < 3 {
            warn.push(format!("A fence polygon with {} corners was skipped.", pts.len()));
            continue;
        }
        let cmd = if inclusion { FENCE_POLY_INCLUSION } else { FENCE_POLY_EXCLUSION };
        plan.fence
            .extend(pts.iter().map(|&(lat, lon)| row(fence_item(cmd, pts.len() as f64, lat, lon))));
    }
    for c in fence.get("circles").and_then(Value::as_array).into_iter().flatten() {
        if c.get("homeCentered").and_then(Value::as_bool) == Some(true) {
            warn.push("A circle centered on home was skipped: on ArduPilot that is the FENCE_RADIUS parameter.".into());
            continue;
        }
        let inclusion = c.get("inclusion").and_then(Value::as_bool).unwrap_or(true);
        let circle = c.get("circle").cloned().unwrap_or(Value::Null);
        let (Some((lat, lon)), Some(r)) = (circle.get("center").and_then(latlon), circle.get("radius").and_then(Value::as_f64)) else {
            warn.push("A fence circle without a center or radius was skipped.".into());
            continue;
        };
        plan.fence.push(row(fence_item(
            if inclusion { FENCE_CIRCLE_INCLUSION } else { FENCE_CIRCLE_EXCLUSION },
            r,
            lat,
            lon,
        )));
    }

    let rally = v.get("rallyPoints").cloned().unwrap_or(Value::Null);
    for p in rally.get("points").and_then(Value::as_array).into_iter().flatten() {
        // Version 3: {"coordinate": [lat, lon, alt], "frame": f}; version 2: [lat, lon, alt],
        // relative to home.
        let (coord, frame) = match p.get("coordinate") {
            Some(c) => (c, p.get("frame").and_then(Value::as_u64).unwrap_or(FRAME_RELATIVE as u64) as u8),
            None => (p, FRAME_RELATIVE),
        };
        let Some(a) = coord.as_array().filter(|a| a.len() >= 2) else {
            warn.push("A rally point without a position was skipped.".into());
            continue;
        };
        let mut it = fence_item(RALLY, 0.0, num(&a[0]), num(&a[1]));
        it.frame = frame;
        it.z = a.get(2).map(num).unwrap_or(0.0);
        plan.rally.push(row(it));
    }
    Ok((plan, warn))
}

/// A `.plan` file for `plan`, and what it couldn't hold.
pub fn write(plan: &PlanFile, vehicle: QgcVehicle) -> (String, Vec<String>) {
    let mut warn = Vec::new();
    if !plan.surveys.is_empty() {
        warn.push("Surveys were saved as their waypoints (QGroundControl can't edit them as surveys).".into());
    }
    if !plan.overlays.is_empty() {
        warn.push("Map overlays aren't in .plan files: they were left out.".into());
    }
    if !plan.gcs.points.is_empty() {
        warn.push("Ground stations (Antenna LOS) aren't in .plan files: they were left out.".into());
    }
    if !plan.runways.is_empty() {
        warn.push("Runways aren't in .plan files: they were left out.".into());
    }
    if plan.home.iter().chain(&plan.mission).any(|r| !r.locks.is_empty()) {
        warn.push("Locks aren't in .plan files: they were left out.".into());
    }
    let home = plan
        .home
        .as_ref()
        .map(|h| &h.item)
        .or_else(|| plan.mission.iter().map(|r| &r.item).find(|i| i.frame != 2 && (i.x != 0.0 || i.y != 0.0)));
    let planned_home = match home {
        Some(h) => json!([h.x, h.y, h.z]),
        None => json!([0.0, 0.0, 0.0]),
    };
    let items: Vec<Value> = plan
        .mission
        .iter()
        .enumerate()
        .map(|(i, r)| {
            let it = &r.item;
            json!({
                "AMSLAltAboveTerrain": null,
                "Altitude": it.z,
                "AltitudeMode": altitude_mode(it.frame),
                "autoContinue": it.autocontinue,
                "command": it.command,
                // Row k (from 1) is doJumpId k, so a DO_JUMP's target is written as it is.
                "doJumpId": i + 1,
                "frame": it.frame,
                "params": [it.param1, it.param2, it.param3, it.param4, it.x, it.y, it.z],
                "type": "SimpleItem",
            })
        })
        .collect();

    // Fence: a polygon is a run of vertices of one command (the editor keeps P1 = their count).
    let (mut polygons, mut circles) = (Vec::new(), Vec::new());
    let f: Vec<&MissionItem> = plan.fence.iter().map(|r| &r.item).collect();
    let mut i = 0;
    while i < f.len() {
        let it = f[i];
        match it.command {
            FENCE_POLY_INCLUSION | FENCE_POLY_EXCLUSION => {
                let n = (it.param1 as usize).max(1);
                let run: Vec<Value> = f[i..]
                    .iter()
                    .take(n)
                    .take_while(|v| v.command == it.command)
                    .map(|v| json!([v.x, v.y]))
                    .collect();
                i += run.len().max(1);
                polygons.push(json!({ "inclusion": it.command == FENCE_POLY_INCLUSION, "polygon": run, "version": 1 }));
            }
            FENCE_CIRCLE_INCLUSION | FENCE_CIRCLE_EXCLUSION => {
                circles.push(
                    json!({ "circle": { "center": [it.x, it.y], "radius": it.param1 }, "inclusion": it.command == FENCE_CIRCLE_INCLUSION, "version": 1 }),
                );
                i += 1;
            }
            FENCE_RETURN => {
                warn.push("The fence return point has no place in a .plan file: it was left out.".into());
                i += 1;
            }
            c => {
                warn.push(format!("Fence item {c} was left out."));
                i += 1;
            }
        }
    }
    let rally: Vec<Value> = plan
        .rally
        .iter()
        .map(|r| json!({ "coordinate": [r.item.x, r.item.y, r.item.z], "frame": r.item.frame }))
        .collect();
    if plan.mission.is_empty() {
        warn.push("The mission is empty: QGroundControl expects at least one mission item.".into());
    }

    let doc = json!({
        "fileType": "Plan",
        "groundStation": "MCS",
        "version": 1,
        "mission": {
            "version": 2,
            "firmwareType": vehicle.autopilot(),
            "vehicleType": vehicle.mav_type(),
            "globalPlanAltitudeMode": 1,
            "cruiseSpeed": 15,
            "hoverSpeed": 5,
            "plannedHomePosition": planned_home,
            "items": items,
        },
        "geoFence": { "version": 2, "circles": circles, "polygons": polygons },
        "rallyPoints": { "version": 3, "points": rally },
    });
    let mut text = serde_json::to_string_pretty(&doc).expect("plain data");
    text.push('\n');
    (text, warn)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLANE: QgcVehicle = QgcVehicle {
        family: QgcFamily::Plane,
        px4: false,
    };

    fn wp(command: u16, frame: u8, p1: f64, x: f64, y: f64, z: f64) -> MissionItem {
        MissionItem {
            command,
            frame,
            param1: p1,
            param2: 0.0,
            param3: 0.0,
            param4: 0.0,
            x,
            y,
            z,
            autocontinue: true,
        }
    }

    fn sample() -> PlanFile {
        PlanFile {
            home: Some(row(MissionItem::home(47.39, 8.54, 488.0))),
            mission: vec![row(wp(22, 3, 15.0, 0.0, 0.0, 50.0)), row(wp(16, 3, 0.0, 47.40, 8.55, 60.0))],
            fence: vec![
                row(fence_item(5001, 3.0, 47.0, 8.0)),
                row(fence_item(5001, 3.0, 47.1, 8.0)),
                row(fence_item(5001, 3.0, 47.1, 8.1)),
                row(fence_item(5004, 30.0, 47.05, 8.05)),
            ],
            rally: vec![row(MissionItem {
                frame: 10,
                ..fence_item(5100, 0.0, 47.2, 8.2)
            })],
            ..Default::default()
        }
    }

    #[test]
    fn round_trips_every_list() {
        let (text, warn) = write(&sample(), PLANE);
        assert!(warn.is_empty(), "{warn:?}");
        let v: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(v["mission"]["firmwareType"], 3);
        assert_eq!(v["mission"]["vehicleType"], 1);
        // Each item's altitude mode follows its frame (relative here), never 0 ("mixed").
        assert_eq!(v["mission"]["items"][1]["AltitudeMode"], 1);
        assert_eq!([0, 5, 3, 6, 10, 11, 2].map(altitude_mode), [2, 2, 1, 1, 4, 4, 1]);
        assert_eq!(v["mission"]["plannedHomePosition"], json!([47.39, 8.54, 488.0]));
        assert_eq!(v["geoFence"]["polygons"][0]["polygon"].as_array().unwrap().len(), 3);
        assert_eq!(v["geoFence"]["circles"][0]["inclusion"], false);
        let (back, warn) = parse(&text).unwrap();
        assert!(warn.is_empty(), "{warn:?}");
        assert_eq!(back, sample());
    }

    #[test]
    fn reads_the_docs_example_shapes() {
        // Shapes as the QGroundControl doc shows them (values shortened), incl. a NaN param
        // (null), a version-2 rally point and a home-centered circle.
        let text = r#"{
          "fileType": "Plan", "groundStation": "QGroundControl", "version": 1,
          "mission": { "version": 2, "firmwareType": 12, "vehicleType": 2, "globalPlanAltitudeMode": 1,
            "cruiseSpeed": 15, "hoverSpeed": 5, "plannedHomePosition": [47.3977419, 8.545594, 487.989],
            "items": [
              { "AMSLAltAboveTerrain": null, "Altitude": 50, "AltitudeMode": 0, "autoContinue": true, "command": 22,
                "doJumpId": 1, "frame": 3, "params": [15, 0, 0, null, 47.3985099, 8.5451002, 50], "type": "SimpleItem" },
              { "type": "ComplexItem", "complexItemType": "survey", "version": 5, "polygon": [[47.39, 8.54]],
                "TransectStyleComplexItem": { "version": 1, "Items": [
                  { "autoContinue": true, "command": 16, "doJumpId": 2, "frame": 3, "params": [0,0,0,null,47.39,8.54,50], "type": "SimpleItem" },
                  { "autoContinue": true, "command": 16, "doJumpId": 3, "frame": 3, "params": [0,0,0,null,47.40,8.54,50], "type": "SimpleItem" } ] } },
              { "type": "ComplexItem", "complexItemType": "StructureScan", "version": 2 }
            ] },
          "geoFence": { "version": 2,
            "circles": [ { "circle": { "center": [47.39, 8.54], "radius": 319.85 }, "inclusion": true, "version": 1 },
                         { "circle": { "center": [0, 0], "radius": 100 }, "inclusion": true, "version": 2, "homeCentered": true } ],
            "polygons": [ { "inclusion": false, "polygon": [[47.1, 8.1], [47.2, 8.1], [47.2, 8.2], [47.1, 8.2]], "version": 1 } ] },
          "rallyPoints": { "version": 2, "points": [[47.39, 8.54, 30]] }
        }"#;
        let (p, warn) = parse(text).unwrap();
        assert_eq!(p.home.unwrap().item.z, 487.989);
        assert_eq!(p.mission.len(), 3);
        assert!(p.mission[0].item.param4.is_nan());
        assert_eq!(p.mission[0].item.param1, 15.0);
        assert_eq!(p.fence.iter().map(|r| r.item.command).collect::<Vec<_>>(), [5002, 5002, 5002, 5002, 5003]);
        assert_eq!(p.fence[0].item.param1, 4.0);
        assert_eq!(p.fence[4].item.param1, 319.85);
        assert_eq!((p.rally[0].item.frame, p.rally[0].item.z), (3, 30.0));
        assert_eq!(warn.len(), 3, "{warn:?}"); // survey made rows, structure scan skipped, home circle skipped
    }

    #[test]
    fn says_what_a_plan_file_cannot_hold() {
        let mut p = sample();
        p.fence.insert(0, row(fence_item(5000, 0.0, 47.0, 8.0)));
        p.mission[0].locks = vec![crate::missionfile::LockAttr::Alt];
        p.overlays = vec![crate::missionfile::MapOverlay {
            id: 1,
            name: "o".into(),
            file: String::new(),
            color: String::new(),
            visible: true,
            shapes: vec![],
        }];
        let (_, warn) = write(
            &p,
            QgcVehicle {
                family: QgcFamily::Copter,
                px4: true,
            },
        );
        assert_eq!(warn.len(), 3, "{warn:?}");
    }

    #[test]
    fn jump_targets_follow_the_rows() {
        // Rows: takeoff, waypoint, jump to the waypoint (row 2). The file names it by its
        // doJumpId, 2, for either firmware, and it comes back as row 2 whichever firmware wrote
        // it: a plan numbers rows the same on every vehicle.
        for px4 in [false, true] {
            let mut p = sample();
            p.mission.push(row(wp(DO_JUMP, 2, 2.0, 0.0, 0.0, 0.0)));
            let v = QgcVehicle {
                family: QgcFamily::Copter,
                px4,
            };
            let (text, _) = write(&p, v);
            let json: Value = serde_json::from_str(&text).unwrap();
            assert_eq!(json["mission"]["items"][2]["params"][0], 2.0, "px4 {px4}");
            let (back, warn) = parse(&text).unwrap();
            assert!(warn.is_empty(), "{warn:?}");
            assert_eq!(back.mission[2].item.param1, 2.0, "px4 {px4}");
            // Written for the other firmware, it still names the same row.
            let (other, _) = write(
                &back,
                QgcVehicle {
                    family: QgcFamily::Copter,
                    px4: !px4,
                },
            );
            assert_eq!(parse(&other).unwrap().0.mission[2].item.param1, 2.0, "px4 {px4}");
        }
        // A PX4 file's jump to its first item (doJumpId 1) is the plan's first row.
        let text = r#"{ "fileType": "Plan", "version": 1, "mission": { "version": 2, "firmwareType": 12, "items": [
            { "command": 16, "doJumpId": 1, "params": [0,0,0,0,1,1,50], "type": "SimpleItem" },
            { "command": 177, "doJumpId": 2, "params": [1,1,0,0,0,0,0], "type": "SimpleItem" } ] } }"#;
        assert_eq!(parse(text).unwrap().0.mission[1].item.param1, 1.0);
        // A survey's rows shift the target: the doJumpId still finds it.
        let text = r#"{ "fileType": "Plan", "version": 1, "mission": { "version": 2, "firmwareType": 3, "items": [
            { "type": "ComplexItem", "complexItemType": "survey", "TransectStyleComplexItem": { "Items": [
              { "command": 16, "doJumpId": 1, "params": [0,0,0,0,1,1,50], "type": "SimpleItem" },
              { "command": 16, "doJumpId": 2, "params": [0,0,0,0,1,2,50], "type": "SimpleItem" } ] } },
            { "command": 16, "doJumpId": 3, "params": [0,0,0,0,2,2,50], "type": "SimpleItem" },
            { "command": 177, "doJumpId": 4, "params": [3,1,0,0,0,0,0], "type": "SimpleItem" },
            { "command": 177, "doJumpId": 5, "params": [9,1,0,0,0,0,0], "type": "SimpleItem" } ] } }"#;
        let (p, warn) = parse(text).unwrap();
        assert_eq!(p.mission[3].item.param1, 3.0); // the third row; ArduPilot: home is 0
        assert_eq!(p.mission[4].item.param1, 9.0); // not in the file: kept, and said
        assert_eq!(warn.len(), 2, "{warn:?}");
    }

    #[test]
    fn refuses_other_json() {
        assert!(parse("{\"format\":\"mcs-mission\"}").unwrap_err().contains("fileType"));
        assert!(parse("nope").is_err());
    }
}
