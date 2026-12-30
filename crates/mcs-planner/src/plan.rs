//! The mission being edited: the commands, the geofence and the rally points, each a list with its
//! own selection, and what goes with them. No UI here. Rules as the app's src/mission/planStore.ts
//! and catalog.ts.

pub mod drawn;
mod elements;
mod hand;
mod history;
mod import;
#[cfg(test)]
mod made_tests;
mod runways;

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::PathBuf;

use mcs_geo::mercator::MOST_LAT;
use mcs_mission::mav_cmd;
use mcs_mission::mission_commands::{self as catalog, ParamMap};
use mcs_mission::missionfile::{GcsPoint, GroundStations, LockAttr, MapOverlay, PlanFile, PlanRow, Runway, RunwayApproach, Survey, SurveyStart};
use mcs_mission::{Mission, MissionItem, MissionKind};

use crate::constraints::{self, LegAttr, SolveEdit, SolvePoint, alt_offsets};
use crate::fallbacks::{assumed_param, param_radius};
use crate::geo::{self, LatLon, home_set, wrap_lon};
use crate::leg_path::{Autopilot, LegPath};
use crate::route::{Way, shortest_stops};
use crate::survey_rows::{self, RowMaker};
use crate::tangent::{normalize_entries, takes_tangent_entry, with_entries};
use mcs_platform::settings::Key;

use hand::Hand;
use history::{History, Origin, Step};

pub use crate::geo::PathPoint;
pub use drawn::{Corner, ShapeKey, ShapeKind};
pub use elements::Element;
pub use hand::{Drawing, Tool};
pub use import::{Parts, ShapeAs, ShapesTaken, Take};
pub use runways::{GroundAsked, can_hold, height_frame, is_made};

/// What new points get (existing ones are never changed by these).
pub const DEFAULT_ALT: Key<f64> = Key::new("plan.defaultAlt", || 100.0);
pub const DEFAULT_FRAME: Key<u8> = Key::new("plan.defaultFrame", || RELATIVE);
/// 0: left to the autopilot's WP_RADIUS.
pub const DEFAULT_WP_RADIUS: Key<f64> = Key::new("plan.defaultWpRadius", || 0.0);
pub const DEFAULT_FENCE_RADIUS: Key<f64> = Key::new("plan.defaultFenceRadius", || 100.0);
/// The vehicle type planned for without a vehicle.
pub const FAMILY: Key<u8> = Key::new("plan.family", || catalog::PLANE);
/// The list the Mission panel shows.
const TAB: Key<MissionKind> = Key::new("plan.mode", || MissionKind::Mission);

pub use mcs_mission::mav_frame::{GLOBAL as ABSOLUTE, GLOBAL_RELATIVE_ALT as RELATIVE, GLOBAL_TERRAIN_ALT as TERRAIN};
const WP_LOITER_RAD: &str = "WP_LOITER_RAD";

/// The fence's and rally points' commands.
pub mod cmd {
    pub use mcs_mission::mav_cmd::{
        NAV_FENCE_CIRCLE_EXCLUSION as CIRCLE_OUT, NAV_FENCE_CIRCLE_INCLUSION as CIRCLE_IN, NAV_FENCE_POLYGON_VERTEX_EXCLUSION as POLY_OUT,
        NAV_FENCE_POLYGON_VERTEX_INCLUSION as POLY_IN, NAV_FENCE_RETURN_POINT as RETURN, NAV_RALLY_POINT as RALLY,
    };
}

pub fn is_vertex(command: u16) -> bool {
    matches!(command, cmd::POLY_IN | cmd::POLY_OUT)
}

pub fn is_circle(command: u16) -> bool {
    matches!(command, cmd::CIRCLE_IN | cmd::CIRCLE_OUT)
}

pub fn is_inclusion(command: u16) -> bool {
    matches!(command, cmd::POLY_IN | cmd::CIRCLE_IN)
}

pub const KINDS: [MissionKind; 3] = [MissionKind::Mission, MissionKind::Fence, MissionKind::Rally];

pub type Uid = u32;

/// A row of one of the plan's lists.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    /// Its own through every edit; goes nowhere else.
    pub uid: Uid,
    pub item: MissionItem,
    /// Mission: what is locked on it (`mission::constraints`).
    pub locks: Vec<LockAttr>,
    /// Mission: the survey that made it.
    pub survey: Option<u32>,
    /// Mission: the runway whose approach it is held on.
    pub runway: Option<u32>,
    /// Mission: a loiter flown into on a tangent, and the waypoint kept on its circle for that.
    pub tangent_entry: bool,
    pub entry_point: bool,
    /// Fence: the polygon this corner belongs to.
    pub poly: Option<u32>,
}

impl Item {
    pub fn plain(uid: Uid, item: MissionItem) -> Self {
        Self {
            uid,
            item: normal(item),
            locks: Vec::new(),
            survey: None,
            runway: None,
            tangent_entry: false,
            entry_point: false,
            poly: None,
        }
    }

    fn row(&self) -> PlanRow {
        PlanRow {
            item: self.item.clone(),
            locks: self.locks.clone(),
            survey: self.survey,
            runway: self.runway,
            tangent_entry: self.tangent_entry,
            entry_point: self.entry_point,
        }
    }

    pub fn at(&self) -> LatLon {
        (self.item.x, self.item.y)
    }
}

/// Longitude in -180..180: a repeated copy of the world would overflow MAVLink's integers.
fn normal(mut it: MissionItem) -> MissionItem {
    if matches!(it.frame, 0 | 3 | 5 | 6 | 10 | 11) && has_position(&it) {
        it.y = wrap_lon(it.y);
    }
    it
}

#[derive(Clone, Default, PartialEq)]
struct State {
    /// Home: the mission's only.
    home: Option<PlanRow>,
    rows: Vec<Item>,
    surveys: Vec<Survey>,
    runways: Vec<Runway>,
}

/// One of the vehicle's lists.
#[derive(Default)]
pub struct Doc {
    state: State,
    selected: BTreeSet<Uid>,
    /// Where a Shift range starts, and what a new row goes after.
    pub anchor: Option<Uid>,
    /// Not as it was last saved, read or written.
    pub dirty: bool,
    /// Changes with every edit of it.
    pub revision: u64,
}

impl Doc {
    pub fn rows(&self) -> &[Item] {
        &self.state.rows
    }

    pub fn selected(&self) -> &BTreeSet<Uid> {
        &self.selected
    }

    pub fn row_of(&self, uid: Uid) -> Option<usize> {
        self.state.rows.iter().position(|r| r.uid == uid)
    }

    /// The selected rows, in order.
    pub fn selected_rows(&self) -> Vec<usize> {
        let rows = self.state.rows.iter().enumerate();
        rows.filter(|(_, r)| self.selected.contains(&r.uid)).map(|(i, _)| i).collect()
    }

    fn changed(&mut self) {
        self.revision += 1;
        self.dirty = true;
        let uids: BTreeSet<Uid> = self.state.rows.iter().map(|r| r.uid).collect();
        self.selected.retain(|u| uids.contains(u));
        self.anchor = self.anchor.filter(|u| uids.contains(u));
    }
}

/// `uids` with every survey they touch taken whole, and each tangent-entry loiter's waypoint.
fn whole(rows: &[Item], uids: &BTreeSet<Uid>) -> BTreeSet<Uid> {
    with_entries(rows, &survey_rows::with_whole_blocks(rows, uids))
}

/// The rows of the table: a survey's are one, and a tangent-entry loiter's with its waypoint.
pub fn list_rows(rows: &[Item]) -> Vec<std::ops::Range<usize>> {
    let mut out: Vec<std::ops::Range<usize>> = Vec::new();
    for (i, r) in rows.iter().enumerate() {
        let first = |l: &std::ops::Range<usize>, is: fn(&Item, &Item) -> bool| rows.get(l.start).is_some_and(|f| is(f, r));
        match out.last_mut() {
            Some(l) if r.survey.is_some() && first(l, |f, r| f.survey == r.survey) => l.end = i + 1,
            Some(l) if r.tangent_entry && l.len() == 1 && first(l, |f, _| f.entry_point) => l.end = i + 1,
            _ => out.push(i..i + 1),
        }
    }
    out
}

/// Why Save asks before it writes over the plan's file.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SaveAsks {
    /// It was opened in an earlier run: the user may not know that it still is.
    Restored,
    /// A list was cleared or read from a vehicle: this may be another mission by now.
    Replaced,
}

pub struct Plan {
    mission: Doc,
    fence: Doc,
    rally: Doc,
    active: MissionKind,
    history: History,
    next_uid: Uid,
    next_poly: u32,
    overlays: Vec<MapOverlay>,
    /// Changes with them: a shape is changed in its place.
    pub(crate) overlays_changed: u64,
    gcs: GroundStations,
    /// The one selected.
    element: Option<Element>,
    /// The shape selected, of the overlay selected ([`Plan::shape`]).
    picked_shape: Option<ShapeKey>,
    hand: Hand,
    pub name: String,
    pub notes: String,
    /// Changes with every edit of anything in it.
    pub revision: u64,
    /// The .mission file Save writes to.
    pub path: Option<PathBuf>,
    /// That file has parts this build doesn't know (`mcs_mission::newer`), which aren't in here: Save
    /// must not write over it. Set after opening it.
    pub partial: bool,
    /// Why Save asks before it writes over that file. None: it doesn't.
    save_asks: Option<SaveAsks>,
    /// Not all of it is in that file.
    unsaved: bool,
    /// Counts the changes, to tell after a save whether there were more meanwhile.
    edits: u64,
    /// Home was put somewhere without an altitude: it is to get the ground's.
    pub home_needs_ground: bool,
    /// The vehicle family planned for.
    pub family: u8,
    /// The flight stack of the vehicle connected, or of the last one that was. None: not known.
    pub autopilot: Option<Autopilot>,
    /// The connected plane's WP_LOITER_RAD, once read.
    loiter_rad: Option<f64>,
    /// The family and WP_LOITER_RAD the made rows (surveys, tangent entries) are for; None: not known
    /// (a plan from a file, an undo step).
    made_for: Option<(u8, Option<f64>)>,
    /// To be said in a toast (true: a refusal).
    pub said: Vec<(bool, String)>,
    /// A long survey being dragged, as it will be when let go, and the mission's revision it is of.
    survey_draft: Option<(u64, Survey)>,
    /// Counts what was put there.
    drafts: u64,
    /// Aim points whose ground isn't known: not asked for again by themselves.
    no_ground: Vec<LatLon>,
    /// Asked of the map: show all of it, or these points.
    pub fit: Option<Vec<LatLon>>,
    /// The legs lit in the table, by the row each goes to: selected, pointed at.
    pub lit_legs: (BTreeSet<usize>, BTreeSet<usize>),
    /// The leg from home was picked, not the waypoint it goes to (this one, which is selected).
    pub only_leg: Option<Uid>,
}

impl Default for Plan {
    fn default() -> Self {
        Self {
            mission: Doc::default(),
            fence: Doc::default(),
            rally: Doc::default(),
            active: MissionKind::Mission,
            history: History::default(),
            next_uid: 1,
            next_poly: 1,
            overlays: Vec::new(),
            overlays_changed: 0,
            gcs: GroundStations::default(),
            element: None,
            picked_shape: None,
            hand: Hand::default(),
            name: String::new(),
            notes: String::new(),
            revision: 0,
            path: None,
            partial: false,
            save_asks: None,
            unsaved: false,
            edits: 0,
            home_needs_ground: false,
            family: catalog::PLANE,
            autopilot: None,
            loiter_rad: None,
            made_for: None,
            said: Vec::new(),
            survey_draft: None,
            drafts: 0,
            no_ground: Vec::new(),
            fit: None,
            lit_legs: Default::default(),
            only_leg: None,
        }
    }
}

pub fn has_position(it: &MissionItem) -> bool {
    catalog::command(it.command).is_none_or(|c| c.has_location) && (it.x != 0.0 || it.y != 0.0) && it.x.is_finite() && it.y.is_finite()
}

/// It carries an altitude, and so a frame.
pub fn has_altitude(it: &MissionItem) -> bool {
    catalog::command(it.command).is_none_or(|c| c.has_alt)
}

pub fn slot(it: &mut MissionItem, n: u8) -> &mut f64 {
    match n {
        1 => &mut it.param1,
        2 => &mut it.param2,
        3 => &mut it.param3,
        _ => &mut it.param4,
    }
}

/// Where a column of the waypoint table is stored for this command and vehicle family.
pub fn mapping(command: u16, field: &str, family: u8) -> Option<&'static ParamMap> {
    catalog::command(command)?.params.iter().find(|p| p.field == field && p.vehicles & family != 0)
}

pub fn get_field(it: &MissionItem, field: &str, family: u8) -> Option<f64> {
    mapping(it.command, field, family).map(|m| *slot(&mut it.clone(), m.slot))
}

/// Only the mapped parameter changes; nothing if the command has none for it.
pub fn set_field(it: &mut MissionItem, field: &str, value: f64, family: u8) {
    if let Some(m) = mapping(it.command, field, family).filter(|_| value.is_finite()) {
        *slot(it, m.slot) = value;
    }
}

/// The parameters are cleared: what they mean depends on the command.
fn change_command(it: &mut MissionItem, command: u16) {
    if it.command == command {
        return;
    }
    let (location, alt) = catalog::command(command).map_or((true, true), |c| (c.has_location, c.has_alt));
    it.command = command;
    (it.param1, it.param2, it.param3, it.param4) = (0.0, 0.0, 0.0, 0.0);
    if !location {
        (it.x, it.y) = (0.0, 0.0);
    }
    if !alt {
        it.z = 0.0;
    }
}

/// The default WP radius, where the command has an acceptance radius.
fn with_defaults(mut it: MissionItem, family: u8) -> MissionItem {
    let r = DEFAULT_WP_RADIUS.get();
    if r > 0.0 {
        set_field(&mut it, "acceptRadius", r, family);
    }
    it
}

/// A waypoint with the planning defaults as they are now.
pub fn new_waypoint(lat: f64, lon: f64, family: u8) -> MissionItem {
    let it = MissionItem {
        command: mav_cmd::NAV_WAYPOINT,
        frame: DEFAULT_FRAME.get(),
        ..MissionItem::home(lat, lon, DEFAULT_ALT.get())
    };
    with_defaults(it, family)
}

fn blank(command: u16, frame: u8, lat: f64, lon: f64, alt: f64) -> MissionItem {
    MissionItem {
        command,
        frame,
        ..MissionItem::home(lat, lon, alt)
    }
}

/// Each fence polygon's corners together, in the order its first one appears, each with the number of corners as the
/// vehicle expects. A polygon whose corners disagree on the type takes its first one's.
fn normalize_fence(rows: Vec<Item>, next_poly: &mut u32) -> Vec<Item> {
    let mut polygons: BTreeMap<u32, Vec<Item>> = BTreeMap::new();
    let mut out: Vec<Result<Item, u32>> = Vec::with_capacity(rows.len());
    for mut r in rows {
        if !is_vertex(r.item.command) {
            r.poly = None;
            out.push(Ok(r));
            continue;
        }
        let id = *r.poly.get_or_insert_with(|| {
            *next_poly += 1;
            *next_poly
        });
        let corners = polygons.entry(id).or_default();
        if corners.is_empty() {
            out.push(Err(id));
        }
        corners.push(r);
    }
    out.into_iter()
        .flat_map(|r| match r {
            Ok(r) => vec![r],
            Err(id) => {
                let mut corners = polygons.remove(&id).unwrap_or_default();
                let (n, command) = (corners.len() as f64, corners.first().map_or(cmd::POLY_IN, |c| c.item.command));
                for c in &mut corners {
                    (c.item.param1, c.item.command) = (n, command);
                }
                corners
            }
        })
        .collect()
}

/// The polygons of a list as loaded: a run of corners of one type, as many as the first one says.
fn assign_polygons(rows: &mut [Item], next_poly: &mut u32) {
    let (mut left, mut command) = (0usize, 0);
    for r in rows {
        r.poly = None;
        if !is_vertex(r.item.command) {
            left = 0;
            continue;
        }
        if left == 0 || r.item.command != command {
            *next_poly += 1;
            command = r.item.command;
            // A count that can't be right: the run lasts until the type changes.
            let n = r.item.param1;
            left = if n.fract() == 0.0 && n >= 3.0 { n as usize } else { usize::MAX };
        }
        left -= 1;
        r.poly = Some(*next_poly);
    }
}

/// Targets of DO_JUMP (row numbers, the first row is 1) follow the row they pointed at; if it is
/// gone, the one that took its place.
fn keep_jump_targets(before: &[Uid], rows: &mut [Item], family: u8) {
    if before.len() == rows.len() && before.iter().zip(rows.iter()).all(|(u, r)| *u == r.uid) {
        return;
    }
    let now: HashMap<Uid, usize> = rows.iter().enumerate().map(|(i, r)| (r.uid, i)).collect();
    let was: BTreeSet<Uid> = before.iter().copied().collect();
    for r in rows.iter_mut().filter(|r| was.contains(&r.uid)) {
        let Some(target) = get_field(&r.item, "jumpTo", family) else { continue };
        if target.fract() != 0.0 || target < 1.0 || target > before.len() as f64 {
            continue;
        }
        let old = target as usize - 1;
        let at = before.iter().skip(old).chain(before.iter().take(old).rev()).find_map(|u| now.get(u));
        if let Some(i) = at {
            set_field(&mut r.item, "jumpTo", (i + 1) as f64, family);
        }
    }
}

const LEG_LOCKS: [LockAttr; 3] = [LockAttr::Dist, LockAttr::Bearing, LockAttr::Aoc];

/// The leg to this row starts or ends at a waypoint made from settings (a survey's, a tangent
/// entry's), so nothing on it can be locked.
pub fn leg_touches_survey(rows: &[Item], i: usize) -> bool {
    let Some(r) = rows.get(i) else { return false };
    is_made(r) || rows.iter().take(i).rfind(|r| has_position(&r.item)).is_some_and(is_made)
}

fn numbers(rows: &[usize]) -> String {
    let list: Vec<String> = rows.iter().map(|r| (r + 1).to_string()).collect();
    format!("{} {}", if rows.len() == 1 { "row" } else { "rows" }, list.join(", "))
}

const TERRAIN_ANGLE: &str = "A leg with a Terrain end follows the ground, so its climb angle can't be set or locked";
const REFUSED: &str = "That conflicts with the locked values: unlock one of them first.";

/// Take off the locks that can't hold after an edit; said why.
fn drop_locks(home: Option<&MissionItem>, rows: &mut [Item], said: &mut Vec<(bool, String)>) {
    let mut survey = Vec::new();
    for i in 0..rows.len() {
        let touches = leg_touches_survey(rows, i);
        let Some(r) = rows.get_mut(i).filter(|r| touches && !r.locks.is_empty() && has_position(&r.item)) else {
            continue;
        };
        let (whole, had) = (is_made(r), r.locks.len());
        r.locks.retain(|l| !whole && !LEG_LOCKS.contains(l));
        if r.locks.len() < had {
            survey.push(i);
        }
    }
    if !survey.is_empty() {
        let text = "A survey's waypoints are made from its settings, so the legs into and out of it can't be locked";
        said.push((false, format!("{text}: unlocked {}.", numbers(&survey))));
    }
    let mut before = home_set(home).map(|_| ABSOLUTE);
    let mut angles = Vec::new();
    for (i, r) in rows.iter_mut().enumerate().filter(|(_, r)| has_position(&r.item)) {
        let was = before.replace(r.item.frame);
        let terrain = was.is_some_and(|f| f == TERRAIN || r.item.frame == TERRAIN);
        if terrain && r.locks.contains(&LockAttr::Aoc) {
            r.locks.retain(|l| *l != LockAttr::Aoc);
            angles.push(i);
        }
    }
    if !angles.is_empty() {
        said.push((false, format!("{TERRAIN_ANGLE}: unlocked the climb angle on {}.", numbers(&angles))));
    }
}

/// The mission as the solver takes it: home, then every row with a position.
struct Solvable {
    points: Vec<SolvePoint>,
    keys: Vec<Option<Uid>>,
    home_alt: Option<f64>,
}

fn solvable(s: &State, path: LegPath) -> Solvable {
    let home = home_set(s.home.as_ref().map(|h| &h.item));
    let point = |it: &MissionItem, frame, locks: &[LockAttr], fixed, line| SolvePoint {
        lat: it.x,
        lon: it.y,
        alt: it.z,
        frame,
        locks: locks.to_vec(),
        fixed,
        line,
        path,
    };
    let mut out = Solvable {
        points: Vec::new(),
        keys: Vec::new(),
        home_alt: home.map(|h| h.z),
    };
    if let (Some(h), Some(row)) = (home, &s.home) {
        out.points.push(point(h, ABSOLUTE, &row.locks, true, None));
        out.keys.push(None);
    }
    for (i, r) in s.rows.iter().enumerate().filter(|(_, r)| has_position(&r.item)) {
        // Made from settings: never moved.
        let line = r.runway.and_then(|_| runways::line_of(s, i));
        out.points.push(point(&r.item, r.item.frame, &r.locks, is_made(r), line));
        out.keys.push(Some(r.uid));
    }
    out
}

/// The rows a solve moved go where it put them.
fn move_rows(rows: &mut [Item], v: &Solvable, done: &constraints::Solved) {
    let to: HashMap<Uid, (f64, f64, f64)> = done.moved.iter().filter_map(|i| Some(((*v.keys.get(*i)?)?, *done.points.get(*i)?))).collect();
    for r in rows.iter_mut() {
        if let Some(p) = to.get(&r.uid) {
            (r.item.x, r.item.y, r.item.z) = (p.0, wrap_lon(p.1), p.2);
        }
    }
}

#[derive(Debug, PartialEq, Clone, Copy)]
enum Solve {
    Done,
    Refused,
    /// The row has no place on the path.
    OffPath,
}

/// The selected rows, one after another, that can be flown in another order.
struct RouteRun {
    rows: std::ops::Range<usize>,
    stops: Vec<std::ops::Range<usize>>,
    start: Option<LatLon>,
    end: Option<LatLon>,
}

impl Plan {
    /// The user's mission: with the list shown that was when MCS closed.
    pub fn as_left() -> Self {
        Self {
            active: TAB.get(),
            ..Self::default()
        }
    }

    pub fn doc(&self, k: MissionKind) -> &Doc {
        match k {
            MissionKind::Mission => &self.mission,
            MissionKind::Fence => &self.fence,
            MissionKind::Rally => &self.rally,
        }
    }

    fn doc_mut(&mut self, k: MissionKind) -> &mut Doc {
        match k {
            MissionKind::Mission => &mut self.mission,
            MissionKind::Fence => &mut self.fence,
            MissionKind::Rally => &mut self.rally,
        }
    }

    /// The list the Mission panel shows, which its buttons work on.
    pub fn active(&self) -> MissionKind {
        self.active
    }

    pub fn show_list(&mut self, k: MissionKind) {
        if k != self.active {
            self.active = k;
            TAB.set(&k);
        }
    }

    /// The mission's rows.
    pub fn rows(&self) -> &[Item] {
        &self.mission.state.rows
    }

    pub fn surveys(&self) -> &[Survey] {
        &self.mission.state.surveys
    }

    pub fn runways(&self) -> &[Runway] {
        &self.mission.state.runways
    }

    pub fn home(&self) -> Option<&MissionItem> {
        self.mission.state.home.as_ref().map(|r| &r.item)
    }

    pub fn home_locks(&self) -> &[LockAttr] {
        self.mission.state.home.as_ref().map_or(&[], |h| &h.locks)
    }

    /// All of it, as a .mission file holds it.
    pub fn file(&self) -> PlanFile {
        let rows = |d: &Doc| d.state.rows.iter().map(Item::row).collect();
        PlanFile {
            name: self.name.clone(),
            notes: self.notes.clone(),
            home: self.mission.state.home.clone(),
            mission: rows(&self.mission),
            fence: rows(&self.fence),
            rally: rows(&self.rally),
            surveys: self.surveys().to_vec(),
            runways: self.runways().to_vec(),
            overlays: self.overlays.clone(),
            gcs: self.gcs.clone(),
        }
    }

    pub fn is_empty(&self) -> bool {
        KINDS.iter().all(|k| self.doc(*k).rows().is_empty()) && self.elements() == [Element::Home]
    }

    /// 0, which no row has, when there is no such row.
    pub fn uid(&self, row: usize) -> Uid {
        self.rows().get(row).map_or(0, |r| r.uid)
    }

    pub fn row_of(&self, uid: Uid) -> Option<usize> {
        self.mission.row_of(uid)
    }

    /// The mission's selected rows.
    pub fn selected(&self) -> &BTreeSet<Uid> {
        &self.mission.selected
    }

    /// Whether something in it isn't in its file.
    pub fn is_unsaved(&self) -> bool {
        self.unsaved
    }

    /// Why the user may not mean `path` with Save, until it was saved there once.
    pub fn save_asks(&self) -> Option<SaveAsks> {
        self.save_asks.filter(|_| self.path.is_some())
    }

    pub fn edits(&self) -> u64 {
        self.edits
    }

    fn changed_file(&mut self) {
        self.edits += 1;
        self.unsaved = true;
    }

    /// Saved there as it was at `edits`.
    pub fn saved(&mut self, edits: u64, path: PathBuf) {
        self.keep_marks();
        self.path = Some(path);
        self.partial = false;
        self.save_asks = None;
        if self.edits == edits {
            self.unsaved = false;
            KINDS.into_iter().for_each(|k| self.doc_mut(k).dirty = false);
        }
        self.revision += 1;
    }

    /// What each list is at.
    pub fn revisions(&self) -> [u64; 3] {
        KINDS.map(|k| self.doc(k).revision)
    }

    /// Written to the vehicle or a file of its own, unless changed since `revision`.
    pub fn mark_saved(&mut self, k: MissionKind, revision: u64) {
        self.keep_marks();
        let d = self.doc_mut(k);
        d.dirty &= d.revision != revision;
        self.revision += 1;
    }

    /// One list as the vehicle gets it.
    pub fn to_mission(&self, k: MissionKind) -> Mission {
        Mission {
            home: self.home().cloned(),
            items: self.doc(k).state.rows.iter().map(|r| r.item.clone()).collect(),
        }
    }

    pub fn warn(&mut self, text: impl Into<String>) {
        self.said.push((true, text.into()));
    }

    // ------------------------------------------------------------ edits

    /// Every edit goes through here. `live`: a drag's or field's key, whose changes in a row are
    /// one undo step. Whether something changed.
    fn edit(&mut self, k: MissionKind, live: Option<u64>, f: impl FnOnce(&mut State)) -> bool {
        let d = self.doc_mut(k);
        let before = d.state.clone();
        f(&mut d.state);
        if d.state == before {
            return false;
        }
        let uids: Vec<Uid> = before.rows.iter().map(|r| r.uid).collect();
        match k {
            MissionKind::Mission => self.settle_mission(&before, &uids),
            MissionKind::Fence => {
                let rows = std::mem::take(&mut self.fence.state.rows);
                self.fence.state.rows = normalize_fence(rows, &mut self.next_poly);
            }
            MissionKind::Rally => {}
        }
        let d = self.doc_mut(k);
        // A survey without a path yet isn't in the mission: nothing to save there.
        let quiet = !d.dirty && d.state.rows == before.rows && d.state.home == before.home;
        d.changed();
        d.dirty &= !quiet;
        self.record(live, Step::list(k, before));
        self.settle();
        true
    }

    /// Change how something of the mission looks, one undo step: no row is made again.
    fn edit_look(&mut self, f: impl FnOnce(&mut State)) {
        let before = self.mission.state.clone();
        f(&mut self.mission.state);
        if self.mission.state != before {
            let dirty = self.mission.dirty;
            self.mission.changed();
            // Nothing new to write to the vehicle.
            self.mission.dirty = dirty;
            self.record(None, Step::list(MissionKind::Mission, before));
            self.settle();
        }
    }

    /// Surveys' rows as their surveys make them, jumps to the rows they went to, only locks that hold.
    fn settle_mission(&mut self, before: &State, uids: &[Uid]) {
        let (family, leg_path) = (self.family, self.leg_path());
        let mut next = self.next_uid;
        let mut new_uid = || {
            next += 1;
            next - 1
        };
        let read = self.loiter_rad;
        let param = |n: &str| read.filter(|_| n == WP_LOITER_RAD).or_else(|| assumed_param(n));
        self.made_for = Some((family, param(WP_LOITER_RAD)));
        let mut mk = RowMaker {
            family,
            waypoint: &|lat, lon| new_waypoint(lat, lon, family),
            new_uid: &mut new_uid,
            loiter_radius: self.loiter_radius(),
        };
        let s = &mut self.mission.state;
        keep_jump_targets(uids, &mut s.rows, family);
        let mut added = Vec::new();
        if !s.surveys.is_empty() || s.rows.iter().any(|r| is_made(r) || r.tangent_entry) {
            let order = |rows: &[Item]| rows.iter().map(|r| r.uid).collect::<Vec<_>>();
            let home = s.home.as_ref().map(|h| h.item.clone());
            let was = order(&s.rows);
            let (rows, surveys) = (std::mem::take(&mut s.rows), std::mem::take(&mut s.surveys));
            let made = survey_rows::surveys_in_mission(&before.rows, home.as_ref(), rows, surveys, self.mission.anchor, &mut mk);
            (s.rows, s.surveys, added) = (made.items, made.surveys, made.added);
            keep_jump_targets(&was, &mut s.rows, family);
            let was = order(&s.rows);
            let rows = survey_rows::normalize_survey_rows(home.as_ref(), std::mem::take(&mut s.rows), &s.surveys, &mut mk);
            s.rows = normalize_entries(home.as_ref(), rows, family, &param, mk.new_uid);
            keep_jump_targets(&was, &mut s.rows, family);
            survey_rows::survey_jumps(&mut s.rows, family);
        }
        runways::drop_ties(&mut s.rows);
        drop_locks(s.home.as_ref().map(|h| &h.item), &mut s.rows, &mut self.said);
        if !runways::settle_landings(s, before, leg_path) {
            self.said.push((true, REFUSED.into()));
        }
        runways::settle_glide(s, leg_path);
        self.next_uid = next;
        if let Some(first) = added.first() {
            self.mission.anchor = Some(*first);
            self.mission.selected = added.into_iter().collect();
        }
    }

    /// The radius (m) a plane loiters at by its own WP_LOITER_RAD: ArduPlane's default until the
    /// connected one's is read.
    pub fn loiter_radius(&self) -> f64 {
        let param = |n: &str| self.loiter_rad.or_else(|| assumed_param(n));
        param_radius(18, "radius", catalog::PLANE, 0.0, &param).map_or(60.0, f64::abs)
    }

    fn makes_rows(&self) -> bool {
        let s = &self.mission.state;
        !s.surveys.is_empty() || s.rows.iter().any(|r| r.tangent_entry)
    }

    /// The rows made from settings (surveys, tangent entries) made again; the mission as it was.
    fn make_again(&mut self) -> State {
        let before = self.mission.state.clone();
        let uids: Vec<Uid> = before.rows.iter().map(|r| r.uid).collect();
        self.settle_mission(&before, &uids);
        before
    }

    /// The connected vehicle's type (None: no vehicle, or not known), and its WP_LOITER_RAD once
    /// read. When either changes, the rows made with them are made again, or the old one's places
    /// would be written to the vehicle. Not an edit (no undo step), but the mission is no longer the
    /// one saved or written. A lost link changes nothing. Call every frame, after `family` is set.
    pub fn follow_vehicle(&mut self, known: Option<u8>, loiter_rad: Option<f64>) {
        self.loiter_rad = loiter_rad.filter(|r| r.is_finite());
        let made = self.made_for;
        let family = known.or(made.map(|m| m.0)).unwrap_or(self.family);
        let plane = family == catalog::PLANE;
        if if plane {
            self.loiter_rad.is_none() && made.is_none_or(|m| m.0 == catalog::PLANE)
        } else {
            known.is_none()
        } {
            return;
        }
        let radius = self.loiter_rad.or_else(|| assumed_param(WP_LOITER_RAD));
        if made.is_some_and(|m| m.0 == family && (!plane || m.1 == radius)) {
            return;
        }
        self.made_for = Some((family, radius));
        if self.makes_rows() && self.make_again().rows != self.mission.state.rows {
            self.mission.changed();
            self.changed_file();
            self.revision += 1;
        }
    }

    /// Plan for another vehicle type, without a vehicle connected: the surveys and tangent entries
    /// are made again for it (a plane's can be loiters, others' are waypoints), as one undo step.
    pub fn set_manual_family(&mut self, family: u8) {
        let was = FAMILY.get();
        if family == was {
            return;
        }
        FAMILY.set(&family);
        self.family = family;
        self.revision += 1;
        if self.makes_rows() {
            let before = self.make_again();
            self.mission.changed();
            self.changed_file();
            self.history.push(Step {
                what: "Change the vehicle type".into(),
                family: Some(was),
                ..Step::list(MissionKind::Mission, before)
            });
        }
    }

    /// The drag or typing is over: the next change is a new undo step.
    pub fn end_live(&mut self) {
        self.drop_survey();
        self.history.live = None;
        self.history.before = None;
    }

    // ------------------------------------------------------------ whole plans

    fn new_uid(&mut self) -> Uid {
        self.next_uid += 1;
        self.next_uid - 1
    }

    fn plain_rows(&mut self, k: MissionKind, items: Vec<MissionItem>) -> Vec<Item> {
        let rows = items.into_iter().map(PlanRow::plain).collect();
        self.items_of(k, rows)
    }

    fn items_of(&mut self, k: MissionKind, rows: Vec<PlanRow>) -> Vec<Item> {
        let mut out: Vec<Item> = rows
            .into_iter()
            .map(|r| Item {
                locks: r.locks,
                survey: r.survey,
                runway: r.runway,
                tangent_entry: r.tangent_entry,
                entry_point: r.entry_point,
                ..Item::plain(self.new_uid(), r.item)
            })
            .collect();
        if k == MissionKind::Fence {
            assign_polygons(&mut out, &mut self.next_poly);
            out = normalize_fence(out, &mut self.next_poly);
        }
        out
    }

    /// Put a list's new contents in place, as saved. What it was.
    fn put(&mut self, k: MissionKind, state: State) -> State {
        if k == MissionKind::Mission {
            self.made_for = None;
        }
        let d = self.doc_mut(k);
        let was = std::mem::replace(&mut d.state, state);
        d.selected.clear();
        d.changed();
        d.dirty = false;
        was
    }

    /// Open a mission in place of this one, in one undo step.
    pub fn open(&mut self, file: PlanFile, path: Option<PathBuf>) {
        let name = path.as_deref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned());
        let was = self.put_file(file, path);
        self.history.push(Step {
            what: format!("Open {}", name.as_deref().unwrap_or("mission")),
            ..was
        });
        self.fit = Some(Vec::new());
    }

    pub fn start_new(&mut self) {
        let was = self.put_file(PlanFile::default(), None);
        self.history.push(Step {
            what: "New mission".into(),
            ..was
        });
    }

    /// The mission kept from the last run.
    pub fn restore(&mut self, file: PlanFile, path: Option<PathBuf>, unsaved: bool) {
        self.put_file(file, path);
        self.unsaved = unsaved;
        self.save_asks = Some(SaveAsks::Restored);
        self.history = History::default();
    }

    /// All of it is replaced. What it was.
    fn put_file(&mut self, file: PlanFile, path: Option<PathBuf>) -> Step {
        let mut state = State {
            home: file.home,
            rows: self.items_of(MissionKind::Mission, file.mission),
            surveys: file.surveys,
            runways: file.runways,
        };
        // A row held on a runway the mission doesn't have is held on none.
        for r in &mut state.rows {
            r.runway = r.runway.filter(|id| state.runways.iter().any(|x| x.id == *id));
        }
        let legs = self.leg_path_from(state.home.as_ref().map(|h| &h.item));
        runways::settle_glide(&mut state, legs);
        let other = |rows| State { rows, ..State::default() };
        let fence = other(self.items_of(MissionKind::Fence, file.fence));
        let rally = other(self.items_of(MissionKind::Rally, file.rally));
        let was = Step {
            lists: [
                Some(self.put(MissionKind::Mission, state)),
                Some(self.put(MissionKind::Fence, fence)),
                Some(self.put(MissionKind::Rally, rally)),
            ],
            overlays: Some(std::mem::replace(&mut self.overlays, file.overlays)),
            gcs: Some(std::mem::replace(&mut self.gcs, file.gcs)),
            origin: Some(Origin {
                name: std::mem::replace(&mut self.name, file.name),
                notes: std::mem::replace(&mut self.notes, file.notes),
                path: std::mem::replace(&mut self.path, path),
                partial: std::mem::take(&mut self.partial),
                save_asks: self.save_asks.take(),
                unsaved: std::mem::take(&mut self.unsaved),
            }),
            ..Step::default()
        };
        self.edits += 1;
        self.overlays_changed += 1;
        self.forget_hand();
        self.element = self.surveys().first().map(|v| Element::Survey(v.id));
        self.settle();
        was
    }

    /// A list from the vehicle in place of this one; the rest stays. Surveys go with the mission
    /// they were part of; runways stay.
    pub fn replace(&mut self, k: MissionKind, m: Mission) {
        let (had, surveys) = (self.to_mission(k), self.surveys().len());
        let home = match k {
            MissionKind::Mission => m.home.map(PlanRow::plain).or(self.mission.state.home.clone()),
            _ => None,
        };
        let runways = if k == MissionKind::Mission { self.runways().to_vec() } else { Vec::new() };
        let state = State {
            home,
            runways,
            rows: self.plain_rows(k, m.items),
            ..State::default()
        };
        let was = self.put(k, state);
        let what = match k {
            MissionKind::Mission => "Read the commands",
            MissionKind::Fence => "Read the fence",
            MissionKind::Rally => "Read the rally points",
        };
        self.history.push(Step {
            what: what.into(),
            ..Step::list(k, was)
        });
        // Without a file, the vehicle has it: nothing would be lost.
        if self.path.is_some() && (self.to_mission(k) != had || self.surveys().len() != surveys) {
            self.changed_file();
            self.save_asks = Some(SaveAsks::Replaced);
        }
        self.settle();
    }

    pub fn replace_mission(&mut self, m: Mission) {
        self.replace(MissionKind::Mission, m);
    }

    /// The vehicle's home in a plan without one: not an edit, but surveys flown from it follow.
    pub fn adopt_home(&mut self, lat: f64, lon: f64, alt: f64) {
        if home_set(self.home()).is_some() || (lat == 0.0 && lon == 0.0) {
            return;
        }
        let (before, uids) = (self.mission.state.clone(), self.rows().iter().map(|r| r.uid).collect::<Vec<_>>());
        self.mission.state.home = Some(PlanRow::plain(MissionItem::home(lat, wrap_lon(lon), alt)));
        self.settle_mission(&before, &uids);
        let dirty = self.mission.dirty;
        self.mission.changed();
        self.mission.dirty = dirty;
        self.revision += 1;
    }

    /// The home a vehicle's own list is shown with (never the user's plan). None: it has none.
    pub fn show_home(&mut self, home: Option<(f64, f64, f64)>) {
        let home = home.map(|(lat, lon, alt)| MissionItem::home(lat, wrap_lon(lon), alt));
        if self.home() != home.as_ref() {
            self.mission.state.home = home.map(PlanRow::plain);
            self.mission.changed();
            self.revision += 1;
        }
    }

    // ------------------------------------------------------------ selection

    /// Select these of one list; a survey's rows go together.
    fn choose(&mut self, k: MissionKind, uids: BTreeSet<Uid>, anchor: Option<Uid>) {
        let uids = match k {
            MissionKind::Mission => whole(self.rows(), &uids),
            _ => uids,
        };
        self.only_leg = None;
        let d = self.doc_mut(k);
        (d.selected, d.anchor) = (uids, anchor);
    }

    fn clear_others(&mut self, k: MissionKind) {
        for other in KINDS.into_iter().filter(|o| *o != k) {
            self.unselect(other);
        }
    }

    pub fn unselect(&mut self, k: MissionKind) {
        self.choose(k, BTreeSet::new(), None);
    }

    pub fn unselect_all(&mut self) {
        KINDS.into_iter().for_each(|k| self.unselect(k));
    }

    pub fn select_only(&mut self, k: MissionKind, uid: Uid) {
        self.clear_others(k);
        self.choose(k, BTreeSet::from([uid]), Some(uid));
    }

    /// The mission's current item, on the map of a vehicle.
    pub fn show_current(&mut self, uid: Option<Uid>) {
        self.mission.selected = uid.into_iter().collect();
    }

    /// A click on a row or marker: Ctrl adds or takes off, Shift selects from the last one clicked.
    pub fn click(&mut self, k: MissionKind, uid: Uid, ctrl: bool, shift: bool) {
        let d = self.doc(k);
        let range = d.anchor.and_then(|a| d.row_of(a)).zip(d.row_of(uid)).filter(|_| shift);
        if let Some((a, b)) = range {
            let anchor = d.anchor;
            let mut all: BTreeSet<Uid> = d.rows().iter().take(a.max(b) + 1).skip(a.min(b)).map(|r| r.uid).collect();
            if ctrl {
                all.extend(&d.selected);
            } else {
                self.clear_others(k);
            }
            self.choose(k, all, anchor);
        } else if ctrl {
            let mut all = d.selected.clone();
            if !all.contains(&uid) {
                all.insert(uid);
                return self.choose(k, all, Some(uid));
            }
            let gone = match k {
                MissionKind::Mission => whole(self.rows(), &BTreeSet::from([uid])),
                _ => BTreeSet::from([uid]),
            };
            all.retain(|u| !gone.contains(u));
            let anchor = self.doc(k).anchor.filter(|a| all.contains(a)).or(all.last().copied());
            self.choose(k, all, anchor);
        } else {
            self.select_only(k, uid);
        }
    }

    /// Select these; `add`: to what is selected, in every list.
    pub fn select_many(&mut self, k: MissionKind, uids: impl IntoIterator<Item = Uid>, add: bool) {
        if !add {
            self.clear_others(k);
        }
        let d = self.doc(k);
        let mut all: BTreeSet<Uid> = uids.into_iter().collect();
        if add {
            all.extend(&d.selected);
        }
        let last = d.rows().iter().rev().map(|r| r.uid).find(|u| all.contains(u));
        let anchor = d.anchor.filter(|a| all.contains(a)).or(last);
        self.choose(k, all, anchor);
    }

    pub fn select_all(&mut self, k: MissionKind) {
        let all: Vec<Uid> = self.doc(k).rows().iter().map(|r| r.uid).collect();
        self.select_many(k, all, false);
    }

    /// How many of each list, as the user counts them (fence corners one by one).
    pub fn selected_counts(&self) -> [usize; 3] {
        KINDS.map(|k| self.doc(k).selected.len())
    }

    // ------------------------------------------------------------ rows

    /// Change one row's item.
    pub fn update(&mut self, k: MissionKind, uid: Uid, live: Option<u64>, f: impl FnOnce(&mut MissionItem)) {
        self.edit(k, live, |s| {
            if let Some(r) = s.rows.iter_mut().find(|r| r.uid == uid) {
                f(&mut r.item);
                r.item = normal(r.item.clone());
            }
        });
    }

    /// Fly these loiters into on a tangent, or not: their entry waypoints are made, or taken away,
    /// with it. Rows that can't take one are left.
    pub fn set_tangent_entry(&mut self, uids: &BTreeSet<Uid>, on: bool) {
        let family = self.family;
        self.edit(MissionKind::Mission, None, |s| {
            for r in s.rows.iter_mut().filter(|r| uids.contains(&r.uid)) {
                r.tangent_entry = on && (r.tangent_entry || takes_tangent_entry(r.item.command, family));
            }
        });
        // The entries just made are selected with their loiters, as one row.
        self.mission.selected = with_entries(&self.mission.state.rows, &self.mission.selected);
    }

    pub fn set_command(&mut self, k: MissionKind, uid: Uid, command: u16, live: Option<u64>) {
        if k == MissionKind::Fence {
            return self.set_fence_type(uid, command, live);
        }
        let family = self.family;
        self.update(k, uid, live, |it| {
            if it.command != command {
                change_command(it, command);
                *it = with_defaults(it.clone(), family);
            }
        });
    }

    /// The type of a fence row. A corner's whole polygon changes with it; a corner turned into
    /// anything else leaves its polygon.
    pub fn set_fence_type(&mut self, uid: Uid, command: u16, live: Option<u64>) {
        let Some(row) = self.fence.rows().iter().find(|r| r.uid == uid).cloned() else {
            return;
        };
        self.edit(MissionKind::Fence, live, |s| {
            for r in &mut s.rows {
                if is_vertex(row.item.command) && is_vertex(command) {
                    if r.poly == row.poly {
                        r.item.command = command;
                    }
                } else if r.uid == uid {
                    let radius = r.item.param1;
                    let circles = is_circle(r.item.command) && is_circle(command);
                    change_command(&mut r.item, command);
                    if circles {
                        r.item.param1 = radius;
                    }
                    r.poly = None;
                }
            }
        });
    }

    /// The altitude numbers stay: only what they are measured from changes.
    pub fn set_all_frames(&mut self, k: MissionKind, frame: u8) {
        self.edit(k, None, |s| {
            s.rows.iter_mut().filter(|r| has_altitude(&r.item)).for_each(|r| r.item.frame = frame);
            for v in &mut s.surveys {
                if s.rows.iter().any(|r| r.survey == Some(v.id)) {
                    v.settings.frame = frame;
                }
            }
        });
    }

    /// The row a new one goes at: `at`, or after the survey it falls inside.
    fn outside_surveys(&self, mut at: usize) -> usize {
        let survey = |i: usize| self.rows().get(i).and_then(|r| r.survey);
        while at > 0 && survey(at).is_some() && survey(at) == survey(at - 1) {
            at += 1;
        }
        at
    }

    /// Put a new row at `at`, and select it.
    pub fn insert(&mut self, k: MissionKind, at: usize, item: MissionItem, live: Option<u64>) -> Uid {
        let mut at = at.min(self.doc(k).rows().len());
        if k == MissionKind::Mission {
            at = self.outside_surveys(at);
        }
        let row = Item::plain(self.new_uid(), item);
        let uid = row.uid;
        self.edit(k, live, |s| s.rows.insert(at, row));
        self.select_only(k, uid);
        uid
    }

    /// Several new rows from `at` on, in one step, and select them. Where they went.
    pub fn insert_all(&mut self, k: MissionKind, at: usize, items: Vec<MissionItem>) -> std::ops::Range<usize> {
        let mut at = at.min(self.doc(k).rows().len());
        if k == MissionKind::Mission {
            at = self.outside_surveys(at);
        }
        let rows: Vec<Item> = items.into_iter().map(|it| Item::plain(self.new_uid(), it)).collect();
        let uids: Vec<Uid> = rows.iter().map(|r| r.uid).collect();
        self.edit(k, None, |s| drop(s.rows.splice(at..at, rows)));
        let first = uids.first().and_then(|u| self.doc(k).row_of(*u)).unwrap_or(at);
        let n = uids.len();
        self.select_many(k, uids, false);
        first..first + n
    }

    /// `at_end`, else after the last one clicked.
    pub fn add(&mut self, k: MissionKind, item: MissionItem, at_end: bool) -> Uid {
        let d = self.doc(k);
        let after = d.anchor.and_then(|u| d.row_of(u)).filter(|_| !at_end);
        let at = after.map_or(d.rows().len(), |r| r + 1);
        self.insert(k, at, item, None)
    }

    pub fn add_waypoint(&mut self, lat: f64, lon: f64, at_end: bool) -> Uid {
        self.add(MissionKind::Mission, new_waypoint(lat, lon, self.family), at_end)
    }

    pub fn add_rally(&mut self, lat: f64, lon: f64) -> Uid {
        let it = blank(cmd::RALLY, DEFAULT_FRAME.get(), lat, lon, DEFAULT_ALT.get());
        self.add(MissionKind::Rally, it, true)
    }

    /// A waypoint in the leg to row `at`, between the altitudes of its ends.
    pub fn split_leg(&mut self, at: usize, lat: f64, lon: f64, live: Option<u64>) -> Uid {
        let mut wp = new_waypoint(lat, lon, self.family);
        if let Some(next) = self.rows().get(at) {
            let before = self.rows().iter().take(at).rfind(|r| has_position(&r.item));
            wp.frame = next.item.frame;
            wp.z = before
                .filter(|b| b.item.frame == wp.frame)
                .map_or(next.item.z, |b| (b.item.z + next.item.z) / 2.0);
        }
        self.insert(MissionKind::Mission, at, wp, live)
    }

    /// Several rows at the end, in one step.
    pub fn append(&mut self, k: MissionKind, rows: Vec<Item>) {
        self.edit(k, None, |s| s.rows.extend(rows));
        self.unselect(k);
    }

    pub fn delete(&mut self, k: MissionKind, uids: &BTreeSet<Uid>) {
        let gone = match k {
            MissionKind::Mission => whole(self.rows(), uids),
            _ => uids.clone(),
        };
        self.edit(k, None, |s| s.rows.retain(|r| !gone.contains(&r.uid)));
    }

    /// The selected rows of every list, in one undo step.
    pub fn delete_selected(&mut self) {
        self.as_one(|p| {
            for k in KINDS {
                let uids = p.doc(k).selected.clone();
                if !uids.is_empty() {
                    p.delete(k, &uids);
                }
            }
        });
    }

    pub fn clear(&mut self, k: MissionKind) {
        if self.edit(k, None, |s| s.rows.clear()) {
            self.save_asks = Some(SaveAsks::Replaced);
        }
    }

    /// Put these rows, together and in their order, before the one that is at `to` now.
    pub fn move_rows(&mut self, k: MissionKind, uids: &BTreeSet<Uid>, to: usize) {
        let moving = match k {
            MissionKind::Mission => whole(self.rows(), uids),
            _ => uids.clone(),
        };
        self.edit(k, None, |s| {
            let (mut head, mut group, mut tail) = (Vec::new(), Vec::new(), Vec::new());
            for (i, r) in std::mem::take(&mut s.rows).into_iter().enumerate() {
                match (moving.contains(&r.uid), i < to) {
                    (true, _) => group.push(r),
                    (_, true) => head.push(r),
                    _ => tail.push(r),
                }
            }
            s.rows = head.into_iter().chain(group).chain(tail).collect();
        });
    }

    /// Change the order of the rows as the table shows them (a survey is one).
    fn reorder(&mut self, k: MissionKind, f: impl FnOnce(&mut Vec<Vec<Item>>)) -> bool {
        self.edit(k, None, |s| {
            let lengths: Vec<usize> = list_rows(&s.rows).iter().map(|r| r.len()).collect();
            let mut all = std::mem::take(&mut s.rows).into_iter();
            let mut rows: Vec<Vec<Item>> = lengths.into_iter().map(|n| all.by_ref().take(n).collect()).collect();
            f(&mut rows);
            s.rows = rows.into_iter().flatten().collect();
        })
    }

    /// One place up or down.
    pub fn move_row(&mut self, k: MissionKind, uid: Uid, down: bool) {
        self.reorder(k, |rows| {
            let Some(i) = rows.iter().position(|r| r.iter().any(|x| x.uid == uid)) else {
                return;
            };
            let j = if down { i + 1 } else { i.wrapping_sub(1) };
            if j < rows.len() {
                rows.swap(i, j);
            }
        });
    }

    /// The selected rows as the table counts them.
    pub fn picked(&self, k: MissionKind) -> Vec<usize> {
        let d = self.doc(k);
        let rows = list_rows(d.rows()).into_iter().enumerate();
        let first = |start: usize| d.rows().get(start).is_some_and(|r| d.selected.contains(&r.uid));
        rows.filter(|(_, r)| first(r.start)).map(|(i, _)| i).collect()
    }

    /// The selected rows in reverse order, in the places they hold.
    pub fn reverse_selected(&mut self, k: MissionKind) {
        let at = self.picked(k);
        let done = self.reorder(k, |rows| {
            for (a, b) in at.iter().zip(at.iter().rev()).take(at.len() / 2) {
                if (*a).max(*b) < rows.len() {
                    rows.swap(*a, *b);
                }
            }
        });
        if done {
            self.name_step(if at.len() == 2 {
                "Swap 2 rows".into()
            } else {
                format!("Reverse {} rows", at.len())
            });
        }
    }

    /// The selected rows if they are three or more in a row, each a waypoint or a survey, and the
    /// points flown from and to.
    fn route_run(&self) -> Option<RouteRun> {
        let all = list_rows(self.rows());
        let at = self.picked(MissionKind::Mission);
        let (first, last) = (*at.first()?, *at.last()?);
        if at.len() < 3 || last - first != at.len() - 1 {
            return None;
        }
        let stops = all.get(first..=last)?.to_vec();
        let rows = stops.first()?.start..stops.last()?.end;
        let r = self.rows();
        let flown = |s: &std::ops::Range<usize>| r.get(s.start).is_some_and(|r| r.survey.is_some() || has_position(&r.item));
        if !stops.iter().all(flown) {
            return None;
        }
        let before = r.iter().take(rows.start).rfind(|r| has_position(&r.item)).map(Item::at);
        Some(RouteRun {
            start: before.or(home_set(self.home()).map(|h| (h.x, h.y))),
            end: r.iter().skip(rows.end).find(|r| has_position(&r.item)).map(Item::at),
            rows,
            stops,
        })
    }

    pub fn can_shorten(&self) -> bool {
        self.route_run().is_some()
    }

    /// The selected run in its shortest order; a survey is one stop, flown from its best corner.
    pub fn shortest_route(&mut self) {
        let Some(run) = self.route_run() else { return };
        let rows = self.rows();
        let Some(run_rows) = rows.get(run.rows.clone()) else { return };
        let survey = |s: &std::ops::Range<usize>| {
            let id = rows.get(s.start)?.survey?;
            self.surveys().iter().find(|v| v.id == id)
        };
        let ways: Vec<Vec<survey_rows::SurveyWay>> = run.stops.iter().map(|s| survey(s).map(survey_rows::survey_ways).unwrap_or_default()).collect();
        let stops: Option<Vec<Vec<Way>>> = std::iter::zip(&run.stops, &ways)
            .map(|(s, w)| {
                if !w.is_empty() {
                    let way = |w: &survey_rows::SurveyWay| Way {
                        entry: w.entry,
                        exit: w.exit,
                        length: w.length,
                    };
                    return Some(w.iter().map(way).collect());
                }
                let own = rows.get(s.clone())?;
                let mut points = own.iter().filter(|r| has_position(&r.item)).map(Item::at);
                let entry = points.next().or_else(|| own.first().map(Item::at))?;
                Some(vec![Way {
                    entry,
                    exit: points.next_back().unwrap_or(entry),
                    length: 0.0,
                }])
            })
            .collect();
        let Some(stops) = stops else { return };
        let best = shortest_stops(&stops, run.start, run.end);
        // Every row again, or no change: none may be lost.
        let order: Option<Vec<&[Item]>> = best.order.iter().map(|i| rows.get(run.stops.get(*i)?.clone())).collect();
        let Some(order) = order.map(|o| o.concat()).filter(|o| o.len() == run_rows.len()) else {
            return;
        };
        // The start corner chosen, for the surveys that wouldn't pick it themselves.
        let starts: Vec<(u32, SurveyStart)> = std::iter::zip(&run.stops, &ways)
            .enumerate()
            .filter_map(|(k, (s, w))| Some((survey(s)?.id, w.get(*best.way.get(k)?)?.start?)))
            .collect();
        let length = |p: &Self| p.legs().iter().flatten().map(|l| l.dist).sum::<f64>();
        let was = length(self);
        let run_path: Vec<LatLon> = run
            .start
            .into_iter()
            .chain(run_rows.iter().filter(|r| has_position(&r.item)).map(Item::at))
            .chain(run.end)
            .collect();
        let run_was: f64 = run_path.array_windows().map(|[a, b]| self.leg_path().length(*a, *b)).sum();
        // Both ways to settle the surveys' starts, measured as they would be flown.
        let mut found: Option<(f64, bool)> = None;
        let attempt = |p: &mut Self, pin: bool| {
            p.edit(MissionKind::Mission, None, |s| {
                s.rows.splice(run.rows.clone(), order.iter().cloned());
                if pin {
                    for v in &mut s.surveys {
                        if let Some((_, start)) = starts.iter().find(|x| x.0 == v.id) {
                            v.settings.start = *start;
                        }
                    }
                }
            })
        };
        for pin in [false, true] {
            if pin && starts.is_empty() {
                continue;
            }
            let Some(l) = self.tried(|p| attempt(p, pin).then(|| length(p))) else {
                continue;
            };
            if l < was - 0.01 && found.is_none_or(|f| l < f.0 - 0.01) {
                found = Some((l, pin));
            }
        }
        let Some((l, pin)) = found else {
            return self.said.push((false, "Already the shortest order for these rows".into()));
        };
        attempt(self, pin);
        self.name_step("Shortest route");
        let percent = (100.0 * (was - l) / run_was.max(was - l)).round().max(1.0);
        self.said.push((false, format!("Shortest order: the path is {percent}% shorter")));
    }

    // ------------------------------------------------------------ fence

    /// A new polygon's id: its first corner makes it.
    pub fn new_polygon(&mut self) -> u32 {
        self.next_poly += 1;
        self.next_poly
    }

    /// A corner of polygon `poly`, after `after` or at its end; a new polygon goes at the list's end.
    pub fn add_vertex(&mut self, lat: f64, lon: f64, poly: u32, inclusion: bool, after: Option<Uid>, live: Option<u64>) -> Uid {
        let command = if inclusion { cmd::POLY_IN } else { cmd::POLY_OUT };
        let mut v = Item::plain(self.new_uid(), blank(command, ABSOLUTE, lat, lon, 0.0));
        v.poly = Some(poly);
        let uid = v.uid;
        self.edit(MissionKind::Fence, live, |s| {
            let after = after.and_then(|a| s.rows.iter().position(|r| r.uid == a));
            let at = after.or(s.rows.iter().rposition(|r| r.poly == Some(poly)));
            // Same type as the polygon it joins.
            if let Some(first) = s.rows.iter().find(|r| r.poly == Some(poly)) {
                v.item.command = first.item.command;
            }
            s.rows.insert(at.map_or(s.rows.len(), |i| i + 1), v);
        });
        self.select_only(MissionKind::Fence, uid);
        uid
    }

    pub fn new_polygon_rows(&mut self, corners: &[[f64; 2]], inclusion: bool) -> Vec<Item> {
        let poly = Some(self.new_polygon());
        let command = if inclusion { cmd::POLY_IN } else { cmd::POLY_OUT };
        let row = |p: &[f64; 2]| Item {
            poly,
            ..Item::plain(self.new_uid(), blank(command, ABSOLUTE, p[0], p[1], 0.0))
        };
        corners.iter().map(row).collect()
    }

    pub fn add_circle(&mut self, lat: f64, lon: f64, inclusion: bool) -> Uid {
        let command = if inclusion { cmd::CIRCLE_IN } else { cmd::CIRCLE_OUT };
        let mut it = blank(command, ABSOLUTE, lat, lon, 0.0);
        it.param1 = DEFAULT_FENCE_RADIUS.get();
        self.add(MissionKind::Fence, it, true)
    }

    /// There is only one: an existing one is moved.
    pub fn set_return_point(&mut self, lat: f64, lon: f64) {
        match self.fence.rows().iter().find(|r| r.item.command == cmd::RETURN).map(|r| r.uid) {
            Some(uid) => self.update(MissionKind::Fence, uid, None, |it| (it.x, it.y) = (lat, lon)),
            None => {
                self.add(MissionKind::Fence, blank(cmd::RETURN, ABSOLUTE, lat, lon, 0.0), true);
            }
        }
    }

    pub fn polygon_uids(&self, poly: u32) -> BTreeSet<Uid> {
        self.fence.rows().iter().filter(|r| r.poly == Some(poly)).map(|r| r.uid).collect()
    }

    // ------------------------------------------------------------ surveys

    /// Change the surveys; the rows they make follow.
    pub fn edit_surveys(&mut self, live: Option<u64>, f: impl FnOnce(&mut Vec<Survey>)) {
        self.edit(MissionKind::Mission, live, |s| f(&mut s.surveys));
    }

    pub fn edit_survey(&mut self, id: u32, live: Option<u64>, f: impl FnOnce(&mut Survey)) {
        self.edit_surveys(live, |all| {
            if let Some(v) = all.iter_mut().find(|v| v.id == id) {
                f(v);
            }
        });
    }

    pub fn survey_of(&self, id: u32) -> Option<&Survey> {
        self.surveys().iter().find(|v| v.id == id)
    }

    /// A corner of a survey (`survey_handles`) dragged to a point. The mission follows as it moves; past
    /// `LIVE_POINTS` waypoints only a draft of the survey does, which `end_live` puts into the plan.
    pub fn drag_survey(&mut self, id: u32, corner: usize, at: [f64; 2], live: u64) {
        let Some(mut v) = self.shown_survey(id).cloned() else { return };
        if !survey_rows::move_handle(&mut v, corner, at) {
            return;
        }
        let rows = self.rows().iter().filter(|r| r.survey == Some(id)).count();
        let path = survey_rows::path_of(&v, self.home(), self.rows(), self.mission.anchor).points.len();
        if self.draft().is_none() && rows.max(path) <= survey_rows::LIVE_POINTS {
            self.edit_survey(id, Some(live), |s| *s = v);
        } else {
            self.survey_draft = Some((self.mission.revision, v));
            self.drafts += 1;
        }
    }

    /// The survey dragged ahead of its waypoints. The mission changed meanwhile (undone): none.
    pub fn draft(&self) -> Option<&Survey> {
        self.survey_draft.as_ref().filter(|d| d.0 == self.mission.revision).map(|d| &d.1)
    }

    /// Changes with `draft`, which `revision` doesn't.
    pub fn draft_revision(&self) -> Option<u64> {
        self.draft().map(|_| self.drafts)
    }

    /// The survey as it is to be shown: while it is dragged, where it is now.
    pub fn shown_survey(&self, id: u32) -> Option<&Survey> {
        self.draft().filter(|d| d.id == id).or_else(|| self.survey_of(id))
    }

    /// What was dragged goes into the plan, in the drag's undo step.
    fn drop_survey(&mut self) {
        let v = self.draft().cloned();
        self.survey_draft = None;
        if let Some(v) = v {
            let live = self.history.live;
            self.edit_survey(v.id, live, |s| *s = v);
        }
    }

    /// Its waypoints become plain rows, and it is gone.
    pub fn decompose_survey(&mut self, id: u32) {
        self.edit(MissionKind::Mission, None, |s| {
            s.rows.iter_mut().filter(|r| r.survey == Some(id)).for_each(|r| r.survey = None);
            s.surveys.retain(|v| v.id != id);
        });
    }

    pub fn remove_survey(&mut self, id: u32) {
        self.edit(MissionKind::Mission, None, |s| {
            s.rows.retain(|r| r.survey != Some(id));
            s.surveys.retain(|v| v.id != id);
        });
    }

    // ------------------------------------------------------------ home

    /// Home, at `alt` m above sea level (None: as it was, then the ground's).
    pub fn set_home(&mut self, lat: f64, lon: f64, alt: Option<f64>, live: Option<u64>) {
        let lon = wrap_lon(lon);
        let at = |p: &Self| p.home().map(|h| (h.x, h.y));
        let before = at(self);
        self.edit(MissionKind::Mission, live, |s| {
            let was = s.home.take();
            let z = alt.unwrap_or(was.as_ref().map_or(0.0, |h| h.item.z));
            s.home = Some(PlanRow {
                locks: was.map(|h| h.locks).unwrap_or_default(),
                ..PlanRow::plain(MissionItem::home(lat, lon, z))
            });
        });
        self.home_needs_ground |= alt.is_none() && at(self) != before;
    }

    /// The ground's height where home was put: part of the step that put it there. Nothing if it
    /// is elsewhere by now.
    pub fn ground_home(&mut self, at: (f64, f64), alt: f64) {
        let leg_path = self.leg_path();
        if let Some(h) = self.mission.state.home.as_mut().filter(|h| (h.item.x, h.item.y) == at && h.item.z != alt) {
            h.item.z = alt;
            runways::settle_glide(&mut self.mission.state, leg_path);
            self.mission.changed();
            self.changed_file();
            self.revision += 1;
        }
    }

    // ------------------------------------------------------------ locks

    /// Make one edit so that every lock still holds, the rest moving as little as it can.
    fn solve(&mut self, key: Option<Uid>, live: Option<u64>, edit: impl FnOnce(usize) -> SolveEdit) -> Solve {
        let v = solvable(&self.mission.state, self.leg_path());
        let Some(point) = v.keys.iter().position(|k| *k == key) else {
            return Solve::OffPath;
        };
        let done = constraints::solve(&v.points, v.home_alt, &edit(point));
        if !done.ok {
            return Solve::Refused;
        }
        let home = done
            .moved
            .iter()
            .find(|i| v.keys.get(**i) == Some(&None))
            .and_then(|i| done.points.get(*i).copied());
        if let Some(p) = home
            && !self.locked_legs_stay(&v, &done, self.leg_path_from(Some(&MissionItem::home(p.0, p.1, p.2))))
        {
            return Solve::Refused;
        }
        self.edit(MissionKind::Mission, live, |s| {
            // Home's altitude is the ground's: never solved.
            if let (Some(h), Some(p)) = (&mut s.home, home) {
                (h.item.x, h.item.y) = (p.0, wrap_lon(p.1));
            }
            move_rows(&mut s.rows, &v, &done);
        });
        Solve::Done
    }

    /// Whether every leg with a lock still goes the same way round the Earth along `path`, that of a
    /// home moved. Copter's, Rover's and Sub's go the other way when the longitude opposite home
    /// comes between their ends, and are then of another length and bearing.
    fn locked_legs_stay(&self, v: &Solvable, done: &constraints::Solved, path: LegPath) -> bool {
        let was = self.leg_path();
        let locked = |p: &SolvePoint| p.locks.iter().any(|l| matches!(l, LockAttr::Dist | LockAttr::Bearing | LockAttr::Aoc));
        let mut legs = done.points.array_windows().zip(v.points.iter().skip(1));
        legs.all(|([a, b], p)| !locked(p) || (was.turn(a.1, b.1) - path.turn(a.1, b.1)).abs() < 180.0)
    }

    /// A position or altitude typed into a mission row (None: home): set exactly, the others follow
    /// their locks. False, and said why, when those don't allow it.
    pub fn edit_point(&mut self, key: Option<Uid>, lat: Option<f64>, lon: Option<f64>, alt: Option<f64>, live: Option<u64>) -> bool {
        let done = self.solve(key, live, |point| SolveEdit::Set { point, lat, lon, alt });
        let moved = lat.is_some() || lon.is_some();
        match (done, key) {
            (Solve::Refused, _) => {
                let why = self.refused_at(key);
                self.warn(why);
                return false;
            }
            (Solve::OffPath, None) => {
                let (x, y) = self.home().map_or((0.0, 0.0), |h| (h.x, h.y));
                self.set_home(lat.unwrap_or(x), lon.unwrap_or(y), alt, live);
            }
            (Solve::OffPath, Some(uid)) => self.update(MissionKind::Mission, uid, live, |it| {
                (it.x, it.y, it.z) = (lat.unwrap_or(it.x), lon.unwrap_or(it.y), alt.unwrap_or(it.z));
            }),
            (Solve::Done, None) => self.home_needs_ground |= moved,
            (Solve::Done, _) => {}
        }
        true
    }

    /// A value typed for the leg to a row: the waypoint at its far end moves, or what the locks
    /// leave free. False, and said why, when it can't be.
    pub fn edit_leg(&mut self, uid: Uid, attr: LegAttr, value: f64, live: Option<u64>) -> bool {
        let sane = match attr {
            LegAttr::Dist => value > 0.0,
            LegAttr::Aoc => value.abs() < 89.0,
            LegAttr::Bearing => value.is_finite(),
        };
        if !sane {
            return false;
        }
        if attr == LegAttr::Aoc {
            let s = solvable(&self.mission.state, self.leg_path());
            let mut legs = s.points.array_windows().zip(s.keys.iter().skip(1));
            if let Some(([a, b], _)) = legs.find(|(_, k)| **k == Some(uid)) {
                let (a, b) = (a.frame, b.frame);
                if alt_offsets(a, b, s.home_alt).is_none() {
                    self.warn(if a == TERRAIN || b == TERRAIN {
                        format!("{TERRAIN_ANGLE}.")
                    } else {
                        "Can't compare these altitude frames without home: set home first.".into()
                    });
                    return false;
                }
            }
        }
        let value = if attr == LegAttr::Bearing { value.rem_euclid(360.0) } else { value };
        let done = self.solve(Some(uid), live, |point| SolveEdit::Leg { point, attr, value });
        match done {
            Solve::Done => return true,
            Solve::Refused => {
                let why = self.refused_at(Some(uid));
                self.warn(why);
            }
            Solve::OffPath => self.warn("This row has no leg there."),
        }
        false
    }

    /// A marker (None: home) dragged there. Locked legs pull their neighbors along; where the locks
    /// stop it, it stays at the last place it could be.
    pub fn drag_point(&mut self, key: Option<Uid>, lat: f64, lon: f64, live: u64) {
        match self.solve(key, Some(live), |point| SolveEdit::Drag { point, lat, lon }) {
            Solve::Done => self.home_needs_ground |= key.is_none(),
            Solve::Refused => {}
            Solve::OffPath => match key {
                None => self.set_home(lat, lon, None, Some(live)),
                Some(uid) => self.update(MissionKind::Mission, uid, Some(live), |it| (it.x, it.y) = (lat, lon)),
            },
        }
    }

    /// Nothing holds this row where it is, nor the legs at it.
    pub fn can_move(&self, row: usize) -> bool {
        let Some(r) = self.rows().get(row) else { return false };
        let next = self.rows().iter().skip(row + 1).find(|r| has_position(&r.item));
        let locked = |r: &Item, l: &[LockAttr]| r.locks.iter().any(|x| l.contains(x));
        !is_made(r) && !locked(r, &[LockAttr::Pos]) && !locked(r, &LEG_LOCKS) && next.is_none_or(|n| !locked(n, &LEG_LOCKS))
    }

    /// Move the selected mission rows that may move by so many degrees (one step of a drag).
    pub fn shift_selected(&mut self, dlat: f64, dlon: f64, live: u64) {
        let picked = self.mission.selected_rows().into_iter().filter(|i| self.can_move(*i));
        let rows: Vec<&Item> = picked.filter_map(|i| self.rows().get(i)).filter(|r| has_position(&r.item)).collect();
        let uids: BTreeSet<Uid> = rows.iter().map(|r| r.uid).collect();
        let path = self.leg_path();
        let before = if rows.iter().any(|r| r.runway.is_some()) {
            self.rows().to_vec()
        } else {
            Vec::new()
        };
        self.edit(MissionKind::Mission, Some(live), |s| {
            for r in s.rows.iter_mut().filter(|r| uids.contains(&r.uid)) {
                let it = &mut r.item;
                it.x = (it.x + dlat).clamp(-MOST_LAT, MOST_LAT);
                it.y = wrap_lon(it.y + dlon);
            }
            runways::settle_moved(s, &before, &uids, path);
        });
    }

    /// Whether a drag up or down changes this row's altitude: no lock holds it, nor a runway.
    fn can_raise(&self, row: usize) -> bool {
        let Some(r) = self.rows().get(row) else { return false };
        let next = self.rows().iter().skip(row + 1).find(|r| has_position(&r.item));
        let locked = |r: &Item, l: LockAttr| r.locks.contains(&l);
        let held = locked(r, LockAttr::Alt) || locked(r, LockAttr::Aoc) || next.is_some_and(|n| locked(n, LockAttr::Aoc));
        !is_made(r) && r.runway.is_none() && has_altitude(&r.item) && !held
    }

    /// Raise the selected mission rows that may be by so many meters (one step of a drag).
    pub fn raise_selected(&mut self, by: f64, live: u64) {
        let picked = self.mission.selected_rows().into_iter().filter(|i| self.can_raise(*i));
        let uids: BTreeSet<Uid> = picked.map(|i| self.uid(i)).collect();
        self.edit(MissionKind::Mission, Some(live), |s| {
            for r in s.rows.iter_mut().filter(|r| uids.contains(&r.uid)) {
                r.item.z += by;
            }
        });
    }

    /// Whether this can be locked on this row.
    pub fn can_lock(&self, row: usize, attr: LockAttr, legs: &[Option<geo::Leg>]) -> bool {
        let Some(r) = self.rows().get(row) else { return false };
        let def = catalog::command(r.item.command);
        let location = def.is_none_or(|d| d.has_location);
        let leg = legs.get(row).copied().flatten();
        !is_made(r)
            && match attr {
                LockAttr::Pos => location,
                LockAttr::Alt => location && def.is_none_or(|d| d.has_alt),
                LockAttr::Dist | LockAttr::Bearing => leg.is_some() && !leg_touches_survey(self.rows(), row),
                LockAttr::Aoc => leg.is_some_and(|l| l.angle.is_some()) && !leg_touches_survey(self.rows(), row),
            }
    }

    /// Lock or unlock on these rows, in one step. Not a change to be saved.
    pub fn set_lock(&mut self, uids: &BTreeSet<Uid>, attr: LockAttr, on: bool) {
        self.change_locks(uids, false, |l| {
            l.retain(|a| *a != attr);
            if on {
                l.push(attr);
            }
        });
    }

    /// A runway's approach too.
    pub fn clear_locks(&mut self, uids: &BTreeSet<Uid>) {
        self.change_locks(uids, true, Vec::clear);
    }

    fn change_locks(&mut self, uids: &BTreeSet<Uid>, untie: bool, f: impl Fn(&mut Vec<LockAttr>)) {
        let dirty = self.mission.dirty;
        self.edit(MissionKind::Mission, None, |s| {
            for i in 0..s.rows.len() {
                let touches = leg_touches_survey(&s.rows, i);
                let Some(r) = s.rows.get_mut(i).filter(|r| uids.contains(&r.uid) && r.survey.is_none()) else {
                    continue;
                };
                if untie {
                    r.runway = None;
                }
                let locks = &mut r.locks;
                f(locks);
                // Rows selected with others keep only the locks that can hold.
                locks.retain(|l| !touches || !LEG_LOCKS.contains(l));
            }
        });
        self.mission.dirty = dirty;
    }

    // ------------------------------------------------------------ overlays, ground stations

    /// It is selected.
    pub fn add_overlay(&mut self, name: String, file: String, shapes: Vec<mcs_mission::kml::Shape>) -> u32 {
        /// Distinct, readable on satellite imagery.
        const PALETTE: [&str; 7] = ["#00e5ff", "#ff4fd8", "#ffd60a", "#ff9f43", "#7cff6b", "#ffffff", "#a78bfa"];
        let id = elements::free_id(self.overlays.iter().map(|o| o.id));
        self.edit_overlays(None, |all| {
            all.push(MapOverlay {
                id,
                name,
                file,
                color: (*PALETTE.get(all.len() % PALETTE.len()).unwrap_or(&PALETTE[0])).into(),
                visible: true,
                locked: false,
                shapes,
            });
        });
        self.element = Some(Element::Overlay(id));
        id
    }

    /// It is selected.
    pub fn add_station(&mut self, lat: f64, lon: f64) -> u32 {
        /// Apart from the path's colors, the mission's yellow and home's blue.
        const PALETTE: [&str; 6] = ["#a44fd8", "#17b8c9", "#e05fb8", "#8d6e63", "#5c6bc0", "#ffffff"];
        let id = elements::free_id(self.gcs.points.iter().map(|p| p.id));
        self.edit_gcs(None, |g| {
            let (n, height) = (g.points.len(), g.home_height);
            // Home is the first.
            let name = (n + 2..).map(|n| format!("GCS {n}")).find(|n| g.points.iter().all(|p| p.name != *n));
            g.points.push(GcsPoint {
                id,
                name: name.unwrap_or_default(),
                lat,
                lon: wrap_lon(lon),
                height,
                color: (*PALETTE.get(n % PALETTE.len()).unwrap_or(&PALETTE[0])).into(),
                enabled: true,
                hidden: false,
                locked: false,
            });
        });
        self.element = Some(Element::Station(id));
        id
    }

    // ------------------------------------------------------------ geometry

    /// Home, then every row with a position.
    pub fn path(&self) -> Vec<PathPoint> {
        geo::path(self.home(), self.rows())
    }

    /// The leg to each mission row; None for rows without one.
    pub fn legs(&self) -> Vec<Option<geo::Leg>> {
        geo::legs(self.home(), self.rows(), self.leg_path())
    }

    /// How the vehicle planned for flies a leg.
    pub fn leg_path(&self) -> LegPath {
        self.leg_path_from(self.home())
    }

    /// The same with another home.
    fn leg_path_from(&self, home: Option<&MissionItem>) -> LegPath {
        LegPath::of(self.family, self.autopilot, home_set(home).map(|h| (h.x, h.y)))
    }

    /// Everything to show when the map is fitted to the plan.
    pub fn extent(&self) -> Vec<LatLon> {
        let mut out: Vec<LatLon> = self.path().iter().map(|p| p.at()).collect();
        for r in self.fence.rows().iter().filter(|r| has_position(&r.item)) {
            if is_circle(r.item.command) {
                out.extend([0.0, 90.0, 180.0, 270.0].map(|b| geo::destination(r.at(), b, r.item.param1.abs())));
            } else {
                out.push(r.at());
            }
        }
        out.extend(self.rally.rows().iter().filter(|r| has_position(&r.item)).map(Item::at));
        out.extend(self.surveys().iter().filter(|v| !v.hidden).flat_map(|v| v.area.iter().map(|p| (p[0], p[1]))));
        out.extend(self.gcs.points.iter().filter(|p| !p.hidden).map(|p| (p.lat, p.lon)));
        out.extend(self.runways().iter().filter(|r| !r.hidden).flat_map(crate::runway::ends));
        if out.is_empty() {
            out = self.overlays.iter().filter(|o| o.visible).flat_map(|o| shape_points(&o.shapes)).collect();
        }
        out
    }

    /// A row's altitude above sea level; `ground` gives the terrain there. None: not known.
    pub fn alt_msl(&self, it: &MissionItem, ground: impl Fn(f64, f64) -> Option<f64>) -> Option<f64> {
        match it.frame {
            ABSOLUTE => Some(it.z),
            TERRAIN => Some(ground(it.x, it.y)? + it.z),
            _ => {
                let h = self.home()?;
                // A home set on the map has no altitude yet: the ground's.
                Some(if h.z == 0.0 { ground(h.x, h.y).unwrap_or(0.0) } else { h.z } + it.z)
            }
        }
    }

    /// Where to draw a row: as `alt_msl`, but one over terrain not known (yet) as if the ground were
    /// as high as home. Only to draw: never say from it how far something is from the ground.
    pub fn alt_drawn(&self, it: &MissionItem, ground: impl Fn(f64, f64) -> Option<f64>) -> Option<f64> {
        self.alt_msl(it, &ground).or_else(|| {
            let h = self.home()?;
            let home = if h.z == 0.0 { ground(h.x, h.y).unwrap_or(0.0) } else { h.z };
            Some(home + it.z)
        })
    }
}

/// Every point of these shapes.
pub fn shape_points(shapes: &[mcs_mission::kml::Shape]) -> Vec<LatLon> {
    use mcs_mission::kml::Shape;
    let mut out = Vec::new();
    for s in shapes {
        match s {
            Shape::Polygon { outer, holes, .. } => out.extend(outer.iter().chain(holes.iter().flatten()).map(|p| (p[0], p[1]))),
            Shape::Line { points, .. } => out.extend(points.iter().map(|p| (p[0], p[1]))),
            Shape::Point { lat, lon, .. } => out.push((*lat, *lon)),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use mcs_mission::missionfile::SurveyPattern;

    use super::*;
    use catalog::{COPTER, PLANE};
    use mcs_mission::DO_JUMP;

    const M: MissionKind = MissionKind::Mission;
    const F: MissionKind = MissionKind::Fence;

    fn plan(n: usize) -> Plan {
        let mut p = Plan::default();
        p.set_home(41.0, -87.0, Some(180.0), None);
        for i in 0..n {
            p.add_waypoint(41.0 + 0.01 * (i + 1) as f64, -87.0, true);
        }
        p
    }

    fn lats(p: &Plan) -> Vec<i64> {
        p.rows().iter().map(|r| ((r.item.x - 41.0) * 100.0).round() as i64).collect()
    }

    fn jump(p: &mut Plan, at: usize, target: f64) {
        let mut it = blank(DO_JUMP, 3, 0.0, 0.0, 0.0);
        it.param1 = target;
        p.insert(M, at, it, None);
    }

    fn one(p: &Plan, row: usize) -> BTreeSet<Uid> {
        BTreeSet::from([p.uid(row)])
    }

    /// Home moved so that the longitude opposite it comes between two waypoints: a copter would fly
    /// their leg the other way round, and its locked length couldn't hold.
    #[test]
    fn home_stays_where_a_locked_leg_needs_it() {
        let mut p = Plan {
            family: COPTER,
            ..Plan::default()
        };
        p.set_home(80.0, 0.0, Some(0.0), None);
        p.add_waypoint(80.0, -179.5, true);
        p.add_waypoint(80.0, 179.5, true);
        let length = |p: &Plan| p.legs()[1].map(|l| l.dist).unwrap();
        let far = length(&p);
        p.set_lock(&one(&p, 1), LockAttr::Dist, true);
        assert!(p.edit_point(None, None, Some(0.1), None, None) && (length(&p) - far).abs() < 1.0);
        assert!(!p.edit_point(None, None, Some(1.1), None, None), "{far} {}", length(&p));
        assert!(p.home().is_some_and(|h| (h.y - 0.1).abs() < 1e-9));
        p.set_lock(&one(&p, 1), LockAttr::Dist, false);
        assert!(p.edit_point(None, None, Some(1.1), None, None) && length(&p) < 0.01 * far);
    }

    #[test]
    fn a_drag_is_one_undo_step() {
        let mut p = plan(3);
        for i in 1..6 {
            p.drag_point(Some(p.uid(1)), 41.02 + 0.001 * i as f64, -87.0, 7);
        }
        p.end_live();
        assert!((p.rows()[1].item.x - 41.025).abs() < 1e-7);
        p.drag_point(Some(p.uid(1)), 41.03, -87.0, 7);
        p.undo();
        assert!((p.rows()[1].item.x - 41.025).abs() < 1e-7, "the next drag was its own step");
        p.undo();
        assert_eq!(lats(&p), [1, 2, 3]);
        p.redo();
        assert!((p.rows()[1].item.x - 41.025).abs() < 1e-7);
    }

    #[test]
    fn jumps_follow_their_waypoint() {
        let mut p = plan(4);
        jump(&mut p, 4, 3.0); // to the third waypoint
        p.delete(M, &one(&p, 0));
        assert_eq!(p.rows()[3].item.param1, 2.0);
        p.insert(M, 0, new_waypoint(41.5, -87.0, PLANE), None);
        assert_eq!(p.rows()[4].item.param1, 3.0);
        // Its waypoint deleted: the one that took its place.
        p.delete(M, &one(&p, 2));
        assert_eq!(p.rows()[3].item.param1, 3.0);
        p.undo();
        assert_eq!(p.rows()[4].item.param1, 3.0);
    }

    #[test]
    fn rows_change_places() {
        let mut p = plan(5);
        let two = BTreeSet::from([p.uid(1), p.uid(2)]);
        p.move_rows(M, &two, 4);
        assert_eq!(lats(&p), [1, 4, 2, 3, 5]);
        p.move_rows(M, &two, 0);
        assert_eq!(lats(&p), [2, 3, 1, 4, 5]);
        p.move_row(M, p.uid(0), false);
        assert_eq!(lats(&p), [2, 3, 1, 4, 5], "already first");
        p.select_all(M);
        p.reverse_selected(M);
        assert_eq!(lats(&p), [5, 4, 1, 3, 2]);
        assert!(p.can_shorten());
        p.shortest_route();
        assert_eq!(lats(&p), [1, 2, 3, 4, 5]);
        assert!(p.said[0].1.starts_with("Shortest order: the path is "), "{:?}", p.said);
        p.undo();
        assert_eq!(lats(&p), [5, 4, 1, 3, 2], "in one step");
    }

    #[test]
    fn a_survey_is_one_row() {
        let mut p = plan(2);
        let area = vec![[41.1, -87.0], [41.1, -87.002], [41.102, -87.002], [41.102, -87.0]];
        let v = survey_rows::new_survey(p.surveys(), area, 100.0, RELATIVE);
        p.select_only(M, p.uid(0));
        p.edit_surveys(None, |all| all.push(v));
        let n = p.rows().iter().filter(|r| r.survey.is_some()).count();
        assert!(
            n > 4 && p.rows()[1].survey.is_some() && p.rows()[n + 1].survey.is_none(),
            "after the selected row"
        );
        assert_eq!(list_rows(p.rows()).len(), 3);
        p.insert(M, 3, new_waypoint(41.9, -87.0, PLANE), None);
        assert!(
            p.rows()[n + 1].survey.is_none() && p.rows()[n].survey.is_some(),
            "goes after the survey, not into it"
        );
        p.move_row(M, p.uid(2), true);
        assert!(p.rows()[1].survey.is_none() && p.rows()[2].survey.is_some(), "moves whole");
        p.delete(M, &one(&p, 4));
        assert!(p.rows().iter().all(|r| r.survey.is_none()) && p.surveys().is_empty());
        p.undo();
        let id = p.surveys()[0].id;
        p.decompose_survey(id);
        assert!(p.surveys().is_empty() && p.rows().len() == n + 3);
    }

    #[test]
    fn a_long_survey_is_dragged_as_a_draft() {
        let mut p = plan(1);
        let v = survey_rows::new_circle_survey(p.surveys(), [41.1, -87.0], 100.0, RELATIVE);
        let id = v.id;
        p.edit_surveys(None, |all| all.push(v));
        let radius = |v: Option<&Survey>| v.and_then(|v| v.circle.as_ref()).map(|c| c.radius.round());
        let east = |m: f64| {
            let to = geo::destination((41.1, -87.0), 90.0, m);
            [to.0, to.1]
        };
        // Short: the mission follows.
        p.drag_survey(id, 1, east(300.0), 7);
        assert!(p.draft().is_none() && radius(p.survey_of(id)) == Some(300.0));
        p.end_live();

        p.edit_survey(id, None, |v| (v.settings.pattern, v.settings.spacing) = (SurveyPattern::Spiral, 5.0));
        let (rows, revision) = (p.rows().to_vec(), p.revision);
        assert!(rows.len() > survey_rows::LIVE_POINTS);
        p.drag_survey(id, 1, east(320.0), 8);
        let first = p.draft_revision();
        p.drag_survey(id, 1, east(350.0), 8);
        assert!(p.rows() == rows && p.revision == revision, "the plan waits");
        assert_eq!((radius(p.shown_survey(id)), radius(p.survey_of(id))), (Some(350.0), Some(300.0)));
        assert!(first.is_some() && p.draft_revision() != first, "drawn again");
        p.end_live();
        assert!(p.draft().is_none() && p.rows() != rows && radius(p.survey_of(id)) == Some(350.0));
        p.undo();
        assert!(p.rows() == rows && radius(p.survey_of(id)) == Some(300.0), "one step");

        // Undone while it is held: what was dragged is of a plan that is gone.
        p.drag_survey(id, 1, east(400.0), 9);
        p.undo();
        assert!(p.draft().is_none());
        let now = p.surveys().to_vec();
        p.end_live();
        assert_eq!(p.surveys(), now);
    }

    /// It grew long on the way: still one undo step.
    #[test]
    fn a_survey_dragged_until_it_is_long_is_one_step() {
        let mut p = plan(1);
        let mut v = survey_rows::new_circle_survey(p.surveys(), [41.1, -87.0], 100.0, RELATIVE);
        (v.settings.pattern, v.settings.spacing) = (SurveyPattern::Spiral, 50.0);
        let id = v.id;
        p.edit_surveys(None, |all| all.push(v));
        let before = p.surveys().to_vec();
        for m in [150.0, 300.0, 3000.0, 3100.0] {
            let to = geo::destination((41.1, -87.0), 90.0, m);
            p.drag_survey(id, 1, [to.0, to.1], 7);
        }
        assert!(p.draft().is_some() && p.surveys() != before, "followed, then waited");
        p.end_live();
        assert!(p.rows().len() > survey_rows::LIVE_POINTS);
        p.undo();
        assert_eq!(p.surveys(), before);
    }

    #[test]
    fn locks_hold_and_refuse() {
        let mut p = plan(3);
        p.set_lock(&one(&p, 2), LockAttr::Dist, true);
        p.mark_saved(M, p.doc(M).revision);
        let was = p.legs()[2].unwrap().dist;
        p.drag_point(Some(p.uid(1)), 41.05, -87.01, 1);
        assert!((p.legs()[2].unwrap().dist - was).abs() < 0.02 && lats(&p)[2] != 3, "the locked leg follows");
        p.set_lock(&one(&p, 1), LockAttr::Pos, true);
        p.set_lock(&one(&p, 2), LockAttr::Pos, true);
        assert!(!p.edit_leg(p.uid(2), LegAttr::Dist, 5000.0, None));
        assert_eq!(p.said.pop().unwrap().1, REFUSED);
        // A Terrain end can't have a locked climb angle.
        p.clear_locks(&p.rows().iter().map(|r| r.uid).collect());
        p.set_lock(&one(&p, 1), LockAttr::Aoc, true);
        p.set_all_frames(M, TERRAIN);
        assert!(p.rows()[1].locks.is_empty() && p.said.pop().unwrap().1.contains("on row 2."));
    }

    #[test]
    fn a_new_command_clears_the_parameters() {
        let mut p = plan(1);
        p.update(M, p.uid(0), None, |it| set_field(it, "acceptRadius", 30.0, PLANE));
        assert_eq!(p.rows()[0].item.param2, 30.0);
        assert_eq!(get_field(&p.rows()[0].item, "acceptRadius", COPTER), None);
        p.set_command(M, p.uid(0), 20, None); // RETURN_TO_LAUNCH
        let it = &p.rows()[0].item;
        assert_eq!((it.param2, it.x, it.y), (0.0, 0.0, 0.0));
        assert_eq!(p.path().len(), 1, "home alone");
    }

    #[test]
    fn fence_polygons_stay_whole() {
        let mut p = Plan::default();
        let a = p.new_polygon();
        for (lat, lon) in [(1.0, 1.0), (1.0, 2.0), (2.0, 2.0)] {
            p.add_vertex(lat, lon, a, true, None, None);
        }
        p.add_circle(5.0, 5.0, false);
        let first = p.doc(F).rows()[0].uid;
        p.add_vertex(1.0, 1.5, a, false, Some(first), None);
        let commands = |p: &Plan| p.doc(F).rows().iter().map(|r| (r.item.command, r.item.param1)).collect::<Vec<_>>();
        let corner = (cmd::POLY_IN, 4.0);
        assert_eq!(commands(&p), [corner, corner, corner, corner, (cmd::CIRCLE_OUT, 100.0)]);
        p.set_fence_type(first, cmd::POLY_OUT, None);
        assert!(commands(&p)[..4].iter().all(|c| c.0 == cmd::POLY_OUT));
        // Read back from a vehicle: the counts say which corners belong together.
        let m = p.to_mission(F);
        let twice = Mission {
            home: None,
            items: m.items[..4].iter().chain(&m.items[..4]).cloned().collect(),
        };
        p.replace(F, twice);
        let polys: BTreeSet<_> = p.doc(F).rows().iter().map(|r| r.poly).collect();
        assert_eq!(polys.len(), 2);
        p.undo();
        assert_eq!(p.doc(F).rows().len(), 5);
    }

    #[test]
    fn a_selection_can_cross_lists() {
        let mut p = plan(3);
        let r = p.add_rally(42.0, -87.0);
        assert_eq!(p.selected_counts(), [0, 0, 1]);
        p.click(M, p.uid(0), true, false);
        p.click(M, p.uid(2), true, true);
        assert_eq!(p.selected_counts(), [3, 0, 1]);
        p.delete_selected();
        assert!(p.rows().is_empty() && p.doc(MissionKind::Rally).row_of(r).is_none());
    }

    #[test]
    fn other_lists_survive_a_read_from_the_vehicle() {
        let mut p = plan(2);
        p.add_rally(1.0, 2.0);
        p.replace_mission(Mission::default());
        assert!(p.rows().is_empty() && p.home().is_some() && p.file().rally.len() == 1);
        p.undo();
        assert_eq!(p.rows().len(), 2);
        assert_eq!(p.alt_msl(&p.rows()[0].item, |_, _| None), Some(280.0));
    }

    #[test]
    fn over_unknown_terrain_a_waypoint_is_drawn_as_above_home() {
        let p = plan(1);
        let mut it = p.rows()[0].item.clone();
        (it.frame, it.z) = (TERRAIN, 107.0);
        assert_eq!(p.alt_msl(&it, |_, _| None), None);
        assert_eq!(p.alt_drawn(&it, |_, _| None), Some(287.0));
        assert_eq!(p.alt_drawn(&it, |_, _| Some(500.0)), Some(607.0));
    }

    #[test]
    fn undo_brings_a_whole_plan_back() {
        let mut p = plan(2);
        p.add_overlay("a".into(), "a.kml".into(), Vec::new());
        p.open(PlanFile::default(), None);
        assert!(p.overlays.is_empty() && p.home().is_none());
        p.undo();
        assert!(p.overlays.len() == 1 && p.rows().len() == 2);
        p.redo();
        assert!(p.overlays.is_empty());
    }
}
