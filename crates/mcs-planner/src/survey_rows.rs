//! A survey in the mission is one block of rows (one row in the table), made from its area and
//! settings, never edited one by one (src/mission/surveyRows.ts, and what is pure of
//! surveyStore.ts). After every edit `surveys_in_mission` then `normalize_survey_rows` keep each
//! block whole and as its survey makes it: rows inserted inside a block go after it, a block
//! reordered or partly deleted is made again, and a survey whose settings changed (or whose block
//! now comes after another waypoint, for a start "nearest the waypoint before it") gets its new
//! rows where the block is. Uids are kept in order, so selection and DO_JUMP targets follow.
//! A survey is part of the mission while it exists: it goes in as soon as it has a path, and goes
//! when its rows are deleted.

use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::rc::Rc;

use mcs_geo::simplify::{douglas_peucker, douglas_peucker_ring};
use mcs_mission::MissionItem;
use mcs_mission::kml::Shape;
use mcs_mission::mav_cmd::NAV_LOITER_TURNS as LOITER_TURNS;
use mcs_mission::mission_commands::PLANE;
use mcs_mission::missionfile::{MapOverlay, Survey, SurveyCircle, SurveyLine, SurveyPattern, SurveySettings, SurveyStart};

use super::geo::{distance_m, home_set};
use super::survey::{
    DEFAULT_CIRCLE_SPACING, DEFAULT_RADIUS, DEFAULT_WIDTH, MIN_TURN_RADIUS, Maker, Point, SurveyPath, circle_area, default_settings, ends_only, is_grid,
    is_loiter_track, is_rings, line_area, line_items, loiter_flies, loop_items, path_for, racetrack_items, radius_to, ring_items, survey_handles, survey_items,
};
use crate::plan::{Item, Uid, get_field, has_position, set_field};

/// What the rows of a survey are made with: the vehicle family, a waypoint with the plan's creation
/// defaults, and a new uid.
pub struct RowMaker<'a> {
    pub family: u8,
    pub waypoint: &'a dyn Fn(f64, f64) -> MissionItem,
    pub new_uid: &'a mut dyn FnMut() -> Uid,
    /// WP_LOITER_RAD (m): the tightest a plane is turned by rings, spirals and line ends, unless the
    /// survey has its own.
    pub loiter_radius: f64,
}

impl RowMaker<'_> {
    fn row(&mut self, item: MissionItem, uid: Option<Uid>, survey: u32) -> Item {
        let uid = uid.unwrap_or_else(|| (self.new_uid)());
        Item {
            uid,
            item,
            locks: Vec::new(),
            survey: Some(survey),
            runway: None,
            tangent_entry: false,
            entry_point: false,
            poly: None,
        }
    }
}

/// Paths last made: a survey not changed and not moved isn't worked out again on every edit.
const KEPT_PATHS: usize = 32;
struct Kept {
    survey: Survey,
    from: Option<Point>,
    path: Rc<SurveyPath>,
}
thread_local! {
    static PATHS: RefCell<Vec<Kept>> = const { RefCell::new(Vec::new()) };
}

/// `path_for`, kept for the surveys worked with last.
pub fn kept_path(v: &Survey, from: Option<Point>) -> Rc<SurveyPath> {
    let same =
        |k: &Kept| k.from == from && k.survey.settings == v.settings && k.survey.area == v.area && k.survey.circle == v.circle && k.survey.line == v.line;
    PATHS.with_borrow_mut(|kept| {
        let hit = match kept.iter().position(same) {
            Some(i) => kept.remove(i),
            None => Kept {
                survey: v.clone(),
                from,
                path: Rc::new(path_for(v, from)),
            },
        };
        let path = hit.path.clone();
        kept.insert(0, hit);
        kept.truncate(KEPT_PATHS);
        path
    })
}

/// The mission items survey `v` makes when flown from `from` (empty: no path).
pub fn survey_row_items(v: &Survey, from: Option<Point>, mk: &RowMaker) -> Vec<MissionItem> {
    let path = kept_path(v, from);
    let s = &v.settings;
    let make = Maker {
        s,
        family: mk.family,
        waypoint: mk.waypoint,
    };
    // Loops, rings and spirals over a circle, and the turns between lines can be a plane's loiters;
    // other vehicles (no exit tangent, PX4 among them) fly them by waypoints.
    let by_loiter = mk.family == PLANE && s.loiter_turns;
    // A radius of 0 or ±1 in an item is WP_LOITER_RAD's.
    let tightest = if s.turn_radius > 0.0 {
        s.turn_radius.max(MIN_TURN_RADIUS)
    } else {
        mk.loiter_radius
    };
    match (&v.line, &v.circle) {
        (Some(l), _) if is_loiter_track(s.pattern) => racetrack_items(&path.loiters, l.width, &make, from),
        (Some(l), _) if by_loiter && s.pattern == SurveyPattern::Loops && loiter_flies(l.width / 2.0 - s.margin.max(0.0), MIN_TURN_RADIUS) => {
            loop_items(&path.loiters, &path.lead, l.width, &make, from)
        }
        (_, Some(c)) if by_loiter && is_rings(s.pattern) && !path.points.is_empty() => ring_items(c, &make, from, tightest),
        _ if by_loiter && !path.lines.is_empty() => line_items(&path.lines, &make, tightest),
        _ => survey_items(&path.points, s, mk.family, mk.waypoint),
    }
}

fn position(it: &MissionItem) -> Option<Point> {
    has_position(it).then_some([it.x, it.y])
}

/// The point flown from just before position `at` of the mission: the waypoint before it, or home.
pub fn point_before(home: Option<&MissionItem>, items: &[Item], at: usize) -> Option<Point> {
    let before = items.iter().take(at).rev().find_map(|i| position(&i.item));
    before.or_else(|| home_set(home).map(|h| [h.x, h.y]))
}

/// Where a survey not in the mission goes: after the selected row (after its block, for a survey's
/// row), else at the end.
pub fn insert_at(items: &[Item], selected: Option<Uid>) -> usize {
    let Some(sel) = selected.and_then(|u| items.iter().position(|i| i.uid == u)) else {
        return items.len();
    };
    let survey = items.get(sel).and_then(|i| i.survey);
    let rest = items.iter().skip(sel + 1);
    sel + 1 + rest.take_while(|i| i.survey.is_some() && i.survey == survey).count()
}

/// The plan after an edit with every survey part of the mission.
pub struct InMission {
    pub items: Vec<Item>,
    pub surveys: Vec<Survey>,
    /// The rows of the survey last put in, to select (its first is the anchor); empty: none was,
    /// the selection stays.
    pub added: Vec<Uid>,
}

/// Every survey as part of the mission, after an edit that left `items` and `surveys`: a survey
/// whose rows the edit took away (deleted, cleared: `prev_items` had them) goes with them, and one
/// not in the mission that has a path now goes in, after the selected row, else at the end.
pub fn surveys_in_mission(
    prev_items: &[Item],
    home: Option<&MissionItem>,
    mut items: Vec<Item>,
    mut surveys: Vec<Survey>,
    selected: Option<Uid>,
    mk: &mut RowMaker,
) -> InMission {
    let ids = |items: &[Item]| items.iter().filter_map(|i| i.survey).collect::<HashSet<u32>>();
    let mut added = Vec::new();
    if !surveys.is_empty() {
        let (had, has) = (ids(prev_items), ids(&items));
        surveys.retain(|v| has.contains(&v.id) || !had.contains(&v.id));
        for v in surveys.iter().filter(|v| !has.contains(&v.id)) {
            let at = insert_at(&items, added.first().copied().or(selected));
            let made = survey_row_items(v, point_before(home, &items, at), mk);
            if made.is_empty() {
                continue;
            }
            let rows: Vec<Item> = made.into_iter().map(|w| mk.row(w, None, v.id)).collect();
            added = rows.iter().map(|r| r.uid).collect();
            items.splice(at..at, rows);
        }
    }
    InMission { items, surveys, added }
}

/// The mission's items with every survey block whole, in place (where its first row is) and as its
/// survey makes it now. Rows of a survey that no longer exists become plain rows. A survey with no
/// path (fewer than 3 corners, too many waypoints) keeps the waypoints it has. Rows that don't
/// change come back equal, with their uids.
pub fn normalize_survey_rows(home: Option<&MissionItem>, items: Vec<Item>, surveys: &[Survey], mk: &mut RowMaker) -> Vec<Item> {
    if items.iter().all(|i| i.survey.is_none()) {
        return items;
    }
    let by_id: HashMap<u32, &Survey> = surveys.iter().map(|v| (v.id, v)).collect();
    let mut blocks: HashMap<u32, Vec<Item>> = HashMap::new();
    // What stays where it is: plain rows, and each survey at its first row.
    enum Slot<'a> {
        Row(Item),
        Block(&'a Survey),
    }
    let mut slots = Vec::with_capacity(items.len());
    for it in items {
        match it.survey.and_then(|id| by_id.get(&id)) {
            None => slots.push(Slot::Row(Item { survey: None, ..it })),
            Some(v) => {
                let block = blocks.entry(v.id).or_default();
                if block.is_empty() {
                    slots.push(Slot::Block(v));
                }
                block.push(it);
            }
        }
    }
    let mut from = point_before(home, &[], 0);
    let mut out = Vec::new();
    for slot in slots {
        let first = out.len();
        match slot {
            Slot::Row(it) => out.push(it),
            Slot::Block(v) => {
                let old = blocks.remove(&v.id).unwrap_or_default();
                let mut want = survey_row_items(v, from, mk);
                // Rows with loiters stay as they are but for the altitude: they aren't waypoints to
                // make again.
                let loiters = is_loiter_track(v.settings.pattern) || old.iter().any(|r| r.item.command == LOITER_TURNS);
                if want.is_empty() && !loiters {
                    // No path now: its last waypoints stay where they are, with the altitude, frame
                    // and camera it has now.
                    let kept: Vec<Point> = old.iter().filter_map(|r| position(&r.item)).collect();
                    want = survey_items(&kept, &v.settings, mk.family, mk.waypoint);
                }
                if want.is_empty() {
                    out.extend(old.into_iter().map(|mut r| {
                        if has_position(&r.item) {
                            (r.item.z, r.item.frame) = (v.settings.alt, v.settings.frame);
                        }
                        r
                    }));
                } else {
                    let mut old = old.into_iter();
                    for mut w in want {
                        let old = old.next();
                        // Its own DO_JUMP's target is the block's place (`survey_jumps`), not part of
                        // what it makes.
                        if let Some(to) = old.as_ref().and_then(|o| get_field(&o.item, "jumpTo", mk.family)) {
                            set_field(&mut w, "jumpTo", to, mk.family);
                        }
                        out.push(match old {
                            Some(o) if o.item == w => o,
                            o => mk.row(w, o.map(|o| o.uid), v.id),
                        });
                    }
                }
            }
        }
        from = out.iter().skip(first).rev().find_map(|r: &Item| position(&r.item)).or(from);
    }
    out
}

/// Each survey's own DO_JUMP (a racetrack's laps) goes back to its block's first loiter, else its
/// first row, wherever the block is now; right after a loiter (a racetrack that starts on its first
/// leg, its first loiter flown at the end of each lap: `racetrack_items`), to the block's second
/// waypoint.
pub fn survey_jumps(items: &mut [Item], family: u8) {
    #[derive(Default)]
    struct Block {
        first: usize,
        loiter: Option<usize>,
        /// Its waypoints: how many, and the second.
        seen: usize,
        second: Option<usize>,
    }
    let mut blocks: HashMap<u32, Block> = HashMap::new();
    for (i, it) in items.iter().enumerate() {
        let Some(id) = it.survey else { continue };
        let b = blocks.entry(id).or_insert(Block {
            first: i,
            ..Default::default()
        });
        if it.item.command == LOITER_TURNS {
            b.loiter.get_or_insert(i);
        }
        if has_position(&it.item) {
            b.seen += 1;
            if b.seen == 2 {
                b.second = Some(i);
            }
        }
    }
    // The survey and command of the row before.
    let mut row_before = None;
    for it in items {
        let before = row_before.replace((it.survey, it.item.command));
        let Some((id, b)) = it.survey.and_then(|id| Some((id, blocks.get(&id)?))) else {
            continue;
        };
        let after_loiter = before == Some((Some(id), LOITER_TURNS));
        let to = b.second.filter(|_| after_loiter).or(b.loiter).unwrap_or(b.first);
        // The list's first row is 1.
        set_field(&mut it.item, "jumpTo", (to + 1) as f64, family);
    }
}

/// `uids` with every survey block they touch taken whole (a survey is selected, moved and deleted
/// as one row).
pub fn with_whole_blocks(items: &[Item], uids: &BTreeSet<Uid>) -> BTreeSet<Uid> {
    let groups: HashSet<u32> = items.iter().filter(|i| uids.contains(&i.uid)).filter_map(|i| i.survey).collect();
    let more = items.iter().filter(|i| i.survey.is_some_and(|g| groups.contains(&g))).map(|i| i.uid);
    uids.iter().copied().chain(more).collect()
}

/// One way to fly a survey for the shortest route (`mission::route`): where it is entered and left,
/// the length flown inside it, and the start corner that flies it that way (None: rings and
/// spirals, which join where they are nearest the point before, and a sector or square search,
/// which starts at its center).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SurveyWay {
    pub entry: (f64, f64),
    pub exit: (f64, f64),
    pub length: f64,
    pub start: Option<SurveyStart>,
}

/// Most ways tried for rings (entries spread around the outer ring).
const RING_WAYS: usize = 8;

/// The ways survey `v` can be flown: lines, crosshatch and zigzag from each start corner (only the
/// one set, when one is; loops from either end), rings entered at up to RING_WAYS corners of the
/// first ring, a spiral from near as many corners of the area, a sector or square search its one
/// way. Empty: no path.
pub fn survey_ways(v: &Survey) -> Vec<SurveyWay> {
    let way = |points: &[Point], start| {
        let ll = |p: &Point| (p[0], p[1]);
        let length = points.array_windows().map(|[a, b]| distance_m(ll(a), ll(b))).sum();
        Some(SurveyWay {
            entry: ll(points.first()?),
            exit: ll(points.last()?),
            length,
            start,
        })
    };
    // From near corners spread evenly round `ring`.
    let round = |ring: &[Point]| {
        let n = ring.len().min(RING_WAYS);
        let corners = (0..n).filter_map(|k| ring.get(k * ring.len() / n));
        corners.filter_map(|p| way(&path_for(v, Some(*p)).points, None)).collect()
    };
    let s = &v.settings;
    match s.pattern {
        SurveyPattern::Concentric => {
            let pts = path_for(v, None).points;
            // The first ring: up to where it closes.
            let end = pts.iter().skip(1).position(|p| Some(p) == pts.first()).map_or(pts.len(), |i| i + 1);
            round(pts.get(..end).unwrap_or(&pts))
        }
        SurveyPattern::Spiral => round(&v.area),
        p if is_grid(p) || ends_only(p) => {
            let starts: &[u8] = match s.start {
                SurveyStart::Corner(c) => &[c],
                SurveyStart::Auto if ends_only(p) => &[0, 2],
                SurveyStart::Auto => &[0, 1, 2, 3],
            };
            let mut v = v.clone();
            let from = |c: &u8| {
                v.settings.start = SurveyStart::Corner(*c);
                way(&path_for(&v, None).points, Some(v.settings.start))
            };
            starts.iter().filter_map(from).collect()
        }
        _ => way(&path_for(v, None).points, None).into_iter().collect(),
    }
}

// ---------------------------------------------------------------- the surveys

/// Where the survey's block starts in the mission; None: not in it.
pub fn block_start(items: &[Item], id: u32) -> Option<usize> {
    items.iter().position(|i| i.survey == Some(id))
}

/// The survey's path as it is flown where it is (in the mission) or would go.
pub fn path_of(v: &Survey, home: Option<&MissionItem>, items: &[Item], selected: Option<Uid>) -> Rc<SurveyPath> {
    let at = block_start(items, v.id).unwrap_or_else(|| insert_at(items, selected));
    kept_path(v, point_before(home, items, at))
}

/// Highest survey id.
const MAX_ID: u32 = 1_000_000_000;

/// The id of a new survey, within 1..=MAX_ID: past the highest, else the lowest free.
pub fn new_id(surveys: &[Survey]) -> u32 {
    let next = surveys.iter().map(|v| v.id).max().unwrap_or(0).saturating_add(1);
    if next <= MAX_ID {
        return next;
    }
    let ids: HashSet<u32> = surveys.iter().map(|v| v.id).collect();
    (1..=MAX_ID).find(|id| !ids.contains(id)).unwrap_or(MAX_ID)
}

/// "Survey 1", or the first number no other survey has.
pub fn new_name(surveys: &[Survey]) -> String {
    let free = |name: &String| surveys.iter().all(|v| v.name != *name);
    (1..).map(|n: u32| format!("Survey {n}")).find(free).unwrap_or_default()
}

/// A new survey with this area (may be empty: drawn next) and the plan's default altitude and frame.
pub fn new_survey(surveys: &[Survey], area: Vec<Point>, alt: f64, frame: u8) -> Survey {
    Survey {
        id: new_id(surveys),
        name: new_name(surveys),
        area,
        circle: None,
        line: None,
        settings: default_settings(alt, frame),
        hidden: false,
        locked: false,
    }
}

/// A new circular survey round a point. It starts as a sector search, the pattern made for a point;
/// any other can be picked.
pub fn new_circle_survey(surveys: &[Survey], [lat, lon]: Point, alt: f64, frame: u8) -> Survey {
    let circle = SurveyCircle {
        lat,
        lon,
        radius: DEFAULT_RADIUS,
    };
    let settings = SurveySettings {
        pattern: SurveyPattern::Sector,
        spacing: DEFAULT_CIRCLE_SPACING,
        ..default_settings(alt, frame)
    };
    Survey {
        circle: Some(circle),
        settings,
        ..new_survey(surveys, circle_area(&circle), alt, frame)
    }
}

/// Most points of a line a survey starts with (our choice). A recorded track has thousands: every pass
/// has a waypoint for each, and working them out grows with their square.
const MAX_LINE_POINTS: usize = 300;

/// A line of more than that, without the points nearest to the line through the others.
fn thinned(points: Vec<Point>) -> Vec<Point> {
    if points.len() <= MAX_LINE_POINTS {
        return points;
    }
    let all: Vec<_> = points.iter().map(|p| ((p[0], p[1]), 0.0)).collect();
    // What a GPS receiver is off by anyway, first. Then always from that line, so the most it is off by
    // doesn't add up; from `all`, the ends of its runs alone could be too many.
    let mut off = 2.0;
    let near = douglas_peucker(&all, off);
    let mut line = near.clone();
    while line.len() > MAX_LINE_POINTS && off < 1e6 {
        off *= 1.5;
        line = douglas_peucker(&near, off);
    }
    line.into_iter().map(|((lat, lon), _)| [lat, lon]).collect()
}

/// A new survey along a line (its next points are drawn, its width set in the editor).
pub fn new_line_survey(surveys: &[Survey], points: Vec<Point>, alt: f64, frame: u8) -> Survey {
    let line = SurveyLine {
        points: thinned(points),
        width: DEFAULT_WIDTH,
    };
    let settings = SurveySettings {
        spacing: DEFAULT_CIRCLE_SPACING,
        ..default_settings(alt, frame)
    };
    Survey {
        settings,
        area: line_area(&line),
        line: Some(line),
        ..new_survey(surveys, Vec::new(), alt, frame)
    }
}

/// Change a circular survey's center or radius; its area follows. False: it isn't one.
pub fn set_circle(v: &mut Survey, change: impl FnOnce(&mut SurveyCircle)) -> bool {
    let Some(c) = &mut v.circle else { return false };
    change(c);
    v.area = circle_area(c);
    true
}

/// Change a survey line's points or width; its area follows. False: it doesn't follow a line.
pub fn set_line(v: &mut Survey, change: impl FnOnce(&mut SurveyLine)) -> bool {
    let Some(l) = v.line.as_mut().filter(|_| v.circle.is_none()) else {
        return false;
    };
    change(l);
    v.area = line_area(l);
    true
}

/// Fewest corners (a line: points) that make a path.
pub fn min_corners(v: &Survey) -> usize {
    if v.line.is_some() { 2 } else { 3 }
}

/// Change the corners, or a line's points. False: a circle has none.
fn set_corners(v: &mut Survey, change: impl FnOnce(&mut Vec<Point>)) -> bool {
    if v.circle.is_some() {
        return false;
    }
    if v.line.is_some() {
        return set_line(v, |l| change(&mut l.points));
    }
    change(&mut v.area);
    true
}

/// Add a corner, or a line's point, after corner `after` or at the end.
pub fn add_corner(v: &mut Survey, at: Point, after: Option<usize>) -> bool {
    set_corners(v, |a| a.insert(after.map_or(a.len(), |i| i.saturating_add(1).min(a.len())), at))
}

pub fn remove_corner(v: &mut Survey, i: usize) -> bool {
    i < survey_handles(v).len()
        && set_corners(v, |a| {
            a.remove(i);
        })
}

/// Put handle `i` (`survey_handles`: a corner; of a circle, 0 its center, 1 its edge) at a point.
/// False: there is no such handle.
pub fn move_handle(v: &mut Survey, i: usize, at: Point) -> bool {
    let put = |c: &mut SurveyCircle| match i {
        0 => (c.lat, c.lon) = (at[0], at[1]),
        _ => c.radius = radius_to(c, at),
    };
    let put_corner = |a: &mut Vec<Point>| {
        if let Some(corner) = a.get_mut(i) {
            *corner = at;
        }
    };
    i < survey_handles(v).len() && (set_circle(v, put) || set_corners(v, put_corner))
}

/// The survey with the corners its area (or the points its line) can do without left out: none of them is
/// farther than `m` meters from it. A circle is as it was.
pub fn simplified(v: &Survey, m: f64) -> Survey {
    let mut out = v.clone();
    let line = v.line.is_some();
    set_corners(&mut out, |a| {
        let all: Vec<_> = a.iter().map(|p| ((p[0], p[1]), 0.0)).collect();
        let less = if line { douglas_peucker(&all, m) } else { douglas_peucker_ring(&all, m) };
        *a = less.into_iter().map(|((lat, lon), _)| [lat, lon]).collect();
    });
    out
}

/// Most waypoints whose rows follow a drag as it moves: past it, only a draft of the survey does
/// until it is let go (the table, the ground check and the graph work through the whole mission
/// after each change).
pub const LIVE_POINTS: usize = 150;

// ---------------------------------------------------------------- areas to start from

/// An area, or a line, a survey can start from.
#[derive(Clone, Debug, PartialEq)]
pub struct AreaSource {
    pub key: String,
    pub label: String,
    pub area: Vec<Point>,
    /// The area is a line to survey along.
    pub line: bool,
}

/// A polygon of the fence.
#[derive(Clone, Debug, PartialEq)]
pub struct FencePolygon {
    /// Its own among the fence's polygons (`Item::poly`).
    pub key: u32,
    pub inclusion: bool,
    pub vertices: Vec<Point>,
}

/// The fence's polygons, as areas a survey can start from.
pub fn fence_areas(polygons: &[FencePolygon]) -> Vec<AreaSource> {
    let source = |(k, p): (usize, &FencePolygon)| AreaSource {
        key: format!("fence:{}", p.key),
        label: format!(
            "Fence {} polygon {} ({} corners)",
            if p.inclusion { "inclusion" } else { "exclusion" },
            k + 1,
            p.vertices.len()
        ),
        area: p.vertices.clone(),
        line: false,
    };
    polygons.iter().filter(|p| p.vertices.len() >= 3).enumerate().map(source).collect()
}

/// The polygons (outer boundary only) and lines of the KML overlays, as areas and lines a survey can
/// start from.
pub fn overlay_areas(overlays: &[MapOverlay]) -> Vec<AreaSource> {
    let mut out = Vec::new();
    for o in overlays {
        let label = |name: &str, kind: &str, k: usize| match name {
            "" => format!("{}: {kind} {}", o.name, k + 1),
            _ => format!("{}: {name}", o.name),
        };
        let polygons = o.shapes.iter().filter_map(|s| match s {
            Shape::Polygon { name, outer, .. } => Some((name, outer)),
            _ => None,
        });
        for (k, (name, outer)) in polygons.enumerate() {
            let mut area = outer.clone();
            // KML closes a ring by repeating its first point; a survey's last corner joins the first
            // anyway.
            if area.len() > 1 && area.first() == area.last() {
                area.pop();
            }
            out.push(AreaSource {
                key: format!("kml:{}:{k}", o.id),
                label: label(name, "polygon", k),
                area,
                line: false,
            });
        }
        let lines = o.shapes.iter().filter_map(|s| match s {
            Shape::Line { name, points, .. } if points.len() >= 2 => Some((name, points)),
            _ => None,
        });
        for (k, (name, points)) in lines.enumerate() {
            out.push(AreaSource {
                key: format!("kml:{}:line:{k}", o.id),
                label: label(name, "line", k),
                area: points.clone(),
                line: true,
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use mcs_mission::mission_commands::PLANE;

    use super::*;

    const LAT0: f64 = 41.8586;
    const LON0: f64 = -87.6075;
    const M: f64 = 111_319.49;
    fn pt(e: f64, n: f64) -> Point {
        [LAT0 + n / M, LON0 + e / (M * LAT0.to_radians().cos())]
    }

    #[test]
    fn an_area_and_a_line_are_simplified_and_a_circle_isnt() {
        let mut area = square();
        area.insert(1, [f64::midpoint(area[0][0], area[1][0]), f64::midpoint(area[0][1], area[1][1])]);
        let v = new_survey(&[], area.clone(), 100.0, 3);
        assert_eq!(simplified(&v, 1.0).area, square());
        let v = new_line_survey(&[], area, 100.0, 3);
        let less = simplified(&v, 1.0);
        assert_eq!(less.line.as_ref().unwrap().points, square());
        assert_eq!(less.area, line_area(less.line.as_ref().unwrap()));
        let v = new_circle_survey(&[], [LAT0, LON0], 100.0, 3);
        assert_eq!(simplified(&v, 1e5), v);
    }

    #[test]
    fn a_long_track_is_thinned_and_a_drawn_line_isnt() {
        // 40 km along a winding path, a point each 2 m, a meter off here and there.
        let track: Vec<Point> = (0..20_000)
            .map(f64::from)
            .map(|i| pt((i * 0.002).sin() * 300.0 + (i * 1.7).sin(), i * 2.0))
            .collect();
        let v = new_line_survey(&[], track.clone(), 100.0, 3);
        let line = v.line.unwrap().points;
        assert!((20..=MAX_LINE_POINTS).contains(&line.len()), "{}", line.len());
        assert_eq!((line.first(), line.last()), (track.first(), track.last()));
        // Still where it went.
        let at = |k: f64| pt((k * 0.002).sin() * 300.0, k * 2.0);
        for p in &line {
            let k = (p[0] - LAT0) * M / 2.0;
            assert!(distance_m((p[0], p[1]), (at(k)[0], at(k)[1])) < 3.0);
        }
        let drawn: Vec<Point> = track.into_iter().take(MAX_LINE_POINTS).collect();
        assert_eq!(new_line_survey(&[], drawn.clone(), 100.0, 3).line.unwrap().points, drawn);
    }

    /// A 200 m square.
    fn square() -> Vec<Point> {
        vec![pt(0., 0.), pt(200., 0.), pt(200., 200.), pt(0., 200.)]
    }
    fn wp(at: Point, z: f64) -> MissionItem {
        MissionItem {
            frame: 3,
            ..MissionItem::home(at[0], at[1], z)
        }
    }
    fn at(p: (f64, f64), to: Point, m: f64) -> bool {
        distance_m(p, (to[0], to[1])) < m
    }

    /// A plan as planStore keeps it: every edit goes through both functions.
    struct Doc {
        home: Option<MissionItem>,
        items: Vec<Item>,
        surveys: Vec<Survey>,
        selected: Option<Uid>,
        next: Uid,
    }

    impl Doc {
        /// Waypoints at altitudes 1, 2, 3….
        fn new(points: &[Point]) -> Self {
            let row = |(i, p): (usize, &Point)| Item {
                uid: i as Uid,
                item: wp(*p, i as f64 + 1.0),
                locks: vec![],
                survey: None,
                runway: None,
                tangent_entry: false,
                entry_point: false,
                poly: None,
            };
            Doc {
                home: None,
                items: points.iter().enumerate().map(row).collect(),
                surveys: vec![],
                selected: None,
                next: 100,
            }
        }
        /// With a survey of the square at 50 m spacing and 60 m altitude after the first of 3.
        fn with_survey() -> Self {
            let mut d = Doc::new(&[pt(0., -900.), pt(100., -900.), pt(200., -900.)]);
            d.selected = Some(0);
            d.edit(|d| {
                let mut v = new_survey(&d.surveys, square(), 60.0, 3);
                v.settings.spacing = 50.0;
                d.surveys.push(v);
            });
            d
        }
        fn edit(&mut self, f: impl FnOnce(&mut Doc)) {
            let prev = self.items.clone();
            f(self);
            let mut new_uid = || {
                self.next += 1;
                self.next
            };
            let mut mk = RowMaker {
                family: PLANE,
                waypoint: &|lat, lon| wp([lat, lon], 0.0),
                new_uid: &mut new_uid,
                loiter_radius: 60.0,
            };
            let (items, surveys) = (std::mem::take(&mut self.items), std::mem::take(&mut self.surveys));
            let done = surveys_in_mission(&prev, self.home.as_ref(), items, surveys, self.selected, &mut mk);
            self.items = normalize_survey_rows(self.home.as_ref(), done.items, &done.surveys, &mut mk);
            self.surveys = done.surveys;
            self.selected = done.added.first().copied().or(self.selected);
        }
        fn alts(&self) -> Vec<f64> {
            self.items.iter().map(|i| i.item.z).collect()
        }
        fn uids(&self) -> Vec<Uid> {
            self.items.iter().map(|i| i.uid).collect()
        }
        fn commands(&self) -> Vec<u16> {
            self.items.iter().map(|i| i.item.command).collect()
        }
        fn first(&self) -> (f64, f64) {
            let r = &self.items[block_start(&self.items, 1).unwrap()].item;
            (r.x, r.y)
        }
    }
    fn alts(before: &[f64], n: usize, after: &[f64]) -> Vec<f64> {
        [before, &vec![60.0; n], after].concat()
    }

    #[test]
    fn goes_in_after_the_selected_row_and_is_made_again_in_place() {
        let mut d = Doc::with_survey();
        assert_eq!(d.alts(), alts(&[1.], 10, &[2., 3.]));
        assert_eq!(d.selected, Some(d.items[1].uid));
        let uids = d.uids();
        let before = d.items.clone();
        d.edit(|_| ());
        assert_eq!(d.items, before);
        d.edit(|d| (d.surveys[0].settings.spacing, d.surveys[0].settings.cam_dist) = (100.0, 10.0));
        assert_eq!(d.commands(), [16, 16, 206, 16, 16, 16, 16, 16, 206, 16, 16]);
        assert_eq!(d.uids()[..9], uids[..9]);
        assert_eq!(d.uids()[9..], uids[11..]);
        // Two put in by one edit: the second after the first's block.
        let mut d = Doc::with_survey();
        d.edit(|d| {
            for _ in 0..2 {
                let v = new_survey(&d.surveys, square(), 70.0, 3);
                d.surveys.push(v);
            }
        });
        let mut order: Vec<_> = d.items.iter().map(|i| i.survey).collect();
        order.dedup();
        assert_eq!(order, [None, Some(1), Some(2), Some(3), None]);
    }

    #[test]
    fn rows_go_round_it_and_it_moves_whole() {
        let mut d = Doc::with_survey();
        let plain = |z| Item {
            uid: z as Uid,
            item: wp(pt(0., -900.), z),
            locks: vec![],
            survey: None,
            runway: None,
            tangent_entry: false,
            entry_point: false,
            poly: None,
        };
        d.edit(|d| d.items.insert(4, plain(8.0))); // inside the block: ends up after it
        assert_eq!(d.alts(), alts(&[1.], 10, &[8., 2., 3.]));
        // Its first row alone moved: the block is where its first row is now.
        d.edit(|d| {
            let row = d.items.remove(1);
            d.items.insert(0, row);
        });
        assert_eq!(d.alts(), alts(&[], 10, &[1., 8., 2., 3.]));
        let picked = with_whole_blocks(&d.items, &BTreeSet::from([d.items[3].uid, 8]));
        assert_eq!(picked.len(), 11);
        // One row deleted: made whole again; all of them: the survey goes too.
        d.edit(|d| drop(d.items.remove(3)));
        assert_eq!(d.items.len(), 14);
        d.edit(|d| d.items.retain(|i| i.survey.is_none()));
        assert!(d.surveys.is_empty() && d.alts() == [1., 8., 2., 3.]);
    }

    #[test]
    fn a_survey_gone_leaves_plain_rows() {
        let mut d = Doc::with_survey();
        d.edit(|d| d.surveys.clear());
        assert!(d.items.len() == 13 && d.items.iter().all(|i| i.survey.is_none()));
    }

    #[test]
    fn starts_nearest_the_point_before_it() {
        let mut d = Doc::new(&[pt(-50., -50.), pt(250., 250.)]);
        d.selected = Some(0);
        d.edit(|d| d.surveys.push(new_survey(&[], square(), 60.0, 3)));
        assert!(at(d.first(), pt(0., 0.), 30.0));
        let last = d.items.len() - 1;
        d.edit(|d| d.items.swap(0, last));
        assert!(at(d.first(), pt(200., 200.), 30.0));
        let mut d = Doc::new(&[]);
        d.edit(|d| d.surveys.push(new_survey(&[], square(), 60.0, 3)));
        d.edit(|d| d.home = Some(wp(pt(250., 250.), 180.0)));
        assert!(at(d.first(), pt(200., 200.), 30.0));
    }

    #[test]
    fn without_a_path_it_keeps_its_waypoints() {
        let mut d = Doc::with_survey();
        d.edit(|d| assert!(remove_corner(&mut d.surveys[0], 3)));
        d.edit(|d| assert!(remove_corner(&mut d.surveys[0], 2)));
        let n = d.items.len();
        assert!(n > 3);
        d.edit(|d| (d.surveys[0].settings.alt, d.surveys[0].settings.cam_dist) = (40.0, 10.0));
        assert_eq!(d.items.len(), n + 2);
        assert!(d.items.iter().filter(|i| i.survey.is_some() && i.item.command == 16).all(|i| i.item.z == 40.0));
        // Not in the mission yet: goes in with its third corner.
        let mut d = Doc::new(&[]);
        d.edit(|d| d.surveys.push(new_survey(&[], vec![], 60.0, 3)));
        for (i, p) in square()[..3].iter().enumerate() {
            assert!(d.items.is_empty(), "{i} corners");
            d.edit(|d| assert!(add_corner(&mut d.surveys[0], *p, None)));
        }
        assert!(!d.items.is_empty() && d.surveys.len() == 1);
    }

    #[test]
    fn circles_follow_their_handles() {
        let mut d = Doc::new(&[]);
        d.edit(|d| d.surveys.push(new_circle_survey(&[], [LAT0, LON0], 100.0, 3)));
        assert_eq!(d.items.len(), 8);
        let mut v = d.surveys[0].clone();
        assert!(set_circle(&mut v, |c| c.radius = 400.0));
        let edge = survey_handles(&v)[1];
        assert!(move_handle(&mut v, 1, edge));
        assert_eq!(v.circle.unwrap().radius, 400.0);
        assert!(move_handle(&mut v, 1, pt(0., -150.)) && move_handle(&mut v, 0, pt(500., 500.)));
        let [lat, lon] = pt(500., 500.);
        assert_eq!(v.circle, Some(SurveyCircle { lat, lon, radius: 150.0 }));
        assert_eq!(v.area, circle_area(&v.circle.unwrap()));
        let before = v.clone();
        assert!(!add_corner(&mut v, [LAT0, LON0], None) && !remove_corner(&mut v, 0) && !move_handle(&mut v, 2, [LAT0, LON0]));
        assert_eq!(v, before);
        d.edit(|d| d.surveys[0].settings.speed = 12.0);
        assert_eq!((d.commands()[..3].to_vec(), d.items[1].item.param2), (vec![16, 178, 16], 12.0));
    }

    #[test]
    fn lines_follow_their_points() {
        let mut v = new_line_survey(&[], vec![[LAT0, LON0]], 100.0, 3);
        assert!(path_for(&v, None).points.is_empty() && min_corners(&v) == 2);
        assert!(add_corner(&mut v, pt(500., 0.), None));
        assert_eq!(v.area.len(), 4);
        assert!(add_corner(&mut v, pt(250., 100.), Some(0)) && move_handle(&mut v, 1, pt(250., 200.)));
        assert_eq!(v.line.as_ref().unwrap().points[1], pt(250., 200.));
        assert!(set_line(&mut v, |l| l.width = 60.0) && remove_corner(&mut v, 1) && !remove_corner(&mut v, 2));
        assert_eq!(
            v.line,
            Some(SurveyLine {
                points: vec![[LAT0, LON0], pt(500., 0.)],
                width: 60.0
            })
        );
        assert_eq!(v.area, line_area(v.line.as_ref().unwrap()));
    }

    #[test]
    fn ids_and_names() {
        let mut v = new_survey(&[], square(), 100.0, 3);
        assert_eq!((v.id, v.name.as_str()), (1, "Survey 1"));
        v.id = MAX_ID;
        let next = new_survey(&[v], square(), 100.0, 3);
        assert_eq!((next.id, next.name.as_str()), (1, "Survey 2"));
    }

    #[test]
    fn ways() {
        let mut v = new_survey(&[], square(), 100.0, 3);
        v.settings.spacing = 50.0;
        let w = survey_ways(&v);
        assert_eq!(
            w.iter().map(|w| w.start).collect::<Vec<_>>(),
            [0, 1, 2, 3].map(|c| Some(SurveyStart::Corner(c)))
        );
        assert!(w.iter().all(|w| (w.length - 1200.0).abs() < 5.0));
        v.settings.start = SurveyStart::Corner(2);
        assert_eq!(survey_ways(&v), [w[2]]);
        for (pattern, n) in [(SurveyPattern::Concentric, 4), (SurveyPattern::Spiral, 4), (SurveyPattern::Sector, 1)] {
            v.settings.pattern = pattern;
            let w = survey_ways(&v);
            assert!(w.len() == n && w.iter().all(|w| w.start.is_none()), "{pattern:?}");
        }
        v.area.clear();
        assert!(survey_ways(&v).is_empty());
        let c = new_circle_survey(&[], [LAT0, LON0], 100.0, 3);
        let c = Survey {
            settings: SurveySettings {
                pattern: SurveyPattern::Concentric,
                ..c.settings.clone()
            },
            ..c
        };
        assert_eq!(survey_ways(&c).len(), RING_WAYS);
    }

    #[test]
    fn areas_to_start_from() {
        let fence = fence_areas(&[
            FencePolygon {
                key: 7,
                inclusion: true,
                vertices: square(),
            },
            FencePolygon {
                key: 8,
                inclusion: false,
                vertices: square()[..2].to_vec(),
            },
        ]);
        assert!(fence.len() == 1 && fence[0].label == "Fence inclusion polygon 1 (4 corners)");
        let line = |name: &str, points| Shape::Line {
            name: name.into(),
            points,
            alts: vec![],
            altitude_mode: Default::default(),
        };
        let outer = [square(), square()[..1].to_vec()].concat();
        let north = Shape::Polygon {
            name: "North".into(),
            outer,
            holes: vec![],
            outer_alts: vec![],
            hole_alts: vec![],
            altitude_mode: Default::default(),
        };
        let shapes = vec![north, line("", vec![]), line("", square())];
        let kml = overlay_areas(&[MapOverlay {
            id: 1,
            name: "Fields".into(),
            file: String::new(),
            color: String::new(),
            visible: true,
            locked: false,
            shapes,
        }]);
        let got: Vec<_> = kml.iter().map(|k| (k.key.as_str(), k.label.as_str(), k.area.len(), k.line)).collect();
        assert_eq!(got, [("kml:1:0", "Fields: North", 4, false), ("kml:1:line:0", "Fields: line 1", 4, true)]);
    }
}
