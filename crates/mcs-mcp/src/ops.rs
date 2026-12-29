//! What each tool does to a plan, whichever plan it is: a file's or the one open in MCS.
//!
//! A change is first tried on a copy: one that is refused, in any part, changes nothing. Then it is
//! made as one undo step, named "MCP: …".

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use mcs_mission::mission_commands::{self as catalog, COPTER, CommandDef, PLANE, ROVER, SUB};
use mcs_mission::missionfile::{LockAttr, SurveyCircle, SurveyLine, SurveyPattern, SurveySettings};
use mcs_mission::{MissionItem, MissionKind};
use mcs_planner::ground_check::GroundCheckResult;
use mcs_planner::plan::{self, ABSOLUTE, Plan, RELATIVE, TERRAIN, Uid, has_position, is_circle, is_made, is_vertex};
use mcs_planner::{survey, survey_rows};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::view;

/// Most rows, points or changes in one call.
pub const MAX_ITEMS: usize = 500;
/// Most rows changed in one call: each change is worked out against the locks by itself.
pub const MAX_CHANGES: usize = 100;
/// Before the name of an undo step made here: `undo` takes back only those.
const STEP: &str = "MCP: ";

/// A call, without the mission it is about.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Call {
    pub tool: String,
    pub args: Map<String, Value>,
    /// The family (`mission_commands`) the assistant says it plans for.
    pub vehicle: Option<u8>,
    /// What `get_mission` said it had read.
    pub revision: Option<String>,
}

/// The ground under the mission, as far as it was checked.
#[derive(Clone)]
pub enum Ground {
    /// Nothing here knows it.
    Unknown,
    Checking,
    Checked(Arc<GroundCheckResult>),
}

pub fn family_named(name: &str) -> Option<u8> {
    [PLANE, COPTER, ROVER, SUB].into_iter().find(|f| family_name(*f) == name)
}

pub fn family_name(family: u8) -> &'static str {
    match family {
        COPTER => "copter",
        ROVER => "rover",
        SUB => "sub",
        _ => "plane",
    }
}

/// Do it. `revision`: the plan's as it is now; `live`: it is the one open in MCS.
pub fn run(plan: &mut Plan, call: &Call, revision: &str, live: bool, ground: &Ground) -> Result<Value, String> {
    if let Some(v) = call.vehicle.filter(|v| *v != plan.family) {
        return Err(format!(
            "The mission open in MCS is for a {}, not a {}: the user picks the vehicle type in MCS.",
            family_name(plan.family),
            family_name(v)
        ));
    }
    if call.revision.as_ref().is_some_and(|r| r != revision) {
        return Err("The mission changed since that revision: read it again with get_mission, then make the change with its rows.".into());
    }
    let named = || match call.revision {
        Some(_) => Ok(()),
        None => Err("revision is needed: the one get_mission gave with these row numbers.".to_string()),
    };
    let args = &call.args;
    match call.tool.as_str() {
        "get_mission" => view::mission(plan, &read(args)?),
        "check_mission" => read::<Nothing>(args).map(|_| view::check(plan, ground)),
        "set_home" => set_home(plan, &read(args)?, live),
        "add_items" => {
            let a: AddItems = read(args)?;
            if a.before.is_some() || a.items.iter().any(|n| n.fields.contains_key("jumpTo")) {
                named()?;
            }
            add_items(plan, &a)
        }
        "update_items" => named().and_then(|()| update_items(plan, &read(args)?)),
        "delete_items" => named().and_then(|()| delete_items(plan, &read(args)?)),
        "move_items" => named().and_then(|()| move_items(plan, &read(args)?)),
        "add_fence" => add_fence(plan, &read(args)?),
        "add_rally_points" => add_rally(plan, &read(args)?),
        "add_survey" => {
            let a: AddSurvey = read(args)?;
            if a.after.is_some() {
                named()?;
            }
            add_survey(plan, &a, live)
        }
        "undo" => read::<Nothing>(args).and_then(|_| undo(plan, live)),
        other => Err(format!("Unknown tool: {other}")),
    }
}

/// Whether a tool only reads.
pub fn only_reads(tool: &str) -> bool {
    matches!(tool, "get_mission" | "check_mission")
}

pub(crate) fn read<T: DeserializeOwned>(args: &Map<String, Value>) -> Result<T, String> {
    T::deserialize(Value::Object(args.clone())).map_err(|e| format!("Arguments: {e}"))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Nothing {}

// ---------------------------------------------------------------- changing a plan

/// Try `f` on a copy, then do it in one undo step. What MCS says about it goes into the answer.
fn change(plan: &mut Plan, what: &str, f: impl Fn(&mut Plan) -> Result<Value, String>) -> Result<Value, String> {
    let mut trial = Plan::default();
    trial.restore(plan.file(), None, false);
    trial.family = plan.family;
    f(&mut trial)?;

    let said = plan.said.len();
    let mut out = Ok(Value::Null);
    let changed = plan.as_one(|p| out = f(p));
    if changed {
        plan.name_step(format!("{STEP}{what}"));
    }
    let mut out = out?;
    let notes: Vec<&str> = plan.said.iter().skip(said).map(|s| s.1.as_str()).collect();
    if !notes.is_empty() {
        crate::put(&mut out, "notes", json!(notes));
    }
    crate::put(&mut out, "changed", json!(changed));
    Ok(out)
}

/// Why a plan refused what was just asked of it.
fn refused(plan: &Plan) -> String {
    plan.said.last().map_or_else(|| "MCS refused it".into(), |s| s.1.clone())
}

fn count(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

fn at_most(n: usize, most: usize) -> Result<(), String> {
    match n {
        0 => Err("Nothing was given.".into()),
        n if n > most => Err(format!("At most {most} in one call: make several calls.")),
        _ => Ok(()),
    }
}

fn place(lat: f64, lon: f64) -> Result<(), String> {
    if !(-90.0..=90.0).contains(&lat) || !(-180.0..=180.0).contains(&lon) {
        return Err(format!("{lat}, {lon} is no position: latitude is -90 to 90, longitude -180 to 180."));
    }
    if lat == 0.0 && lon == 0.0 {
        return Err("0, 0 means \"no position\" to the autopilot.".into());
    }
    Ok(())
}

/// The rows' uids; `rows` count from 1.
fn uids(plan: &Plan, k: MissionKind, rows: &[usize]) -> Result<BTreeSet<Uid>, String> {
    let all = plan.doc(k).rows();
    let uid = |n: &usize| n.checked_sub(1).and_then(|i| all.get(i)).map(|r| r.uid).ok_or_else(|| no_row(*n, all.len()));
    rows.iter().map(uid).collect()
}

fn no_row(n: usize, of: usize) -> String {
    format!("There is no row {n}: the list has {of}, counted from 1.")
}

#[derive(Clone, Copy, PartialEq, Debug, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Frame {
    Relative,
    Absolute,
    Terrain,
}

impl Frame {
    fn number(self) -> u8 {
        match self {
            Self::Relative => RELATIVE,
            Self::Absolute => ABSOLUTE,
            Self::Terrain => TERRAIN,
        }
    }
}

type Fields = BTreeMap<String, f64>;

fn command_named(name: &str, k: MissionKind, family: u8) -> Result<&'static CommandDef, String> {
    let c = catalog::COMMANDS.iter().find(|c| c.name.eq_ignore_ascii_case(name) && c.kind == k);
    let c = c.ok_or_else(|| format!("There is no {} command {name}: list_commands has them all.", k.noun()))?;
    if c.vehicles & family == 0 {
        return Err(format!("A {} has no {}.", family_name(family), c.name));
    }
    Ok(c)
}

/// The columns' values, each where this command keeps it; the others stay.
fn put_fields(it: &mut MissionItem, fields: &Fields, family: u8) -> Result<(), String> {
    let c = catalog::command(it.command).ok_or("MCS doesn't know this row's command: give it another one.")?;
    for (field, value) in fields {
        let Some(m) = plan::mapping(it.command, field, family).filter(|_| field != "vertices") else {
            let has: Vec<&str> = view::fields_of(c, family).map(|p| p.field).collect();
            let has = if has.is_empty() { "none".into() } else { has.join(", ") };
            return Err(format!("{} has no field {field} on a {}. It has: {has}.", c.name, family_name(family)));
        };
        if !m.choices.is_empty() && !m.choices.iter().any(|ch| ch.value == *value) {
            let can: Vec<&str> = m.choices.iter().map(|ch| ch.label).collect();
            return Err(format!("{}: {field} can't be {value}. It can be: {}.", c.name, can.join(", ")));
        }
        plan::set_field(it, field, *value, family);
    }
    Ok(())
}

// ---------------------------------------------------------------- home

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct SetHome {
    lat: f64,
    lon: f64,
    alt_msl: Option<f64>,
}

fn set_home(plan: &mut Plan, a: &SetHome, live: bool) -> Result<Value, String> {
    place(a.lat, a.lon)?;
    if a.alt_msl.is_none() && !live {
        return Err("altMsl is needed for a file: the ground's height there above sea level, in meters. (MCS looks it up only for \"live\".)".into());
    }
    let mut out = change(plan, "Set home", |p| {
        // Legs locked to home follow it.
        let was = p.home().map(|h| [h.x, h.y, h.z]);
        locks_hold(p.home_locks(), was, [Some(a.lat), Some(a.lon), a.alt_msl])?;
        if !p.edit_point(None, Some(a.lat), Some(a.lon), None, None) {
            return Err(refused(p));
        }
        if let Some(alt) = a.alt_msl {
            p.set_home(a.lat, a.lon, Some(alt), None);
            p.home_needs_ground = false;
        }
        Ok(json!({}))
    })?;
    if a.alt_msl.is_none() {
        let note = "MCS puts home on the ground as soon as it knows the terrain there: read it with get_mission.";
        crate::put(&mut out, "altitude", json!(note));
    }
    Ok(out)
}

// ---------------------------------------------------------------- mission rows

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AddItems {
    items: Vec<NewItem>,
    /// The row they go before; None: at the end.
    before: Option<usize>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NewItem {
    command: String,
    lat: Option<f64>,
    lon: Option<f64>,
    alt: Option<f64>,
    frame: Option<Frame>,
    #[serde(default)]
    fields: Fields,
}

/// It means something without a position: LAND and VTOL_LAND (where it is then), DO_LAND_START (not
/// needed), DO_SET_HOME with option 1 (the current position).
/// <https://ardupilot.org/plane/docs/common-mavlink-mission-command-messages-mav_cmd.html>
pub(crate) fn position_may_be_missing(it: &MissionItem) -> bool {
    matches!(it.command, 21 | 85 | 189) || (it.command == 179 && it.param1 == 1.0)
}

fn new_item(n: &NewItem, family: u8) -> Result<MissionItem, String> {
    let c = command_named(&n.command, MissionKind::Mission, family)?;
    let (lat, lon) = match (n.lat, n.lon) {
        (Some(lat), Some(lon)) if c.has_location => place(lat, lon).map(|()| (lat, lon))?,
        (None, None) => (0.0, 0.0),
        _ if c.has_location => return Err("lat and lon go together.".into()),
        _ => return Err(format!("{} has no position.", c.name)),
    };
    let alt = match n.alt {
        Some(alt) if c.has_alt => alt,
        None if !c.has_alt || (c.has_location && n.lat.is_none()) => 0.0,
        None => return Err(format!("{} needs alt, in meters.", c.name)),
        Some(_) => return Err(format!("{} has no altitude.", c.name)),
    };
    let mut it = MissionItem {
        command: c.id,
        frame: n.frame.unwrap_or(Frame::Relative).number(),
        ..MissionItem::home(lat, lon, alt)
    };
    put_fields(&mut it, &n.fields, family)?;
    if c.has_location && n.lat.is_none() && !position_may_be_missing(&it) {
        return Err(format!("{} needs lat and lon.", c.name));
    }
    Ok(it)
}

fn add_items(plan: &mut Plan, a: &AddItems) -> Result<Value, String> {
    at_most(a.items.len(), MAX_ITEMS)?;
    let of = plan.rows().len();
    let at = match a.before {
        None => of,
        Some(n) if (1..=of + 1).contains(&n) => n - 1,
        Some(n) => return Err(no_row(n, of)),
    };
    let numbered = a.items.iter().enumerate();
    let items = numbered
        .map(|(i, n)| new_item(n, plan.family).map_err(|e| format!("Item {}: {e}", i + 1)))
        .collect::<Result<Vec<_>, _>>()?;
    let what = format!("Add {}", count(items.len(), "command", "commands"));
    change(plan, &what, |p| {
        let rows = p.insert_all(MissionKind::Mission, at, items.clone());
        Ok(json!({ "firstRow": rows.start + 1, "lastRow": rows.end }))
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UpdateItems {
    #[serde(default = "mission_list")]
    list: MissionKind,
    changes: Vec<Update>,
}

fn mission_list() -> MissionKind {
    MissionKind::Mission
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Update {
    row: usize,
    command: Option<String>,
    lat: Option<f64>,
    lon: Option<f64>,
    alt: Option<f64>,
    frame: Option<Frame>,
    #[serde(default)]
    fields: Fields,
}

fn update_items(plan: &mut Plan, a: &UpdateItems) -> Result<Value, String> {
    at_most(a.changes.len(), MAX_CHANGES)?;
    let what = format!("Change {}", count(a.changes.len(), "item", "items"));
    change(plan, &what, |p| {
        // Rows move when a tangent entry comes or goes: by uid.
        let all = p.doc(a.list).rows();
        let uid = |u: &Update| u.row.checked_sub(1).and_then(|i| all.get(i)).map(|r| r.uid);
        let found = a.changes.iter().map(|u| uid(u).ok_or_else(|| no_row(u.row, all.len())));
        let found = found.collect::<Result<Vec<Uid>, _>>()?;
        for (u, uid) in a.changes.iter().zip(found) {
            update(p, a.list, uid, u).map_err(|e| format!("Row {}: {e}", u.row))?;
        }
        if a.list == MissionKind::Fence && a.changes.iter().any(|u| u.command.is_some()) {
            whole_polygons(p)?;
        }
        Ok(json!({}))
    })
}

/// The user's own locks: `edit_point` sets a value even over the lock of the row it is given for. `was`
/// and `to`: latitude, longitude, altitude.
fn locks_hold(locks: &[LockAttr], was: Option<[f64; 3]>, to: [Option<f64>; 3]) -> Result<(), String> {
    let Some(was) = was else { return Ok(()) };
    let [lat, lon, alt] = std::array::from_fn(|i| to.get(i).copied().flatten().is_some_and(|v| was.get(i) != Some(&v)));
    let what = match () {
        () if (lat || lon) && locks.contains(&LockAttr::Pos) => "position",
        () if alt && locks.contains(&LockAttr::Alt) => "altitude",
        () => return Ok(()),
    };
    Err(format!("The user locked its {what}: only the user can unlock it, in MCS."))
}

fn update(p: &mut Plan, k: MissionKind, uid: Uid, u: &Update) -> Result<(), String> {
    let family = p.family;
    let made = |p: &Plan| p.doc(k).rows().iter().find(|r| r.uid == uid).cloned().ok_or("it is gone");
    let row = made(p)?;
    if is_made(&row) {
        return Err("MCS makes this row from a survey's or a loiter's settings: it can't be changed by itself.".into());
    }
    let was = &row.item;
    locks_hold(&row.locks, Some([was.x, was.y, was.z]), [u.lat, u.lon, u.alt])?;
    if u.frame.is_some_and(|f| f.number() != was.frame) && row.locks.contains(&LockAttr::Alt) {
        return Err("The user locked its altitude, and frame changes what that means: only the user can unlock it, in MCS.".into());
    }
    if let Some(name) = &u.command {
        let c = command_named(name, k, family)?;
        p.set_command(k, uid, c.id, None);
    }
    let it = made(p)?.item;
    let c = catalog::command(it.command);
    let (located, high) = c.map_or((true, true), |c| (c.has_location, c.has_alt));
    let name = c.map_or("This command", |c| c.name);
    if (u.lat.is_some() || u.lon.is_some()) && !located {
        return Err(format!("{name} has no position."));
    }
    if (u.alt.is_some() || u.frame.is_some()) && !high {
        return Err(format!("{name} has no altitude."));
    }
    if u.lat.is_some() || u.lon.is_some() {
        place(u.lat.unwrap_or(it.x), u.lon.unwrap_or(it.y))?;
    }
    if let Some(f) = u.frame {
        p.update(k, uid, None, |it| it.frame = f.number());
    }
    if u.lat.is_some() || u.lon.is_some() || u.alt.is_some() {
        if k == MissionKind::Mission {
            // The rows locked to it follow, or it is refused.
            if !p.edit_point(Some(uid), u.lat, u.lon, u.alt, None) {
                return Err(refused(p));
            }
        } else {
            p.update(k, uid, None, |it| {
                (it.x, it.y, it.z) = (u.lat.unwrap_or(it.x), u.lon.unwrap_or(it.y), u.alt.unwrap_or(it.z));
            });
        }
    }
    if !u.fields.is_empty() {
        let mut it = made(p)?.item;
        put_fields(&mut it, &u.fields, family)?;
        p.update(k, uid, None, |was| *was = it);
    }
    let it = made(p)?.item;
    if located && !has_position(&it) && !position_may_be_missing(&it) {
        return Err(format!("{name} needs lat and lon."));
    }
    if is_circle(it.command) && it.param1 <= 0.0 {
        return Err("A fence circle's radius must be more than 0.".into());
    }
    Ok(())
}

/// A polygon with two corners is no fence.
fn whole_polygons(p: &Plan) -> Result<(), String> {
    let mut corners: BTreeMap<u32, usize> = BTreeMap::new();
    let fence = p.doc(MissionKind::Fence).rows();
    fence.iter().filter_map(|r| r.poly).for_each(|id| *corners.entry(id).or_default() += 1);
    if corners.values().any(|n| *n < 3) {
        return Err("That leaves a fence polygon with fewer than 3 corners: delete all of its corners, or keep 3. add_fence makes a new one.".into());
    }
    Ok(())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DeleteItems {
    #[serde(default = "mission_list")]
    list: MissionKind,
    rows: Vec<usize>,
}

fn delete_items(plan: &mut Plan, a: &DeleteItems) -> Result<Value, String> {
    at_most(a.rows.len(), usize::MAX)?;
    let had = plan.doc(a.list).rows().len();
    change(plan, "Delete items", |p| {
        let gone = uids(p, a.list, &a.rows)?;
        p.delete(a.list, &gone);
        if a.list == MissionKind::Fence {
            whole_polygons(p)?;
        }
        Ok(json!({ "deleted": had - p.doc(a.list).rows().len() }))
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MoveItems {
    rows: Vec<usize>,
    before: usize,
}

fn move_items(plan: &mut Plan, a: &MoveItems) -> Result<Value, String> {
    at_most(a.rows.len(), usize::MAX)?;
    let of = plan.rows().len();
    if !(1..=of + 1).contains(&a.before) {
        return Err(no_row(a.before, of));
    }
    change(plan, "Move commands", |p| {
        let moving = uids(p, MissionKind::Mission, &a.rows)?;
        p.move_rows(MissionKind::Mission, &moving, a.before - 1);
        Ok(json!({}))
    })
}

// ---------------------------------------------------------------- fence and rally points

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "lowercase")]
enum FenceShape {
    Polygon(Vec<[f64; 2]>),
    Circle(Circle),
    #[serde(rename = "returnPoint")]
    ReturnPoint([f64; 2]),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Circle {
    lat: f64,
    lon: f64,
    radius: f64,
}

#[derive(Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Zone {
    Inclusion,
    Exclusion,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AddFence {
    zone: Option<Zone>,
    shape: FenceShape,
}

fn corners(points: &[[f64; 2]], fewest: usize) -> Result<(), String> {
    at_most(points.len(), MAX_ITEMS)?;
    points.iter().try_for_each(|p| place(p[0], p[1]))?;
    let mut different: Vec<[u64; 2]> = points.iter().map(|p| p.map(f64::to_bits)).collect();
    different.sort_unstable();
    different.dedup();
    if different.len() < fewest || different.len() < points.len() {
        return Err(format!(
            "It needs at least {fewest} points, each given once (the last joins the first by itself)."
        ));
    }
    Ok(())
}

fn add_fence(plan: &mut Plan, a: &AddFence) -> Result<Value, String> {
    let zone = a.zone.ok_or("zone is needed: inclusion (stay inside) or exclusion (stay out).");
    match &a.shape {
        FenceShape::Polygon(points) => {
            let inside = zone? == Zone::Inclusion;
            corners(points, 3)?;
            change(plan, "Add a fence polygon", |p| {
                let rows = p.new_polygon_rows(points, inside);
                p.append(MissionKind::Fence, rows);
                Ok(json!({}))
            })
        }
        FenceShape::Circle(c) => {
            let inside = zone? == Zone::Inclusion;
            place(c.lat, c.lon)?;
            if c.radius <= 0.0 {
                return Err("The radius must be more than 0.".into());
            }
            change(plan, "Add a fence circle", |p| {
                let uid = p.add_circle(c.lat, c.lon, inside);
                p.update(MissionKind::Fence, uid, None, |it| it.param1 = c.radius);
                Ok(json!({}))
            })
        }
        FenceShape::ReturnPoint([lat, lon]) => {
            place(*lat, *lon)?;
            change(plan, "Set the fence return point", |p| {
                p.set_return_point(*lat, *lon);
                Ok(json!({}))
            })
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AddRally {
    points: Vec<RallyPoint>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RallyPoint {
    lat: f64,
    lon: f64,
    alt: f64,
    frame: Option<Frame>,
}

fn add_rally(plan: &mut Plan, a: &AddRally) -> Result<Value, String> {
    at_most(a.points.len(), MAX_ITEMS)?;
    a.points.iter().try_for_each(|r| place(r.lat, r.lon))?;
    let item = |r: &RallyPoint| MissionItem {
        command: plan::cmd::RALLY,
        frame: r.frame.unwrap_or(Frame::Relative).number(),
        ..MissionItem::home(r.lat, r.lon, r.alt)
    };
    let what = format!("Add {}", count(a.points.len(), "rally point", "rally points"));
    change(plan, &what, |p| {
        let at = p.doc(MissionKind::Rally).rows().len();
        p.insert_all(MissionKind::Rally, at, a.points.iter().map(item).collect());
        Ok(json!({}))
    })
}

// ---------------------------------------------------------------- surveys

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "lowercase")]
enum Area {
    Polygon(Vec<[f64; 2]>),
    Circle(Circle),
    Line(Line),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Line {
    points: Vec<[f64; 2]>,
    width: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AddSurvey {
    area: Area,
    alt: f64,
    frame: Option<Frame>,
    name: Option<String>,
    #[serde(default)]
    settings: Map<String, Value>,
    /// The row it goes after; None: at the end.
    after: Option<usize>,
}

/// Those given, over a new survey's own.
fn settings(of: &SurveySettings, given: &Map<String, Value>) -> Result<SurveySettings, String> {
    let bad = |e: serde_json::Error| format!("settings: {e}");
    let mut all = serde_json::to_value(of).map_err(bad)?;
    if let Some(all) = all.as_object_mut() {
        // Files have it only where it is on. A direction that was asked for is flown.
        let on = of.angle_follows_drift && !given.contains_key("angle");
        all.insert("angleFollowsDrift".into(), on.into());
        all.insert("linesDrift".into(), of.lines_drift.into());
    }
    for (key, value) in given {
        let Some(slot) = all.get_mut(key).filter(|_| key != "alt" && key != "frame") else {
            return Err(format!("settings has no {key} (alt and frame go beside it)."));
        };
        *slot = value.clone();
    }
    let s = SurveySettings::deserialize(all).map_err(bad)?;
    if s.spacing < survey::MIN_SPACING {
        return Err(format!("settings: spacing must be at least {} m.", survey::MIN_SPACING));
    }
    if [s.overshoot, s.margin, s.speed, s.drift_speed, s.cam_dist, s.turn_radius]
        .iter()
        .any(|v| *v < 0.0)
    {
        return Err("settings: distances and speeds can't be negative.".into());
    }
    if !survey::SECTOR_PASSES.contains(&s.sectors) {
        return Err(format!("settings: sectors must be one of {:?}.", survey::SECTOR_PASSES));
    }
    if s.skip > survey::MAX_SKIP {
        return Err(format!("settings: skip is at most {}.", survey::MAX_SKIP));
    }
    if s.laps < -1 || s.laps > survey::MAX_LAPS {
        return Err(format!("settings: laps is -1 (forever) to {}.", survey::MAX_LAPS));
    }
    Ok(s)
}

fn add_survey(plan: &mut Plan, a: &AddSurvey, live: bool) -> Result<Value, String> {
    let frame = a.frame.unwrap_or(Frame::Relative).number();
    let had = plan.surveys();
    let mut v = match &a.area {
        Area::Polygon(points) => {
            corners(points, 3)?;
            survey_rows::new_survey(had, points.clone(), a.alt, frame)
        }
        Area::Circle(c) => {
            place(c.lat, c.lon)?;
            if !(survey::MIN_RADIUS..=survey::MAX_RADIUS).contains(&c.radius) {
                return Err(format!("The radius is {} to {} m.", survey::MIN_RADIUS, survey::MAX_RADIUS));
            }
            let mut v = survey_rows::new_circle_survey(had, [c.lat, c.lon], a.alt, frame);
            survey_rows::set_circle(&mut v, |to: &mut SurveyCircle| to.radius = c.radius);
            v
        }
        Area::Line(l) => {
            corners(&l.points, 2)?;
            if !(survey::MIN_WIDTH..=survey::MAX_WIDTH).contains(&l.width) {
                return Err(format!("The width is {} to {} m.", survey::MIN_WIDTH, survey::MAX_WIDTH));
            }
            let mut v = survey_rows::new_line_survey(had, l.points.clone(), a.alt, frame);
            survey_rows::set_line(&mut v, |to: &mut SurveyLine| to.width = l.width);
            v
        }
    };
    v.settings = settings(&v.settings, &a.settings)?;
    if !survey::flies_pattern(&v, v.settings.pattern) {
        return Err(if v.line.is_some() {
            "That pattern covers an area: it can't be flown along a line.".into()
        } else {
            "That pattern is flown along a line: give the area as a line.".into()
        });
    }
    // Its path comes from the terrain, which MCS reads for the mission it has open.
    let contour = v.settings.pattern == SurveyPattern::Contour;
    if contour && !live {
        return Err("A contour search is worked out from the terrain: only the mission open in MCS (\"live\") can get one.".into());
    }
    if let Some(name) = a.name.as_ref().filter(|n| !n.trim().is_empty()) {
        v.name.clone_from(name);
    }
    if a.after.is_some_and(|n| n == 0 || n > plan.rows().len()) {
        return Err(no_row(a.after.unwrap_or(0), plan.rows().len()));
    }
    let what = format!("Add {}", v.name);
    change(plan, &what, |p| {
        match a.after {
            Some(n) => p.select_only(MissionKind::Mission, p.uid(n - 1)),
            None => p.unselect(MissionKind::Mission),
        }
        p.edit_surveys(None, |all| all.push(v.clone()));
        let rows: Vec<usize> = p
            .rows()
            .iter()
            .enumerate()
            .filter(|(_, r)| r.survey == Some(v.id))
            .map(|(i, _)| i + 1)
            .collect();
        let (Some(first), Some(last)) = (rows.first(), rows.last()) else {
            if contour {
                let note = "MCS is working out its rows from the terrain: read them with get_mission in a moment.";
                return Ok(json!({ "survey": v.name, "note": note }));
            }
            let path = survey_rows::path_of(&v, p.home(), p.rows(), None);
            return Err(path
                .problem
                .clone()
                .unwrap_or_else(|| "It makes no waypoints: check the area and the spacing.".into()));
        };
        Ok(json!({ "survey": v.name, "firstRow": first, "lastRow": last }))
    })
}

// ---------------------------------------------------------------- undo

fn undo(plan: &mut Plan, live: bool) -> Result<Value, String> {
    if !live {
        return Err("A file has no undo: only the mission open in MCS (\"live\") has.".into());
    }
    let [last, _] = plan.next_steps();
    match last.map(str::to_string) {
        Some(what) if what.starts_with(STEP) => {
            plan.undo();
            Ok(json!({ "undone": what, "changed": true }))
        }
        Some(what) => Err(format!("The last change is the user's own (\"{what}\"): only the user takes that back.")),
        None => Err("There is nothing to undo.".into()),
    }
}

/// A fence row that is a polygon's corner.
pub(crate) fn is_corner(it: &MissionItem) -> bool {
    is_vertex(it.command)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(tool: &str, args: Value) -> Call {
        let Value::Object(args) = args else { panic!() };
        Call {
            tool: tool.into(),
            args,
            vehicle: None,
            revision: Some("r".into()),
        }
    }

    fn go(p: &mut Plan, tool: &str, args: Value) -> Result<Value, String> {
        run(p, &call(tool, args), "r", true, &Ground::Unknown)
    }

    fn three() -> Plan {
        let mut p = Plan::default();
        go(&mut p, "set_home", json!({ "lat": 41.0, "lon": -87.0, "altMsl": 180.0 })).unwrap();
        let wp = |lat: f64| json!({ "command": "WAYPOINT", "lat": lat, "lon": -87.0, "alt": 100 });
        let items = json!([{ "command": "TAKEOFF", "alt": 50, "fields": { "takeoffPitch": 12 } }, wp(41.01), wp(41.02)]);
        let r = go(&mut p, "add_items", json!({ "items": items })).unwrap();
        assert_eq!((&r["firstRow"], &r["lastRow"]), (&json!(1), &json!(3)));
        p
    }

    /// A new search's first leg follows its drift, but not where a direction is asked for.
    #[test]
    fn an_angle_given_is_flown() {
        let new = survey::default_settings(100.0, 3);
        let follows = |given: Value| settings(&new, given.as_object().unwrap()).unwrap().angle_follows_drift;
        assert!(follows(json!({ "pattern": "sector", "driftSpeed": 1 })));
        assert!(!follows(json!({ "pattern": "sector", "driftSpeed": 1, "angle": 40 })));
        assert!(follows(json!({ "angle": 40, "angleFollowsDrift": true })));
    }

    #[test]
    fn a_contour_search_waits_for_the_terrain() {
        let args = json!({ "area": { "circle": { "lat": 46.0, "lon": 8.0, "radius": 400 } }, "alt": 60, "settings": { "pattern": "contour" } });
        let mut p = Plan::default();
        let r = go(&mut p, "add_survey", args.clone()).unwrap();
        assert!(r["note"].as_str().unwrap().contains("get_mission") && p.surveys().len() == 1 && !p.contours_asked().is_empty());
        let e = run(&mut p, &call("add_survey", args), "r", false, &Ground::Unknown).unwrap_err();
        assert!(e.contains("terrain"), "{e}");
    }

    #[test]
    fn a_mission_is_made_and_each_call_is_one_undo_step() {
        let mut p = three();
        assert_eq!(p.rows().iter().map(|r| r.item.command).collect::<Vec<_>>(), [22, 16, 16]);
        assert_eq!((p.rows()[0].item.param1, p.rows()[1].item.frame), (12.0, RELATIVE));
        assert_eq!((p.home().unwrap().z, p.home_needs_ground), (180.0, false));
        assert_eq!(p.steps().0, ["MCP: Set home", "MCP: Add 3 commands"]);
        go(&mut p, "undo", json!({})).unwrap();
        assert!(p.rows().is_empty());
        go(&mut p, "undo", json!({})).unwrap();
        assert!(go(&mut p, "undo", json!({})).is_err());
        p.add_waypoint(41.0, -87.0, true);
        assert!(go(&mut p, "undo", json!({})).unwrap_err().contains("user's own"));
        assert_eq!(p.rows().len(), 1);
    }

    /// The second of two changes is wrong: the first isn't made either, nor is there a step.
    #[test]
    fn a_refused_call_changes_nothing() {
        let mut p = three();
        let (before, steps) = (p.file(), p.steps().1);
        for (tool, args) in [
            ("update_items", json!({ "changes": [{ "row": 2, "alt": 60 }, { "row": 9, "alt": 60 }] })),
            (
                "update_items",
                json!({ "changes": [{ "row": 2, "alt": 60 }, { "row": 3, "fields": { "turns": 2 } }] }),
            ),
            ("update_items", json!({ "changes": [{ "row": 1, "lat": 41.0, "lon": -87.0 }] })),
            ("update_items", json!({ "changes": [{ "row": 1, "command": "WAYPOINT" }] })),
            ("add_items", json!({ "items": [{ "command": "WAYPOINT", "alt": 50 }] })),
            ("add_items", json!({ "items": [{ "command": "WAYPOINT", "lat": 95, "lon": 0, "alt": 50 }] })),
            ("add_items", json!({ "items": [{ "command": "DO_SET_HOME" }] })),
            ("add_items", json!({ "items": [{ "command": "CONDITION_YAW" }] })),
            (
                "add_items",
                json!({ "items": [{ "command": "DO_CHANGE_SPEED", "fields": { "speedType": 7 } }] }),
            ),
            ("add_items", json!({ "items": [], "typo": 1 })),
            ("delete_items", json!({ "rows": [0] })),
            ("add_fence", json!({ "zone": "inclusion", "shape": { "polygon": [[41, -87], [41.1, -87]] } })),
            ("add_fence", json!({ "shape": { "circle": { "lat": 41, "lon": -87, "radius": 50 } } })),
            (
                "add_survey",
                json!({ "area": { "polygon": [[41, -87], [41.1, -87], [41.1, -87.1]] }, "alt": 50, "settings": { "gap": 5 } }),
            ),
            (
                "add_survey",
                json!({ "area": { "polygon": [[41, -87], [41.1, -87], [41.1, -87.1]] }, "alt": 50, "settings": { "spacing": 0.5 } }),
            ),
        ] {
            let e = go(&mut p, tool, args.clone());
            assert!(e.is_err(), "{tool} {args}: {e:?}");
            assert!(p.file() == before && p.steps().1 == steps, "{tool} {args}");
        }
    }

    #[test]
    fn rows_need_the_revision_they_were_read_at() {
        let mut p = three();
        let mut c = call("delete_items", json!({ "rows": [1] }));
        c.revision = None;
        assert!(run(&mut p, &c, "r", true, &Ground::Unknown).unwrap_err().contains("revision"));
        c.revision = Some("older".into());
        assert!(run(&mut p, &c, "r", true, &Ground::Unknown).unwrap_err().contains("changed"));
        assert_eq!(p.rows().len(), 3);
        // One added at the end can name a row too.
        let mut jump = call("add_items", json!({ "items": [{ "command": "DO_JUMP", "fields": { "jumpTo": 2 } }] }));
        jump.revision = None;
        assert!(run(&mut p, &jump, "r", true, &Ground::Unknown).unwrap_err().contains("revision"));
        c.revision = Some("r".into());
        c.vehicle = Some(COPTER);
        assert!(run(&mut p, &c, "r", true, &Ground::Unknown).unwrap_err().contains("plane"));
    }

    #[test]
    fn jumps_follow_their_rows_and_locked_rows_hold() {
        let mut p = three();
        go(
            &mut p,
            "add_items",
            json!({ "items": [{ "command": "DO_JUMP", "fields": { "jumpTo": 2, "repeat": 1 } }] }),
        )
        .unwrap();
        go(&mut p, "move_items", json!({ "rows": [2], "before": 4 })).unwrap();
        assert_eq!(p.rows()[3].item.param1, 3.0);
        go(
            &mut p,
            "add_items",
            json!({ "before": 1, "items": [{ "command": "DELAY", "fields": { "hold": 5 } }] }),
        )
        .unwrap();
        assert_eq!(p.rows()[4].item.param1, 4.0);
        let uid = p.uid(2);
        p.set_lock(&BTreeSet::from([uid]), mcs_mission::missionfile::LockAttr::Pos, true);
        let was = p.rows()[2].item.clone();
        go(&mut p, "update_items", json!({ "changes": [{ "row": 4, "lat": 41.05 }] })).unwrap();
        assert_eq!((p.rows()[2].item.x, p.rows()[3].item.x), (was.x, 41.05));
        // Its own locks too: the position is locked, the altitude isn't yet.
        let change = |p: &mut Plan, c: Value| go(p, "update_items", json!({ "changes": [c] }));
        assert!(change(&mut p, json!({ "row": 3, "lon": -87.1 })).unwrap_err().contains("locked its position"));
        change(&mut p, json!({ "row": 3, "lat": was.x, "alt": 120 })).unwrap();
        p.set_lock(&BTreeSet::from([uid]), LockAttr::Alt, true);
        assert!(change(&mut p, json!({ "row": 3, "alt": 130 })).unwrap_err().contains("locked its altitude"));
        assert!(change(&mut p, json!({ "row": 3, "frame": "absolute" })).unwrap_err().contains("altitude"));
        assert_eq!((p.rows()[2].item.y, p.rows()[2].item.z, p.rows()[2].item.frame), (was.y, 120.0, RELATIVE));
    }

    /// More single edits than the undo history keeps: still one step, taken back whole.
    #[test]
    fn a_big_change_is_undone_whole() {
        let mut p = Plan::default();
        let wp = json!({ "command": "WAYPOINT", "lat": 41.0, "lon": -87.0, "alt": 100 });
        go(&mut p, "add_items", json!({ "items": vec![wp; MAX_CHANGES] })).unwrap();
        let before = p.file();
        let to = |row: usize| json!({ "row": row, "command": "LOITER_TURNS", "frame": "absolute", "fields": { "turns": 2 } });
        let all: Vec<Value> = (1..=MAX_CHANGES).map(to).collect();
        go(&mut p, "update_items", json!({ "changes": all })).unwrap();
        assert!(p.rows().iter().all(|r| r.item.param1 == 2.0) && p.steps().1 == 2);
        go(&mut p, "undo", json!({})).unwrap();
        assert!(p.file() == before);
    }

    #[test]
    fn fences_rally_points_and_surveys() {
        let mut p = three();
        go(
            &mut p,
            "add_fence",
            json!({ "zone": "inclusion", "shape": { "polygon": [[41, -87.1], [41.1, -87.1], [41.1, -86.9], [41, -86.9]] } }),
        )
        .unwrap();
        go(
            &mut p,
            "add_fence",
            json!({ "zone": "exclusion", "shape": { "circle": { "lat": 41.05, "lon": -87, "radius": 80 } } }),
        )
        .unwrap();
        go(&mut p, "add_fence", json!({ "shape": { "returnPoint": [41.02, -87] } })).unwrap();
        let fence: Vec<(u16, f64)> = p.doc(MissionKind::Fence).rows().iter().map(|r| (r.item.command, r.item.param1)).collect();
        assert_eq!(fence, [(5001, 4.0), (5001, 4.0), (5001, 4.0), (5001, 4.0), (5004, 80.0), (5000, 0.0)]);
        assert!(go(&mut p, "delete_items", json!({ "list": "fence", "rows": [1, 2] })).is_err());
        go(&mut p, "delete_items", json!({ "list": "fence", "rows": [1] })).unwrap();
        assert_eq!(p.doc(MissionKind::Fence).rows()[0].item.param1, 3.0);
        // A corner made a circle leaves two; a circle made a corner is alone.
        for change in [
            json!({ "row": 1, "command": "INCLUSION_CIRCLE", "fields": { "radius": 50 } }),
            json!({ "row": 4, "command": "INCLUSION_POLYGON" }),
        ] {
            let e = go(&mut p, "update_items", json!({ "list": "fence", "changes": [change] }));
            assert!(e.unwrap_err().contains("fewer than 3"));
        }
        go(&mut p, "add_rally_points", json!({ "points": [{ "lat": 41.01, "lon": -87, "alt": 60 }] })).unwrap();
        assert_eq!(p.doc(MissionKind::Rally).rows()[0].item.z, 60.0);

        let area = json!({ "polygon": [[41.01, -87.01], [41.02, -87.01], [41.02, -87.0], [41.01, -87.0]] });
        let r = go(
            &mut p,
            "add_survey",
            json!({ "area": area, "alt": 80, "name": "Field", "after": 2, "settings": { "spacing": 100, "angle": 90 } }),
        )
        .unwrap();
        assert_eq!(r["firstRow"], 3);
        let last = r["lastRow"].as_u64().unwrap() as usize;
        assert!(last > 6 && p.rows()[last].survey.is_none() && p.rows()[2].item.z == 80.0);
        assert!(go(&mut p, "update_items", json!({ "changes": [{ "row": 3, "alt": 10 }] })).is_err());
        let r = go(&mut p, "delete_items", json!({ "rows": [3] })).unwrap();
        assert_eq!((r["deleted"].as_u64().unwrap() as usize, p.rows().len()), (last - 2, 3));
        assert!(p.surveys().is_empty());
    }
}
