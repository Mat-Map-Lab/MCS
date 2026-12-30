//! Antenna LOS: where terrain stands between the plan's ground stations and the mission's path, and
//! the vehicle (src/panels/map3d/antennaLos.ts; the check itself is `mcs_map::antenna_los`). It
//! checks the mission's own line as drawn in 3D, not the expected path, on threads of its own and
//! only while a map shows it. What isn't known (ground not loaded, an altitude over it) is
//! never taken for a clear line.

use std::cell::Cell;
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;
use std::time::{Duration, Instant};

use mcs_map::antenna_los::{Analysis, LosAntenna, LosFresnel, LosRadio, LosStatus, analyze};
use mcs_map::srtm::Terrain;
use mcs_map::terrain_source::GroundSource;
use mcs_mission::MissionItem;
use mcs_mission::missionfile::{GroundStations, LosCriterion};

use super::Wake;
use super::flown_path::{Point, known_path};
use super::geo::{LatLon, PathPoint, distance_m, unwrap_lon, wrap_lon};
use super::ground_check::Ground;
use super::jumps::JumpLine;
use super::leg_path::LegPath;
use super::terrain_legs::LoiterPaths;
use super::worker::Worker;
use crate::plan::{ABSOLUTE, Item, has_position};

/// Obstructed stretches less than this much flight (s) apart are one: a spiral that dips behind a
/// ridge on every turn is one outage.
const JOIN_GAP_S: f64 = 5.0;
/// One from the very start shorter than this (s) is left out: the takeoff, on the ground beside the
/// antenna.
const TAKEOFF_S: f64 = 2.0;
/// Overlaps shorter than this (s) are too short to hand the link over in.
const MIN_OVERLAP_S: f64 = 2.0;
const LIVE_EVERY: Duration = Duration::from_secs(1);
/// Checked again this long after a check that ground was missing from: still coming, or not.
const PENDING_AGAIN: Duration = Duration::from_secs(1);
const MISSING_AGAIN: Duration = Duration::from_secs(10);
/// Still shown when no map drew it for so long (another window's frame).
const SHOWN_FOR: Duration = Duration::from_millis(500);

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Station {
    Home,
    /// A point, by its id.
    Point(u32),
}

/// The line to the vehicle now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Live {
    pub status: LosStatus,
    /// m against the criterion (negative: obstructed by that much).
    pub clearance: Option<f64>,
}

/// What a map with Antenna LOS on found (src/panels/map3d/antennaLos.ts).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LosReport {
    /// The stations checked; `live` follows their order.
    pub stations: Vec<Station>,
    /// Why the check failed.
    pub error: Option<String>,
    /// The obstructed stretches' lengths, m.
    pub obstructed: Vec<f64>,
    /// With several stations: the lengths of the stretches two or more see clearly.
    pub overlapped: Vec<f64>,
    /// The share (0..1) of the path whose terrain isn't known; None: not checked yet.
    pub unknown: Option<f64>,
    /// The share where a second clear link isn't known.
    pub overlap_unknown: Option<f64>,
    /// Parts of the path have no known altitude.
    pub partial: bool,
    /// None: no vehicle position.
    pub live: Vec<Option<Live>>,
    /// Used while the plan has no cruise speed, m/s.
    pub vehicle_cruise: Option<f64>,
}

impl LosReport {
    /// None: this station isn't checked.
    pub fn live_of(&self, s: Station) -> Option<Option<Live>> {
        let i = self.stations.iter().position(|x| *x == s)?;
        Some(self.live.get(i).copied().flatten())
    }
}

pub const NO_STATION: &str = "No ground station to check from: home isn't known yet and none is placed";

/// A ground station checked.
#[derive(Clone, PartialEq, Debug)]
pub struct Site {
    pub station: Station,
    pub name: String,
    /// As in the plan (`#rrggbb`); empty: home, or none.
    pub color: String,
    pub at: LatLon,
    /// Of its antenna over the ground, m.
    height: f64,
}

/// Home first, while it is on and known, then each point that is on.
fn sites(g: &GroundStations, home: Option<LatLon>) -> Vec<Site> {
    let home = home.filter(|_| g.home).map(|at| Site {
        station: Station::Home,
        name: "Home".into(),
        color: String::new(),
        at,
        height: g.home_height.max(0.0),
    });
    let points = g.points.iter().filter(|p| p.enabled).map(|p| Site {
        station: Station::Point(p.id),
        name: p.name.clone(),
        color: p.color.clone(),
        at: (p.lat, p.lon),
        height: p.height.max(0.0),
    });
    home.into_iter().chain(points).collect()
}

/// What is found while nobody knows what must be clear: what is clear by the plan's own criterion may
/// not be by the one meant. What is blocked is so by any.
fn unsure(s: LosStatus) -> LosStatus {
    if s == LosStatus::Clear { LosStatus::Unknown } else { s }
}

/// What must be clear, from the plan's criterion.
fn radio(g: &GroundStations) -> LosRadio {
    let zone = match g.criterion {
        LosCriterion::Geometric => None,
        LosCriterion::F2400 => Some((2400.0, 60.0)),
        LosCriterion::F900 => Some((900.0, 30.0)),
        LosCriterion::Custom => Some((g.custom_mhz, g.custom_pct)),
    };
    LosRadio {
        fresnel: zone.filter(|(mhz, _)| *mhz > 0.0).map(|(mhz, pct)| LosFresnel {
            frequency: mhz * 1e6,
            clearance: (pct / 100.0).clamp(0.0, 1.0),
        }),
        k_factor: Some(g.k_factor).filter(|k| g.curvature && *k > 0.0),
    }
}

/// The mission to check: a copy, for the thread.
pub struct Mission {
    pub home: Option<MissionItem>,
    pub rows: Vec<Item>,
    pub rally: Vec<Item>,
    pub family: u8,
    pub leg_path: LegPath,
    pub path: Vec<PathPoint>,
    pub jumps: Vec<JumpLine>,
    pub loiters: LoiterPaths,
    pub params: HashMap<String, f64>,
}

/// The vehicle now.
#[derive(Clone, Copy)]
pub struct Aircraft {
    pub sysid: u8,
    pub at: LatLon,
    /// m MSL
    pub alt: f64,
}

/// What a check is of.
pub struct Ask<'a> {
    pub gcs: &'a GroundStations,
    /// The vehicle's, else the mission's.
    pub home: Option<LatLon>,
    /// None: no position now.
    pub vehicle: Option<Aircraft>,
    /// Its cruise airspeed, m/s.
    pub cruise: Option<f64>,
    /// The mission's `Analysis::revision`.
    pub revision: u64,
    /// Checked once it was left alone this long: it is being edited.
    pub rest: Duration,
}

/// A line of the path without a gap, as sampled for the check.
#[derive(Clone, PartialEq, Debug)]
struct Line {
    points: Vec<Point>,
    /// By station, by point.
    status: Vec<Vec<LosStatus>>,
}

/// What a check found.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Checked {
    lines: Vec<Line>,
    /// The antennas' tops, by station; None: the ground there isn't known.
    pub tops: Vec<Option<Point>>,
    /// Ground is still being downloaded.
    pending: bool,
    /// Some of it isn't known.
    incomplete: bool,
    /// The altitude of parts of the path isn't known.
    partial: bool,
    /// Parts of the path aren't in `lines` at all (without home).
    pub gaps: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Of(LosStatus),
    /// Two or more stations see the vehicle clearly: a window to hand the link over in.
    Overlap,
}

/// In the order drawn, the worst last: from above, a loiter's turns lie on each other, and one that
/// is clear hides none that isn't.
pub const KINDS: [Kind; 5] = [
    Kind::Of(LosStatus::Clear),
    Kind::Overlap,
    Kind::Of(LosStatus::Unknown),
    Kind::Of(LosStatus::Fresnel),
    Kind::Of(LosStatus::Blocked),
];

/// A stretch of the path: how long (m, climbs included), and the point halfway along it.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Stretch {
    pub kind: Kind,
    pub length: f64,
    pub mid: Point,
}

/// What it comes to at a cruise speed.
#[derive(Clone, PartialEq, Debug)]
pub struct Found {
    pub checked: Arc<Checked>,
    pub lines: Vec<(Kind, Vec<Point>)>,
    /// Where no station sees the path clearly.
    pub obstructed: Vec<Stretch>,
    pub overlapped: Vec<Stretch>,
    /// The share (0..1) of the path whose terrain isn't known.
    pub unknown: f64,
    /// The share where only that keeps two stations from seeing it.
    pub overlap_unknown: f64,
    /// m/s
    pub cruise: Option<f64>,
}

const fn rank(s: LosStatus) -> u8 {
    match s {
        LosStatus::Clear => 0,
        LosStatus::Fresnel => 1,
        LosStatus::Blocked => 2,
        LosStatus::Unknown => 3,
    }
}

/// Clear if any is; else unknown if any is (it might be clear); else the better one.
fn best(of: impl Iterator<Item = LosStatus> + Clone) -> LosStatus {
    if of.clone().any(|s| s == LosStatus::Clear) {
        return LosStatus::Clear;
    }
    if of.clone().any(|s| s == LosStatus::Unknown) {
        return LosStatus::Unknown;
    }
    of.min_by_key(|s| rank(*s)).unwrap_or(LosStatus::Unknown)
}

/// The path between two samples: the best line any station has, each one's the worse of its ends.
struct Part {
    from: Point,
    to: Point,
    length: f64,
    status: LosStatus,
    clear: usize,
    unknown: usize,
}

fn length(a: &Point, b: &Point) -> f64 {
    distance_m(a.0, b.0).hypot(b.1 - a.1)
}

impl Line {
    /// Each station's line to the part from sample `i` on: the worse of its ends.
    fn worse(&self, i: usize) -> impl Iterator<Item = LosStatus> + Clone + '_ {
        self.status.iter().map(move |s| {
            let (a, b) = (status_at(s, i), status_at(s, i + 1));
            if rank(a) >= rank(b) { a } else { b }
        })
    }

    /// How far on in `KINDS` the part from sample `i` on is.
    fn drawn(&self, i: usize) -> usize {
        let of = self.worse(i);
        let several = of.clone().filter(|s| *s == LosStatus::Clear).count() >= 2;
        let kind = if several { Kind::Overlap } else { Kind::Of(best(of)) };
        KINDS.iter().position(|k| *k == kind).unwrap_or(0)
    }

    fn parts(&self) -> Vec<Part> {
        let part = |(i, [from, to]): (usize, &[Point; 2])| {
            let of = self.worse(i);
            let count = |x: LosStatus| of.clone().filter(|s| *s == x).count();
            Part {
                from: *from,
                to: *to,
                length: length(from, to),
                status: best(of.clone()),
                clear: count(LosStatus::Clear),
                unknown: count(LosStatus::Unknown),
            }
        };
        self.points.array_windows().enumerate().map(part).collect()
    }
}

/// One sample's status, of a station's; Unknown where it has none.
fn status_at(of: &[LosStatus], i: usize) -> LosStatus {
    of.get(i).copied().unwrap_or(LosStatus::Unknown)
}

/// The stretch these parts make: the first and those after it.
fn stretch(kind: Kind, first: &Part, rest: &[Part]) -> Stretch {
    let total = rest.iter().fold(first.length, |sum, p| sum + p.length);
    let (mut left, mut half) = (total / 2.0, first);
    for p in rest {
        if half.length >= left {
            break;
        }
        left -= half.length;
        half = p;
    }
    let (a, b) = (half.from, half.to);
    let t = if half.length > 0.0 { left / half.length } else { 0.0 };
    let east = unwrap_lon(a.0.1, b.0.1) - a.0.1;
    let mid = ((a.0.0 + (b.0.0 - a.0.0) * t, wrap_lon(a.0.1 + east * t)), a.1 + (b.1 - a.1) * t);
    Stretch { kind, length: total, mid }
}

fn find(checked: Arc<Checked>, cruise: Option<f64>) -> Found {
    let m = |s: f64| cruise.map_or(0.0, |v| s * v);
    let mut f = Found {
        checked: checked.clone(),
        lines: Vec::new(),
        obstructed: Vec::new(),
        overlapped: Vec::new(),
        unknown: 0.0,
        overlap_unknown: 0.0,
        cruise,
    };
    let mut all = 0.0;
    for (n, line) in checked.lines.iter().enumerate() {
        let parts = line.parts();
        for p in &parts {
            all += p.length;
            f.unknown += if p.status == LosStatus::Unknown { p.length } else { 0.0 };
            let could = p.clear < 2 && p.clear + p.unknown >= 2;
            f.overlap_unknown += if could { p.length } else { 0.0 };
        }
        let kind = |p: &Part| if p.clear >= 2 { Kind::Overlap } else { Kind::Of(p.status) };
        for run in parts.chunk_by(|a, b| kind(a) == kind(b)) {
            let [first, rest @ ..] = run else { continue };
            let mut k = kind(first);
            if k == Kind::Overlap {
                let s = stretch(k, first, rest);
                if s.length >= m(MIN_OVERLAP_S) {
                    f.overlapped.push(s);
                } else {
                    k = Kind::Of(LosStatus::Clear);
                }
            }
            f.lines.push((k, [first.from].into_iter().chain(run.iter().map(|p| p.to)).collect()));
        }
        obstructions(&parts, m(JOIN_GAP_S), if n == 0 { m(TAKEOFF_S) } else { 0.0 }, &mut f.obstructed);
    }
    if all > 0.0 {
        f.unknown /= all;
        f.overlap_unknown /= all;
    }
    f
}

/// A clear stretch shorter than `join` (m) between two joins them; an unknown one never does. One
/// from the first point shorter than `takeoff` (m) is left out.
fn obstructions(parts: &[Part], join: f64, takeoff: f64, out: &mut Vec<Stretch>) {
    /// First part, past the last obstructed one, the worst.
    type Run = (usize, usize, LosStatus);
    let mut run: Option<Run> = None;
    let mut gap = 0.0;
    let mut close = |run: &mut Option<Run>| {
        if let Some((from, to, worst)) = run.take()
            && let Some([first, rest @ ..]) = parts.get(from..to)
        {
            let s = stretch(Kind::Of(worst), first, rest);
            if from > 0 || s.length >= takeoff {
                out.push(s);
            }
        }
    };
    for (i, p) in parts.iter().enumerate() {
        match p.status {
            LosStatus::Unknown => close(&mut run),
            LosStatus::Clear => {
                gap += p.length;
                if gap >= join {
                    close(&mut run);
                }
            }
            s => {
                let (from, _, worst) = run.unwrap_or((i, i, s));
                run = Some((from, i + 1, if rank(s) > rank(worst) { s } else { worst }));
                gap = 0.0;
            }
        }
    }
    close(&mut run);
}

/// Where on the checked path the pointer is: each station's status there.
pub struct Spot {
    pub at: Point,
    pub status: Vec<LosStatus>,
}

impl Found {
    /// The sample at the pointer: on the line between two that passes nearest, within `near`
    /// points, the nearer of them. `screen`: where a point is drawn; None: behind the camera.
    /// `flat`: seen from above; of lines on each other the one drawn on top.
    pub fn spot(&self, pointer: [f32; 2], near: f32, flat: bool, screen: impl Fn(&Point) -> Option<[f32; 2]>) -> Option<Spot> {
        /// Lines this close (points) are on each other.
        const SAME: f32 = 2.0;
        let mut best: (f32, Option<(usize, usize)>) = (near, None);
        // How far, how far up it is drawn, the line and the sample.
        let mut all: Vec<(f32, usize, (usize, usize))> = Vec::new();
        for (n, line) in self.checked.lines.iter().enumerate() {
            let mut before: Option<[f32; 2]> = None;
            for (i, p) in line.points.iter().enumerate() {
                let now = screen(p);
                if let (Some(a), Some(b)) = (before, now) {
                    let ab = [b[0] - a[0], b[1] - a[1]];
                    let to = [pointer[0] - a[0], pointer[1] - a[1]];
                    let t = ((to[0] * ab[0] + to[1] * ab[1]) / (ab[0] * ab[0] + ab[1] * ab[1]).max(1e-6)).clamp(0.0, 1.0);
                    let far = (ab[0] * t - to[0]).hypot(ab[1] * t - to[1]);
                    let sample = (n, if t < 0.5 { i - 1 } else { i });
                    if flat && far <= near {
                        all.push((far, line.drawn(i - 1), sample));
                    }
                    if far <= best.0 {
                        best = (far, Some(sample));
                    }
                }
                before = now;
            }
        }
        let top = all
            .iter()
            .filter(|p| p.0 <= best.0 + SAME)
            .max_by(|a, b| a.1.cmp(&b.1).then(b.0.total_cmp(&a.0)));
        let (n, i) = top.map(|p| p.2).or(best.1)?;
        let line = self.checked.lines.get(n)?;
        Some(Spot {
            at: *line.points.get(i)?,
            status: line.status.iter().map(|s| status_at(s, i)).collect(),
        })
    }
}

struct Job {
    of: u64,
    mission: Mission,
    antennas: Vec<LosAntenna>,
    radio: LosRadio,
    ground: Arc<Ground>,
    heights: Arc<dyn GroundSource>,
    /// What must be clear isn't known.
    no_criterion: bool,
}

struct Done {
    of: u64,
    result: Result<Arc<Checked>, String>,
}

struct LiveJob {
    of: u64,
    antennas: Vec<LosAntenna>,
    radio: LosRadio,
    to: (f64, f64, f64),
    heights: Arc<dyn GroundSource>,
    /// What must be clear isn't known.
    no_criterion: bool,
}

struct LiveDone {
    of: u64,
    live: Vec<Option<Live>>,
}

/// Without home only what is given in altitudes above sea level can be placed.
fn without_home(m: &Mission) -> (Vec<(bool, Vec<Point>)>, bool) {
    let place = |p: &PathPoint| {
        let it = &m.rows.get(p.row?)?.item;
        (it.frame == ABSOLUTE && has_position(it)).then_some((p.at(), it.z))
    };
    let all: Vec<Option<Point>> = m.path.iter().map(place).collect();
    let runs = all.split(Option::is_none).map(|r| r.iter().flatten().copied().collect::<Vec<Point>>());
    (runs.filter(|r| r.len() > 1).map(|r| (true, r)).collect(), all.contains(&None))
}

/// Samples checked before a page may draw a frame: up to 600 heights each.
const AT_ONCE: usize = 8;

/// Does a part of the check each time it is called.
fn check(job: Job) -> impl FnMut() -> Option<Done> + Send + 'static {
    let Job {
        of,
        mission: m,
        antennas,
        radio,
        ground,
        heights,
        no_criterion,
    } = job;
    let param = |n: &str| m.params.get(n).copied();
    let known = known_path(m.home.as_ref(), &m.rows, &m.rally, m.family, m.leg_path, &m.jumps, &m.loiters, &param, &|p| {
        ground.at(p)
    });
    let (path, gaps) = known.map_or_else(|| without_home(&m), |p| (p, false));
    let mut check = PathCheck::new(path, gaps, antennas, radio, heights);
    move || {
        let mut result = check.go_on(AT_ONCE)?;
        if no_criterion && let Ok(c) = &mut result {
            let all = c.lines.iter_mut().flat_map(|l| &mut l.status).flatten();
            all.for_each(|s| *s = unsure(*s));
        }
        Some(Done {
            of,
            result: result.map(Arc::new),
        })
    }
}

type Lookup = Box<dyn Fn(f64, f64) -> Terrain + Send>;

/// A path checked from one antenna after the other.
struct PathCheck {
    paths: Vec<Vec<(f64, f64, f64)>>,
    antennas: Vec<LosAntenna>,
    radio: LosRadio,
    heights: Arc<dyn GroundSource>,
    /// From the antenna whose top comes next in `out`.
    now: Option<Analysis<Lookup>>,
    out: Checked,
}

impl PathCheck {
    /// `path`: whether a line's altitudes are known, and its points.
    fn new(path: Vec<(bool, Vec<Point>)>, gaps: bool, antennas: Vec<LosAntenna>, radio: LosRadio, heights: Arc<dyn GroundSource>) -> Self {
        let finite = |p: &Point| p.0.0.is_finite() && p.0.1.is_finite() && p.1.is_finite();
        let paths = path
            .iter()
            .map(|(known, p)| match known {
                true => p.iter().filter(|p| finite(p)).map(|p| (p.0.0, p.0.1, p.1)).collect(),
                false => Vec::new(),
            })
            .collect();
        let mut out = Checked {
            partial: gaps || path.iter().any(|p| !p.0),
            gaps,
            ..Checked::default()
        };
        // Nothing is said of a line whose altitudes are only guessed.
        out.lines = path
            .into_iter()
            .map(|(known, points)| Line {
                status: if known {
                    Vec::new()
                } else {
                    vec![vec![LosStatus::Unknown; points.len()]; antennas.len()]
                },
                points,
            })
            .collect();
        Self {
            paths,
            antennas,
            radio,
            heights,
            now: None,
            out,
        }
    }

    /// Checks up to `samples` more; the result once there are no more.
    fn go_on(&mut self, samples: usize) -> Option<Result<Checked, String>> {
        let n = self.out.tops.len();
        let Some(a) = self.antennas.get(n) else { return Some(Ok(self.finish())) };
        let now = match &mut self.now {
            Some(now) => now,
            none => {
                let heights = self.heights.clone();
                let ground: Lookup = Box::new(move |lat, lon| heights.ground(lat, lon, true));
                match Analysis::new(a, &self.radio, &self.paths, ground) {
                    Ok(new) => none.insert(new),
                    Err(e) => return Some(Err(e)),
                }
            }
        };
        if !now.go_on(samples) {
            return None;
        }
        let r = self.now.take()?.finish();
        let out = &mut self.out;
        out.pending |= r.pending;
        out.incomplete |= r.antenna_ground.is_none();
        out.tops.push(r.antenna_ground.map(|g| ((a.lat, a.lon), g + a.height)));
        for (line, samples) in out.lines.iter_mut().zip(r.paths).filter(|(l, _)| l.status.len() <= n) {
            if n == 0 {
                line.points = samples.iter().map(|s| ((s.lat, s.lon), s.alt)).collect();
            }
            line.status.push(samples.iter().map(|s| s.status).collect());
        }
        None
    }

    fn finish(&mut self) -> Checked {
        let mut out = std::mem::take(&mut self.out);
        out.lines.retain(|l| l.points.len() > 1);
        out.incomplete |= out.partial || out.lines.iter().flat_map(|l| &l.status).any(|s| s.contains(&LosStatus::Unknown));
        out
    }
}

fn check_live(job: LiveJob) -> LiveDone {
    let one = |a: &LosAntenna| {
        let r = analyze(a, &job.radio, &[vec![job.to]], |lat, lon| job.heights.ground(lat, lon, true)).ok()?;
        let s = r.paths.first()?.first()?;
        Some(Live {
            status: if job.no_criterion { unsure(s.status) } else { s.status },
            clearance: s.clearance.filter(|_| !job.no_criterion),
        })
    };
    LiveDone {
        of: job.of,
        live: job.antennas.iter().map(one).collect(),
    }
}

/// Checks a mission again and again while a map shows it.
pub struct Los {
    wanted: Cell<bool>,
    seen: Option<Instant>,
    sites: Vec<Site>,
    of: u64,
    /// The next check, not before then.
    due: Option<Instant>,
    /// The check `of` is under way.
    waiting: bool,
    /// When the last one was there, and how much ground was known as it started.
    done: Option<(Instant, Arc<Done>)>,
    ground: u64,
    worker: Worker<Job, Done>,
    live_of: u64,
    live_next: Option<Instant>,
    live_worker: Worker<LiveJob, LiveDone>,
    no_criterion: bool,
    found: Option<Arc<Found>>,
    report: Option<LosReport>,
}

impl Default for Los {
    fn default() -> Self {
        Self {
            wanted: Cell::new(false),
            seen: None,
            sites: Vec::new(),
            of: 0,
            due: None,
            waiting: false,
            done: None,
            ground: 0,
            worker: Worker::new("antenna-los"),
            live_of: 0,
            live_next: None,
            live_worker: Worker::new("antenna-los-now"),
            no_criterion: false,
            found: None,
            report: None,
        }
    }
}

impl Los {
    /// Called by a map in every frame it shows it. True: another frame is needed for it.
    pub fn want(&self) -> bool {
        self.wanted.set(true);
        self.report.is_none()
    }

    /// Of the mission as it is now; None: not checked yet.
    pub fn found(&self) -> Option<&Arc<Found>> {
        self.found.as_ref()
    }

    pub fn sites(&self) -> &[Site] {
        &self.sites
    }

    /// None: no map shows it.
    pub fn report(&self) -> Option<&LosReport> {
        self.report.as_ref()
    }

    /// What a map's switch says while it is on, and whether that is an error.
    pub fn note(&self) -> Option<(String, bool)> {
        let r = self.report.as_ref()?;
        if self.sites.is_empty() {
            return Some((
                "No ground station yet: home isn't known and none is placed (MISSION, the Elements panel)".into(),
                false,
            ));
        }
        if let Some(e) = &r.error {
            return Some((e.clone(), true));
        }
        if self.no_criterion {
            return Some(("Nothing shows as clear until a criterion is chosen (MISSION, the Elements panel)".into(), false));
        }
        let share = (r.unknown? * 100.0).round().clamp(1.0, 100.0);
        let some = self.found.as_ref().is_some_and(|f| f.checked.incomplete);
        some.then(|| {
            let what = if r.partial { "Altitude or terrain" } else { "Terrain" };
            (format!("{what} not known for {share}% of the path (gray)"), false)
        })
    }

    /// Call every frame.
    pub fn update(&mut self, a: Ask, ground: &Arc<Ground>, heights: &Arc<dyn GroundSource>, wake: &Wake, mission: impl FnOnce() -> Mission) {
        let now = Instant::now();
        if self.wanted.take() {
            self.seen = Some(now);
        }
        let Some(seen) = self.seen else { return };
        if now.duration_since(seen) > SHOWN_FOR {
            (self.seen, self.found, self.report, self.done, self.of) = (None, None, None, None, 0);
            (self.due, self.live_next, self.live_of) = (None, None, 0);
            self.sites.clear();
            return;
        }
        wake.after(SHOWN_FOR * 2);
        self.sites = sites(a.gcs, a.home);
        let antennas: Vec<LosAntenna> = self
            .sites
            .iter()
            .map(|s| LosAntenna {
                lat: s.at.0,
                lon: s.at.1,
                height: s.height,
            })
            .collect();
        let radio = radio(a.gcs);
        let mut h = DefaultHasher::new();
        let no_criterion = a.gcs.criterion_unknown;
        self.no_criterion = no_criterion;
        format!("{antennas:?} {radio:?} {no_criterion}").hash(&mut h);
        heights.changes().hash(&mut h);
        let mut live = h.clone();
        a.revision.hash(&mut h);
        let of = h.finish();
        if self.of != of {
            // An answer about another path is never shown.
            (self.of, self.found, self.done, self.waiting) = (of, None, None, false);
            self.due = (!antennas.is_empty()).then(|| now + a.rest);
        }
        self.take(now);
        if self.due.is_none()
            && !self.waiting
            && let Some((at, Done { result: Ok(c), .. })) = self.done.as_ref().map(|(at, d)| (at, &**d))
            && c.incomplete
        {
            let soon = c.pending || self.ground != ground.revision();
            let again = *at + if soon { PENDING_AGAIN } else { MISSING_AGAIN };
            wake.after(again.saturating_duration_since(now));
            self.due = (now >= again).then_some(now);
        }
        match self.due {
            Some(t) if now >= t => {
                (self.due, self.waiting, self.ground) = (None, true, ground.revision());
                let job = Job {
                    of,
                    mission: mission(),
                    antennas: antennas.clone(),
                    radio,
                    ground: ground.clone(),
                    heights: heights.clone(),
                    no_criterion,
                };
                self.worker.request_in_parts(job, || (check, waker(wake)));
            }
            Some(t) => wake.after(t - now),
            None => {}
        }

        let vehicle = a.vehicle.filter(|_| !antennas.is_empty());
        vehicle.map(|v| v.sysid).hash(&mut live);
        let live = live.finish();
        if self.live_of != live {
            (self.live_of, self.live_next) = (live, None);
        }
        if let Some(v) = vehicle {
            if self.live_next.is_none_or(|t| now >= t) {
                self.live_next = Some(now + LIVE_EVERY);
                let job = LiveJob {
                    of: live,
                    antennas,
                    radio,
                    to: (v.at.0, v.at.1, v.alt),
                    heights: heights.clone(),
                    no_criterion,
                };
                self.live_worker.request(job, || (check_live, waker(wake)));
            }
            wake.after(LIVE_EVERY);
        }
        self.tell(&a, vehicle.is_some());
    }

    fn take(&mut self, now: Instant) {
        let Some(d) = self.worker.latest().filter(|d| d.of == self.of) else { return };
        if self.done.as_ref().is_none_or(|(_, had)| !Arc::ptr_eq(had, &d)) {
            (self.done, self.waiting) = (Some((now, d)), false);
        }
    }

    fn tell(&mut self, a: &Ask, vehicle: bool) {
        let cruise = a.gcs.cruise.or(a.cruise).filter(|v| *v > 0.0);
        let result = self.done.as_ref().map(|(_, d)| &d.result);
        self.found = result.and_then(|r| r.as_ref().ok()).map(|c| match &self.found {
            Some(f) if Arc::ptr_eq(&f.checked, c) && f.cruise == cruise => f.clone(),
            _ => Arc::new(find(c.clone(), cruise)),
        });
        let error = match result {
            _ if self.sites.is_empty() => Some(NO_STATION.into()),
            Some(Err(e)) => Some(e.clone()),
            _ => None,
        };
        let live = self.live_worker.latest().filter(|l| vehicle && l.of == self.live_of);
        let f = self.found.as_deref();
        let lengths = |s: &[Stretch]| s.iter().map(|s| s.length).collect();
        self.report = Some(LosReport {
            stations: self.sites.iter().map(|s| s.station).collect(),
            error,
            obstructed: f.map_or_else(Vec::new, |f| lengths(&f.obstructed)),
            overlapped: f.map_or_else(Vec::new, |f| lengths(&f.overlapped)),
            unknown: f.map(|f| f.unknown),
            overlap_unknown: f.map(|f| f.overlap_unknown),
            partial: f.is_some_and(|f| f.checked.partial),
            live: live.map_or_else(Vec::new, |l| l.live.clone()),
            vehicle_cruise: a.cruise,
        });
    }
}

fn waker(wake: &Wake) -> impl Fn() + Send + 'static {
    let wake = wake.clone();
    move || wake.now()
}

#[cfg(test)]
mod tests {
    use LosStatus::{Blocked as B, Clear as C, Fresnel as F, Unknown as U};

    use super::*;

    /// 100 m between samples, eastward on the equator.
    fn line(status: &[&[LosStatus]]) -> Line {
        let place = |i: usize| ((0.0, i as f64 * 100.0 / 111_194.93), 500.0);
        Line {
            points: (0..status[0].len()).map(place).collect(),
            status: status.iter().map(|s| s.to_vec()).collect(),
        }
    }
    fn found(lines: Vec<Line>, cruise: Option<f64>) -> Found {
        find(Arc::new(Checked { lines, ..Checked::default() }), cruise)
    }
    fn lengths(s: &[Stretch]) -> Vec<f64> {
        s.iter().map(|s| s.length.round()).collect()
    }
    fn kinds(f: &Found) -> Vec<Kind> {
        f.lines.iter().map(|l| l.0).collect()
    }

    fn check_path(path: Vec<(bool, Vec<Point>)>, from: &[LosAntenna], heights: &Arc<dyn GroundSource>) -> Checked {
        let mut check = PathCheck::new(path, false, from.to_vec(), PLAIN, heights.clone());
        loop {
            if let Some(r) = check.go_on(3) {
                return r.unwrap();
            }
        }
    }

    #[test]
    fn unknown_ground_never_passes_for_clear() {
        let f = found(vec![line(&[&[C, C, U, C, C]])], None);
        assert_eq!(kinds(&f), [Kind::Of(C), Kind::Of(U), Kind::Of(C)]);
        assert!((f.unknown - 0.5).abs() < 1e-6 && f.obstructed.is_empty());
        // Another that sees it does; one that is blocked says nothing of the unknown one.
        assert_eq!(best([U, C].into_iter()), C);
        assert_eq!(best([U, B].into_iter()), U);
        assert_eq!(best([F, B].into_iter()), F);
        assert_eq!(best([].into_iter()), U);
    }

    /// Two turns of a loiter, one over the other: the lower is blocked.
    #[test]
    fn from_above_the_blocked_turn_is_the_one_pointed_at() {
        let turn = |s: LosStatus| line(&[&[s, s, s]]);
        let screen = |p: &Point| Some([(p.0.1 * 111_194.93) as f32, 0.0]);
        let at = [90.0, 3.0];
        for lines in [vec![turn(B), turn(C)], vec![turn(C), turn(B)]] {
            let f = found(lines, None);
            assert_eq!(f.spot(at, 12.0, true, screen).unwrap().status, [B]);
            assert!(f.spot([90.0, 13.0], 12.0, true, screen).is_none());
        }
        // In 3D the nearest, whatever it is.
        let f = found(vec![turn(B), turn(C)], None);
        assert_eq!(f.spot(at, 12.0, false, screen).unwrap().status, [C]);
        assert_eq!(KINDS.last(), Some(&Kind::Of(B)));
    }

    #[test]
    fn close_obstructions_are_one_and_the_takeoff_is_left_out() {
        let s: &[LosStatus] = &[B, B, C, C, C, C, F, F, C, B, B, C, C];
        // Without a speed each is its own, from the clear sample before to the one after.
        assert_eq!(lengths(&found(vec![line(&[s])], None).obstructed), [200.0, 600.0]);
        // 60 m/s: 300 m apart are joined, all from the start, and too long for a takeoff.
        let f = found(vec![line(&[s])], Some(61.0));
        assert_eq!(lengths(&f.obstructed), [1100.0]);
        assert_eq!(f.obstructed[0].kind, Kind::Of(B));
        assert!((f.obstructed[0].mid.0.1 * 111_194.93 - 550.0).abs() < 1.0);
        let start = |v| lengths(&found(vec![line(&[&[B, C, C, C, C, C, C, C, C, C]])], Some(v)).obstructed);
        assert_eq!(start(40.0), [100.0]);
        assert_eq!(start(60.0), [] as [f64; 0], "under 2 s");
        // Unknown between two keeps them apart.
        assert_eq!(found(vec![line(&[&[B, B, U, B, B]])], Some(100.0)).obstructed.len(), 1);
    }

    #[test]
    fn where_two_see_it_the_link_can_be_handed_over() {
        let two: [&[LosStatus]; 2] = [&[C, C, C, C, C, B, B], &[B, B, C, C, C, C, B]];
        let f = found(vec![line(&two)], None);
        assert_eq!(kinds(&f), [Kind::Of(C), Kind::Overlap, Kind::Of(C), Kind::Of(B)]);
        assert_eq!(lengths(&f.overlapped), [200.0]);
        // Too short at 150 m/s: plain clear.
        let f = found(vec![line(&two)], Some(150.0));
        assert!(f.overlapped.is_empty() && !kinds(&f).contains(&Kind::Overlap));
        let f = found(vec![line(&[&[C, C, C], &[U, U, B]])], None);
        assert_eq!((f.unknown, f.overlap_unknown), (0.0, 1.0));
    }

    /// A ridge north of home, no terrain past 41.05 N.
    struct Ridge;
    impl GroundSource for Ridge {
        fn lookup(&self, lat: f64, _: f64) -> Terrain {
            match lat {
                l if l > 41.05 => Terrain::Missing,
                l if (l - 41.02).abs() < 0.001 => Terrain::Height(300.0),
                _ => Terrain::Height(100.0),
            }
        }
    }
    const HOME: LosAntenna = LosAntenna {
        lat: 41.0,
        lon: -87.0,
        height: 2.0,
    };
    const PLAIN: LosRadio = LosRadio { fresnel: None, k_factor: None };

    #[test]
    fn a_guessed_altitude_is_not_checked() {
        let heights: Arc<dyn GroundSource> = Arc::new(Ridge);
        let (a, b, c) = (((41.001, -87.0), 180.0), ((41.04, -87.0), 180.0), ((41.045, -87.0), 5000.0));
        let path = vec![(true, vec![a, b]), (false, vec![b, c])];
        let r = check_path(path, &[HOME, HOME], &heights);
        assert_eq!(r.tops[0], Some(((41.0, -87.0), 102.0)));
        assert!(r.partial && r.incomplete && !r.pending);
        let s = &r.lines[0].status;
        assert_eq!((s.len(), s[0][0], *s[0].last().unwrap()), (2, C, B));
        assert_eq!(r.lines[1].status, [[U, U], [U, U]], "high enough to be clear, but only a guess");
        // Past the end of the terrain.
        let far = vec![(true, vec![((41.06, -87.0), 5000.0), ((41.07, -87.0), 5000.0)])];
        let r = check_path(far, &[HOME], &heights);
        assert!(r.incomplete && !r.partial && r.lines[0].status[0].iter().all(|s| *s == U));
    }

    #[test]
    fn it_is_checked_while_a_map_shows_it() {
        let wake = Wake::default();
        let heights: Arc<dyn GroundSource> = Arc::new(Ridge);
        let ground = Arc::new(Ground::new(heights.clone(), || {}));
        let mut plan = crate::plan::Plan::default();
        plan.set_home(41.0, -87.0, Some(100.0), None);
        plan.add_station(41.03, -87.0);
        let mut los = Los::default();
        let mission = || Mission {
            home: Some(crate::terrain_legs::fixtures::item(16, 41.0, -87.0, 100.0, ABSOLUTE).item),
            rows: vec![crate::terrain_legs::fixtures::wp(41.04, -87.0, 80.0)],
            rally: Vec::new(),
            family: 1,
            leg_path: LegPath::ArduPlane,
            path: Vec::new(),
            jumps: Vec::new(),
            loiters: LoiterPaths::new(),
            params: HashMap::new(),
        };
        let update = |los: &mut Los, revision| {
            let ask = Ask {
                gcs: plan.gcs(),
                home: Some((41.0, -87.0)),
                vehicle: Some(Aircraft {
                    sysid: 1,
                    at: (41.04, -87.0),
                    alt: 180.0,
                }),
                cruise: Some(20.0),
                revision,
                rest: Duration::ZERO,
            };
            los.update(ask, &ground, &heights, &wake, mission);
        };
        update(&mut los, 1);
        assert!(los.report().is_none(), "no map asked");
        assert!(los.want());
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(20) && !los.report().is_some_and(|r| r.unknown.is_some() && !r.live.is_empty()) {
            los.want();
            update(&mut los, 1);
            std::thread::sleep(Duration::from_millis(5));
        }
        let r = los.report().unwrap();
        assert_eq!((r.stations.len(), r.error.as_deref(), r.unknown), (2, None, Some(0.0)));
        // Home doesn't see it behind the ridge, the other does.
        assert_eq!([r.live[0].unwrap().status, r.live[1].unwrap().status], [B, C]);
        assert!(los.note().is_none());
        // Changed: nothing is said until it is checked again.
        los.want();
        update(&mut los, 2);
        assert!(los.found().is_none() && los.report().unwrap().unknown.is_none());

        // What must be clear isn't known: blocked stays, clear doesn't.
        let mut unsure = plan.gcs().clone();
        unsure.criterion_unknown = true;
        let start = Instant::now();
        let known = |los: &Los| los.report().is_some_and(|r| r.unknown.is_some() && r.live.iter().flatten().count() == 2);
        while start.elapsed() < Duration::from_secs(20) && !known(&los) {
            los.want();
            let ask = Ask {
                gcs: &unsure,
                home: Some((41.0, -87.0)),
                vehicle: Some(Aircraft {
                    sysid: 1,
                    at: (41.04, -87.0),
                    alt: 180.0,
                }),
                cruise: Some(20.0),
                revision: 2,
                rest: Duration::ZERO,
            };
            los.update(ask, &ground, &heights, &wake, mission);
            std::thread::sleep(Duration::from_millis(5));
        }
        let r = los.report().unwrap();
        assert_eq!([r.live[0].unwrap().status, r.live[1].unwrap().status], [B, U]);
        assert!(r.unknown.unwrap() > 0.0 && !kinds(los.found().unwrap()).contains(&Kind::Of(C)));
        assert!(los.note().unwrap().0.contains("criterion"));
        std::thread::sleep(SHOWN_FOR + Duration::from_millis(50));
        update(&mut los, 2);
        assert!(los.report().is_none() && los.sites().is_empty(), "switched off");
    }
}
