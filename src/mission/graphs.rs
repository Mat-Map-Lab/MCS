//! The Mission Graph's graphs (src/panels/graph/graphs.ts): each is a few series of values along
//! the route (one per profile point, SI), the lines worth comparing them against, and the quantity
//! up the side. Worked out on a thread of its own: a long route has very many points.

use std::collections::{BTreeMap, HashMap};
use std::ops::Range;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};

use mcs_mission::MissionItem;
use mcs_mission::mission_commands::PLANE;
use mcs_mission::missionfile::LockAttr;
use serde::{Deserialize, Serialize};

use super::analysis::FIRST_SEQ;
use super::geo::{LatLon, distance_m};
use super::ground_check::{Ground, GroundCheckResult, GroundMark, MarkKind, Marks};
use super::jumps::mission_jumps;
use super::profile::{ProfilePoint, RouteLeg, RouteProfile, route_legs, route_profile};
use super::radii::mission_radii;
use super::terrain_legs::{ALT_SLOPE_MIN_DEFAULT, ClimbLimits, TerrainOff, VehicleModel, loiter_paths};
use crate::plan::{Item, has_altitude, has_position, is_made};
use crate::units::Quantity;

/// Saved in the panel's setting `plan.graph`: never rename one.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum GraphKind {
    #[default]
    Agl,
    Alt,
    Angle,
    HomeDist,
    HomeElev,
    Turn,
}

impl GraphKind {
    pub const ALL: [Self; 6] = [Self::Agl, Self::Alt, Self::Angle, Self::HomeDist, Self::HomeElev, Self::Turn];

    pub fn label(self) -> &'static str {
        match self {
            Self::Agl => "Height above terrain",
            Self::Alt => "Altitude and terrain",
            Self::Angle => "Climb / descent angle",
            Self::HomeDist => "Distance from home",
            Self::HomeElev => "Elevation angle from home",
            Self::Turn => "Turn at each waypoint",
        }
    }

    /// What it is for.
    pub fn title(self) -> &'static str {
        match self {
            Self::Agl => "How high above the ground (SRTM) the vehicle flies along the route; the clearance line marks too close",
            Self::Alt => "The altitude flown (above mean sea level) over the ground below it",
            Self::Angle => "The path's slope along the route, against the plane's pitch limits (once its parameters are read)",
            Self::HomeDist => "How far the vehicle is from home along the route: radio and visual range",
            Self::HomeElev => "How high above the horizon the vehicle is, seen from home: where a ground antenna points",
            Self::Turn => "How sharply the route turns at each waypoint (+ right, − left)",
        }
    }
}

/// A color of the theme.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Ink {
    Accent,
    Muted,
    Warn,
    Danger,
}

pub struct Series {
    pub name: &'static str,
    pub ink: Ink,
    /// One per profile point (SI); None: a gap.
    pub values: Vec<Option<f64>>,
    /// Filled down to the bottom of the graph (the ground).
    pub area: bool,
    /// A thin dashed line to read the others against.
    pub dashed: bool,
}

/// A horizontal line to read the series against (a limit, the ground).
pub struct RefLine {
    pub y: f64,
    pub label: String,
    pub ink: Ink,
    pub dashed: bool,
    /// Shaded from this line down (below the ground).
    pub shade_below: bool,
}

pub struct Graph {
    /// None: degrees.
    pub y: Option<Quantity>,
    pub series: Vec<Series>,
    pub refs: Vec<RefLine>,
    /// Bars by waypoint (row, value) instead of series along the route.
    pub bars: Option<Vec<(usize, f64)>>,
    /// Says so while the ground is being looked up.
    pub needs_ground: bool,
    /// Under the graph: what it assumes.
    pub note: String,
    /// The series the ground check's marks sit on.
    pub mark_series: Option<usize>,
}

const ROUTE_NOTE: &str = "Along the route as flown, each jump taken once (its loop flown twice); each loiter circle flown once round.";

/// The caution distance: meters, and as shown.
#[derive(Clone, PartialEq, Debug)]
pub struct Caution {
    pub m: f64,
    pub text: String,
}

fn line(name: &'static str, ink: Ink, values: Vec<Option<f64>>) -> Series {
    Series {
        name,
        ink,
        values,
        area: false,
        dashed: false,
    }
}

fn level(y: f64, label: impl Into<String>, ink: Ink) -> RefLine {
    RefLine {
        y,
        label: label.into(),
        ink,
        dashed: false,
        shade_below: false,
    }
}

pub fn build_graph(kind: GraphKind, p: &RouteProfile, limits: Option<&ClimbLimits>, caution: &Caution) -> Graph {
    let clearance = &caution.text;
    let graph = |y, series, refs, note: String| Graph {
        y,
        series,
        refs,
        bars: None,
        needs_ground: false,
        note: format!("{note} {ROUTE_NOTE}"),
        mark_series: None,
    };
    match kind {
        GraphKind::Agl => {
            let ground = RefLine {
                shade_below: true,
                ..level(0.0, "Ground", Ink::Danger)
            };
            let near = RefLine {
                dashed: true,
                ..level(caution.m, "Clearance", Ink::Warn)
            };
            // No line at 0: the ground line is there.
            let refs = if caution.m > 0.0 { vec![near, ground] } else { vec![ground] };
            Graph {
                needs_ground: true,
                mark_series: Some(0),
                ..graph(
                    Some(Quantity::Alt),
                    vec![line("Above terrain", Ink::Accent, p.height_above_ground())],
                    refs,
                    format!("Ground from SRTM; the clearance line is {clearance} (SETTINGS > General), as the mission table marks it."),
                )
            }
        }
        GraphKind::Alt => {
            let mut series = vec![Series {
                area: true,
                ..line("Terrain", Ink::Muted, p.points.iter().map(|q| q.ground).collect())
            }];
            let mut note = "Above mean sea level; ground from SRTM.".to_string();
            if caution.m > 0.0 {
                series.push(Series {
                    dashed: true,
                    ..line("Clearance", Ink::Warn, p.points.iter().map(|q| Some(q.ground? + caution.m)).collect())
                });
                note += &format!(" The clearance line is {clearance} above it (SETTINGS > General), as the mission table marks it.");
            }
            series.push(line("Flown", Ink::Accent, p.points.iter().map(|q| q.alt).collect()));
            Graph {
                needs_ground: true,
                mark_series: Some(series.len() - 1),
                ..graph(Some(Quantity::Alt), series, Vec::new(), note)
            }
        }
        GraphKind::Angle => {
            let mut refs = vec![level(0.0, "Level", Ink::Muted)];
            let limit = |deg, label| RefLine {
                dashed: true,
                ..level(deg, label, Ink::Warn)
            };
            if let Some(l) = limits.and_then(|l| l.climb.as_ref()) {
                refs.push(limit(l.deg, format!("Climb limit ({})", l.source)));
            }
            if let Some(l) = limits.and_then(|l| l.descend.as_ref()) {
                refs.push(limit(-l.deg, format!("Descent limit ({})", l.source)));
            }
            let mut note = "Over 200 m windows; no angle on takeoff, VTOL and loiter-to-altitude legs.".to_string();
            if limits.is_none() {
                note += " Limits show for a plane once its parameters are read.";
            }
            graph(None, vec![line("Angle", Ink::Accent, p.climb_angles())], refs, note)
        }
        GraphKind::HomeDist => {
            let values = p.distance_from_home().into_iter().map(Some).collect();
            let note = "Straight-line distance over the ground.".into();
            graph(Some(Quantity::Dist), vec![line("From home", Ink::Accent, values)], Vec::new(), note)
        }
        GraphKind::HomeElev => graph(
            None,
            vec![line("Elevation", Ink::Accent, p.elevation_from_home(0.0))],
            vec![level(0.0, "Horizon", Ink::Muted)],
            "Seen from home's ground (an antenna on a mast sees a little less).".into(),
        ),
        GraphKind::Turn => Graph {
            bars: Some(p.waypoints.iter().filter_map(|w| Some((w.row?, w.turn?))).collect()),
            ..graph(
                None,
                Vec::new(),
                vec![level(0.0, "Straight on", Ink::Muted)],
                "The change of heading between the legs in and out of each waypoint.".into(),
            )
        },
    }
}

/// About `target` round numbers spanning lo..hi (1, 2, 5 × 10ⁿ steps).
pub fn nice_ticks(lo: f64, hi: f64, target: f64) -> Vec<f64> {
    if !lo.is_finite() || !hi.is_finite() {
        return Vec::new();
    }
    if hi <= lo {
        return vec![lo];
    }
    let raw = (hi - lo) / target.max(1.0);
    let mag = 10f64.powf(raw.log10().floor());
    let steps = [0.5, 1.0, 2.0, 5.0, 10.0].map(|m| m * mag);
    let mut n = steps.iter().position(|s| *s >= raw).unwrap_or(steps.len() - 1);
    // Rounding the step up can leave a single tick: at least two (one step) across the range.
    while n > 0 && (hi - lo) / steps[n] < 2.0 {
        n -= 1;
    }
    let step = steps[n];
    let first = (lo / step).ceil();
    let count = ((hi / step + 1e-9).floor() - first).clamp(-1.0, 1000.0) as i32;
    (0..=count).map(|k| (first + f64::from(k)) * step).filter(|v| v.is_finite()).collect()
}

/// The line shown with a graph drawn from the altitude flown when the mission has Terrain
/// waypoints: it assumes terrain following is on; a warning (true) when the vehicle has it off.
pub fn terrain_assumption(kind: GraphKind, has_terrain: bool, off: Option<&TerrainOff>) -> Option<(&'static str, bool)> {
    if !has_terrain || matches!(kind, GraphKind::HomeDist | GraphKind::Turn) {
        return None;
    }
    Some(match off {
        Some(o) if o.plane => (
            "This plane has terrain following off (TERRAIN_ENABLE = 0): it flies Terrain waypoints above home, not as drawn here.",
            true,
        ),
        Some(_) => (
            "This copter has terrain following off: at a Terrain waypoint it fails safe (RTL or Land), not as drawn here.",
            true,
        ),
        None => (
            "Assumes terrain following is on (TERRAIN_ENABLE = 1): with it off, Terrain waypoints aren't flown as drawn.",
            false,
        ),
    })
}

/// The y range to draw: the values and the lines, with a little room.
pub fn y_range(g: &Graph) -> (f64, f64) {
    let bars = g.bars.iter().flatten().map(|b| b.1);
    let values = g.series.iter().flat_map(|s| s.values.iter().copied().flatten()).chain(bars);
    let over = |(lo, hi): (f64, f64), v: f64| if v.is_finite() { (lo.min(v), hi.max(v)) } else { (lo, hi) };
    let of_values = values.fold((f64::INFINITY, f64::NEG_INFINITY), over);
    if of_values.0 > of_values.1 {
        return (0.0, 1.0);
    }
    let zero = g.bars.is_some().then_some(0.0);
    let (lo, hi) = g.refs.iter().map(|r| r.y).chain(zero).fold(of_values, over);
    let pad = (hi - lo) * 0.08;
    let pad = if pad > 0.0 { pad } else { 1.0 };
    (lo - pad, hi + pad)
}

/// A ground check mark where it falls on the route.
pub struct RouteMark {
    /// Index into the profile's points.
    pub point: usize,
    pub row: usize,
    pub mark: GroundMark,
}

/// How far (m) a leg may pass from a leg mark's point and still carry it: within the sample spacing
/// (~30 m) and the grid it snaps to, so a leg flown twice (a loop) carries the mark on each pass the
/// check sampled, and not on a pass that went elsewhere. A loiter's mark goes on every lap of its
/// circle: a lap's points needn't be near the check's.
const MARK_NEAR_M: f64 = 100.0;
const M_PER_DEG: f64 = 111_320.0;

/// Each leg's own points.
fn leg_points(p: &RouteProfile) -> Vec<Range<usize>> {
    let mut out = vec![0..0; p.legs.len()];
    let mut k = 0;
    for own in p.points.chunk_by(|a, b| a.leg == b.leg) {
        if let Some(r) = out.get_mut(own[0].leg) {
            *r = k..k + own.len();
        }
        k += own.len();
    }
    out
}

/// The ground check's marks on the route: each at the point nearest its lowest point, on every leg
/// it is about that passes near it (in a loop flown twice: on both; a loiter's: each lap; a
/// DO_JUMP's: the jump). Marks with no place (no terrain data) are left out.
pub fn route_marks(p: &RouteProfile, marks: &Marks) -> Vec<RouteMark> {
    let own = leg_points(p);
    // The legs each row's marks may be about: (a lap, the row).
    let mut about: HashMap<(bool, usize), Vec<usize>> = HashMap::new();
    for (li, l) in p.legs.iter().enumerate() {
        about.entry((l.lap, l.jump.unwrap_or(l.to))).or_default().push(li);
    }
    let mut out = Vec::new();
    for (row, mark) in marks.iter().flat_map(|(row, ms)| ms.iter().map(|m| (*row, m))) {
        let Some(at) = mark.at else { continue };
        let lap = mark.kind == MarkKind::Loiter;
        let cos = at.0.to_radians().cos();
        for &li in about.get(&(lap, row)).into_iter().flatten() {
            let (leg, mut pts) = (&p.legs[li], own[li].clone());
            let Some(first) = p.points[pts.clone()].first() else { continue };
            // A leg's first sample is dropped where it is the leg before's last: that point is this
            // leg's start too.
            if first.s - leg.s0 > 1e-6 && pts.start > 0 && (p.points[pts.start - 1].s - leg.s0).abs() < 1e-6 {
                pts.start -= 1;
            }
            let off = |k: usize| {
                let q = p.points[k].at;
                // The short way round across the antimeridian.
                let dlon = (q.1 - at.1 + 540.0).rem_euclid(360.0) - 180.0;
                (q.0 - at.0).hypot(dlon * cos)
            };
            let Some(best) = pts.min_by(|a, b| off(*a).total_cmp(&off(*b))) else {
                continue;
            };
            // A leg mark that says which leg goes on that leg's passes only, wherever its point.
            let placed = lap
                || match mark.start {
                    Some(start) => distance_m(leg.a.at, start) < 1.0 && (mark.curve_id.is_none() || mark.curve_id == leg.curve_id),
                    None => off(best) * M_PER_DEG <= MARK_NEAR_M,
                };
            if placed {
                out.push(RouteMark {
                    point: best,
                    row,
                    mark: mark.clone(),
                });
            }
        }
    }
    out.sort_by_key(|m| m.point);
    out
}

/// Where a waypoint's altitude can be taken hold of on the flown line: its row, and the point where
/// the vehicle has reached that altitude. Not one MCS makes (a survey's, a tangent entry's), nor a locked one.
fn handles(p: &RouteProfile, rows: &[Item]) -> Vec<(usize, usize)> {
    let free = |row: usize| {
        rows.get(row)
            .is_some_and(|r| !is_made(r) && !r.locks.contains(&LockAttr::Alt) && has_position(&r.item) && has_altitude(&r.item))
    };
    let reached = |l: &RouteLeg| if l.lap { l.from_arrival } else { !l.b.hold && !l.rtl };
    let legs = p.legs.iter().zip(leg_points(p));
    legs.filter(|(l, own)| reached(l) && !own.is_empty() && free(l.to))
        .map(|(l, own)| (l.to, own.end - 1))
        .collect()
}

// ---------------------------------------------------------------- working it out

/// The plan to draw, as it was when asked.
pub struct Input {
    pub home: Option<MissionItem>,
    pub rows: Vec<Item>,
    pub family: u8,
    /// The rally points a RETURN_TO_LAUNCH may go to.
    pub rally: Vec<Item>,
    pub params: HashMap<String, f64>,
    pub limits: Option<ClimbLimits>,
    pub survey_names: BTreeMap<u32, String>,
}

impl Input {
    pub fn legs(&self) -> Vec<RouteLeg> {
        let param = |n: &str| self.params.get(n).copied();
        let (home, rows) = (self.home.as_ref(), &self.rows[..]);
        let vehicle = VehicleModel {
            family: self.family,
            param: &param,
            rally: &self.rally,
        };
        let loiters = loiter_paths(rows, self.family, &mission_radii(rows, self.family, &param));
        route_legs(home, rows, &mission_jumps(home, rows, self.family, FIRST_SEQ), &loiters, Some(&vehicle))
    }
}

#[derive(Clone)]
pub struct Request {
    pub input: Arc<Input>,
    /// The ground check's last result.
    pub check: Arc<GroundCheckResult>,
    /// `Ground::revision`: more of it is known.
    pub ground: u64,
    pub kind: GraphKind,
    pub caution: Caution,
}

impl PartialEq for Request {
    fn eq(&self, o: &Self) -> bool {
        Arc::ptr_eq(&self.input, &o.input) && Arc::ptr_eq(&self.check, &o.check) && (self.ground, self.kind, &self.caution) == (o.ground, o.kind, &o.caution)
    }
}

/// A graph ready to be drawn.
pub struct Shown {
    pub input: Arc<Input>,
    pub profile: RouteProfile,
    pub graph: Graph,
    pub range: (f64, f64),
    pub marks: Vec<RouteMark>,
    /// Altitudes that can be dragged (row, point), in route order.
    pub handles: Vec<(usize, usize)>,
}

impl Shown {
    pub fn new(r: &Request, legs: Vec<RouteLeg>, ground: &Ground) -> Self {
        let input = r.input.clone();
        let slope_min = (input.family == PLANE).then(|| input.params.get("ALT_SLOPE_MIN").copied().unwrap_or(ALT_SLOPE_MIN_DEFAULT));
        let home_alt = legs.first().map(|l| l.a.alt);
        let profile = route_profile(legs, home_alt, &|p| ground.at(p), slope_min, &|p| ground.near(p));
        let graph = build_graph(r.kind, &profile, input.limits.as_ref(), &r.caution);
        let on_line = graph.mark_series.is_some();
        Self {
            range: y_range(&graph),
            marks: if on_line { route_marks(&profile, &r.check.marks) } else { Vec::new() },
            handles: if on_line { handles(&profile, &input.rows) } else { Vec::new() },
            input,
            profile,
            graph,
        }
    }

    /// The point nearest `s` meters along the route.
    pub fn point_at(&self, s: f64) -> Option<usize> {
        let pts = &self.profile.points;
        let after = pts.partition_point(|p| p.s < s);
        let off = |k: &usize| (pts[*k].s - s).abs();
        [after.checked_sub(1), Some(after)]
            .into_iter()
            .flatten()
            .filter(|k| *k < pts.len())
            .min_by(|a, b| off(a).total_cmp(&off(b)))
    }

    pub fn leg_of(&self, q: &ProfilePoint) -> Option<&RouteLeg> {
        self.profile.legs.get(q.leg)
    }

    pub fn at(&self, point: usize) -> Option<LatLon> {
        self.profile.points.get(point).map(|q| q.at)
    }
}

#[derive(Default)]
struct Job {
    /// The newest one, not started yet.
    next: Option<(Request, Arc<Ground>)>,
    started: bool,
    stop: bool,
    shown: Option<Arc<Shown>>,
}

#[derive(Default)]
struct Jobs {
    job: Mutex<Job>,
    work: Condvar,
}

fn lock(m: &Mutex<Job>) -> MutexGuard<'_, Job> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Works the newest request out on a thread of its own, which ends when this is dropped.
#[derive(Default)]
pub struct GraphWorker {
    jobs: Arc<Jobs>,
    asked: Option<Request>,
}

impl GraphWorker {
    /// Call every frame: nothing happens unless something changed. `wake`: a new graph is there.
    pub fn request(&mut self, r: Request, ground: &Arc<Ground>, wake: impl FnOnce() -> Box<dyn Fn() + Send>) {
        if self.asked.as_ref() == Some(&r) {
            return;
        }
        self.asked = Some(r.clone());
        let mut job = lock(&self.jobs.job);
        job.next = Some((r, ground.clone()));
        if !job.started {
            job.started = true;
            let (jobs, wake) = (self.jobs.clone(), wake());
            if let Err(e) = std::thread::Builder::new().name("mission-graph".into()).spawn(move || run(&jobs, &*wake)) {
                log::error!("the mission graph could not start: {e}");
                job.started = false;
            }
        }
        self.jobs.work.notify_one();
    }

    /// The last graph worked out: of an earlier request while the newest is in the works.
    pub fn latest(&self) -> Option<Arc<Shown>> {
        lock(&self.jobs.job).shown.clone()
    }
}

impl Drop for GraphWorker {
    fn drop(&mut self) {
        lock(&self.jobs.job).stop = true;
        self.jobs.work.notify_one();
    }
}

fn run(jobs: &Jobs, wake: &dyn Fn()) {
    // The last plan's legs: more ground or another graph needs no new ones.
    let mut last: Option<(Arc<Input>, Vec<RouteLeg>)> = None;
    let mut job = lock(&jobs.job);
    while !job.stop {
        let Some((r, ground)) = job.next.take() else {
            job = jobs.work.wait(job).unwrap_or_else(PoisonError::into_inner);
            continue;
        };
        drop(job);
        let shown = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let legs = match &last {
                Some((of, legs)) if Arc::ptr_eq(of, &r.input) => legs.clone(),
                _ => {
                    let legs = r.input.legs();
                    last = Some((r.input.clone(), legs.clone()));
                    legs
                }
            };
            Arc::new(Shown::new(&r, legs, &ground))
        }));
        drop(ground);
        job = lock(&jobs.job);
        match shown {
            Ok(s) => {
                job.shown = Some(s);
                drop(job);
                wake();
                job = lock(&jobs.job);
            }
            Err(_) => log::error!("the mission graph failed"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::ground_check::{GroundAt, Level};
    use super::super::terrain_legs::LoiterPaths;
    use super::super::terrain_legs::fixtures::*;
    use super::*;

    fn caution() -> Caution {
        Caution { m: 30.0, text: "30 m".into() }
    }
    fn fly(home: &MissionItem, rows: &[Item], loiters: &LoiterPaths, ground: f64, slope_min: Option<f64>) -> RouteProfile {
        let legs = route_legs(Some(home), rows, &[], loiters, None);
        route_profile(legs, Some(home.z), &|_| GroundAt::Height(ground), slope_min, &|_| None)
    }
    fn mark(kind: MarkKind, at: Option<LatLon>, start: Option<LatLon>) -> GroundMark {
        GroundMark {
            level: Level::Warn,
            text: String::new(),
            kind,
            at,
            above: 0.0,
            start,
            curve_id: None,
        }
    }
    fn one(row: usize, m: GroundMark) -> Marks {
        Marks::from([(row, vec![m])])
    }
    /// A 300 m circle, then a waypoint: legs in, lap, out.
    fn circled() -> RouteProfile {
        let rows = [item(18, 40.0, -86.98, 100.0, 3), wp(40.02, -86.98, 100.0)];
        fly(&home(), &rows, &paths(&[circle(&rows, 0, 300.0)], false), 150.0, None)
    }

    #[test]
    fn kinds_are_saved_as_the_app_saves_them() {
        let names = GraphKind::ALL.map(|k| serde_json::to_string(&k).unwrap());
        assert_eq!(names, ["agl", "alt", "angle", "homeDist", "homeElev", "turn"].map(|n| format!("\"{n}\"")));
    }

    #[test]
    fn ticks_are_round() {
        assert_eq!(nice_ticks(0.0, 100.0, 5.0), [0.0, 20.0, 40.0, 60.0, 80.0, 100.0]);
        assert_eq!(nice_ticks(-12.0, 13.0, 5.0), [-10.0, -5.0, 0.0, 5.0, 10.0]);
        assert_eq!(nice_ticks(3.0, 3.0, 5.0), [3.0]);
        assert!(nice_ticks(0.0, 9.0, 1.0).len() >= 2);
        assert!(nice_ticks(f64::NAN, 1.0, 5.0).is_empty() && nice_ticks(0.0, f64::INFINITY, 5.0).is_empty());
        assert!(nice_ticks(1e300, 1.1e300, 5.0).len() < 20);
    }

    #[test]
    fn marks_go_on_their_leg_or_lap() {
        let p = circled();
        let out = &p.legs[2];
        let mid = ((out.a.at.0 + out.b.at.0) / 2.0, (out.a.at.1 + out.b.at.1) / 2.0);
        let mut marks = one(1, mark(MarkKind::Leg, Some(mid), None));
        marks.insert(0, vec![mark(MarkKind::Loiter, Some((40.0, -86.98 + 0.0035)), None)]);
        let r = route_marks(&p, &marks);
        assert_eq!(r.iter().map(|m| (m.row, p.points[m.point].leg)).collect::<Vec<_>>(), [(0, 1), (1, 2)]);
        assert!(distance_m(p.points[r[1].point].at, mid) < 30.0);
        assert!(p.points[r[0].point].at.1 > -86.98 + 0.003, "the circle's east side");
        // Nowhere, or far from the leg; but the leg it names carries it wherever it is.
        let far = Some((40.5, -86.98));
        assert!(route_marks(&p, &one(1, mark(MarkKind::Leg, None, None))).is_empty());
        assert!(route_marks(&p, &one(1, mark(MarkKind::Leg, far, None))).is_empty());
        let named = route_marks(&p, &one(1, mark(MarkKind::Leg, far, Some(out.a.at))));
        assert_eq!(named.iter().map(|m| p.points[m.point].leg).collect::<Vec<_>>(), [2]);
        assert!(route_marks(&p, &one(1, mark(MarkKind::Leg, Some(mid), Some((41.0, -86.0))))).is_empty());
    }

    #[test]
    fn a_mark_at_a_legs_start_is_put_there() {
        let at_start = |p: &RouteProfile| {
            let r = route_marks(p, &one(1, mark(MarkKind::Leg, Some(p.legs[1].a.at), None)));
            assert_eq!(r.len(), 1);
            p.points[r[0].point]
        };
        let p = fly(&home(), &[wp(40.0, -86.99, 100.0), wp(40.0, -86.98, 100.0)], &LoiterPaths::new(), 150.0, None);
        near(at_start(&p).s, p.legs[1].s0, 1e-6);
        // Where a plane takes a small descent at once, on the leg's own point.
        let p = fly(
            &home(),
            &[wp(40.0, -86.99, 100.0), wp(40.0, -86.98, 90.0)],
            &LoiterPaths::new(),
            0.0,
            Some(15.0),
        );
        let q = at_start(&p);
        assert_eq!((q.leg, q.alt), (1, Some(290.0)));
    }

    #[test]
    fn marks_cross_the_antimeridian() {
        let h = item(16, 0.0, 179.99, 0.0, 0).item;
        let p = fly(&h, &[wp(0.0, 180.0, 100.0), wp(0.0, -179.98, 100.0)], &LoiterPaths::new(), 0.0, None);
        let r = route_marks(&p, &one(1, mark(MarkKind::Leg, Some((0.0, 180.0)), None)));
        near(p.points[r[0].point].at.1.abs(), 180.0, 0.001);
    }

    #[test]
    fn graphs_say_what_they_draw() {
        let p = circled();
        let of = |k, m: f64| build_graph(k, &p, None, &Caution { m, ..caution() });
        let alt = of(GraphKind::Alt, 30.0);
        assert_eq!(alt.series[alt.mark_series.unwrap()].name, "Flown");
        assert_eq!((alt.series.len(), of(GraphKind::Alt, 0.0).series.len()), (3, 2), "no clearance line at 0");
        assert_eq!((of(GraphKind::Agl, 30.0).refs.len(), of(GraphKind::Agl, 0.0).refs.len()), (2, 1));
        for k in GraphKind::ALL {
            let g = of(k, 30.0);
            assert!(g.series.iter().all(|s| s.values.len() == p.points.len()), "{k:?}");
            let (lo, hi) = y_range(&g);
            assert!(lo < hi, "{k:?}");
            assert_eq!(g.mark_series.is_some(), matches!(k, GraphKind::Agl | GraphKind::Alt));
        }
        let limits = ClimbLimits {
            climb: None,
            descend: Some(super::super::terrain_legs::AngleLimit { deg: 20.0, source: "X".into() }),
        };
        let g = build_graph(GraphKind::Angle, &p, Some(&limits), &caution());
        assert_eq!((g.refs[1].y, g.refs[1].label.as_str()), (-20.0, "Descent limit (X)"));
    }

    #[test]
    fn nothing_to_draw_is_no_trouble() {
        let p = RouteProfile::default();
        for k in GraphKind::ALL {
            let g = build_graph(k, &p, None, &caution());
            assert_eq!(y_range(&g), (0.0, 1.0));
        }
        assert!(route_marks(&p, &one(3, mark(MarkKind::Leg, Some((1.0, 1.0)), None))).is_empty());
        assert!(handles(&p, &[]).is_empty());
    }

    #[test]
    fn only_free_altitudes_are_taken_hold_of() {
        // A plain one, a locked one, a survey's, a LOITER_TO_ALT (at the end of its circle).
        let mut rows = [
            wp(40.0, -86.99, 100.0),
            wp(40.0, -86.98, 100.0),
            wp(40.0, -86.97, 100.0),
            item(31, 40.0, -86.95, 50.0, 3),
        ];
        rows[1].locks = vec![LockAttr::Alt];
        rows[2].survey = Some(1);
        let p = fly(&home(), &rows, &paths(&[circle(&rows, 3, 100.0)], false), 0.0, None);
        let h = handles(&p, &rows);
        assert_eq!(h.iter().map(|h| h.0).collect::<Vec<_>>(), [0, 3]);
        near(p.points[h[1].1].alt.unwrap(), 250.0, 1e-6);
    }

    #[test]
    fn terrain_waypoints_are_assumed_followed() {
        let off = |plane| TerrainOff { plane, text: "" };
        assert!(terrain_assumption(GraphKind::Agl, false, None).is_none());
        assert!(terrain_assumption(GraphKind::Turn, true, None).is_none());
        assert!(!terrain_assumption(GraphKind::Alt, true, None).unwrap().1);
        assert!(terrain_assumption(GraphKind::Alt, true, Some(&off(true))).unwrap().0.contains("plane"));
        assert!(terrain_assumption(GraphKind::Angle, true, Some(&off(false))).unwrap().1);
    }
}
