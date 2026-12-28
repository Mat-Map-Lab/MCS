//! A plan as the assistant reads it, and what is wrong with it.

use mcs_mission::mission_commands::{self as catalog, CommandDef, ParamMap};
use mcs_mission::{DO_JUMP, MissionItem, MissionKind};
use mcs_planner::geo::{Leg, home_set};
use mcs_planner::ground_check::{Level, MarkKind};
use mcs_planner::plan::{self, ABSOLUTE, Item, KINDS, Plan, RELATIVE, TERRAIN, has_position};
use mcs_planner::survey_rows;
use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::ops::{Ground, family_name, is_corner, position_may_be_missing};

const PAGE: usize = 200;
const MOST: usize = 1000;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Which {
    list: Option<MissionKind>,
    from: Option<usize>,
    limit: Option<usize>,
}

/// The parameters a command has for a vehicle, by the waypoint table's columns.
pub fn fields_of(c: &'static CommandDef, family: u8) -> impl Iterator<Item = &'static ParamMap> {
    c.params.iter().filter(move |p| p.vehicles & family != 0 && p.field != "vertices")
}

fn list_name(k: MissionKind) -> &'static str {
    match k {
        MissionKind::Mission => "mission",
        MissionKind::Fence => "fence",
        MissionKind::Rally => "rally",
    }
}

fn frame_name(frame: u8) -> Value {
    match frame {
        RELATIVE => json!("relative"),
        ABSOLUTE => json!("absolute"),
        TERRAIN => json!("terrain"),
        n => json!(format!("MAV_FRAME {n}")),
    }
}

/// To a tenth: for lengths and angles worked out here.
fn tenth(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

pub fn mission(plan: &Plan, which: &Which) -> Result<Value, String> {
    let from = which.from.unwrap_or(1).max(1);
    let limit = which.limit.unwrap_or(PAGE).clamp(1, MOST);
    let legs = plan.legs();
    let mut out = json!({
        "vehicle": family_name(plan.family),
        "home": home_set(plan.home()).map(|h| json!({ "lat": h.x, "lon": h.y, "altMsl": h.z })),
        "pathLength": tenth(legs.iter().flatten().fold(0.0, |sum, l| sum + l.dist)),
    });
    for (key, text) in [("name", &plan.name), ("notes", &plan.notes)] {
        if !text.is_empty() {
            crate::put(&mut out, key, json!(text));
        }
    }
    for k in KINDS.into_iter().filter(|k| which.list.is_none_or(|l| l == *k)) {
        let all = plan.doc(k).rows();
        let shown = all.iter().enumerate().skip(from - 1).take(limit);
        let rows: Vec<Value> = shown
            .map(|(i, r)| {
                let leg = legs.get(i).copied().flatten().filter(|_| k == MissionKind::Mission);
                row(i, r, leg, plan)
            })
            .collect();
        let mut listed = json!({ "count": all.len(), "rows": rows });
        if all.len() > (from - 1).saturating_add(limit) {
            crate::put(&mut listed, "nextFrom", json!(from + limit));
        }
        crate::put(&mut out, list_name(k), listed);
    }
    if !plan.surveys().is_empty() {
        let surveys: Vec<Value> = plan
            .surveys()
            .iter()
            .map(|v| {
                let rows: Vec<usize> = plan
                    .rows()
                    .iter()
                    .enumerate()
                    .filter(|(_, r)| r.survey == Some(v.id))
                    .map(|(i, _)| i + 1)
                    .collect();
                json!({ "name": v.name, "firstRow": rows.first(), "lastRow": rows.last(), "settings": v.settings })
            })
            .collect();
        crate::put(&mut out, "surveys", json!(surveys));
    }
    Ok(out)
}

fn row(i: usize, r: &Item, leg: Option<Leg>, plan: &Plan) -> Value {
    let it = &r.item;
    let mut o = Map::new();
    let mut put = |key: &str, v: Value| drop(o.insert(key.into(), v));
    put("row", json!(i + 1));
    let c = catalog::command(it.command);
    put("command", c.map_or_else(|| json!(format!("MAV_CMD {}", it.command)), |c| json!(c.name)));
    if has_position(it) {
        put("lat", json!(it.x));
        put("lon", json!(it.y));
    }
    if plan::has_altitude(it) {
        put("alt", json!(it.z));
        put("frame", frame_name(it.frame));
    }
    let (fields, raw) = parameters(it, c, plan.family);
    if !fields.is_empty() {
        put("fields", Value::Object(fields));
    }
    if !raw.is_empty() {
        put("otherParameters", Value::Object(raw));
    }
    if let Some(l) = leg {
        put("legDistance", json!(tenth(l.dist)));
        put("legBearing", json!(tenth(l.bearing)));
        if let Some(a) = l.angle {
            put("legClimbAngle", json!(tenth(a)));
        }
    }
    if !r.locks.is_empty() {
        put("locks", json!(r.locks));
    }
    if let Some(v) = r.survey.and_then(|id| plan.survey_of(id)) {
        put("madeBySurvey", json!(v.name));
    }
    if r.entry_point {
        put("madeForNextLoiter", json!(true));
    }
    if let Some(poly) = r.poly.filter(|_| is_corner(it)) {
        // Numbered in the list's order, not by MCS's own ids.
        let mut ids: Vec<u32> = plan.doc(MissionKind::Fence).rows().iter().filter_map(|r| r.poly).collect();
        ids.dedup();
        put("polygon", json!(ids.iter().position(|id| *id == poly).map(|n| n + 1)));
    }
    Value::Object(o)
}

/// By the table's columns, and those no column shows but that aren't 0.
fn parameters(it: &MissionItem, c: Option<&'static CommandDef>, family: u8) -> (Map<String, Value>, Map<String, Value>) {
    let slots = [it.param1, it.param2, it.param3, it.param4];
    let (mut fields, mut raw) = (Map::new(), Map::new());
    let mapped: Vec<&ParamMap> = c.into_iter().flat_map(|c| c.params).filter(|p| p.vehicles & family != 0).collect();
    for (slot, value) in (1_u8..).zip(slots) {
        match mapped.iter().find(|p| p.slot == slot) {
            Some(p) if p.field == "vertices" => {}
            Some(p) => drop(fields.insert(p.field.into(), json!(value))),
            None if value != 0.0 => drop(raw.insert(format!("p{slot}"), json!(value))),
            None => {}
        }
    }
    (fields, raw)
}

/// What is wrong, or worth a look. Never "it is safe".
pub fn check(plan: &Plan, ground: &Ground) -> Value {
    let mut found = Vec::new();
    let mut say = |level: &str, list: MissionKind, row: Option<usize>, text: String| {
        let mut o = json!({ "level": level, "text": text });
        if let Some(i) = row {
            crate::put(&mut o, "list", json!(list_name(list)));
            crate::put(&mut o, "row", json!(i + 1));
        }
        found.push(o);
    };
    let (rows, family) = (plan.rows(), plan.family);
    let m = MissionKind::Mission;
    if rows.is_empty() {
        say("warning", m, None, "The mission has no commands.".into());
    }
    if home_set(plan.home()).is_none() {
        say(
            "warning",
            m,
            None,
            "Home isn't set: altitudes relative to home and the first leg can't be worked out.".into(),
        );
    }
    for k in KINDS {
        for (i, r) in plan.doc(k).rows().iter().enumerate() {
            let it = &r.item;
            let Some(c) = catalog::command(it.command) else {
                say("warning", k, Some(i), format!("MCS doesn't know command {}: it is kept as it is.", it.command));
                continue;
            };
            if c.vehicles & family == 0 {
                say("error", k, Some(i), format!("A {} has no {}.", family_name(family), c.name));
            }
            if c.has_location && !has_position(it) && !position_may_be_missing(it) {
                say("warning", k, Some(i), format!("{} has no position.", c.name));
            }
            for p in fields_of(c, family).filter(|p| !p.choices.is_empty()) {
                let v = plan::get_field(it, p.field, family).unwrap_or(0.0);
                if !p.choices.iter().any(|ch| ch.value == v) {
                    say("error", k, Some(i), format!("{}: {} can't be {v}.", c.name, p.field));
                }
            }
            if it.command == DO_JUMP {
                let to = it.param1;
                if to.fract() != 0.0 || to < 1.0 || to > rows.len() as f64 {
                    say("error", k, Some(i), format!("DO_JUMP goes to row {to}, which there isn't."));
                } else if to as usize == i + 1 {
                    say("error", k, Some(i), "DO_JUMP goes to itself.".into());
                }
            }
        }
    }
    for v in plan.surveys() {
        if let Some(why) = &survey_rows::path_of(v, plan.home(), rows, None).problem {
            say("error", m, None, format!("{}: {why}.", v.name));
        }
    }
    let mut not_checked = vec!["whether the path stays inside the fence", "airspace, obstacles, battery and radio range"];
    let terrain = match ground {
        Ground::Unknown => {
            not_checked.insert(0, "clearance over the terrain (open the mission in MCS and check \"live\")");
            "not checked"
        }
        Ground::Checking => "checking",
        Ground::Checked(r) => {
            for (i, mark) in r.marks.iter().flat_map(|(i, all)| all.iter().map(move |m| (*i, m))) {
                let level = if mark.level == Level::Danger { "error" } else { "warning" };
                let what = if mark.kind == MarkKind::Loiter { "Loiter" } else { "Leg to this row" };
                say(level, m, Some(i), format!("{what}: {}", mark.text));
            }
            "checked"
        }
    };
    json!({ "terrain": terrain, "found": found, "notChecked": not_checked })
}

/// The commands a vehicle has, with their fields.
pub fn commands(family: u8) -> Value {
    let all = catalog::COMMANDS.iter().filter(|c| c.vehicles & family != 0 && c.kind == MissionKind::Mission);
    let commands: Vec<Value> = all
        .map(|c| {
            let fields: Map<String, Value> = fields_of(c, family)
                .map(|p| {
                    let hint = catalog::FIELDS.iter().find(|f| f.id == p.field).map_or("", |f| f.hint);
                    let choices: Vec<&str> = p.choices.iter().map(|ch| ch.label).collect();
                    let text = if choices.is_empty() {
                        hint.to_string()
                    } else {
                        format!("one of: {}", choices.join(", "))
                    };
                    (p.field.to_string(), json!(text))
                })
                .collect();
            json!({ "command": c.name, "description": c.description, "position": c.has_location, "altitude": c.has_alt, "fields": fields })
        })
        .collect();
    json!({ "vehicle": family_name(family), "commands": commands })
}
