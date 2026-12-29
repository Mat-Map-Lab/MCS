//! The table of the list being edited: mission, fence or rally points
//! (src/panels/plan/WaypointTablePanel.tsx). Columns have fixed meanings, never relabeled per
//! command: what a column stores where comes from `mcs_mission::mission_commands`; one that a row
//! doesn't use shows "–".
//!
//! A leg's values stand half a row up, between its two waypoints. Every number is text until it is
//! clicked: only one is edited at a time, and only the rows in view are drawn.

mod draw;
#[cfg(test)]
mod tests;

use mcs_ui::i18n::Msg;
use mcs_ui::{msg, tr};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::ops::Range;
use std::sync::Arc;

use eframe::egui::{self, Color32, CursorIcon, FontId, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use mcs_mission::MissionKind;
use mcs_mission::mission_commands::{self as catalog, COMMANDS, Choice, FIELDS};
use mcs_mission::missionfile::{LockAttr, Runway, SurveyPattern};

use super::analysis::Analysis;
use super::constraints::LegAttr;
use super::fallbacks::{field_fallback, loiter_time_radius_misleads, radius_ignored};
use super::geo;
use super::ground_check::{GroundCheckResult, GroundMark, Level};
use super::overlay_ui::{bold, rich};
use super::selection;
use super::tangent::takes_tangent_entry;

use super::terrain_legs::{GroundStatus, SLOPE_WINDOW_M, leg_is_sloped, steep_leg, steep_terrain_leg};
use crate::coords::{self, Format};
use crate::plan::{self, ABSOLUTE, Element, Item, Plan, RELATIVE, TERRAIN, Uid, can_hold, has_altitude, has_position, is_made, is_vertex, list_rows};
use crate::platform::{Edition, edition};
use crate::settings::Key as Setting;
use crate::theme;
use crate::units::{self, Quantity, Units, parse_number, trimmed};

const ROW: f32 = 26.0;
/// Room for a name on two lines: long ones don't make a column wider than its values need.
const HEAD: f32 = 36.0;
const FONT: f32 = 12.0;
/// Between the waypoints' half and the legs'.
const GAP: f32 = 18.0;
const ACTIONS: f32 = 76.0;
const LEG_NAME: f32 = 72.0;
/// A padlock's place, at the left of its cell.
const LOCK: f32 = 16.0;
/// Wheel ticks less than this apart (s) are one undo step.
const WHEEL_BURST: f64 = 1.0;
/// A refused value is marked this long (s).
const BAD: f64 = 1.2;
/// Columns are measured this long (s) after the last change.
const FIT_AFTER: f64 = 0.15;

/// The four parameters as they are sent, in place of the named columns.
pub const RAW: Setting<bool> = Setting::new("plan.rawParams", || false);
/// Columns dragged to a width, by name; the rest fit what is in them.
const WIDTHS: Setting<BTreeMap<String, f32>> = Setting::new("plan.colWidths", BTreeMap::new);

pub const FRAMES: [(u8, Msg, Msg); 3] = [
    (
        RELATIVE,
        msg!("altitude frame: above home, abbreviated" => "Rel"),
        msg!("altitude frame: above home" => "Relative"),
    ),
    (
        ABSOLUTE,
        msg!("altitude frame: above mean sea level, abbreviated" => "Abs"),
        msg!("altitude frame: above mean sea level" => "Absolute (MSL)"),
    ),
    (
        TERRAIN,
        msg!("altitude frame: above the ground, abbreviated" => "Ter"),
        msg!("altitude frame: above the ground" => "Terrain"),
    ),
];

#[derive(Clone, Copy, PartialEq, Debug)]
enum Col {
    Idx,
    Command,
    Polygon,
    Field(&'static str),
    Raw(u8),
    Lat,
    Lon,
    /// The whole position, in a format other than decimal degrees.
    Pos,
    Alt,
    Frame,
    /// The runway whose approach the waypoint is held on.
    Runway,
    /// A loiter's: MCS's own waypoint before it, not a parameter.
    EntryTangent,
    Actions,
    Gap,
    Leg,
    Dist,
    Bearing,
    Angle,
}

impl Col {
    /// As `plan.colWidths` names it; None: its width is fixed.
    fn key(self) -> Option<&'static str> {
        Some(match self {
            Self::Idx => "idx",
            Self::Command => "command",
            Self::Polygon => "polygon",
            Self::Field(f) => f,
            Self::Raw(0 | 1) => "P1",
            Self::Raw(2) => "P2",
            Self::Raw(3) => "P3",
            Self::Raw(_) => "P4",
            Self::Lat => "lat",
            Self::Lon => "lon",
            Self::Pos => "pos",
            Self::Alt => "alt",
            Self::Frame => "frame",
            Self::Runway => "runway",
            Self::EntryTangent => "entryTangent",
            Self::Dist => "dist",
            Self::Bearing => "bearing",
            Self::Angle => "aoc",
            Self::Actions | Self::Gap | Self::Leg => return None,
        })
    }

    fn is_leg(self) -> bool {
        matches!(self, Self::Leg | Self::Dist | Self::Bearing | Self::Angle)
    }

    fn is_position(self) -> bool {
        matches!(self, Self::Lat | Self::Lon | Self::Pos)
    }

    /// Its cells in several rows can be edited together.
    fn is_shared(self) -> bool {
        matches!(self, Self::Command | Self::Raw(_) | Self::Alt | Self::Frame) || matches!(self, Self::Field(f) if !is_auto(f))
    }

    fn lock(self) -> Option<LockAttr> {
        Some(match self {
            Self::Lat | Self::Lon | Self::Pos => LockAttr::Pos,
            Self::Alt => LockAttr::Alt,
            Self::Dist => LockAttr::Dist,
            Self::Bearing => LockAttr::Bearing,
            Self::Angle => LockAttr::Aoc,
            _ => return None,
        })
    }

    fn leg_attr(self) -> Option<LegAttr> {
        Some(match self {
            Self::Dist => LegAttr::Dist,
            Self::Bearing => LegAttr::Bearing,
            Self::Angle => LegAttr::Aoc,
            _ => return None,
        })
    }
}

/// Filled in by MCS (a fence polygon's corner count): shown, not editable.
fn is_auto(field: &str) -> bool {
    field == "vertices"
}

/// The columns shown in the user's units (FIELD_QUANTITY in src/mission/catalog.ts).
fn quantity(field: &str) -> Option<Quantity> {
    Some(match field {
        "radius" | "acceptRadius" | "passRadius" | "distance" => Quantity::Short,
        "speed" => Quantity::Speed,
        "abortAlt" => Quantity::Alt,
        _ => return None,
    })
}

/// Negative speeds are flags (-1: no change), never converted.
fn field_unit(field: &str, v: f64) -> Option<Quantity> {
    quantity(field).filter(|q| *q != Quantity::Speed || v >= 0.0)
}

/// A step that grows with the value: lengths, PWM.
fn is_scaled(field: &str) -> bool {
    matches!(field, "radius" | "acceptRadius" | "passRadius" | "distance" | "abortAlt" | "value")
}

fn command_name(id: u16) -> String {
    catalog::command(id).map_or_else(|| format!("CMD {id}"), |c| c.name.into())
}

fn frame_name(f: u8) -> String {
    FRAMES
        .iter()
        .find(|x| x.0 == f)
        .map_or_else(|| tr!("Frame {frameId}", frameId = f), |x| x.1.tr().into())
}

/// The wheel's step on altitudes (shown units): about 1 % of their range, as 1, 2 or 5 × a power
/// of ten and at least 1. None without a range: the step then grows with the value.
fn alt_wheel_step(range: Option<(f64, f64)>) -> Option<f64> {
    let (least, most) = range?;
    let raw = (most - least) / 100.0;
    if !raw.is_finite() || raw <= 0.0 {
        return None;
    }
    if raw <= 1.0 {
        return Some(1.0);
    }
    let p = 10f64.powf(raw.log10().floor());
    let m = raw / p;
    Some(
        p * if m >= 5.0 {
            5.0
        } else if m >= 2.0 {
            2.0
        } else {
            1.0
        },
    )
}

/// A row: home, or the one of this uid (a survey's: its first; a tangent entry's: its loiter).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Key {
    Home,
    Row(Uid),
}

/// A row of the table.
#[derive(Clone, PartialEq, Debug)]
enum Line {
    Home,
    /// Items of the list: more than one for a survey, or a loiter with its entry's waypoint.
    Items(Range<usize>),
}

/// A number that can be edited, in shown units.
struct Number {
    value: f64,
    decimals: usize,
    /// While it isn't edited.
    shown: String,
    step: f64,
    scaled: bool,
    wraps: bool,
    /// What the autopilot uses where the row has 0.
    faint: bool,
}

impl Number {
    fn new(value: f64, decimals: usize) -> Self {
        Self {
            value,
            decimals,
            shown: trimmed(value, decimals),
            step: 1.0,
            scaled: false,
            wraps: false,
            faint: false,
        }
    }

    fn wheel(mut self, step: f64, scaled: bool) -> Self {
        (self.step, self.scaled) = (step, scaled);
        self
    }
}

/// What a cell shows.
enum Body {
    Blank,
    /// The row has no such value.
    Na,
    Text(String),
    Number(Number),
    /// A position as text.
    Position(String),
    /// A drop-down; `true`: marked.
    Pick(String, bool),
    Check(bool),
}

#[derive(Clone, Copy, PartialEq)]
enum Target {
    Cell(Key, Col),
    /// The frame of every row.
    AllFrames,
}

struct Picking {
    target: Target,
    rect: Rect,
    /// Typed to find an entry.
    typed: String,
    at: Option<usize>,
    /// The frame it was opened in.
    since: u64,
    scrolled: bool,
}

impl Picking {
    fn new(ui: &Ui, target: Target, rect: Rect) -> Self {
        Self {
            target,
            rect,
            typed: String::new(),
            at: None,
            since: ui.ctx().cumulative_pass_nr(),
            scrolled: false,
        }
    }
}

struct Edit {
    /// Its field's, once drawn: the field is within the scroll area, so has that one's scope.
    id: egui::Id,
    key: Key,
    col: Col,
    /// Entered in this format, over the position's columns.
    format: Option<Format>,
    text: String,
    initial: String,
    typed: bool,
    /// Not drawn yet: it takes the focus.
    new: bool,
    /// The last wheel tick: its value, when, and the plan's revision after it.
    wheeled: Option<(f64, f64, u64)>,
    drawn: bool,
}

struct RowDrag {
    from: Pos2,
    uid: Uid,
    uids: BTreeSet<Uid>,
    moved: bool,
}

enum Menu {
    Column(Col),
    Position(Key, geo::LatLon),
    /// Another cell of a row: what can be done with the selected ones.
    Row,
}

/// What of the list takes working out, kept until something in it changes.
struct Facts {
    of: u64,
    cols: Vec<Col>,
    lines: Vec<Line>,
    /// The line of each item.
    line_of: Vec<usize>,
    legs: Arc<Vec<Option<geo::Leg>>>,
    /// A polygon's number and how many corners it has.
    polygons: HashMap<u32, (usize, usize)>,
    alt_steps: Vec<(u8, Option<f64>)>,
    /// The frame all rows have; None: they differ. (None, None): no row has one.
    frame: (bool, Option<u8>),
    /// (rows locked, rows that can be) for each lockable column.
    locks: Vec<(LockAttr, usize, usize)>,
}

/// What everything is drawn from.
struct Cx<'a> {
    kind: MissionKind,
    family: u8,
    units: Units,
    a: &'a Analysis,
    ground: Arc<GroundCheckResult>,
    facts: Arc<Facts>,
}

#[derive(Default)]
pub struct Table {
    /// Which copy of the panel this is ("": the first).
    pub copy: String,
    facts: Option<Arc<Facts>>,
    fit: HashMap<&'static str, f32>,
    /// What `fit` was measured of; and what it should be since when.
    fit_of: Option<u64>,
    fit_due: Option<(u64, f64)>,
    glyphs: HashMap<char, f32>,
    edit: Option<Edit>,
    picking: Option<Picking>,
    bad: Option<(Key, Col, f64)>,
    /// Cells of this column edited together, while these rows are selected.
    multi: Option<(Col, BTreeSet<Uid>)>,
    drag: Option<RowDrag>,
    resize: Option<(&'static str, f32, f32)>,
    menu: Option<Menu>,
    /// Scrolled to already.
    seen: Option<Uid>,
    /// Counts the edits, for their undo steps.
    step: u64,
    /// This table lit the legs pointed at.
    lit: bool,
}

/// The item a line of the list is about: a survey's first, else the loiter of a tangent entry.
fn main_row(rows: &[Item], r: &Range<usize>) -> usize {
    if rows.get(r.start).is_some_and(|i| i.survey.is_some()) {
        r.start
    } else {
        r.end - 1
    }
}

/// The selected rows, without the waypoints of tangent entries: those are their loiters' rows.
fn chosen(plan: &Plan) -> BTreeSet<Uid> {
    let entry = |u: &Uid| plan.row_of(*u).and_then(|i| plan.rows().get(i)).is_some_and(|r| r.entry_point);
    plan.selected().iter().copied().filter(|u| !entry(u)).collect()
}

/// The legs lit because of what is selected: one waypoint's two, those between several, or the one
/// that was picked.
pub fn selected_legs(plan: &Plan, legs: &[Option<geo::Leg>]) -> BTreeSet<usize> {
    let picked = &chosen(plan);
    let mut out = BTreeSet::new();
    if let Some(row) = plan.only_leg.filter(|u| picked.len() == 1 && picked.contains(u)).and_then(|u| plan.row_of(u)) {
        out.insert(row);
        return out;
    }
    match picked.len() {
        0 => {}
        1 => {
            if let Some(row) = picked.first().and_then(|u| plan.row_of(*u)) {
                legs_at(legs, Some(row), &mut out);
                // The leg in goes to its tangent entry's waypoint.
                if let Some(before) = row.checked_sub(1)
                    && plan.rows().get(row).is_some_and(|r| r.tangent_entry)
                    && plan.rows().get(before).is_some_and(|r| r.entry_point)
                {
                    out.insert(before);
                }
            }
        }
        _ => {
            for (i, l) in legs.iter().enumerate().take(plan.rows().len()) {
                let on = |r: usize| picked.contains(&plan.uid(r));
                if l.is_some_and(|l| l.from.is_some_and(on)) && on(i) {
                    out.insert(i);
                }
            }
        }
    }
    out
}

/// The legs into and out of a waypoint (None: home).
fn legs_at(legs: &[Option<geo::Leg>], row: Option<usize>, out: &mut BTreeSet<usize>) {
    if let Some(r) = row.filter(|r| legs.get(*r).is_some_and(Option::is_some)) {
        out.insert(r);
    }
    let start = row.map_or(0, |r| r + 1);
    let next = legs.iter().enumerate().skip(start).find_map(|(i, l)| Some((i, (*l)?)));
    out.extend(next.filter(|(_, l)| l.from == row).map(|(i, _)| i));
}

fn key_hash(of: impl Hash) -> u64 {
    let mut h = DefaultHasher::new();
    of.hash(&mut h);
    h.finish()
}

/// The runway that sets this leg value, unless it is locked itself: the bearing between two
/// waypoints held on its approach, and their climb angle on its glide path.
fn set_by<'a>(plan: &'a Plan, i: usize, attr: LockAttr, legs: &[Option<geo::Leg>]) -> Option<&'a Runway> {
    let rows = plan.rows();
    let row = rows.get(i)?;
    let r = plan.runway_of(row.runway?)?;
    let from = legs.get(i).copied().flatten()?.from?;
    if !matches!(attr, LockAttr::Bearing | LockAttr::Aoc) || row.locks.contains(&attr) || rows.get(from)?.runway != Some(r.id) {
        return None;
    }
    if attr == LockAttr::Bearing {
        return Some(r);
    }
    // Both on the same end's, and neither past its aim point, where it is level.
    let (a, b) = (plan.glide_at(r, from)?, plan.glide_at(r, i)?);
    (a.end == b.end && a.before > -1.0 && b.before > -1.0).then_some(r)
}

fn has_location(it: &Item) -> bool {
    catalog::command(it.item.command).is_none_or(|c| c.has_location)
}

fn has_alt(it: &Item) -> bool {
    catalog::command(it.item.command).is_none_or(|c| c.has_alt)
}

impl Facts {
    fn new(of: u64, plan: &Plan, kind: MissionKind, raw: bool, units: &Units, legs: Arc<Vec<Option<geo::Leg>>>) -> Self {
        let rows = plan.doc(kind).rows();
        let mission = kind == MissionKind::Mission;
        let mut cols = vec![Col::Idx, Col::Command];
        if kind == MissionKind::Fence {
            cols.push(Col::Polygon);
        }
        if raw {
            cols.extend((1..=4).map(Col::Raw));
        } else {
            // A parameter column shows only while a row uses it.
            let used = |f: &str| rows.iter().any(|r| plan::mapping(r.item.command, f, plan.family).is_some());
            cols.extend(FIELDS.iter().filter(|f| used(f.id)).map(|f| Col::Field(f.id)));
            if mission && rows.iter().any(|r| takes_tangent_entry(r.item.command, plan.family)) {
                let exit = cols.iter().position(|c| *c == Col::Field("exitTangent"));
                cols.insert(exit.map_or(cols.len(), |k| k + 1), Col::EntryTangent);
            }
        }
        if units.format == Format::Dd {
            cols.extend([Col::Lat, Col::Lon]);
        } else {
            cols.push(Col::Pos);
        }
        if kind != MissionKind::Fence {
            cols.extend([Col::Alt, Col::Frame]);
        }
        if mission && !plan.runways().is_empty() {
            cols.push(Col::Runway);
        }
        cols.push(Col::Actions);
        if mission {
            cols.extend([Col::Gap, Col::Leg]);
            if legs.iter().any(Option::is_some) {
                cols.extend([Col::Dist, Col::Bearing]);
            }
            if legs.iter().flatten().any(|l| l.angle.is_some() || l.terrain) {
                cols.push(Col::Angle);
            }
        }
        let mut lines = Vec::new();
        if mission {
            lines.push(Line::Home);
        }
        let mut line_of = vec![0; rows.len()];
        for r in list_rows(rows) {
            if let Some(of) = line_of.get_mut(r.clone()) {
                of.fill(lines.len());
            }
            lines.push(Line::Items(r));
        }
        let mut polygons = HashMap::new();
        for r in rows.iter().filter(|r| is_vertex(r.item.command)) {
            if let Some(p) = r.poly {
                let n = polygons.len() + 1;
                polygons.entry(p).or_insert((n, 0)).1 += 1;
            }
        }
        // Home counts as Absolute.
        let mut spans: Vec<(u8, f64, f64)> = Vec::new();
        let home = geo::home_set(plan.home()).filter(|_| mission).map(|h| (ABSOLUTE, h.z));
        let own = rows.iter().filter(|r| has_altitude(&r.item) && (r.item.x != 0.0 || r.item.y != 0.0));
        for (f, z) in home.into_iter().chain(own.map(|r| (r.item.frame, r.item.z))) {
            let z = units.convert(Quantity::Alt, z);
            match spans.iter_mut().find(|s| s.0 == f) {
                Some(s) => (s.1, s.2) = (s.1.min(z), s.2.max(z)),
                None => spans.push((f, z, z)),
            }
        }
        let mut frames = rows.iter().filter(|r| has_altitude(&r.item)).map(|r| r.item.frame);
        let first = frames.next();
        let locks = if mission {
            let all = [LockAttr::Pos, LockAttr::Alt, LockAttr::Dist, LockAttr::Bearing, LockAttr::Aoc];
            let count = |l| {
                let can = |i: &usize| plan.can_lock(*i, l, &legs) && set_by(plan, *i, l, &legs).is_none();
                let can = rows.iter().enumerate().filter(|(i, _)| can(i));
                can.fold((l, 0, 0), |(l, n, of), (_, r)| (l, n + usize::from(r.locks.contains(&l)), of + 1))
            };
            all.map(count).to_vec()
        } else {
            Vec::new()
        };
        Self {
            of,
            cols,
            lines,
            line_of,
            polygons,
            alt_steps: spans.into_iter().map(|(f, a, b)| (f, alt_wheel_step(Some((a, b))))).collect(),
            frame: (first.is_some(), first.filter(|f| frames.all(|x| x == *f))),
            locks,
            legs,
        }
    }
}

impl Cx<'_> {
    fn is_mission(&self) -> bool {
        self.kind == MissionKind::Mission
    }

    fn leg(&self, i: usize) -> Option<geo::Leg> {
        self.facts.legs.get(i).copied().flatten()
    }

    fn alt(&self, si: f64, frame: u8) -> Number {
        let step = self.facts.alt_steps.iter().find(|s| s.0 == frame).and_then(|s| s.1);
        Number::new(self.units.convert(Quantity::Alt, si), 1).wheel(step.unwrap_or(1.0), step.is_none())
    }

    fn field_shown(field: &str, si: f64, u: &Units) -> f64 {
        field_unit(field, si).map_or(si, |q| u.convert(q, si))
    }

    fn position(&self, col: Col, lat: f64, lon: f64) -> Body {
        match col {
            Col::Lat => Body::Number(Number::new(lat, 7).wheel(1e-5, false)),
            Col::Lon => Body::Number(Number::new(lon, 7).wheel(1e-5, false)),
            _ => Body::Position(self.units.position(lat, lon, 7)),
        }
    }

    /// The Angle of a leg with a Terrain end, which can't be set: over the ground, or above home
    /// where the plane's terrain following is off. The text, its tooltip, faint, too steep.
    fn terrain_angle(&self, i: usize, rows: &[Item]) -> (String, String, bool, bool) {
        let s = self.ground.legs.get(&i);
        let limits = self.a.limits.as_ref().filter(|_| rows.get(i).is_some_and(|r| leg_is_sloped(&r.item)));
        let (angle, mut say, faint, steep);
        if let Some(off) = self.a.terrain_off.as_ref().filter(|t| t.plane) {
            angle = s.and_then(|s| s.above_home_angle);
            faint = false;
            say = off.text.to_string();
            if angle.is_none() {
                say = format!("{say} {}", tr!("Set home to work out its slope."));
            }
            steep = steep_leg(angle, limits);
        } else {
            let status = s.map_or(GroundStatus::Loading, |s| s.slope_status);
            let f = s.and_then(|s| s.follow);
            let straight = s.is_some_and(|s| !s.follows);
            angle = f.map(|f| f.angle);
            faint = status != GroundStatus::Ok;
            let window = self.units.format(Quantity::Dist, SLOPE_WINDOW_M, 0);
            let how = if straight {
                tr!("Flown straight from the previous waypoint's height above the ground")
            } else {
                tr!("Follows the ground (with terrain data on board)")
            };
            say = match f {
                _ if status == GroundStatus::Missing => tr!("{how}: no terrain data here, so its slope is unknown.", how),
                None => tr!("{how}: looking up the terrain…", how),
                Some(f) => {
                    let angle = format!("{:.1}", f.angle.abs());
                    let (up, down) = (format!("{:.1}", f.climb), format!("{:.1}", f.descent));
                    match (f.angle >= 0.0, straight) {
                        (true, true) => tr!("{how}: climbs {angle}° from the previous waypoint. Can't be set or locked.", how, angle),
                        (false, true) => tr!("{how}: descends {angle}° from the previous waypoint. Can't be set or locked.", how, angle),
                        (true, false) => tr!(
                            "{how}: climbs {angle}° from the previous waypoint; steepest over {stretch}: {up}° up, {down}° down. Can't be set or locked.",
                            how,
                            angle,
                            stretch = window,
                            up,
                            down
                        ),
                        (false, false) => tr!(
                            "{how}: descends {angle}° from the previous waypoint; steepest over {stretch}: {up}° up, {down}° down. Can't be set or locked.",
                            how,
                            angle,
                            stretch = window,
                            up,
                            down
                        ),
                    }
                }
            };
            steep = f.filter(|_| !faint).and_then(|f| steep_terrain_leg(&f, &window, limits));
        }
        let marked = steep.is_some();
        if let Some(steep) = steep {
            say = format!("{steep} {say}");
        }
        (angle.map_or("–".into(), one_decimal), say, faint, marked)
    }

    /// Why a leg's own angle is marked.
    fn too_steep(&self, i: usize, rows: &[Item]) -> Option<String> {
        let row = rows.get(i)?;
        let leg = self.leg(i).filter(|l| !l.terrain && leg_is_sloped(&row.item))?;
        steep_leg(leg.angle, self.a.limits.as_ref())
    }

    /// A leg's value, in the row it goes to.
    fn leg_body(&self, i: usize, col: Col, rows: &[Item]) -> Body {
        let Some(leg) = self.leg(i) else { return Body::Blank };
        match col {
            Col::Leg => Body::Text(format!("{} → {}", leg.from.map_or("H".into(), |r| (r + 1).to_string()), i + 1)),
            Col::Dist => {
                let (u, q) = (&self.units, Quantity::Dist);
                let whole = u.decimals(q, 0);
                let step = 10f64.powi(-i32::try_from(whole).unwrap_or(0));
                Body::Number(Number {
                    shown: u.number(q, leg.dist, 0),
                    ..Number::new(u.convert(q, leg.dist), u.decimals(q, 2)).wheel(step, true)
                })
            }
            Col::Bearing => Body::Number(Number {
                shown: format!("{:03}", (leg.bearing.round() as i64).rem_euclid(360)),
                wraps: true,
                ..Number::new(leg.bearing, 2)
            }),
            _ if leg.terrain => Body::Text(self.terrain_angle(i, rows).0),
            _ => match leg.angle {
                Some(a) => Body::Number(Number {
                    shown: one_decimal(a),
                    ..Number::new(a, 2).wheel(0.1, false)
                }),
                None => Body::Text("–".into()),
            },
        }
    }

    fn body(&self, plan: &Plan, line: &Line, col: Col) -> Body {
        let rows = plan.doc(self.kind).rows();
        let r = match line {
            Line::Home => {
                let (lat, lon, alt) = plan.home().map_or((0.0, 0.0, 0.0), |h| (h.x, h.y, h.z));
                return match col {
                    Col::Idx => Body::Text("H".into()),
                    Col::Command => Body::Text(tr!("tag on home's row in the mission table" => "HOME").into()),
                    Col::Lat | Col::Lon | Col::Pos => self.position(col, lat, lon),
                    Col::Alt => Body::Number(self.alt(alt, ABSOLUTE)),
                    Col::Frame => Body::Text(tr!("altitude frame: above mean sea level, abbreviated" => "Abs").into()),
                    _ => Body::Blank,
                };
            }
            Line::Items(r) => r,
        };
        let i = main_row(rows, r);
        let Some(it) = rows.get(i) else { return Body::Blank };
        if col.is_leg() {
            return match self.leg_body(i, col, rows) {
                // Not for typing in: the runway sets it.
                Body::Number(n) if self.implied(plan, line, col).is_some() => Body::Text(n.shown),
                b => b,
            };
        }
        if let Some(id) = it.survey {
            let survey = plan.survey_of(id);
            return match (col, survey) {
                (Col::Idx, _) => Body::Text(format!("{}–{}", i + 1, r.end)),
                (Col::Alt, Some(v)) => Body::Number(self.alt(v.settings.alt, v.settings.frame)),
                (Col::Frame, Some(v)) => Body::Pick(frame_name(v.settings.frame), false),
                (Col::Alt | Col::Frame, None) => Body::Na,
                _ => Body::Blank,
            };
        }
        let m = &it.item;
        match col {
            Col::Idx if r.len() > 1 => Body::Text(format!("{}–{}", r.start + 1, r.end)),
            Col::Idx => Body::Text((i + 1).to_string()),
            Col::EntryTangent if takes_tangent_entry(m.command, self.family) => Body::Check(it.tangent_entry),
            Col::EntryTangent => Body::Na,
            Col::Command => {
                let known = catalog::command(m.command);
                let fits = known.is_none_or(|c| c.vehicles & self.family != 0);
                let name = command_name(m.command);
                Body::Pick(
                    if fits {
                        name
                    } else {
                        tr!("{commandLabel} (not for this vehicle)", commandLabel = name)
                    },
                    !fits,
                )
            }
            Col::Polygon => {
                let n = it.poly.and_then(|p| self.facts.polygons.get(&p));
                n.map_or(Body::Na, |n| Body::Text(n.0.to_string()))
            }
            Col::Raw(n) => Body::Number(Number::new(raw(it, n), 6).wheel(1.0, true)),
            Col::Field(f) => {
                let Some(map) = plan::mapping(m.command, f, self.family) else {
                    return Body::Na;
                };
                let si = plan::get_field(m, f, self.family).unwrap_or(0.0);
                let v = Self::field_shown(f, si, &self.units);
                if is_auto(f) {
                    return Body::Text(trimmed(v, 3));
                }
                if !map.choices.is_empty() {
                    let c = map.choices.iter().find(|c| c.value == v);
                    return Body::Pick(c.map_or_else(|| tr!("{value} (unknown)", value = trimmed(v, 3)), |c| c.label.into()), false);
                }
                let mut n = Number::new(v, 3).wheel(1.0, is_scaled(f));
                if let Some(b) = self.fallback(plan, i, f) {
                    n.shown = trimmed(Self::field_shown(f, b.value, &self.units), 3);
                    n.faint = true;
                }
                Body::Number(n)
            }
            Col::Lat | Col::Lon | Col::Pos if has_location(it) => self.position(col, m.x, m.y),
            Col::Alt if has_alt(it) => Body::Number(self.alt(m.z, m.frame)),
            Col::Frame if has_alt(it) => Body::Pick(frame_name(m.frame), false),
            Col::Runway if can_hold(it) => {
                let on = it.runway.and_then(|id| plan.runway_of(id));
                Body::Pick(on.map_or("–".into(), |r| r.name.clone()), false)
            }
            Col::Lat | Col::Lon | Col::Pos | Col::Alt | Col::Frame | Col::Runway => Body::Na,
            _ => Body::Blank,
        }
    }

    /// What the autopilot flies where the row has 0.
    fn fallback(&self, plan: &Plan, i: usize, field: &str) -> Option<super::fallbacks::FallbackValue> {
        let rows = plan.rows();
        if !self.is_mission() || plan::get_field(&rows.get(i)?.item, field, self.family)? != 0.0 {
            return None;
        }
        field_fallback(rows, i, plan.home(), field, self.family, &|n| self.a.param(n))
    }

    /// A radius the autopilot never reads.
    fn ignored(&self, it: &Item, field: &str) -> bool {
        self.is_mission()
            && radius_ignored(it.item.command, field, self.family)
            && plan::get_field(&it.item, field, self.family).is_some_and(|v| loiter_time_radius_misleads(v, self.a.param("WP_LOITER_RAD")))
    }

    /// The marks against the ground a cell shows: a jump's at its target, else at the altitude.
    fn ground_marks(&self, plan: &Plan, r: &Range<usize>, col: Col) -> Option<(Level, String)> {
        if !self.is_mission() {
            return None;
        }
        let rows = plan.rows();
        let survey = rows.get(r.start)?.survey.is_some();
        let jumps = plan::mapping(rows.get(main_row(rows, r))?.item.command, "jumpTo", self.family).is_some();
        if !(col == Col::Alt && !jumps || col == Col::Field("jumpTo") && jumps) {
            return None;
        }
        if !survey {
            // With those of its tangent entry's waypoint (the leg in), which has no row.
            let marks: Vec<&GroundMark> = r.clone().flat_map(|i| Analysis::marks(&self.ground, i)).collect();
            let level = marks.iter().map(|m| m.level).max()?;
            return Some((level, marks.iter().map(|m| m.text.as_str()).collect::<Vec<_>>().join(" ")));
        }
        // A survey's: the worst first, so a danger is never among those left out.
        let of = |i| {
            Analysis::marks(&self.ground, i)
                .iter()
                .map(move |m| (m.level, tr!("Item {item}: {text}", item = i + 1, text = m.text)))
        };
        let mut all: Vec<(Level, String)> = r.clone().flat_map(of).collect();
        all.sort_by_key(|m| std::cmp::Reverse(m.0));
        let level = all.first()?.0;
        let more = all.len().saturating_sub(6);
        let mut lines: Vec<String> = all.into_iter().take(6).map(|m| m.1).collect();
        if more > 0 {
            lines.push(tr!("…and {more} more", more));
        }
        Some((level, lines.join("\n")))
    }

    /// A Terrain altitude the connected vehicle won't follow.
    fn frame_off(&self, plan: &Plan, r: &Range<usize>) -> Option<&'static str> {
        let rows = plan.doc(self.kind).rows();
        let it = rows.get(main_row(rows, r))?;
        let frame = match it.survey {
            Some(id) => plan.survey_of(id).map(|v| v.settings.frame),
            None => has_alt(it).then_some(it.item.frame),
        };
        self.a
            .terrain_off
            .as_ref()
            .filter(|_| self.is_mission() && frame == Some(TERRAIN))
            .map(|t| t.text)
    }

    /// How a cell is marked: yellow or red.
    fn level(&self, plan: &Plan, line: &Line, col: Col) -> Option<Level> {
        let Line::Items(r) = line else { return None };
        let rows = plan.doc(self.kind).rows();
        let i = main_row(rows, r);
        let it = rows.get(i)?;
        let yellow = |on: bool| on.then_some(Level::Warn);
        match col {
            Col::Angle => yellow(match self.leg(i)? {
                l if l.terrain => self.terrain_angle(i, rows).3,
                _ => self.too_steep(i, rows).is_some(),
            }),
            Col::Frame => yellow(self.frame_off(plan, r).is_some()),
            Col::Field(f) if it.survey.is_none() && self.ignored(it, f) => Some(Level::Warn),
            _ => self.ground_marks(plan, r, col).map(|m| m.0),
        }
    }

    /// The padlock a cell has: its state.
    fn lock(&self, plan: &Plan, line: &Line, col: Col) -> Option<bool> {
        let (Line::Items(r), Some(l), true) = (line, col.lock(), self.is_mission()) else {
            return None;
        };
        let i = main_row(plan.rows(), r);
        let row = plan.rows().get(i)?;
        plan.can_lock(i, l, &self.facts.legs).then(|| row.locks.contains(&l))
    }

    /// Why a leg's value can't be changed: a runway sets it.
    fn implied(&self, plan: &Plan, line: &Line, col: Col) -> Option<String> {
        let (Line::Items(r), Some(l), true) = (line, col.lock(), self.is_mission()) else {
            return None;
        };
        let i = main_row(plan.rows(), r);
        if l == LockAttr::Aoc && self.leg(i)?.angle.is_none() {
            return None;
        }
        let name = &set_by(plan, i, l, &self.facts.legs)?.name;
        Some(if l == LockAttr::Aoc {
            tr!(
                "Set by {runwayName}: both waypoints are held at its approach angle. Change the angle in the Elements panel, or take one off its approach.",
                runwayName = name
            )
        } else {
            tr!(
                "Set by {runwayName}: both waypoints are held on its approach. Turn the runway, or take one off its approach, to change it.",
                runwayName = name
            )
        })
    }

    /// A cell's tooltip.
    fn hint(&self, plan: &Plan, line: &Line, col: Col) -> String {
        let position = tr!("Right-click to enter or copy the position as DMS, UTM or MGRS");
        let leg_hint = match col {
            Col::Dist => tr!("Distance from the previous waypoint"),
            Col::Bearing => tr!("Bearing from the previous waypoint (° true)"),
            _ => tr!("Climb angle from the previous waypoint (negative = descending)"),
        };
        let as_text = |lat, lon| {
            format!(
                "{}\n{}",
                coords::in_all_formats(lat, lon, 7),
                tr!("Right-click to enter or copy it in another format.")
            )
        };
        let r = match line {
            Line::Home => {
                return match col {
                    Col::Lat | Col::Lon => position.into(),
                    Col::Pos => plan.home().map(|h| as_text(h.x, h.y)).unwrap_or_default(),
                    Col::Alt => {
                        tr!("Home altitude above sea level: the ground height there when home is moved (set on the map, dragged or its position typed)").into()
                    }
                    _ => String::new(),
                };
            }
            Line::Items(r) => r,
        };
        let rows = plan.doc(self.kind).rows();
        let i = main_row(rows, r);
        let Some(it) = rows.get(i) else { return String::new() };
        let ground = self.ground_marks(plan, r, col).map(|m| m.1);
        if let Some(why) = self.implied(plan, line, col) {
            return why;
        }
        if col.is_leg() {
            return match (col, self.leg(i)) {
                (Col::Leg, _) | (_, None) => String::new(),
                (Col::Angle, Some(l)) if l.terrain => self.terrain_angle(i, rows).1,
                (Col::Angle, Some(l)) if l.angle.is_none() => tr!("Can't compare these altitude frames").into(),
                (Col::Angle, _) => self.too_steep(i, rows).unwrap_or_else(|| leg_hint.into()),
                _ => leg_hint.into(),
            };
        }
        let survey = it.survey.is_some();
        let off = self.frame_off(plan, r);
        match col {
            Col::Idx if survey => tr!(
                "Items {firstItem}–{lastItem} (as sent to the vehicle). Drag to move the survey.",
                firstItem = r.start + 1,
                lastItem = r.end
            ),
            Col::Idx => {
                let hidden = self.hidden(it);
                let mut say = Vec::new();
                if r.len() > 1 {
                    say.push(tr!(
                        "Items {entryItem}–{loiterItem}: the waypoint MCS keeps for the tangent entry, then the loiter",
                        entryItem = r.start + 1,
                        loiterItem = r.end
                    ));
                }
                if !hidden.is_empty() {
                    say.push(format!("{}\n{}", tr!("Values not shown in the current columns:"), hidden.join("\n")));
                }
                say.join("\n")
            }
            Col::EntryTangent if takes_tangent_entry(it.item.command, self.family) => ENTRY_TANGENT.tr().into(),
            Col::Command if !survey => {
                catalog::command(it.item.command).map_or(tr!("Command not in MCS's list; parameters shown raw").into(), |c| c.description.into())
            }
            Col::Lat | Col::Lon if !survey && has_location(it) => position.into(),
            Col::Pos if !survey && has_location(it) => as_text(it.item.x, it.item.y),
            Col::Alt if survey => ground.unwrap_or_else(|| tr!("Altitude of every survey waypoint").into()),
            Col::Alt if has_alt(it) => ground.unwrap_or_else(|| tr!("Altitude").into()),
            Col::Alt => ground.unwrap_or_default(),
            Col::Frame if survey => [off.unwrap_or_default(), tr!("Altitude frame of every survey waypoint")]
                .join(" ")
                .trim()
                .into(),
            Col::Frame if has_alt(it) => {
                let stop = if self.stops(i) { SPLINE_STOP.tr() } else { "" };
                [off.unwrap_or_default(), stop].join(" ").trim().into()
            }
            Col::Field(f) if !survey => {
                let (Some(map), Some(def)) = (plan::mapping(it.item.command, f, self.family), FIELDS.iter().find(|d| d.id == f)) else {
                    return String::new();
                };
                if self.ignored(it, f) {
                    return ignored_radius(self.a.param("WP_LOITER_RAD"));
                }
                if let Some(g) = ground {
                    return format!("{g} ({})", def.hint);
                }

                match self.fallback(plan, i, f) {
                    Some(b) => tr!("{hint} (P{slot}). 0: shows {source}", hint = def.hint, slot = map.slot, source = b.source),
                    None if is_auto(f) || !map.choices.is_empty() => def.hint.into(),
                    None => format!("{} (P{})", def.hint, map.slot),
                }
            }
            _ => String::new(),
        }
    }

    /// A copter's spline path stops there for a change of frame.
    fn stops(&self, i: usize) -> bool {
        self.is_mission() && self.a.spline_stops.contains(&i)
    }

    /// Values a row has that no column shows.
    fn hidden(&self, it: &Item) -> Vec<String> {
        if self.facts.cols.contains(&Col::Raw(1)) {
            return Vec::new();
        }
        let maps = catalog::command(it.item.command).map_or(&[][..], |c| c.params);
        let own = |n: u8| maps.iter().find(|m| m.slot == n && m.vehicles & self.family != 0);
        let mut out = Vec::new();
        for n in 1..=4 {
            let v = raw(it, n);
            match own(n) {
                _ if v == 0.0 => {}
                Some(m) if self.facts.cols.contains(&Col::Field(m.field)) => {}
                Some(m) => {
                    let label = FIELDS.iter().find(|f| f.id == m.field).map_or(m.field, |f| f.label);
                    out.push(format!("{label}: {v}"));
                }
                None => out.push(tr!("P{s} = {v} (not used by this command on this vehicle; kept as-is)", s = n, v)),
            }
        }
        out
    }

    fn label(&self, col: Col) -> String {
        let u = &self.units;
        match col {
            Col::Idx => "#".into(),
            Col::Command if self.is_mission() => tr!("plan list: the mission (its commands)" => "Command").into(),
            Col::Command => tr!("Type").into(),
            Col::Polygon => tr!("mission table column: fence polygon number" => "Polygon").into(),
            // "Radius (m)" → "Radius (ft)".
            Col::Field(f) => {
                let label = FIELDS.iter().find(|d| d.id == f).map_or(f, |d| d.label);
                quantity(f).map_or(label.into(), |q| format!("{} ({})", label.split(" (").next().unwrap_or(label), u.label(q)))
            }
            Col::Lat => tr!("mission table column: latitude" => "Lat").into(),
            Col::Lon => tr!("mission table column: longitude" => "Lon").into(),
            Col::Pos => u.format.short().into(),
            Col::Alt => tr!("mission table column: altitude" => "Alt ({altUnit})", altUnit = u.label(Quantity::Alt)),
            Col::Frame => tr!("mission table column: altitude frame" => "Frame").into(),
            Col::Runway => tr!("mission table column: the runway whose approach the waypoint is held on" => "Runway").into(),
            Col::EntryTangent => tr!("mission table column" => "Entry tangent").into(),
            Col::Leg => tr!("mission table column: a leg between two waypoints" => "Leg").into(),
            Col::Dist => tr!("mission table column: leg distance" => "Dist ({distUnit})", distUnit = u.label(Quantity::Dist)),
            Col::Bearing => tr!("mission table column: leg bearing" => "Bearing (°)").into(),
            Col::Angle => tr!("mission table column: leg climb angle" => "Angle (°)").into(),
            Col::Raw(_) => col.key().unwrap_or_default().into(),
            Col::Actions | Col::Gap => String::new(),
        }
    }

    fn head_hint(&self, col: Col) -> String {
        match col {
            Col::Idx => tr!("Click a row to select it, Ctrl+click to add or remove one, Shift+click for a range, Ctrl+A for all. Shift / Ctrl+click in Command, a parameter, Alt or Frame also marks that column's cells in the selected rows: a value typed or picked in one goes to all of them. Drag a row's number to move it (with the other selected rows).")
                .into(),
            Col::Polygon => tr!("Which fence polygon this corner belongs to").into(),
            Col::Raw(_) => tr!("Raw MAVLink parameter").into(),
            Col::Field(f) => FIELDS.iter().find(|d| d.id == f).map_or(String::new(), |d| d.hint.into()),
            Col::Pos => tr!(
                "Position as {posLabel} (SETTINGS > General > Position). Right-click a cell to enter or copy it in another format.",
                posLabel = self.units.format.short()
            ),
            Col::Runway => tr!("Holds the waypoint on this runway's approach: it stays on the extended centerline, and goes with the runway").into(),
            Col::EntryTangent => ENTRY_TANGENT.tr().into(),
            Col::Leg => tr!("The leg's two waypoints").into(),
            Col::Dist => tr!("Distance from the previous waypoint").into(),
            Col::Bearing => tr!("Bearing from the previous waypoint (° true)").into(),
            Col::Angle => tr!("Climb angle from the previous waypoint (negative = descending)").into(),
            _ => tr!("Right-click a column for its menu").into(),
        }
    }

    /// Change one row's value in a column. False: refused.
    fn set(&self, plan: &mut Plan, key: Key, col: Col, v: f64, live: Option<u64>) -> bool {
        let alt = |v: f64| self.units.to_si(Quantity::Alt, v);
        let Key::Row(uid) = key else {
            return match col {
                Col::Lat => plan.edit_point(None, Some(v), None, None, live),
                Col::Lon => plan.edit_point(None, None, Some(v), None, live),
                Col::Alt => {
                    let (x, y) = plan.home().map_or((0.0, 0.0), |h| (h.x, h.y));
                    plan.set_home(x, y, Some(alt(v)), live);
                    true
                }
                _ => false,
            };
        };
        let doc = plan.doc(self.kind);
        let Some(it) = doc.row_of(uid).and_then(|i| doc.rows().get(i)).cloned() else {
            return false;
        };
        if let Some(attr) = col.leg_attr() {
            let v = if attr == LegAttr::Dist { self.units.to_si(Quantity::Dist, v) } else { v };
            return plan.edit_leg(uid, attr, v, live);
        }
        if let Some(id) = it.survey {
            plan.edit_survey(id, live, |s| match col {
                Col::Alt => s.settings.alt = alt(v),
                Col::Frame => s.settings.frame = v as u8,
                _ => {}
            });
            return true;
        }
        let point = self.is_mission() && has_location(&it);
        match col {
            Col::Lat if point => return plan.edit_point(Some(uid), Some(v), None, None, live),
            Col::Lon if point => return plan.edit_point(Some(uid), None, Some(v), None, live),
            Col::Alt if point => return plan.edit_point(Some(uid), None, None, Some(alt(v)), live),
            Col::Command => plan.set_command(self.kind, uid, v as u16, live),
            Col::Runway => {
                // On a selected row: every selected one.
                let sel = plan.selected();
                let uids = if sel.contains(&uid) { sel.clone() } else { BTreeSet::from([uid]) };
                return plan.hold_on_approach(&uids, (v >= 0.0).then_some(v as u32));
            }
            _ => plan.update(self.kind, uid, live, |m| match col {
                Col::Lat => m.x = v,
                Col::Lon => m.y = v,
                Col::Alt => m.z = alt(v),
                Col::Frame => m.frame = v as u8,
                Col::Raw(n) => *plan::slot(m, n) = v,
                Col::Field(f) => plan::set_field(m, f, field_unit(f, v).map_or(v, |q| self.units.to_si(q, v)), self.family),
                _ => {}
            }),
        }
        true
    }

    fn set_position(&self, plan: &mut Plan, key: Key, (lat, lon): geo::LatLon) -> bool {
        match key {
            Key::Home => plan.edit_point(None, Some(lat), Some(lon), None, None),
            Key::Row(uid) if self.is_mission() => plan.edit_point(Some(uid), Some(lat), Some(lon), None, None),
            Key::Row(uid) => {
                plan.update(self.kind, uid, None, |m| (m.x, m.y) = (lat, lon));
                true
            }
        }
    }

    fn line_of(&self, plan: &Plan, key: Key) -> Option<usize> {
        match key {
            Key::Home => self.is_mission().then_some(0),
            Key::Row(uid) => self.facts.line_of.get(plan.doc(self.kind).row_of(uid)?).copied(),
        }
    }

    fn key_of(&self, plan: &Plan, line: &Line) -> Option<Key> {
        match line {
            Line::Home => Some(Key::Home),
            Line::Items(r) => {
                let rows = plan.doc(self.kind).rows();
                rows.get(main_row(rows, r)).map(|r| Key::Row(r.uid))
            }
        }
    }
}

const ENTRY_TANGENT: Msg = msg!(
    "Fly into the loiter along its circle: MCS adds a waypoint before it, on the circle where the leg from the point before touches it going the \
     loiter's way round, and moves it with the loiter, its radius and direction"
);

const SPLINE_STOP: Msg = msg!(
    "The copter stops here: the altitude frame changes between Terrain and not, and ArduCopter can't fly a spline through that change. To fly \
     through, use Terrain on both sides, or Absolute / Relative on both."
);

fn ignored_radius(param: Option<f64>) -> String {
    match param {
        None => tr!("ArduPlane ignores a LOITER_TIME radius: it always flies WP_LOITER_RAD. Only the sign is used: negative = counter-clockwise, 0 or positive = WP_LOITER_RAD's direction. Enter 0 or WP_LOITER_RAD's value, negative for counter-clockwise.").into(),
        Some(r) if r < 0.0 => tr!(
            "ArduPlane ignores a LOITER_TIME radius: it always flies WP_LOITER_RAD ({loiterRad}). Only the sign is used: negative = counter-clockwise, 0 or positive = WP_LOITER_RAD's direction (counter-clockwise: it is negative). Enter 0 or WP_LOITER_RAD's value, negative for counter-clockwise.",
            loiterRad = r
        ),
        Some(r) => tr!(
            "ArduPlane ignores a LOITER_TIME radius: it always flies WP_LOITER_RAD ({loiterRad}). Only the sign is used: negative = counter-clockwise, 0 or positive = WP_LOITER_RAD's direction. Enter 0 or WP_LOITER_RAD's value, negative for counter-clockwise.",
            loiterRad = r
        ),
    }
}

fn raw(it: &Item, n: u8) -> f64 {
    let m = &it.item;
    match n {
        1 => m.param1,
        2 => m.param2,
        3 => m.param3,
        _ => m.param4,
    }
}

fn one_decimal(v: f64) -> String {
    format!("{:.1}", if v.abs() < 0.05 { 0.0 } else { v })
}

/// What a value typed in a column may be.
fn valid(col: Col, v: f64) -> bool {
    match col {
        Col::Lat => v.abs() <= 90.0,
        Col::Lon => v.abs() <= 180.0,
        Col::Dist => v > 0.0,
        Col::Angle => v.abs() < 89.0,
        _ => v.is_finite(),
    }
}

pub(super) fn pattern_name(p: SurveyPattern) -> &'static str {
    match p {
        SurveyPattern::Lines => tr!("survey pattern" => "Lines"),
        SurveyPattern::Crosshatch => tr!("survey pattern" => "Crosshatch"),
        SurveyPattern::Zigzag => tr!("survey pattern" => "Zigzag"),
        SurveyPattern::Concentric => tr!("Concentric rings"),
        SurveyPattern::Spiral => tr!("survey pattern" => "Spiral"),
        SurveyPattern::Sector => tr!("survey pattern" => "Sector"),
        SurveyPattern::Square => tr!("survey pattern" => "Expanding square"),
        SurveyPattern::Contour => tr!("survey pattern" => "Contour"),
        SurveyPattern::Loops => tr!("survey pattern" => "Loops"),
        SurveyPattern::Racetrack => tr!("survey pattern" => "Racetrack"),
        SurveyPattern::Figure8 => tr!("survey pattern" => "Figure 8"),
    }
}

/// Where everything is on the screen this frame.
struct Geometry {
    /// Of the whole table, its header at the top.
    origin: Pos2,
    /// The part in view.
    clip: Rect,
    /// (column, x from the origin, width)
    cols: Vec<(Col, f32, f32)>,
    width: f32,
    lines: usize,
}

impl Geometry {
    fn top(&self, line: usize) -> f32 {
        self.origin.y + HEAD + line as f32 * ROW
    }

    fn head(&self) -> Rect {
        Rect::from_min_size(pos2(self.origin.x, self.clip.top()), vec2(self.width, HEAD))
    }

    fn cell(&self, line: usize, col: Col) -> Option<Rect> {
        let (_, x, w) = self.cols.iter().find(|c| c.0 == col)?;
        let up = if col.is_leg() { ROW / 2.0 } else { 0.0 };
        Some(Rect::from_min_size(pos2(self.origin.x + x, self.top(line) - up), vec2(*w, ROW)))
    }

    fn col_at(&self, x: f32) -> Option<Col> {
        let x = x - self.origin.x;
        self.cols.iter().find(|c| x >= c.1 && x < c.1 + c.2).map(|c| c.0)
    }

    /// The line and column at a place below the header.
    fn at(&self, p: Pos2) -> Option<(usize, Col)> {
        let col = self.col_at(p.x)?;
        let up = if col.is_leg() { ROW / 2.0 } else { 0.0 };
        let line = ((p.y + up - self.origin.y - HEAD) / ROW).floor();
        (line >= 0.0 && (line as usize) < self.lines).then_some((line as usize, col))
    }

    /// The lines in view, and one more on each side.
    fn seen(&self) -> Range<usize> {
        let line = |y: f32| ((y - self.origin.y - HEAD) / ROW).floor();
        let first = (line(self.clip.top()) - 1.0).max(0.0) as usize;
        first..((line(self.clip.bottom()) + 2.0).max(0.0) as usize).min(self.lines)
    }
}

impl Table {
    /// What everything is drawn from, for the plan as it is now. It has places in the list of rows,
    /// and an edit may change how many there are (a survey's altitude, a tangent entry): after one,
    /// take a new one. Costs nothing while the plan is the same.
    fn cx<'a>(&mut self, ui: &Ui, plan: &Plan, kind: MissionKind, a: &'a Analysis) -> Cx<'a> {
        let units = units::of(ui.ctx());
        let raw = RAW.at(&self.copy).get();
        let revision = plan.doc(kind).revision;
        let of = key_hash((revision, kind as u8, plan.family, raw, format!("{units:?}"), a.revision));
        let facts = match &self.facts {
            Some(f) if f.of == of => f.clone(),
            _ => {
                let legs = match kind {
                    MissionKind::Mission if a.is_of(plan) => a.legs.clone(),
                    MissionKind::Mission => plan.legs(),
                    _ => Vec::new(),
                };
                let f = Arc::new(Facts::new(of, plan, kind, raw, &units, Arc::new(legs)));
                self.facts = Some(f.clone());
                f
            }
        };
        Cx {
            kind,
            family: plan.family,
            units,
            a,
            ground: a.ground(),
            facts,
        }
    }

    /// The whole of it, in the room there is.
    pub fn ui(&mut self, ui: &mut Ui, plan: &mut Plan, kind: MissionKind, a: &Analysis) {
        if self.multi.as_ref().is_some_and(|m| m.1 != *plan.doc(kind).selected()) {
            // Selected elsewhere (the map): what was typed is for the rows marked till now.
            let cx = self.cx(ui, plan, kind, a);
            self.finish(ui, plan, &cx, false);
            self.multi = None;
        }
        self.wheel(ui, plan, kind, a);
        // After what changes the plan before it is drawn.
        let cx = self.cx(ui, plan, kind, a);
        self.fit(ui, plan, &cx);

        let widths = WIDTHS.at(&self.copy).get();
        let mut x = 0.0;
        let mut cols = Vec::with_capacity(cx.facts.cols.len());
        for col in &cx.facts.cols {
            let w = match (col, col.key()) {
                (Col::Gap, _) => GAP,
                (Col::Leg, _) => LEG_NAME,
                (Col::Actions, _) => ACTIONS,
                (_, Some(k)) => widths.get(k).or(self.fit.get(k)).copied().unwrap_or(80.0),
                _ => 80.0,
            };
            cols.push((*col, x, w));
            x += w;
        }
        let lines = cx.facts.lines.len();
        let empty = plan.doc(kind).rows().is_empty();
        let height = HEAD + ROW * lines as f32 + if empty { 60.0 } else { 6.0 };
        // Scrolled to what was picked on the map.
        let anchor = plan.doc(kind).anchor;
        let to = anchor.filter(|a| self.seen != Some(*a)).and_then(|a| cx.line_of(plan, Key::Row(a)));
        self.seen = anchor;

        egui::ScrollArea::both().id_salt("rows").auto_shrink(false).show_viewport(ui, |ui, _| {
            let origin = ui.max_rect().min;
            ui.allocate_rect(Rect::from_min_size(origin, vec2(x, height)), Sense::hover());
            let g = Geometry {
                origin,
                clip: ui.clip_rect(),
                cols,
                width: x,
                lines,
            };
            if let Some(line) = to {
                // Clear of the header.
                let r = Rect::from_min_size(pos2(g.clip.left(), g.top(line) - HEAD), vec2(1.0, ROW + HEAD));
                ui.scroll_to_rect(r, None);
            }
            self.rows(ui, plan, &cx, &g);
            if empty {
                empty_text(ui, kind, pos2(g.clip.left() + 14.0, g.top(lines) + 14.0), g.clip.width() - 28.0);
            }
            let cx = self.cx(ui, plan, kind, a);
            self.head(ui, plan, &cx, &g);
        });
        let cx = self.cx(ui, plan, kind, a);
        self.pick_ui(ui, plan, &cx);
        if self.edit.as_ref().is_some_and(|e| !e.drawn) {
            // Scrolled out of view, or its row is gone.
            let cx = self.cx(ui, plan, kind, a);
            self.finish(ui, plan, &cx, false);
        }
    }

    // ------------------------------------------------------------ column widths

    fn text_width(&mut self, ui: &Ui, text: &str) -> f32 {
        let font = FontId::proportional(FONT);
        let glyphs = &mut self.glyphs;
        text.chars()
            .map(|c| *glyphs.entry(c).or_insert_with(|| ui.ctx().fonts_mut(|f| f.glyph_width(&font, c))))
            .sum()
    }

    /// Widths that fit what is in the columns, a moment after it last changed.
    fn fit(&mut self, ui: &Ui, plan: &Plan, cx: &Cx<'_>) {
        // The autopilot's values and the ground's change what is shown too.
        let of = key_hash((cx.facts.of, cx.ground.loading));
        if self.fit_of == Some(of) {
            return;
        }
        let now = ui.input(|i| i.time);
        if self.fit_of.is_some() {
            match self.fit_due {
                Some((o, at)) if o == of => {
                    if now < at {
                        return ui.ctx().request_repaint_after_secs((at - now) as f32);
                    }
                }
                _ => {
                    self.fit_due = Some((of, now + FIT_AFTER));
                    ui.ctx().request_repaint_after_secs(FIT_AFTER as f32);
                    // A new column can't wait.
                    if cx.facts.cols.iter().filter_map(|c| c.key()).all(|k| self.fit.contains_key(k)) {
                        return;
                    }
                }
            }
        }
        (self.fit_of, self.fit_due) = (Some(of), None);
        for col in &cx.facts.cols {
            let Some(key) = col.key() else { continue };
            let lock = if cx.facts.locks.iter().any(|l| Some(l.0) == col.lock() && l.2 > 0) {
                LOCK
            } else {
                0.0
            };
            let (first, second) = head_lines(&cx.label(*col));
            let name = self.text_width(ui, &first).max(self.text_width(ui, &second));
            let mut need = name * 1.06 + 14.0 + lock;
            if *col == Col::Frame && cx.facts.frame.0 {
                let shown = cx.facts.frame.1.map_or(tr!("altitude frames that differ" => "Mixed").into(), frame_name);
                need = need.max(self.text_width(ui, &shown) + 28.0);
            }
            for line in &cx.facts.lines {
                let more = if col.is_leg() { 12.0 } else { 0.0 };
                let w = match cx.body(plan, line, *col) {
                    Body::Blank | Body::Na | Body::Check(_) => continue,
                    Body::Text(t) if *col == Col::Idx => {
                        let hidden = match line {
                            Line::Items(r) => {
                                let last = plan.doc(cx.kind).rows().get(r.clone()).and_then(<[_]>::last);
                                last.is_some_and(|it| it.survey.is_none() && !cx.hidden(it).is_empty())
                            }
                            _ => false,
                        };
                        self.text_width(ui, &t) + 20.0 + if hidden { 24.0 } else { 0.0 }
                    }
                    Body::Text(t) => self.text_width(ui, &t) + 14.0 + more,
                    Body::Number(n) => self.text_width(ui, &n.shown) + 18.0 + more + lock,
                    Body::Position(t) => self.text_width(ui, &t) + 18.0 + lock,
                    Body::Pick(t, _) => self.text_width(ui, &t) + 30.0,
                };
                need = need.max(w);
            }
            self.fit.insert(key, need.ceil().clamp(28.0, 600.0));
        }
    }

    // ------------------------------------------------------------ editing

    fn live(&self) -> Option<u64> {
        Some(key_hash(("table", &self.copy, self.step)))
    }

    /// This cell and others are edited together.
    fn in_multi(&self, key: Key, col: Col) -> bool {
        matches!((&self.multi, key), (Some((c, uids)), Key::Row(uid)) if *c == col && uids.contains(&uid))
    }

    /// A cell's new value: its row's, or that of all cells edited together (one undo step). `from`:
    /// a tick of the wheel, by which each of them moves. False: this row's was refused.
    fn commit(&mut self, plan: &mut Plan, cx: &Cx<'_>, key: Key, col: Col, v: f64, from: Option<f64>) -> bool {
        let live = self.live();
        if !self.in_multi(key, col) {
            return cx.set(plan, key, col, v, live);
        }
        let marked = self.multi.as_ref().map(|m| m.1.clone()).unwrap_or_default();
        let uids: Vec<Uid> = plan.doc(cx.kind).rows().iter().map(|r| r.uid).filter(|u| marked.contains(u)).collect();
        let mut ok = true;
        for uid in uids {
            // As it is now: an altitude solved round locks may have moved it.
            let doc = plan.doc(cx.kind);
            let Some(i) = doc.row_of(uid).filter(|i| doc.rows().get(*i).is_some_and(|r| !is_made(r))) else {
                continue;
            };
            let value = match cx.body(plan, &Line::Items(i..i + 1), col) {
                Body::Number(n) => from.map_or(v, |from| ((n.value + v - from) * 1e10).round() / 1e10),
                Body::Pick(..) => v,
                _ => continue,
            };
            let done = cx.set(plan, Key::Row(uid), col, value, live);
            if Key::Row(uid) == key {
                ok = done;
            }
        }
        ok
    }

    fn start(&mut self, ui: &Ui, plan: &mut Plan, cx: &Cx<'_>, key: Key, col: Col, format: Option<Format>) {
        self.finish(ui, plan, cx, false);
        let cx = &self.cx(ui, plan, cx.kind, cx.a);
        let Some(line) = cx.line_of(plan, key).and_then(|l| cx.facts.lines.get(l)) else {
            return;
        };
        let text = match cx.body(plan, line, col) {
            _ if format.is_some() => {
                let at = position_of(plan, cx.kind, key);
                coords::format(at.0, at.1, 7, format.unwrap_or_default())
            }
            Body::Number(n) => trimmed(n.value, n.decimals),
            Body::Position(t) => t,
            _ => return,
        };
        self.edit = Some(Edit {
            id: egui::Id::NULL,
            key,
            col,
            format: format.or((col == Col::Pos).then_some(cx.units.format)),
            initial: text.clone(),
            text,
            typed: false,
            new: true,
            wheeled: None,
            drawn: true,
        });
    }

    /// The editing is over: take the value, unless it was given up.
    fn finish(&mut self, ui: &Ui, plan: &mut Plan, cx: &Cx<'_>, cancel: bool) {
        let Some(e) = self.edit.take() else { return };
        let changed = e.text.trim() != e.initial.trim() || (e.typed && self.in_multi(e.key, e.col));
        if !cancel && changed {
            self.step += 1;
            let ok = match e.format {
                Some(f) => coords::parse(&e.text, Some(f)).is_some_and(|at| cx.set_position(plan, e.key, at)),
                None => parse_number(&e.text)
                    .filter(|v| valid(e.col, *v))
                    .is_some_and(|v| self.commit(plan, cx, e.key, e.col, v, None)),
            };
            if !ok {
                self.refuse(ui, e.key, e.col);
            }
        }
        plan.end_live();
    }

    fn refuse(&mut self, ui: &Ui, key: Key, col: Col) {
        self.bad = Some((key, col, ui.input(|i| i.time) + BAD));
        ui.ctx().request_repaint_after_secs(BAD as f32);
    }

    /// The wheel over the number being edited steps it; the table doesn't scroll.
    fn wheel(&mut self, ui: &Ui, plan: &mut Plan, kind: MissionKind, a: &Analysis) {
        let Some(e) = self.edit.as_ref().filter(|e| e.format.is_none() && !e.new) else {
            return;
        };
        let (key, col) = (e.key, e.col);
        let over = ui.ctx().read_response(e.id).is_some_and(|r| r.contains_pointer() && r.has_focus());
        if !over {
            return;
        }
        let ticks = units::wheel_ticks(ui);
        let now = ui.input(|i| i.time);
        for (up, m) in ticks {
            let cx = &self.cx(ui, plan, kind, a);
            let Some(line) = cx.line_of(plan, key).and_then(|l| cx.facts.lines.get(l)) else {
                return;
            };
            let Body::Number(n) = cx.body(plan, line, col) else { return };
            let Some(e) = &self.edit else { return };
            let last = e.wheeled.filter(|w| now - w.1 < WHEEL_BURST && w.2 == plan.revision);
            let typed = (e.text.trim() != e.initial.trim()).then(|| parse_number(&e.text)).flatten();
            let from = last.map(|w| w.0).or(typed).unwrap_or(n.value);
            let mut v = units::wheeled(from, n.step, n.scaled, up, m);
            if n.wraps {
                v = v.rem_euclid(360.0);
            }
            if last.is_none() {
                plan.end_live();
                self.step += 1;
            }
            if !valid(col, v) || !self.commit(plan, cx, key, col, v, Some(from)) {
                self.refuse(ui, key, col);
                return;
            }
            if let Some(e) = &mut self.edit {
                e.wheeled = Some((v, now, plan.revision));
                e.text = trimmed(v, n.decimals);
                // Taken already: leaving the field doesn't take it again.
                e.initial.clone_from(&e.text);
                e.typed = false;
                units::select_all(ui.ctx(), e.id);
            }
        }
    }

    fn field_id(&self, ui: &Ui) -> egui::Id {
        ui.scope_id().with(("cell", &self.copy))
    }

    /// The field over the cell being edited.
    fn field(&mut self, ui: &mut Ui, plan: &mut Plan, cx: &Cx<'_>, g: &Geometry, id: egui::Id) {
        let t = theme::of(ui.ctx());
        let Some(e) = &mut self.edit else { return };
        e.drawn = false;
        let (key, col) = (e.key, e.col);
        let Some(line) = cx.line_of(plan, key) else { return };
        let Some(mut r) = g.cell(line, col) else { return };
        if e.format.is_some() && col == Col::Lat {
            r.max.x = g.cell(line, Col::Lon).map_or(r.max.x, |l| l.max.x);
        }
        // Under the header or out of view: as if it was left.
        let body = g.clip.with_min_y(g.clip.top() + HEAD);
        if !body.expand(1.0).contains(r.center()) && !e.new {
            return;
        }
        e.drawn = true;
        e.id = id;
        let locked = cx.facts.lines.get(line).and_then(|l| cx.lock(plan, l, col));
        let mut r = r.shrink2(if col.is_leg() { vec2(3.0, 2.0) } else { vec2(2.0, 2.0) });
        ui.painter().rect(r, 3.0, t.bg_input, Stroke::new(1.0, t.accent), StrokeKind::Inside);
        if locked.is_some() {
            r.min.x += LOCK - 2.0;
        }
        // Tab goes to the next cell that can be typed in.
        let tab = ui.input_mut(|i| {
            let back = i.consume_key(egui::Modifiers::SHIFT, egui::Key::Tab);
            (back || i.consume_key(egui::Modifiers::NONE, egui::Key::Tab)).then_some(back)
        });
        let hint = match e.format {
            Some(Format::Dms) => r#"41°51'33.8"N 87°36'30.6"W"#,
            Some(Format::Utm) => "16T 449494 4634344",
            Some(Format::Mgrs) => "16T DM 49494 34344",
            _ => tr!("position format hint: latitude, longitude" => "lat, lon"),
        };
        let edit = egui::TextEdit::singleline(&mut e.text)
            .id(id)
            .frame(egui::Frame::NONE)
            .margin(egui::Margin::symmetric(4, 0))
            .font(FontId::proportional(FONT))
            .align(egui::Align2::RIGHT_CENTER)
            .hint_text(if e.format.is_some() { hint } else { "" });
        let response = ui.put(r, edit);
        if response.changed() {
            (e.typed, e.wheeled) = (true, None);
        }
        if std::mem::take(&mut e.new) {
            response.request_focus();
            units::select_all(ui.ctx(), id);
            return;
        }
        if let Some(back) = tab {
            self.finish(ui, plan, cx, false);
            let cx = &self.cx(ui, plan, cx.kind, cx.a);
            if let Some((key, col)) = self.next(plan, cx, key, col, back) {
                self.start(ui, plan, cx, key, col, None);
            }
        } else if !response.has_focus() {
            let cancel = ui.input(|i| i.key_pressed(egui::Key::Escape));
            self.finish(ui, plan, cx, cancel);
        }
    }

    /// The next cell with a number, row after row.
    fn next(&self, plan: &Plan, cx: &Cx<'_>, key: Key, col: Col, back: bool) -> Option<(Key, Col)> {
        let (cols, lines) = (&cx.facts.cols, &cx.facts.lines);
        let n = cols.len();
        let mut at = cx.line_of(plan, key)? * n + cols.iter().position(|c| *c == col)?;
        loop {
            at = if back { at.checked_sub(1)? } else { at + 1 };
            let line = lines.get(at / n)?;
            let col = *cols.get(at % n)?;
            if matches!(cx.body(plan, line, col), Body::Number(_) | Body::Position(_)) {
                return Some((cx.key_of(plan, line)?, col));
            }
        }
    }
}

fn position_of(plan: &Plan, kind: MissionKind, key: Key) -> geo::LatLon {
    match key {
        Key::Home => plan.home().map_or((0.0, 0.0), |h| (h.x, h.y)),
        Key::Row(uid) => {
            let doc = plan.doc(kind);
            doc.row_of(uid).and_then(|i| doc.rows().get(i)).map_or((0.0, 0.0), |r| r.at())
        }
    }
}

/// A column's name on up to two lines, broken where the longer of them is shortest.
fn head_lines(name: &str) -> (String, String) {
    let len = |s: &str| s.chars().count();
    name.match_indices(' ')
        .filter_map(|(at, _)| name.get(..at).zip(name.get(at + 1..)))
        .min_by_key(|(a, b)| len(a).max(len(b)))
        .map_or((name.into(), String::new()), |(a, b)| (a.into(), b.into()))
}

fn empty_text(ui: &mut Ui, kind: MissionKind, at: Pos2, width: f32) {
    let read = bold(tr!("button: read from the vehicle" => "Read"));
    let open = bold(tr!("File > Open mission"));
    let import = bold(tr!("File > Import"));
    let text = match (kind, edition() == Edition::Planner) {
        (MissionKind::Mission, false) => tr!("Pick Waypoint in the map's tools and click the map, or use {read} / {open}.", read, open),
        (MissionKind::Mission, true) => tr!("Pick Waypoint in the map's tools and click the map, or use {open}.", open),
        (MissionKind::Fence, false) => tr!(
            "No fence. Pick a shape in the MISSION map's toolbar and click the map (a polygon gets a corner per click), or use {read} / {open} / {import}.",
            read,
            open,
            import
        ),
        (MissionKind::Fence, true) => tr!(
            "No fence. Pick a shape in the MISSION map's toolbar and click the map (a polygon gets a corner per click), or use {open} / {import}.",
            open,
            import
        ),
        (MissionKind::Rally, false) => tr!(
            "No rally points. Pick Rally point in the map's tools and click the map, or use {read} / {open}.",
            read,
            open
        ),
        (MissionKind::Rally, true) => tr!("No rally points. Pick Rally point in the map's tools and click the map, or use {open}.", open),
    };
    let mut job = rich(ui, &text);
    job.wrap.max_width = width.max(80.0);
    let galley = ui.painter().layout_job(job);
    ui.painter().galley(at, galley, theme::of(ui.ctx()).text_muted);
}
