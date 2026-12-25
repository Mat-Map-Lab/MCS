//! The mission against the ground: each leg flown straight and each loiter circle, how close it
//! comes, as the mission table marks it (on the waypoint's Alt, a DO_JUMP's on its Jump to) and the
//! maps show it (src/mission/groundCheck.ts). [`Ground`] looks the heights up, [`GroundCheck`] runs
//! the check; both off the UI thread.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use mcs_map::srtm::Terrain;
use mcs_map::terrain_source::TerrainDataset;
use mcs_mission::MissionItem;
use mcs_mission::mission_commands::{COPTER, PLANE};

use super::geo::{LatLon, home_set};
use super::jumps::{RALLY_UNREAD_NOTE, mission_jumps};
use super::radii::mission_radii;
use super::terrain_legs::*;
use crate::heights::HeightSource;
use crate::plan::{Item, get_field};

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

// ---------------------------------------------------------------- the ground, looked up

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum GroundAt {
    /// Meters AMSL.
    Height(f64),
    #[default]
    Loading,
    /// No data for now (offline, none on the server).
    Missing,
}

impl GroundAt {
    pub fn height(self) -> Option<f64> {
        match self {
            GroundAt::Height(h) => Some(h),
            _ => None,
        }
    }
}

/// A point on the sample grid (`GRID_DEG`).
type Key = (i32, i32);

fn key_of((lat, lon): LatLon) -> Key {
    ((lat / GRID_DEG).round() as i32, (lon / GRID_DEG).round() as i32)
}

/// What one lookup is answered from as a whole, by either dataset: its 1° SRTM square and its
/// level-12 Terrain Tile. One point's "downloading" or "no data" holds for the cell, never for more.
type Cell = (i32, i32, i32, i32);

fn cell_of((lat, lon): Key) -> Cell {
    let (lat, lon) = (f64::from(lat) * GRID_DEG, f64::from(lon) * GRID_DEG);
    let n = f64::from(1u32 << mcs_map::terrain_tiles::LOOKUP_LEVEL);
    let r = lat.clamp(-85.0511, 85.0511).to_radians();
    let x = ((lon + 180.0).rem_euclid(360.0) / 360.0 * n).floor().min(n - 1.0);
    let y = ((1.0 - (r.tan() + 1.0 / r.cos()).ln() / std::f64::consts::PI) / 2.0 * n)
        .floor()
        .clamp(0.0, n - 1.0);
    (lat.floor() as i32, lon.floor() as i32, x as i32, y as i32)
}

/// While a cell downloads, ask again this often.
const RETRY: Duration = Duration::from_millis(1500);
/// A cell without data is asked again after this.
const NO_DATA: Duration = Duration::from_secs(30);
/// Tell of new heights at most this often.
const WAKE_EVERY: Duration = Duration::from_millis(100);
/// Lookups between two looks at the time.
const BATCH: usize = 1024;

#[derive(Default)]
struct Heights {
    known: HashMap<Key, f64>,
    /// Wanted, by cell.
    wanted: HashMap<Cell, HashSet<Key>>,
    /// Downloading: not asked again before this.
    waiting: HashMap<Cell, Instant>,
    /// No data until this.
    no_data: HashMap<Cell, Instant>,
    /// Goes up when what is known is thrown away: answers asked for before are dropped.
    epoch: u64,
    started: bool,
    stop: bool,
}

impl Heights {
    /// What is known at `p`; else it is wanted (true).
    fn at(&mut self, p: LatLon, now: Instant) -> (GroundAt, bool) {
        if !p.0.is_finite() || !p.1.is_finite() {
            return (GroundAt::Missing, false);
        }
        let key = key_of(p);
        if let Some(h) = self.known.get(&key) {
            return (GroundAt::Height(*h), false);
        }
        let cell = cell_of(key);
        if self.no_data.get(&cell).is_some_and(|t| *t > now) {
            return (GroundAt::Missing, false);
        }
        (GroundAt::Loading, self.wanted.entry(cell).or_default().insert(key))
    }

    /// Some wanted points of one cell that isn't waiting for its download.
    fn batch(&mut self, now: Instant) -> Option<(Cell, Vec<Key>)> {
        let cell = *self.wanted.keys().find(|c| self.waiting.get(c).is_none_or(|t| *t <= now))?;
        let keys = self.wanted.get_mut(&cell)?;
        let some: Vec<Key> = keys.iter().copied().take(BATCH).collect();
        for k in &some {
            keys.remove(k);
        }
        if keys.is_empty() {
            self.wanted.remove(&cell);
        }
        Some((cell, some))
    }
}

struct Shared {
    source: Arc<dyn HeightSource>,
    heights: Mutex<Heights>,
    /// Something is wanted, or it is time to stop.
    work: Condvar,
    revision: AtomicU64,
    wake: Box<dyn Fn() + Send + Sync>,
}

/// Ground heights on the sample grid, for the whole session (a few bytes a point). Never blocks:
/// what isn't known is looked up by a thread of its own, which ends when this is dropped.
pub struct Ground(Arc<Shared>);

impl Ground {
    /// `wake`: heights arrived (called from the thread, at most ~10 times a second).
    pub fn new(source: Arc<dyn HeightSource>, wake: impl Fn() + Send + Sync + 'static) -> Self {
        let (heights, work, revision) = Default::default();
        Self(Arc::new(Shared {
            source,
            heights,
            work,
            revision,
            wake: Box::new(wake),
        }))
    }

    /// Goes up when heights arrived, or were forgotten.
    pub fn revision(&self) -> u64 {
        self.0.revision.load(Ordering::Acquire)
    }

    pub fn at(&self, p: LatLon) -> GroundAt {
        self.each([p], |_, g| g)
    }

    /// The ground under each sample, and how much of it is known.
    pub fn under(&self, samples: &[Sample]) -> (Vec<Option<f64>>, GroundStatus) {
        let mut out = Vec::with_capacity(samples.len());
        let status = self.each(samples.iter().map(|q| q.at), |worst: GroundStatus, g| {
            out.push(g.height());
            worst.max(match g {
                GroundAt::Height(_) => GroundStatus::Ok,
                GroundAt::Loading => GroundStatus::Loading,
                GroundAt::Missing => GroundStatus::Missing,
            })
        });
        (out, status)
    }

    fn each<T: Default>(&self, points: impl IntoIterator<Item = LatLon>, mut f: impl FnMut(T, GroundAt) -> T) -> T {
        let now = Instant::now();
        let (mut out, mut new) = (T::default(), false);
        let mut h = lock(&self.0.heights);
        for p in points {
            let (g, wanted) = h.at(p, now);
            new |= wanted;
            out = f(out, g);
        }
        if new {
            if !h.started {
                h.started = true;
                let shared = self.0.clone();
                if let Err(e) = std::thread::Builder::new().name("mission-ground".into()).spawn(move || look_up(&shared)) {
                    log::error!("the mission's ground lookup could not start: {e}");
                    h.started = false;
                }
            }
            self.0.work.notify_one();
        }
        out
    }

    /// The nearest ground known within ~20 m. For drawing while a moved leg's ground is looked up,
    /// not for checks.
    pub fn near(&self, p: LatLon) -> Option<f64> {
        const CELLS: i32 = 2;
        let (h, (lat, lon)) = (lock(&self.0.heights), key_of(p));
        let around = (-CELLS..=CELLS).flat_map(|i| (-CELLS..=CELLS).map(move |j| (i, j)));
        let known = around.filter_map(|(i, j)| Some((i * i + j * j, *h.known.get(&(lat + i, lon + j))?)));
        known.min_by_key(|(d, _)| *d).map(|(_, g)| g)
    }

    /// The maps are online again: what was missing may download now.
    pub fn retry_missing(&self) {
        self.forget(|h| h.no_data.clear());
    }

    /// Another terrain source: every height came from the old one.
    pub fn clear(&self) {
        self.forget(|h| {
            *h = Heights {
                epoch: h.epoch,
                started: h.started,
                stop: h.stop,
                ..Heights::default()
            }
        });
    }

    fn forget(&self, f: impl FnOnce(&mut Heights)) {
        {
            let mut h = lock(&self.0.heights);
            f(&mut h);
            h.waiting.clear();
            h.epoch += 1;
        }
        self.0.revision.fetch_add(1, Ordering::Release);
        self.0.work.notify_one();
        (self.0.wake)();
    }
}

impl Drop for Ground {
    fn drop(&mut self) {
        lock(&self.0.heights).stop = true;
        self.0.work.notify_one();
    }
}

fn look_up(s: &Shared) {
    // Since when there is news not told yet, and when some was told last.
    let mut news: Option<Instant> = None;
    let mut told: Option<Instant> = None;
    let mut h = lock(&s.heights);
    while !h.stop {
        let now = Instant::now();
        let batch = h.batch(now);
        // Tell when there is nothing left to look up now, or it has been a while.
        let may_tell = told.is_none_or(|t| now >= t + WAKE_EVERY);
        if may_tell && news.is_some_and(|t| batch.is_none() || now >= t + WAKE_EVERY) {
            (news, told) = (None, Some(now));
            s.revision.fetch_add(1, Ordering::Release);
            drop(h);
            (s.wake)();
            h = lock(&s.heights);
        }
        let Some((cell, keys)) = batch else {
            if h.stop {
                return;
            }
            // `wake` ran unlocked: something may be wanted since.
            if h.wanted.keys().any(|c| h.waiting.get(c).is_none_or(|t| *t <= Instant::now())) {
                continue;
            }
            let retry = h.wanted.keys().filter_map(|c| h.waiting.get(c)).min().copied();
            let tell = news.map(|_| told.map_or(now, |t| t + WAKE_EVERY));
            h = match retry.into_iter().chain(tell).min() {
                Some(t) => {
                    s.work
                        .wait_timeout(h, t.saturating_duration_since(Instant::now()))
                        .unwrap_or_else(PoisonError::into_inner)
                        .0
                }
                None => s.work.wait(h).unwrap_or_else(PoisonError::into_inner),
            };
            continue;
        };
        let epoch = h.epoch;
        drop(h);
        let mut found = Vec::with_capacity(keys.len());
        // Points not asked, and why: the rest of a cell that downloads, or has no data.
        let mut left: Option<(usize, Terrain)> = None;
        for (n, k) in keys.iter().enumerate() {
            match s.source.lookup(f64::from(k.0) * GRID_DEG, f64::from(k.1) * GRID_DEG) {
                Terrain::Height(z) => found.push((*k, z)),
                Terrain::Ocean => found.push((*k, 0.0)),
                // A gap in the data: the points beside it may have some.
                Terrain::Missing => left = Some((keys.len(), Terrain::Missing)),
                t @ (Terrain::Downloading | Terrain::Offline) => {
                    left = Some((n, t));
                    break;
                }
            }
        }
        h = lock(&s.heights);
        if h.epoch != epoch {
            continue; // from the old source, or from before the maps went online: whoever needs them asks again
        }
        let mut new = !found.is_empty();
        h.known.extend(found);
        let now = Instant::now();
        match left {
            Some((n, Terrain::Downloading)) => {
                h.wanted.entry(cell).or_default().extend(&keys[n..]);
                h.waiting.insert(cell, now + RETRY);
            }
            Some(_) => {
                h.no_data.insert(cell, now + NO_DATA);
                new = true;
            }
            None => {}
        }
        if new {
            news.get_or_insert(now);
        }
    }
}

// ---------------------------------------------------------------- the marks

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Level {
    /// Yellow: within the caution distance, or not checked for want of data.
    Warn,
    /// Red: into the ground.
    Danger,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MarkKind {
    /// The leg to the row (a DO_JUMP's: the jump).
    Leg,
    Loiter,
}

#[derive(Clone, PartialEq, Debug)]
pub struct GroundMark {
    pub level: Level,
    pub text: String,
    pub kind: MarkKind,
    /// The lowest point, or a point of impact; None for "no terrain data".
    pub at: Option<LatLon>,
    /// How high the flown path is above the ground there (0 at a point of impact).
    pub above: f64,
    /// A leg mark: where its leg starts, so it goes on that leg only (a row's legs after a DO_JUMP
    /// end at the same waypoint); a spline's, also which curve.
    pub start: Option<LatLon>,
    pub curve_id: Option<u64>,
}

impl GroundMark {
    fn no_data(kind: MarkKind, text: String) -> Self {
        Self {
            level: Level::Warn,
            text,
            kind,
            at: None,
            above: 0.0,
            start: None,
            curve_id: None,
        }
    }
}

/// The worst of some marks.
pub fn marks_level(marks: &[GroundMark]) -> Option<Level> {
    marks.iter().map(|m| m.level).max()
}

/// A length as shown, with its unit.
pub type Length = Arc<dyn Fn(f64) -> String + Send + Sync>;

#[derive(Clone)]
pub struct Options {
    /// Sequence number of the first row (1 on ArduPilot, 0 on PX4): DO_JUMPs count from it.
    pub first_seq: u16,
    /// The caution distance (m; `clearance_of`).
    pub caution: f64,
    /// The vehicle's parameters known so far (those `fallbacks` names).
    pub params: HashMap<String, f64>,
    /// The connected plane flies Terrain altitudes above home (`terrain_off_for`).
    pub terrain_off_plane: bool,
    /// The datasets mission checks read, in order (`TerrainSettings::order`).
    pub terrain: (TerrainDataset, Option<TerrainDataset>),
    /// Distances and altitudes as shown (whole numbers).
    pub distance: Length,
    pub altitude: Length,
}

impl Default for Options {
    fn default() -> Self {
        let meters: Length = Arc::new(|m| format!("{m:.0} m"));
        Self {
            first_seq: 1,
            caution: CLEARANCE_M,
            params: HashMap::new(),
            terrain_off_plane: false,
            terrain: (TerrainDataset::Srtm, None),
            distance: meters.clone(),
            altitude: meters,
        }
    }
}

/// What a check measures against. SRTM is a radar surface: it partly includes buildings and tree
/// canopy; towers and wires aren't in it. The Terrain Tiles mix it with bare-ground models.
fn surface(d: TerrainDataset) -> &'static str {
    match d {
        TerrainDataset::Srtm => "the SRTM surface (ground, buildings or trees)",
        TerrainDataset::TerrainTiles => {
            "the terrain (Mapzen Terrain Tiles: bare ground in some regions, such as the US, so buildings and trees may not be in it)"
        }
    }
}

const SIDES: [&str; 8] = ["north", "northeast", "east", "southeast", "south", "southwest", "west", "northwest"];
/// ArduPlane's WP_LOITER_RAD default (`fallbacks`).
const ASSUMED_RADIUS_M: f64 = 60.0;

/// A path's marks. Within the caution distance: one at the lowest point. Into the ground: one at
/// each stretch's first point of impact.
fn clearance_marks(kind: MarkKind, c: Option<&Clearance>, flown: &str, leg: &str, o: &Options) -> Vec<GroundMark> {
    let Some(c) = c.filter(|c| c.m < o.caution) else { return Vec::new() };
    let (first, fill) = o.terrain;
    let surface = match fill {
        Some(f) => format!("{}, or where that has none {}", surface(first), surface(f)),
        None => surface(first).to_owned(),
    };
    let place = |p: &Spot| match p.bearing {
        Some(b) => format!("on its {} side", SIDES[(b / 45.0).round() as usize % 8]),
        None => format!("{} along it", (o.distance)(p.along)),
    };
    let mark = |level, p: &Spot, above, text| GroundMark {
        level,
        text,
        kind,
        at: Some(p.at),
        above,
        start: None,
        curve_id: None,
    };
    if c.m >= 0.0 {
        let text = format!(
            "{flown}, {leg} comes within {} of {surface} {} (towers and wires aren't checked).",
            (o.altitude)(c.m),
            place(&c.lowest)
        );
        return vec![mark(Level::Warn, &c.lowest, c.m, text)];
    }
    let depth = (o.altitude)(-c.m);
    let impacts = if c.impacts.is_empty() { std::slice::from_ref(&c.lowest) } else { &c.impacts };
    let total = impacts.len();
    let into = |(n, p): (usize, &Spot)| {
        let which = match n {
            _ if total == 1 => String::new(),
            0 => " (first)".into(),
            n => format!(" (then again, {} of {total})", n + 1),
        };
        let text = format!(
            "{flown}, {leg} goes into {surface} {}{which} (towers and wires aren't checked); {depth} below it at the deepest. Raise the waypoints.",
            place(p)
        );
        mark(Level::Danger, p, 0.0, text)
    };
    impacts.iter().enumerate().map(into).collect()
}

fn leg_marks(l: &LegState, leg: &str, o: &Options) -> Vec<GroundMark> {
    if l.skipped {
        return Vec::new();
    }
    let above_home = l.terrain && o.terrain_off_plane;
    let flown = if above_home { "Flown above home" } else { "Flown straight" };
    // A known clearance is marked whatever the status.
    let mut passes: Vec<(&LegPass, Option<&Clearance>)> = l
        .passes
        .iter()
        .map(|p| (p, if above_home { p.above_home.as_ref() } else { p.clearance.as_ref() }))
        .collect();
    // The worst first: the table's Alt cell reads them in order.
    let depth = |c: Option<&Clearance>| c.map_or(f64::INFINITY, |c| c.m);
    passes.sort_by(|a, b| depth(a.1).total_cmp(&depth(b.1)));
    let mut out = Vec::new();
    for (p, c) in passes {
        for mut m in clearance_marks(MarkKind::Leg, c, flown, leg, o) {
            // After a takeoff: only into the ground (a low first leg is often meant).
            if l.red_only && m.level != Level::Danger {
                continue;
            }
            if p.assumed {
                let radius = (o.distance)(ASSUMED_RADIUS_M);
                m.text += &format!(" (Where it meets the loiter circle assumes ArduPlane's default WP_LOITER_RAD, {radius}, until the vehicle's is read.)");
            }
            out.push(GroundMark {
                start: Some(p.start),
                curve_id: p.curve_id,
                ..m
            });
        }
    }
    if l.status == GroundStatus::Missing && (l.terrain || l.checked) {
        let text = format!("MCS has no terrain data along {leg} (offline, or none for this area), so it can't check it against the ground.");
        out.push(GroundMark::no_data(MarkKind::Leg, text));
    }
    out
}

/// A loiter circle over the ground.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct LoiterState {
    pub status: GroundStatus,
    pub terrain: bool,
    pub assumed: bool,
    /// As flown; None when not checked, or not known.
    pub clearance: Option<Clearance>,
    /// As a plane with TERRAIN_ENABLE 0 flies it; None without a Terrain altitude.
    pub above_home: Option<Clearance>,
}

fn loiter_marks(l: &LoiterState, o: &Options) -> Vec<GroundMark> {
    let mut out = if o.terrain_off_plane && l.terrain {
        clearance_marks(MarkKind::Loiter, l.above_home.as_ref(), "Flown above home", "the loiter circle", o)
    } else {
        clearance_marks(MarkKind::Loiter, l.clearance.as_ref(), "Loitering", "the circle", o)
    };
    if l.assumed {
        let radius = (o.distance)(ASSUMED_RADIUS_M);
        for m in &mut out {
            m.text += &format!(" (Its radius is ArduPlane's default WP_LOITER_RAD, {radius}, until the vehicle's is read.)");
        }
    }
    if l.status == GroundStatus::Missing {
        let text = "MCS has no terrain data around this loiter circle, or where it is arrived from (offline, or none for this area), so it can't check all \
                    of it against the ground.";
        out.push(GroundMark::no_data(MarkKind::Loiter, text.into()));
    }
    out
}

pub type Legs = BTreeMap<usize, LegState>;
pub type Marks = BTreeMap<usize, Vec<GroundMark>>;

/// Every row's marks, from the states of its leg and its loiter circle.
pub fn ground_marks(rows: &[Item], family: u8, legs: &Legs, loiters: &BTreeMap<usize, LoiterState>, rally_unread: bool, o: &Options) -> Marks {
    let mut out = Marks::new();
    for (i, r) in rows.iter().enumerate() {
        let mut marks = Vec::new();
        if let Some(l) = legs.get(&i) {
            let is_rtl = r.item.command == RTL;
            let name = match l.rally {
                _ if get_field(&r.item, "jumpTo", family).is_some() => "the jump from the waypoint before it to its target".into(),
                Some(n) if is_rtl => format!("the return to rally point {}", n + 1),
                None if is_rtl => "the return home".into(),
                _ => "the leg to this waypoint".into(),
            };
            marks = leg_marks(l, &name, o);
            if is_rtl && rally_unread && l.rally.is_none() {
                marks.iter_mut().for_each(|m| m.text += &format!(" {RALLY_UNREAD_NOTE}"));
            }
        }
        marks.extend(loiters.get(&i).into_iter().flat_map(|l| loiter_marks(l, o)));
        if !marks.is_empty() {
            out.insert(i, marks);
        }
    }
    out
}

// ---------------------------------------------------------------- the check

/// A plan to check.
#[derive(Clone)]
pub struct Request {
    pub home: Option<MissionItem>,
    pub rows: Vec<Item>,
    /// Vehicle family (`mission_commands`).
    pub family: u8,
    /// The rally points a RETURN_TO_LAUNCH may go to; None: the vehicle's aren't read yet (it is
    /// checked to home, the marks saying it may be a rally point instead).
    pub rally: Option<Vec<Item>>,
    pub options: Options,
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct GroundCheckResult {
    /// The leg to each row looked at: its slope over the ground (Angle cell) and clearance.
    pub legs: Legs,
    /// Each row's marks (none: not in the map).
    pub marks: Marks,
    /// Some ground is still being looked up.
    pub loading: bool,
}

/// Check a plan over the ground known now. `last`: the slopes shown while a moved leg's ground
/// loads; pass the same one each time. Too slow for the UI thread on a large plan.
pub fn check(r: &Request, ground: &Ground, last: &mut HashMap<usize, Slopes>) -> GroundCheckResult {
    let (home, rows, o) = (r.home.as_ref(), &r.rows[..], &r.options);
    let param = |n: &str| o.params.get(n).copied();
    let vehicle = VehicleModel {
        family: r.family,
        param: &param,
        rally: r.rally.as_deref().unwrap_or_default(),
    };
    let aircraft = r.family == PLANE || r.family == COPTER;
    let slope_min = (r.family == PLANE).then(|| param("ALT_SLOPE_MIN").unwrap_or(ALT_SLOPE_MIN_DEFAULT));
    let home_alt = home_set(home).map(|h| h.z);

    let circles = mission_radii(rows, r.family, &param);
    let paths = loiter_paths(rows, r.family, &circles);
    let jumps = mission_jumps(home, rows, r.family, o.first_seq);
    let visits = flown_visits(home, rows, &jumps, &paths, Some(&vehicle));
    let mut wants = legs_of(rows, &visits, aircraft);
    if !jumps.is_empty() {
        // Legs a forward DO_JUMP skips: in list order, for their Angle cells only.
        let flown: HashSet<usize> = wants.iter().map(|w| w.to).collect();
        let listed = legs_of(rows, &flown_visits(home, rows, &[], &paths, None), false);
        wants.extend(listed.into_iter().filter(|w| !flown.contains(&w.to)).map(|w| Want { skipped: true, ..w }));
    }

    let mut legs = Legs::new();
    for w in &wants {
        let (g, status) = ground.under(&w.samples);
        let mut st = leg_state(w, &g, status, home_alt, slope_min);
        if !w.extra {
            match st.follow {
                Some(f) => drop(last.insert(w.to, f)),
                None if status == GroundStatus::Loading && w.terrain => st.follow = last.get(&w.to).copied(),
                None => {}
            }
        }
        match legs.get_mut(&w.to) {
            Some(had) if w.extra => had.add_pass(st),
            _ => drop(legs.insert(w.to, st)),
        }
    }

    let mut loiters = BTreeMap::new();
    if aircraft {
        for w in loiters_of(home, rows, &circles, &visits) {
            let (g, mut status) = ground.under(&w.samples);
            let mut source = |e: &LegEnd| {
                let g = ground.at(LoiterWant::source(e)?);
                status = status.max(match g {
                    GroundAt::Height(_) => GroundStatus::Ok,
                    GroundAt::Loading => GroundStatus::Loading,
                    GroundAt::Missing => GroundStatus::Missing,
                });
                g.height()
            };
            let sources: Vec<Option<f64>> = w.from.iter().map(&mut source).collect();
            let clear = |on: bool, above_home| on.then(|| loiter_clearance(&w, &g, &sources, home_alt, above_home)).flatten();
            let st = LoiterState {
                status,
                terrain: w.terrain,
                assumed: w.assumed,
                clearance: clear(w.checked, false),
                above_home: clear(w.terrain, true),
            };
            loiters.insert(w.index, st);
        }
    }
    let loading = legs
        .values()
        .map(|l| l.status)
        .chain(loiters.values().map(|l| l.status))
        .any(|s| s == GroundStatus::Loading);
    GroundCheckResult {
        marks: ground_marks(rows, r.family, &legs, &loiters, r.rally.is_none(), o),
        legs,
        loading,
    }
}

#[derive(Default)]
struct Job {
    request: Option<Arc<Request>>,
    /// Ask again: a new request, or new ground.
    due: bool,
    started: bool,
    stop: bool,
    result: Arc<GroundCheckResult>,
}

#[derive(Default)]
struct Jobs {
    job: Mutex<Job>,
    work: Condvar,
    checking: AtomicBool,
}

/// The ground check on a thread of its own: ask on every edit, read the last result on every frame.
/// It checks again by itself as heights arrive.
pub struct GroundCheck {
    ground: Arc<Ground>,
    jobs: Arc<Jobs>,
    wake: Arc<dyn Fn() + Send + Sync>,
}

impl GroundCheck {
    /// `wake`: a new result, or new heights (`ground().revision()`).
    pub fn new(source: Arc<dyn HeightSource>, wake: impl Fn() + Send + Sync + 'static) -> Self {
        let (jobs, wake): (Arc<Jobs>, Arc<dyn Fn() + Send + Sync>) = (Arc::default(), Arc::new(wake));
        let (j, w) = (jobs.clone(), wake.clone());
        let ground = Ground::new(source, move || {
            lock(&j.job).due = true;
            j.work.notify_one();
            w();
        });
        Self {
            ground: Arc::new(ground),
            jobs,
            wake,
        }
    }

    /// The heights, for others who need them (the Mission Graph).
    pub fn ground(&self) -> &Arc<Ground> {
        &self.ground
    }

    /// Check this plan (instead of one still waiting).
    pub fn request(&self, r: Request) {
        let mut job = lock(&self.jobs.job);
        job.request = Some(Arc::new(r));
        job.due = true;
        if !job.started {
            job.started = true;
            let (ground, jobs, wake) = (self.ground.clone(), self.jobs.clone(), self.wake.clone());
            let run = move || run_checks(&ground, &jobs, &*wake);
            if let Err(e) = std::thread::Builder::new().name("mission-check".into()).spawn(run) {
                log::error!("the mission's ground check could not start: {e}");
                job.started = false;
            }
        }
        self.jobs.work.notify_one();
    }

    /// Nothing to check: no marks from now on.
    pub fn cancel(&self) {
        let mut job = lock(&self.jobs.job);
        (job.request, job.due, job.result) = (None, false, Arc::default());
    }

    /// The last result: of an earlier request while the newest is being checked (`busy`).
    pub fn latest(&self) -> Arc<GroundCheckResult> {
        lock(&self.jobs.job).result.clone()
    }

    pub fn busy(&self) -> bool {
        lock(&self.jobs.job).due || self.jobs.checking.load(Ordering::Acquire)
    }
}

impl Drop for GroundCheck {
    fn drop(&mut self) {
        lock(&self.jobs.job).stop = true;
        self.jobs.work.notify_one();
    }
}

fn run_checks(ground: &Ground, jobs: &Jobs, wake: &(dyn Fn() + Send + Sync)) {
    let mut last = HashMap::new();
    let mut job = lock(&jobs.job);
    while !job.stop {
        let Some(r) = job.request.clone().filter(|_| job.due) else {
            job = jobs.work.wait(job).unwrap_or_else(PoisonError::into_inner);
            continue;
        };
        job.due = false;
        jobs.checking.store(true, Ordering::Release);
        drop(job);
        let checked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| check(&r, ground, &mut last)));
        job = lock(&jobs.job);
        jobs.checking.store(false, Ordering::Release);
        match checked {
            // Cancelled meanwhile: not shown.
            Ok(result) if job.request.is_some() => {
                job.result = Arc::new(result);
                drop(job);
                wake();
                job = lock(&jobs.job);
            }
            Ok(_) => {}
            Err(_) => log::error!("the mission's ground check failed"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::terrain_legs::fixtures::*;
    use super::*;
    use crate::plan::{RELATIVE, TERRAIN};
    use crate::tiles::TileSource;

    fn spot(lat: f64, lon: f64, along: f64) -> Spot {
        Spot {
            at: (lat, lon),
            along,
            bearing: None,
        }
    }
    fn clearance(m: f64) -> Clearance {
        Clearance {
            m,
            lowest: spot(40.001, -86.999, 120.0),
            impacts: Vec::new(),
        }
    }
    fn leg(m: f64) -> LegState {
        LegState {
            checked: true,
            passes: vec![LegPass {
                clearance: Some(clearance(m)),
                ..LegPass::default()
            }],
            ..LegState::default()
        }
    }
    fn rows() -> [Item; 4] {
        [wp(40.0, -87.0, 100.0), item(18, 40.0, -87.0, 100.0, RELATIVE), cmd(177), cmd(RTL)]
    }
    fn marks(row: usize, l: Option<LegState>, c: Option<LoiterState>, unread: bool, o: &Options) -> Vec<GroundMark> {
        let (l, c) = (l.map(|l| (row, l)).into_iter().collect(), c.map(|c| (row, c)).into_iter().collect());
        ground_marks(&rows(), PLANE, &l, &c, unread, o).remove(&row).unwrap_or_default()
    }
    fn of_leg(l: LegState) -> Vec<GroundMark> {
        marks(0, Some(l), None, false, &Options::default())
    }

    #[test]
    fn marks_of_legs() {
        let red = &of_leg(leg(-12.0))[0];
        assert!(red.level == Level::Danger && red.at == Some((40.001, -86.999)) && red.above == 0.0);
        assert_eq!(
            red.text,
            "Flown straight, the leg to this waypoint goes into the SRTM surface (ground, buildings or trees) 120 m along it (towers and wires aren't \
             checked); 12 m below it at the deepest. Raise the waypoints."
        );
        let yellow = &of_leg(leg(10.0))[0];
        assert!(yellow.level == Level::Warn && yellow.above == 10.0 && yellow.text.contains("comes within 10 m of"));
        assert!(of_leg(leg(31.0)).is_empty());
        // After a takeoff only into the ground counts.
        assert!(of_leg(LegState { red_only: true, ..leg(10.0) }).is_empty());
        assert_eq!(of_leg(LegState { red_only: true, ..leg(-10.0) }).len(), 1);
        // One at each stretch's first point of impact.
        let impacts = vec![spot(40.003, -87.0, 300.0), spot(40.008, -87.0, 800.0)];
        let two = of_leg(LegState {
            passes: vec![LegPass {
                clearance: Some(Clearance { impacts, ..clearance(-30.0) }),
                ..LegPass::default()
            }],
            ..leg(0.0)
        });
        assert_eq!(two.iter().map(|m| m.at.unwrap().0).collect::<Vec<_>>(), [40.003, 40.008]);
        assert!(two[0].text.contains("300 m along it (first)") && two[1].text.contains("(then again, 2 of 2)"));
        // Several ways to a row: the worst first.
        let mut l = leg(-5.0);
        l.add_pass(leg(-20.0));
        l.add_pass(leg(80.0));
        let m = of_leg(l);
        assert!(m.len() == 2 && m[0].text.contains("20 m below"));
        // No data: no place on the map; a known danger stays.
        let m = of_leg(LegState {
            status: GroundStatus::Missing,
            ..leg(-8.0)
        });
        assert_eq!(
            m.iter().map(|m| (m.level, m.at.is_some())).collect::<Vec<_>>(),
            [(Level::Danger, true), (Level::Warn, false)]
        );
        assert_eq!(marks_level(&m), Some(Level::Danger));
    }

    #[test]
    fn marks_name_what_they_are_about() {
        let o = Options::default();
        assert!(
            marks(2, Some(leg(-5.0)), None, false, &o)[0]
                .text
                .contains("the jump from the waypoint before it")
        );
        let rtl = |l, unread| marks(3, Some(l), None, unread, &o)[0].text.clone();
        assert!(rtl(leg(-5.0), true).contains("the return home") && rtl(leg(-5.0), true).ends_with(RALLY_UNREAD_NOTE));
        assert!(!rtl(leg(-5.0), false).contains(RALLY_UNREAD_NOTE));
        let rally = rtl(LegState { rally: Some(0), ..leg(-5.0) }, true);
        assert!(rally.contains("rally point 1") && !rally.contains(RALLY_UNREAD_NOTE));
        // The terrain it checked against.
        let o = Options {
            terrain: (TerrainDataset::Srtm, Some(TerrainDataset::TerrainTiles)),
            ..o
        };
        assert!(
            marks(0, Some(leg(10.0)), None, false, &o)[0]
                .text
                .contains("trees), or where that has none the terrain (Mapzen Terrain Tiles")
        );
        // TERRAIN_ENABLE 0: a Terrain leg as flown above home.
        let pass = LegPass {
            above_home: Some(clearance(-3.0)),
            ..LegPass::default()
        };
        let ter = LegState {
            terrain: true,
            passes: vec![pass],
            ..LegState::default()
        };
        assert!(marks(0, Some(ter.clone()), None, false, &o).is_empty());
        let o = Options { terrain_off_plane: true, ..o };
        assert!(marks(0, Some(ter), None, false, &o)[0].text.starts_with("Flown above home"));
    }

    #[test]
    fn marks_of_loiters() {
        let mut c = clearance(5.0);
        c.lowest.bearing = Some(268.0);
        let l = LoiterState {
            assumed: true,
            clearance: Some(c),
            ..LoiterState::default()
        };
        let m = marks(1, Some(leg(-1.0)), Some(l), false, &Options::default());
        assert_eq!(
            m.iter().map(|m| (m.level, m.kind)).collect::<Vec<_>>(),
            [(Level::Danger, MarkKind::Leg), (Level::Warn, MarkKind::Loiter)]
        );
        assert!(m[1].text.contains("Loitering, the circle comes within 5 m") && m[1].text.contains("on its west side"));
        assert!(m[1].text.contains("ArduPlane's default WP_LOITER_RAD, 60 m"));
    }

    /// Flat ground at 100 m with a hill (400 m) east of -86.95; one answer in `slow` is
    /// "downloading" at first.
    struct Fake {
        slow: AtomicBool,
        gone: bool,
    }

    impl TileSource for Fake {
        fn load(&self, _: &str, _: u32, _: u32, _: u32) -> Option<Vec<u8>> {
            None
        }
    }

    impl HeightSource for Fake {
        fn look_at(&self, _: f64, _: f64, _: f64) {}
        fn revision(&self) -> u64 {
            0
        }
        fn lookup(&self, _: f64, lon: f64) -> Terrain {
            match lon {
                _ if self.gone => Terrain::Offline,
                _ if self.slow.swap(false, Ordering::Relaxed) => Terrain::Downloading,
                x if x > -86.95 => Terrain::Height(400.0),
                _ => Terrain::Height(100.0),
            }
        }
        fn ground(&self, lat: f64, lon: f64, _: bool) -> Terrain {
            self.lookup(lat, lon)
        }
        fn another(self: Arc<Self>) -> Arc<dyn HeightSource> {
            self
        }
        fn as_tiles(self: Arc<Self>) -> Arc<dyn TileSource> {
            self
        }
    }

    fn until(what: &str, mut f: impl FnMut() -> bool) {
        let t = Instant::now();
        while !f() {
            assert!(t.elapsed() < Duration::from_secs(20), "never: {what}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn looks_the_ground_up() {
        let woken = Arc::new(AtomicU64::new(0));
        let w = woken.clone();
        let g = Ground::new(
            Arc::new(Fake {
                slow: true.into(),
                gone: false,
            }),
            move || {
                w.fetch_add(1, Ordering::Relaxed);
            },
        );
        let p = (40.0, -87.0);
        assert_eq!(g.at(p), GroundAt::Loading);
        until("a height after a download", || g.at(p) == GroundAt::Height(100.0));
        until("a wake", || g.revision() == 1 && woken.load(Ordering::Relaxed) == 1);
        assert_eq!(g.near((40.0001, -87.0002)), Some(100.0));
        assert_eq!(g.near((40.001, -87.0)), None);
        g.clear();
        assert_eq!((g.near(p), g.at(p)), (None, GroundAt::Loading));
        until("the height again", || g.at(p) == GroundAt::Height(100.0));
        // The thread ends with it.
        let shared = Arc::downgrade(&g.0);
        drop(g);
        until("the end of the thread", || shared.upgrade().is_none());

        let g = Ground::new(
            Arc::new(Fake {
                slow: false.into(),
                gone: true,
            }),
            || {},
        );
        g.at(p);
        until("no data", || g.at(p) == GroundAt::Missing);
        g.retry_missing();
        assert_eq!(g.at(p), GroundAt::Loading);
    }

    #[test]
    fn checks_a_plan() {
        let check = GroundCheck::new(
            Arc::new(Fake {
                slow: true.into(),
                gone: false,
            }),
            || {},
        );
        let rows = vec![
            wp(40.0, -86.98, 50.0),
            wp(40.0, -86.94, 50.0),
            item(16, 40.0, -86.93, 50.0, TERRAIN),
            item(16, 40.0, -86.92, 50.0, TERRAIN),
        ];
        let request = Request {
            home: Some(home()),
            rows,
            family: PLANE,
            rally: None,
            options: Options::default(),
        };
        check.request(request.clone());
        until("a finished check", || {
            let r = check.latest();
            !r.legs.is_empty() && !r.loading && !check.busy()
        });
        let r = check.latest();
        // 250 m AMSL into the 400 m hill; the Terrain legs follow the ground.
        assert_eq!(r.marks.keys().copied().collect::<Vec<_>>(), [1]);
        assert!(r.marks[&1][0].text.contains("150 m below"));
        assert!(r.legs[&3].follows && r.legs[&3].follow.is_some_and(|s| s.angle.abs() < 1e-6));
        // While a moved leg's ground loads, its last slope stays.
        let (ground, mut last) = (
            Ground::new(
                Arc::new(Fake {
                    slow: true.into(),
                    gone: false,
                }),
                || {},
            ),
            HashMap::new(),
        );
        last.insert(
            3,
            Slopes {
                angle: 7.0,
                climb: 7.0,
                descent: 0.0,
            },
        );
        let r = super::check(&request, &ground, &mut last);
        assert!(r.loading && r.legs[&3].follow.unwrap().angle == 7.0);
        check.cancel();
        assert!(check.latest().legs.is_empty());
    }

    /// `cargo test -- --ignored`: how long a check of 500 rows takes.
    #[test]
    #[ignore]
    fn time_500_rows() {
        let g = Ground::new(
            Arc::new(Fake {
                slow: false.into(),
                gone: false,
            }),
            || {},
        );
        let rows = (0..500).map(|k| {
            item(
                if k % 10 == 5 { 18 } else { 16 },
                40.0 + f64::from(k % 20) * 0.01,
                -87.5 + f64::from(k / 20) * 0.01,
                100.0,
                RELATIVE,
            )
        });
        let r = Request {
            home: Some(home()),
            rows: rows.collect(),
            family: PLANE,
            rally: None,
            options: Options::default(),
        };
        let mut last = HashMap::new();
        until("known ground", || !super::check(&r, &g, &mut last).loading);
        let t = Instant::now();
        super::check(&r, &g, &mut last);
        eprintln!("{:?}", t.elapsed());
    }
}
