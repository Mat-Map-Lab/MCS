//! The mission's legs over the ground: the mission as flown, the slope of a leg with a Terrain end,
//! and how close a straight leg or a loiter circle comes to the ground (src/mission/terrainLegs.ts,
//! pitchLimits.ts, terrainOff.ts).
//!
//! Terrain legs assume the vehicle has terrain data on board (ArduPilot's pre-arm waits for it). It
//! follows the ground on such a leg, its height above ground blending from the start's to the
//! waypoint's. A leg *to* an Absolute or Relative waypoint is flown straight. This shows the slope
//! and warns about the ground; it is not a flight simulation.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use mcs_mission::MissionItem;
use mcs_mission::mav_cmd;
use mcs_mission::mission_commands::{COPTER, PLANE};

use super::fallbacks::plane_rtl_altitude;
use super::geo::{LatLon, bearing_deg, destination, distance_m, home_set, wrap_lon};
use super::jumps::JumpLine;
use super::leg_path::LegPath;
use super::radii::{LoiterDirection, RadiusCircle, RadiusKind, next_waypoint, tangent_exit};
use super::spline::{SplineEnd, flown_through, spline_curve};
use crate::ardupilot::copter;
use crate::plan::{ABSOLUTE, Item, RELATIVE, TERRAIN, get_field, has_position};

/// One end of a leg, as the mission stores it.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct LegEnd {
    pub at: LatLon,
    pub alt: f64,
    pub frame: u8,
    /// As the end of a leg: the vehicle keeps the altitude it starts the leg at (the approach to a
    /// LOITER_TO_ALT, which climbs or descends in its circle), whatever this end's own.
    pub hold: bool,
}

impl LegEnd {
    pub fn new(at: LatLon, alt: f64, frame: u8) -> Self {
        Self { at, alt, frame, hold: false }
    }

    fn of(it: &MissionItem) -> Self {
        Self::new((it.x, it.y), it.z, it.frame)
    }

    /// Meters MSL over ground at `ground`; None when it can't be placed (Relative without home).
    fn msl(&self, ground: f64, home_alt: Option<f64>) -> Option<f64> {
        match self.frame {
            ABSOLUTE => Some(self.alt),
            RELATIVE => home_alt.map(|h| self.alt + h),
            TERRAIN => Some(self.alt + ground),
            _ => None,
        }
    }

    /// As a plane with TERRAIN_ENABLE 0 flies it: a Terrain altitude counts above home.
    fn above_home(self) -> Self {
        let frame = if self.frame == TERRAIN { RELATIVE } else { self.frame };
        Self { frame, ..self }
    }
}

/// Ground samples along a leg: SRTM1 is ~30 m; long legs get at most MAX_SAMPLES.
const SAMPLE_M: f64 = 30.0;
const MAX_SAMPLES: f64 = 200.0;
/// The steepest climb / descent is taken over this length (or the whole leg if shorter), so one
/// steep SRTM cell (a cliff, a building) doesn't stand for the leg.
pub const SLOPE_WINDOW_M: f64 = 200.0;
/// Samples sit on this grid (degrees, ~11 m), so a small move reuses the ground already known.
pub const GRID_DEG: f64 = 1e-4;

fn snap((lat, lon): LatLon) -> LatLon {
    let s = |v: f64| (v / GRID_DEG).round() * GRID_DEG;
    (s(lat), wrap_lon(s(lon)))
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Sample {
    pub at: LatLon,
    /// Meters from the start of the leg.
    pub s: f64,
}

/// Points along the leg (both ends included), on the line the map draws.
pub fn leg_samples(a: LatLon, b: LatLon, path: LegPath) -> Vec<Sample> {
    let d = path.length(a, b);
    let n = (d / SAMPLE_M).ceil().clamp(1.0, MAX_SAMPLES) as usize;
    let sample = |k| {
        let t = k as f64 / n as f64;
        Sample {
            at: snap(path.point(a, b, t)),
            s: d * t,
        }
    };
    (0..=n).map(sample).collect()
}

/// Points along an arc from `bearing` through `sweep` degrees (negative: counter-clockwise), both
/// ends included; `s` along the arc.
pub fn arc_samples(center: LatLon, radius: f64, bearing: f64, sweep: f64) -> Vec<Sample> {
    let len = sweep.to_radians().abs() * radius;
    let turns = (sweep.abs() / 360.0).max(1.0);
    let n = (len / SAMPLE_M).ceil().min((MAX_SAMPLES * turns).ceil()).max(8.0) as usize;
    let sample = |k| {
        let t = k as f64 / n as f64;
        Sample {
            at: snap(destination(center, bearing + sweep * t, radius)),
            s: len * t,
        }
    };
    (0..=n).map(sample).collect()
}

/// Points once round a loiter circle, from north clockwise (north only once).
pub fn circle_samples(center: LatLon, radius: f64) -> Vec<Sample> {
    let mut out = arc_samples(center, radius, 0.0, 360.0);
    out.pop();
    out
}

/// Samples along a curve (spline.rs), the ends exactly the curve's.
pub fn curve_samples(curve: &[LatLon]) -> Vec<Sample> {
    let (Some(&first), Some(&last)) = (curve.first(), curve.last()) else {
        return Vec::new();
    };
    let whole: f64 = curve.array_windows().map(|[p, q]| distance_m(*p, *q)).fold(0.0, |sum, d| sum + d);
    let mut steps = curve.array_windows();
    let Some([mut p, mut q]) = steps.next().copied() else {
        return vec![Sample { at: first, s: 0.0 }];
    };
    // Along the curve to p and to q.
    let (mut from, mut to) = (0.0, distance_m(p, q));
    let n = (whole / SAMPLE_M).ceil().clamp(1.0, MAX_SAMPLES) as usize;
    let mut out: Vec<Sample> = Vec::with_capacity(n + 1);
    for k in 0..=n {
        let s = whole * k as f64 / n as f64;
        while to < s
            && let Some(step) = steps.next()
        {
            [p, q] = *step;
            (from, to) = (to, to + distance_m(p, q));
        }
        let f = if to > from { (s - from) / (to - from) } else { 0.0 };
        let at = match k {
            0 => first,
            k if k == n => last,
            _ => snap((p.0 + (q.0 - p.0) * f, p.1 + wrap_lon(q.1 - p.1) * f)),
        };
        out.push(Sample { at, s });
    }
    out
}

/// Which curve these samples are, so a spline flown again another way is told apart (FNV-1a).
pub fn curve_id(samples: &[Sample]) -> u64 {
    let words = samples.iter().flat_map(|q| [q.at.0, q.at.1]).map(|v| (v * 1e7).round() as i64);
    words
        .flat_map(i64::to_le_bytes)
        .fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3))
}

/// The altitude (m MSL) the autopilot aims for at each sample over `ground` (m MSL, one each), or
/// None when an end can't be placed.
pub fn flown_profile(a: &LegEnd, b: &LegEnd, samples: &[Sample], ground: &[f64], home_alt: Option<f64>) -> Option<Vec<f64>> {
    let (first, last) = (*ground.first()?, *ground.last()?);
    let d = samples.last()?.s;
    let za = a.msl(first, home_alt)?;
    if b.hold {
        return Some(vec![za; samples.len()]);
    }
    let t = |q: &Sample| if d > 0.0 { q.s / d } else { 1.0 };
    if b.frame == TERRAIN {
        // The height above the ground blends from the start's to the waypoint's.
        let agl = za - first;
        return Some(samples.iter().zip(ground).map(|(q, g)| g + agl + (b.alt - agl) * t(q)).collect());
    }
    let zb = b.msl(last, home_alt)?;
    Some(samples.iter().map(|q| za + (zb - za) * t(q)).collect())
}

/// Slopes of a flown leg, degrees.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Slopes {
    /// From the start of the leg to the waypoint (+ climbing), as the Angle column shows.
    pub angle: f64,
    /// The steepest climb and descent along it over SLOPE_WINDOW_M (both >= 0).
    pub climb: f64,
    pub descent: f64,
}

pub fn leg_slopes(samples: &[Sample], z: &[f64]) -> Slopes {
    let flown: Vec<(f64, f64)> = samples.iter().zip(z).map(|(q, z)| (q.s, *z)).collect();
    let slope = |a: &(f64, f64), b: &(f64, f64)| (b.1 - a.1).atan2(b.0 - a.0).to_degrees();
    let [first, .., last] = flown.as_slice() else {
        return Slopes {
            angle: 0.0,
            climb: 0.0,
            descent: 0.0,
        };
    };
    let angle = slope(first, last);
    if last.0 <= SLOPE_WINDOW_M {
        return Slopes {
            angle,
            climb: angle.max(0.0),
            descent: (-angle).max(0.0),
        };
    }
    let (mut climb, mut descent, mut j) = (0f64, 0f64, 0);
    for a in &flown {
        while flown.get(j).is_some_and(|b| b.0 - a.0 < SLOPE_WINDOW_M) {
            j += 1;
        }
        let Some(b) = flown.get(j) else {
            break; // the rest is shorter than the window
        };
        let g = slope(a, b);
        (climb, descent) = (climb.max(g), descent.max(-g));
    }
    Slopes { angle, climb, descent }
}

// ---------------------------------------------------------------- clearance over the ground

/// Closer to the ground than this is marked by default (~100 ft). The app's setting
/// `plan.clearance`.
pub const CLEARANCE_M: f64 = 30.0;
/// The largest caution distance taken: more would mark every leg of a normal mission.
pub const CLEARANCE_MAX_M: f64 = 1000.0;

/// A saved caution distance as used.
pub fn clearance_of(saved: Option<f64>) -> f64 {
    saved.filter(|v| v.is_finite() && *v >= 0.0).map_or(CLEARANCE_M, |v| v.min(CLEARANCE_MAX_M))
}

/// A place on a leg or a loiter circle.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Spot {
    pub at: LatLon,
    /// Meters from the start of the leg.
    pub along: f64,
    /// On a loiter circle: degrees clockwise from north, seen from the center.
    pub bearing: Option<f64>,
}

/// The lowest height above the ground along a path.
#[derive(Clone, PartialEq, Debug)]
pub struct Clearance {
    /// Negative: into the ground.
    pub m: f64,
    pub lowest: Spot,
    /// Where each stretch below the ground starts, the first point of impact first.
    pub impacts: Vec<Spot>,
}

/// The lowest point of `z` over the samples whose ground is known (a known danger shows while the
/// rest loads); None when none is. `circle`: the last sample is next to the first, so a stretch can
/// run on across them.
pub fn lowest_clearance(samples: &[Sample], z: &[f64], ground: &[Option<f64>], circle: bool) -> Option<Clearance> {
    let known: Vec<(&Sample, f64)> = samples.iter().zip(z).zip(ground).filter_map(|((q, z), g)| Some((q, z - (*g)?))).collect();
    let closed = circle && known.len() == samples.len() && known.len() > 1;
    let spot = |q: &Sample| Spot {
        at: q.at,
        along: q.s,
        bearing: None,
    };
    let (q, m) = known.iter().copied().reduce(|a, b| if b.1 < a.1 { b } else { a })?;
    let below = |(_, m): &(&Sample, f64)| *m < 0.0;
    // Round a circle that is all below the ground: the one stretch starts at the first sample.
    let all_below = known.iter().all(below);
    let mut was_below = closed && !all_below && known.last().is_some_and(below);
    let mut starts = |k: &(&Sample, f64)| !std::mem::replace(&mut was_below, below(k)) && below(k);
    let impacts = known.iter().filter(|k| starts(k)).map(|k| spot(k.0)).collect();
    Some(Clearance { m, lowest: spot(q), impacts })
}

/// A plane takes a descent under ALT_SLOPE_MIN (or any, when that is <= 0) at once: `z` becomes the
/// lower altitude all along. `slope_min` None: not a plane.
pub fn drop_small_descent(z: &mut [f64], slope_min: Option<f64>) {
    let (Some(min), Some(&first), Some(&last)) = (slope_min, z.first(), z.last()) else {
        return;
    };
    let drop = first - last;
    if drop > 0.0 && (min <= 0.0 || drop < min) {
        z.fill(last);
    }
}

/// The clearance of a leg flown as a straight line (one *to* an Absolute or Relative waypoint).
pub fn straight_clearance(
    a: &LegEnd,
    b: &LegEnd,
    samples: &[Sample],
    ground: &[Option<f64>],
    home_alt: Option<f64>,
    slope_min: Option<f64>,
) -> Option<Clearance> {
    // The altitudes need the ground only at a Terrain start (and all along to a Terrain waypoint).
    if a.frame == TERRAIN && ground.first()?.is_none() || !b.hold && b.frame == TERRAIN && ground.contains(&None) {
        return None;
    }
    let mut z = flown_profile(a, b, samples, &or_zero(ground), home_alt)?;
    drop_small_descent(&mut z, slope_min);
    lowest_clearance(samples, &z, ground, false)
}

fn or_zero(ground: &[Option<f64>]) -> Vec<f64> {
    ground.iter().map(|g| g.unwrap_or(0.0)).collect()
}

/// A leg as a plane with TERRAIN_ENABLE 0 flies it: Terrain altitudes above home, straight.
#[derive(Clone, PartialEq, Debug)]
pub struct AboveHomeLeg {
    /// Degrees, + climbing.
    pub angle: f64,
    /// None while the ground isn't known.
    pub clearance: Option<Clearance>,
}

/// None without home.
pub fn above_home_leg(a: &LegEnd, b: &LegEnd, samples: &[Sample], ground: &[Option<f64>], home_alt: Option<f64>) -> Option<AboveHomeLeg> {
    let z = flown_profile(&a.above_home(), &b.above_home(), samples, &vec![0.0; samples.len()], home_alt)?;
    let (first, last, d) = (*z.first()?, *z.last()?, samples.last()?.s);
    let angle = if d > 0.0 { (last - first).atan2(d).to_degrees() } else { 0.0 };
    Some(AboveHomeLeg {
        angle,
        clearance: lowest_clearance(samples, &z, ground, false),
    })
}

// ---------------------------------------------------------------- the mission as flown

/// Takeoff and land items: their legs leave or reach the ground on purpose.
pub fn is_ground_end(command: u16) -> bool {
    matches!(command, 21 | 22 | 84 | 85)
}

/// The leg after one is flown in the air, from its altitude.
fn is_takeoff(command: u16) -> bool {
    matches!(command, 22 | 84)
}

/// A loiter circle flown round, and how it is left.
#[derive(Clone, PartialEq, Debug)]
pub struct LoiterPath {
    pub circle: RadiusCircle,
    /// Where it is left toward the next waypoint, along a DO_JUMP with repeats; None: where it was
    /// joined. Each visit has its own (`Visit::exit`): the jumps get used up.
    pub exit: Option<LatLon>,
    /// A plane's LOITER_TURNS of less than one turn: its turns.
    pub turns: Option<f64>,
    /// Its "Exit tangent" is set: left on the tangent to the waypoint flown to next.
    pub on_tangent: bool,
    /// A plane's: else left where the line from its center to that waypoint crosses the circle.
    pub crosses: bool,
    /// How the leg after it goes.
    pub path: LegPath,
}

/// A loiter's turns ending this far (degrees) past its exit still leave there.
const EXIT_SLACK: f64 = 10.0;

impl LoiterPath {
    /// Its tangent point toward `next`, when it is left on the tangent.
    pub fn tangent(&self, next: LatLon) -> Option<LatLon> {
        tangent_exit(&self.circle, next, self.path).filter(|_| self.on_tangent)
    }

    /// Where it is left toward `next`; None: where it was joined.
    fn toward(&self, next: LatLon) -> Option<LatLon> {
        let c = &self.circle;
        let across = || (self.crosses && self.path.length(c.at, next) > c.radius).then(|| destination(c.at, self.path.bearing(c.at, next), c.radius));
        self.tangent(next).or_else(across)
    }

    /// How far (degrees, + clockwise) it is flown round from where it is joined (`entry`: bearing
    /// from the center) to `exit`. A plane's LOITER_TURNS of less than a turn: its turns, then on
    /// until the exit ("continue to loiter until heading points to next nav waypoint", ardupilot.org
    /// Plane mission commands); any other once round, then on to the exit.
    pub fn sweep(&self, exit: Option<LatLon>, entry: f64) -> f64 {
        let c = &self.circle;
        let way = if c.direction == Some(LoiterDirection::Ccw) { -1.0 } else { 1.0 };
        let Some(exit) = exit else { return way * 360.0 };
        let turns = self.turns.unwrap_or(1.0) * 360.0;
        let mut on = (way * (bearing_deg(c.at, exit) - entry) - turns).rem_euclid(360.0);
        // Turns ending a little past the exit still leave there, not a lap later: the plane leaves
        // once it heads within about 10 degrees of the next waypoint.
        if on > 360.0 - EXIT_SLACK {
            on = (on - 360.0).max(-turns);
        }
        way * (turns + on)
    }
}

pub type LoiterPaths = BTreeMap<usize, LoiterPath>;

fn flown_round(circles: &[RadiusCircle]) -> impl Iterator<Item = &RadiusCircle> {
    circles.iter().filter(|c| c.kind == RadiusKind::Loiter && c.direction.is_some())
}

/// The loiter circles flown round, by the loiter's row, with their exit points. ArduPlane leaves
/// where its "Exit tangent" says: on the tangent to the next waypoint, or where the line from the
/// center to it crosses the circle. A copter leaves on the tangent when set, else where it joined.
pub fn loiter_paths(rows: &[Item], family: u8, path: LegPath, circles: &[RadiusCircle]) -> LoiterPaths {
    let of = |c: &RadiusCircle| {
        let it = &rows.get(c.index)?.item;
        let field = |f: &str| get_field(it, f, family).filter(|v| !v.is_nan());
        let mut l = LoiterPath {
            circle: *c,
            exit: None,
            turns: field("turns").filter(|n| family == PLANE && it.command == mav_cmd::NAV_LOITER_TURNS && (0.0..1.0).contains(n)),
            on_tangent: field("exitTangent").is_some_and(|v| v != 0.0),
            crosses: family == PLANE,
            path,
        };
        l.exit = next_waypoint(rows, c.index, family).and_then(|n| l.toward(n.at()));
        Some((c.index, l))
    };
    flown_round(circles).filter_map(of).collect()
}

/// The part of a loiter's circle flown, in its direction, when that is less than the whole circle
/// (a plane's LOITER_TURNS of less than a turn): the longest of the arcs it is flown on (`visits`).
pub fn loiter_arc(l: &LoiterPath, visits: &[Visit]) -> Option<Vec<LatLon>> {
    l.turns?;
    let c = &l.circle;
    let arcs = visits
        .iter()
        .filter(|v| v.to == c.index)
        .filter_map(|v| Some((v.bearing?, l.sweep(v.exit, v.bearing?))));
    let (entry, sweep) = arcs.max_by(|a, b| a.1.abs().total_cmp(&b.1.abs()))?;
    if sweep == 0.0 || sweep.abs() >= 360.0 {
        return None;
    }
    let n = (72.0 * sweep.abs() / 360.0).ceil().max(8.0) as usize;
    Some((0..=n).map(|k| destination(c.at, entry + sweep * k as f64 / n as f64, c.radius)).collect())
}

/// Where a leg from `from` reaches a loiter's circle (on the line from the center toward `from`),
/// and its bearing from the center.
pub fn loiter_entry(c: &RadiusCircle, from: LatLon) -> (LatLon, f64) {
    let bearing = if distance_m(c.at, from) > 1.0 { bearing_deg(c.at, from) } else { 0.0 };
    (destination(c.at, bearing, c.radius), bearing)
}

/// What the walk needs of the vehicle: how it flies home, and whether it curves its splines.
#[derive(Clone, Copy)]
pub struct VehicleModel<'a> {
    pub family: u8,
    pub param: &'a dyn Fn(&str) -> Option<f64>,
    /// Its rally points: where a RETURN_TO_LAUNCH may go instead of home.
    pub rally: &'a [Item],
}

/// Where a RETURN_TO_LAUNCH goes (AP_Rally): the nearest rally point (with its index), or home when
/// there is none, it is farther than RALLY_LIMIT_KM (0: no limit), or home counts
/// (RALLY_INCL_HOME) and is nearer.
pub fn rtl_target(from: LatLon, home: &LegEnd, v: &VehicleModel) -> (LegEnd, Option<usize>) {
    let (incl_home, limit_km) = match v.family {
        PLANE => (0.0, 5.0),
        COPTER => (1.0, 0.3),
        _ => (0.0, 1.0),
    };
    let set = v.rally.iter().enumerate().filter(|(_, r)| r.item.x != 0.0 || r.item.y != 0.0);
    let nearest = set
        .map(|(k, r)| ((k, r), distance_m(from, (r.item.x, r.item.y))))
        .min_by(|a, b| a.1.total_cmp(&b.1));
    let limit = (v.param)("RALLY_LIMIT_KM").unwrap_or(limit_km) * 1000.0;
    let incl_home = (v.param)("RALLY_INCL_HOME").unwrap_or(incl_home) != 0.0;
    match nearest {
        Some(((k, r), d)) if !(limit > 0.0 && d > limit || incl_home && d >= distance_m(from, home.at)) => (LegEnd::of(&r.item), Some(k)),
        _ => (*home, None),
    }
}

/// The leg back after a RETURN_TO_LAUNCH, to home or a rally point (its index). A plane flies to a
/// rally point at its altitude, and home going to RTL_ALTITUDE on the way (-1: keeps its own). A
/// copter first climbs, then flies level, or follows the ground with RTL_ALT_TYPE 1. None for other
/// vehicles.
pub fn rtl_leg(from: &LegEnd, home: &LegEnd, v: &VehicleModel) -> Option<(LegEnd, LegEnd, Option<usize>)> {
    if v.family != PLANE && v.family != COPTER {
        return None;
    }
    let (end, rally) = rtl_target(from.at, home, v);
    let keep = (
        *from,
        LegEnd {
            at: end.at,
            hold: true,
            ..*from
        },
        rally,
    );
    if v.family == PLANE {
        let alt = plane_rtl_altitude(v.param);
        return Some(match rally {
            Some(_) => (*from, end, rally),
            None if alt < 0.0 => keep,
            None => (*from, LegEnd::new(end.at, alt, RELATIVE), None),
        });
    }
    // Copter 4.7 renamed the parameters in cm to ones in m.
    let meters = |m: &str, cm: &str| (v.param)(m).or_else(|| (v.param)(cm).map(|c| c / 100.0));
    let rtl_alt = meters("RTL_ALT_M", "RTL_ALT").unwrap_or(copter::RTL_ALT_M);
    let climb_min = meters("RTL_CLIMB_MIN_M", "RTL_CLIMB_MIN").unwrap_or(0.0);
    let slope = (v.param)("RTL_CONE_SLOPE").unwrap_or(copter::RTL_CONE_SLOPE);
    let cone = (slope >= copter::RTL_MIN_CONE_SLOPE).then(|| distance_m(from.at, end.at) * slope);
    let level = |alt, frame| Some((LegEnd::new(from.at, alt, frame), LegEnd::new(end.at, alt, frame), rally));
    if (v.param)("RTL_ALT_TYPE") == Some(1.0) {
        // Its own height above the ground isn't known here: the least it flies.
        return level(
            cone.map_or(rtl_alt.max(copter::RTL_ALT_MIN_M), |c| rtl_alt.min(c.max(copter::RTL_ALT_MIN_M))),
            TERRAIN,
        );
    }
    let above_home = |e: &LegEnd| match e.frame {
        ABSOLUTE => Some(e.alt - home.alt),
        RELATIVE => Some(e.alt),
        _ => None,
    };
    // A Terrain altitude can't be compared with those here: kept.
    let Some(own) = above_home(from) else { return Some(keep) };
    let least = copter::RTL_ALT_MIN_M.max(own + climb_min.max(0.0));
    let target = rally.and_then(|_| above_home(&end)).unwrap_or(0.0).max(0.0);
    let alt = target.max(rtl_alt).max(least);
    level(cone.map_or(alt, |c| alt.min(c.max(least))).max(own), RELATIVE)
}

/// A leg of the mission as flown.
#[derive(Clone, PartialEq, Debug)]
pub struct Visit {
    /// The row it starts at; None: home.
    pub from: Option<usize>,
    pub to: usize,
    /// A DO_JUMP's leg (to its target): the DO_JUMP's row.
    pub jump: Option<usize>,
    /// The leg back after a RETURN_TO_LAUNCH (`to`: its row): the mission ends there.
    pub rtl: bool,
    /// That leg goes to this rally point, not home.
    pub rally: Option<usize>,
    /// It meets or leaves a loiter circle whose radius is assumed.
    pub assumed: bool,
    pub a: LegEnd,
    /// Where it ends: on a loiter's circle, if it has one.
    pub b: LegEnd,
    /// A loiter reached: where on its circle (degrees, from the center).
    pub bearing: Option<f64>,
    /// A loiter's exit point this time, toward the waypoint flown to next, if it has one.
    pub exit: Option<LatLon>,
    /// Where the leg after it starts: a loiter's exit point, or where its circle was reached (once
    /// round); else the item.
    pub leave: LegEnd,
    /// A copter's spline waypoint: samples along the curve it flies.
    pub curve: Option<Vec<Sample>>,
    /// How any other goes.
    pub path: LegPath,
}

impl Visit {
    pub fn samples(&self) -> Vec<Sample> {
        self.curve.clone().unwrap_or_else(|| leg_samples(self.a.at, self.b.at, self.path))
    }
}

/// The mission's legs in the order they are flown, home first. Each DO_JUMP that jumps is taken
/// once, then passed, so a loop is flown twice and nested loops end. Each leg starts where the one
/// before it left off. The ground check and the Mission Graph both walk this list, so they check
/// and draw the same legs. Without `vehicle` there is no leg back after a RETURN_TO_LAUNCH.
pub fn flown_visits(
    home: Option<&MissionItem>,
    rows: &[Item],
    jumps: &[JumpLine],
    loiters: &LoiterPaths,
    path: LegPath,
    vehicle: Option<&VehicleModel>,
) -> Vec<Visit> {
    struct Prev {
        row: Option<usize>,
        end: LegEnd,
        assumed: bool,
    }
    let mut out: Vec<Visit> = Vec::new();
    let home = home_set(home).map(|h| LegEnd::new((h.x, h.y), h.z, ABSOLUTE));
    let mut prev = home.map(|end| Prev {
        row: None,
        end,
        assumed: false,
    });
    let mut jump_at: HashMap<usize, usize> = jumps.iter().filter(|j| j.repeat != 0.0).map(|j| (j.index, j.target_index)).collect();
    // The waypoint flown to after row `i`: each jump not taken yet is still ahead.
    let next_flown = |i: usize, left: &HashMap<usize, usize>| {
        let mut left = left.clone();
        let mut k = i + 1;
        while let Some(r) = rows.get(k) {
            match left.remove(&k) {
                Some(target) => k = target,
                None if has_position(&r.item) => return Some(r.at()),
                None => k += 1,
            }
        }
        None
    };
    // A DO_JUMP just taken: the next leg flown is its leg.
    let mut jumped = None;
    let mut i = 0;
    // Each jump is taken at most once, so this ends.
    while let Some(r) = rows.get(i) {
        let it = &r.item;
        if let Some(target) = jump_at.remove(&i) {
            jumped = Some(i);
            i = target;
            continue;
        }
        if it.command == mav_cmd::NAV_RETURN_TO_LAUNCH {
            let from = prev.as_ref().filter(|p| p.row.is_some());
            if let (Some(p), Some(h), Some(v)) = (from, &home, vehicle)
                && let Some((a, b, rally)) = rtl_leg(&p.end, h, v)
            {
                out.push(Visit {
                    from: p.row,
                    to: i,
                    jump: None,
                    rtl: true,
                    rally,
                    assumed: p.assumed,
                    a,
                    b,
                    bearing: None,
                    exit: None,
                    leave: b,
                    curve: None,
                    path,
                });
            }
            break;
        }
        if has_position(it) {
            let jump = jumped.take();
            // A jump back to the waypoint it is at: nothing to fly.
            if jump.is_none() || prev.as_ref().and_then(|p| p.row) != Some(i) {
                let end = LegEnd::of(it);
                let l = loiters.get(&i);
                let entry = l.zip(prev.as_ref()).map(|(l, p)| loiter_entry(&l.circle, p.end.at));
                let exit = l.and_then(|l| l.toward(next_flown(i, &jump_at)?));
                let leave = LegEnd {
                    at: exit.or(entry.map(|e| e.0)).unwrap_or(end.at),
                    ..end
                };
                let assumed = l.is_some_and(|l| l.circle.assumed);
                if let Some(p) = &prev {
                    // A VTOL_LAND is flown to at the altitude it is at, then straight down.
                    let hold = matches!(it.command, mav_cmd::NAV_LOITER_TO_ALT | mav_cmd::NAV_VTOL_LAND);
                    let b = LegEnd {
                        at: entry.map_or(end.at, |e| e.0),
                        hold,
                        ..end
                    };
                    out.push(Visit {
                        from: p.row,
                        to: i,
                        jump,
                        rtl: false,
                        rally: None,
                        assumed: assumed || p.assumed,
                        a: p.end,
                        b,
                        bearing: entry.map(|e| e.1),
                        exit,
                        leave,
                        curve: None,
                        path,
                    });
                }
                prev = Some(Prev {
                    row: Some(i),
                    end: leave,
                    assumed,
                });
            }
        }
        i += 1;
    }
    if vehicle.is_some_and(|v| v.family == COPTER) {
        curve_splines(&mut out, rows);
    }
    out
}

/// A copter's spline waypoints: the leg to each is a curve, aimed on toward the leg after it.
fn curve_splines(legs: &mut [Visit], rows: &[Item]) {
    let is_spline = |v: &Visit| !v.rtl && rows.get(v.to).is_some_and(|r| r.item.command == mav_cmd::NAV_SPLINE_WAYPOINT);
    let through = |row: Option<usize>| row.and_then(|r| rows.get(r)).is_some_and(|r| flown_through(&r.item));
    let end = |e: &LegEnd, spline, through| SplineEnd {
        at: e.at,
        spline,
        through,
        terrain: e.frame == TERRAIN,
    };
    for k in 0..legs.len() {
        let Some(v) = legs.get(k).filter(|v| is_spline(v)) else { continue };
        // The legs flown one after another. Not into the leg after a RETURN_TO_LAUNCH: that has no
        // location to aim at, so a spline before it stops there.
        let before = k.checked_sub(1).and_then(|p| legs.get(p)).filter(|p| p.leave.at == v.a.at);
        let after = legs.get(k + 1).filter(|n| !n.rtl && n.a.at == v.leave.at);
        let mut ends = Vec::with_capacity(4);
        ends.extend(before.map(|p| end(&p.a, false, false)));
        ends.push(end(&v.a, before.is_some_and(is_spline), through(v.from)));
        ends.push(end(&v.b, true, through(Some(v.to))));
        ends.extend(after.map(|n| end(&n.b, is_spline(n), false)));
        let curve = spline_curve(&ends, if before.is_some() { 2 } else { 1 });
        if let Some(v) = legs.get_mut(k) {
            v.curve = curve.map(|c| curve_samples(&c));
        }
    }
}

/// The rows the vehicle reaches; without home, also the first one with a position (reached with no
/// leg in), unless a RETURN_TO_LAUNCH ends the mission first.
pub fn reached_rows(home: Option<&MissionItem>, rows: &[Item], visits: &[Visit]) -> BTreeSet<usize> {
    let mut out: BTreeSet<usize> = visits.iter().map(|v| v.to).collect();
    if home_set(home).is_none() {
        let first = rows
            .iter()
            .enumerate()
            .find(|(_, r)| has_position(&r.item) || r.item.command == mav_cmd::NAV_RETURN_TO_LAUNCH);
        out.extend(first.filter(|(_, r)| r.item.command != mav_cmd::NAV_RETURN_TO_LAUNCH).map(|(i, _)| i));
    }
    out
}

// ---------------------------------------------------------------- loiter circles

/// A loiter circle to check against the ground.
#[derive(Clone, PartialEq, Debug)]
pub struct LoiterWant {
    pub index: usize,
    /// The loiter's own altitude.
    pub at: LegEnd,
    /// LOITER_TO_ALT: what it can arrive from; its circle is flown between that altitude and its
    /// own, so the lowest is checked. Empty for other loiters.
    pub from: Vec<LegEnd>,
    pub samples: Vec<Sample>,
    /// Absolute or Relative (or arriving from one): checked as flown. A Terrain loiter follows the
    /// ground; it is checked only as flown above home.
    pub checked: bool,
    pub terrain: bool,
    pub assumed: bool,
}

impl LoiterWant {
    /// Where the ground under a Terrain arrival is looked up: where the vehicle was, not the circle.
    pub fn source(from: &LegEnd) -> Option<LatLon> {
        (from.frame == TERRAIN).then(|| snap(from.at))
    }
}

/// The loiter circles flown (`visits`), each to check against the ground.
pub fn loiters_of(home: Option<&MissionItem>, rows: &[Item], circles: &[RadiusCircle], visits: &[Visit]) -> Vec<LoiterWant> {
    let reached = reached_rows(home, rows, visits);
    let want = |c: &RadiusCircle| {
        let it = &rows.get(c.index)?.item;
        let at = LegEnd::of(it);
        let arrivals = visits.iter().filter(|v| it.command == mav_cmd::NAV_LOITER_TO_ALT && v.to == c.index);
        let from: Vec<LegEnd> = arrivals.map(|v| v.a).collect();
        let any = |f: fn(u8) -> bool| f(at.frame) || from.iter().any(|e| f(e.frame));
        Some(LoiterWant {
            index: c.index,
            checked: any(|f| f == ABSOLUTE || f == RELATIVE),
            terrain: any(|f| f == TERRAIN),
            at,
            samples: circle_samples(c.at, c.radius),
            assumed: c.assumed,
            from,
        })
    };
    // A loiter a forward DO_JUMP always skips isn't flown: nothing to check.
    flown_round(circles).filter(|c| reached.contains(&c.index)).filter_map(want).collect()
}

/// The lowest point of a loiter circle over the ground known so far. `sources`: the ground under
/// each of `w.from` (matters for Terrain ones; one not known yet is left out). `above_home`: Terrain
/// altitudes count above home (a plane with TERRAIN_ENABLE 0).
pub fn loiter_clearance(w: &LoiterWant, ground: &[Option<f64>], sources: &[Option<f64>], home_alt: Option<f64>, above_home: bool) -> Option<Clearance> {
    let end = |e: &LegEnd| if above_home { e.above_home() } else { *e };
    let mut arrival = f64::INFINITY;
    for (k, e) in w.from.iter().map(end).enumerate() {
        let g = if e.frame == TERRAIN { sources.get(k).copied().flatten() } else { Some(0.0) };
        if let Some(g) = g {
            arrival = arrival.min(e.msl(g, home_alt)?);
        }
    }
    let at = end(&w.at);
    let z: Vec<f64> = ground
        .iter()
        .map(|g| Some(at.msl(g.unwrap_or(0.0), home_alt)?.min(arrival)))
        .collect::<Option<_>>()?;
    let mut c = lowest_clearance(&w.samples, &z, ground, true)?;
    let round = w.samples.get(1).map_or(0.0, |q| q.s) * w.samples.len() as f64;
    let place = |p: &mut Spot| p.bearing = Some(if round > 0.0 { (360.0 * p.along / round) % 360.0 } else { 0.0 });
    place(&mut c.lowest);
    c.impacts.iter_mut().for_each(place);
    Some(c)
}

// ---------------------------------------------------------------- the legs to look at

/// A leg to look at over the ground.
#[derive(Clone, PartialEq, Debug)]
pub struct Want {
    /// The row it goes to (a jump's leg: the DO_JUMP's).
    pub to: usize,
    pub a: LegEnd,
    pub b: LegEnd,
    pub samples: Vec<Sample>,
    /// An end is in the Terrain frame.
    pub terrain: bool,
    /// It follows the ground.
    pub follows: bool,
    /// Flown straight, and to be checked against the ground.
    pub checked: bool,
    /// A later leg to the row that differs from its first (after a DO_JUMP): counts for it too.
    pub extra: bool,
    /// In list order but never flown (a forward DO_JUMP skips it): only for the Angle cell.
    pub skipped: bool,
    /// Only into the ground is marked (the leg after a takeoff), not the caution distance.
    pub red_only: bool,
    pub rally: Option<usize>,
    pub curve_id: Option<u64>,
    pub assumed: bool,
}

/// The legs to look at of those flown (`visits`): with a Terrain end, and with `check` the ones
/// flown straight (not from home: the vehicle takes off first; not to or from the ground on
/// purpose). The same leg flown again is looked at once.
pub fn legs_of(rows: &[Item], visits: &[Visit], check: bool) -> Vec<Want> {
    let mut seen = HashSet::new();
    let mut had = HashSet::new();
    let mut out = Vec::new();
    // A row that isn't there counts as a waypoint, so its legs are checked against the ground.
    let command = |r: usize| rows.get(r).map_or(mav_cmd::NAV_WAYPOINT, |r| r.item.command);
    let key = |e: &LegEnd| (e.at.0.to_bits(), e.at.1.to_bits(), e.alt.to_bits(), e.frame, e.hold);
    for v in visits {
        let to = v.jump.unwrap_or(v.to);
        let curve_id = v.curve.as_deref().map(curve_id);
        if !seen.insert((to, key(&v.a), key(&v.b), curve_id)) {
            continue;
        }
        let extra = !had.insert(to);
        let from = v.from.map(command);
        let target = command(v.to);
        // A leg flown level at a held altitude doesn't follow the ground, whatever its frame.
        let follows = !v.b.hold && v.b.frame == TERRAIN;
        let terrain = v.a.frame == TERRAIN || v.b.frame == TERRAIN;
        let from_air = from.is_some_and(|c| !is_ground_end(c) || is_takeoff(c));
        let to_air = !is_ground_end(target) || target == mav_cmd::NAV_VTOL_LAND;
        let checked = check && from_air && to_air && !follows && (v.b.hold || matches!(v.b.frame, ABSOLUTE | RELATIVE));
        if terrain || checked {
            out.push(Want {
                to,
                a: v.a,
                b: v.b,
                samples: v.samples(),
                terrain,
                follows,
                checked,
                extra,
                skipped: false,
                red_only: from.is_some_and(is_takeoff),
                rally: v.rally,
                curve_id,
                assumed: v.assumed,
            });
        }
    }
    out
}

/// How much of the ground asked for is known; the worst wins.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Default)]
pub enum GroundStatus {
    #[default]
    Ok,
    /// Asking (a terrain square may be downloading).
    Loading,
    /// None to be had somewhere (offline, or no data).
    Missing,
}

/// One leg's lowest points (a row flown to more than one way has several).
#[derive(Clone, PartialEq, Debug, Default)]
pub struct LegPass {
    /// Flown straight: None when not checked or not known.
    pub clearance: Option<Clearance>,
    pub above_home: Option<Clearance>,
    /// Where the leg starts: which leg it is (a row's legs end at the same waypoint).
    pub start: LatLon,
    pub curve_id: Option<u64>,
    pub assumed: bool,
}

/// What the table shows for the leg to a row.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct LegState {
    /// Of all its passes.
    pub status: GroundStatus,
    /// Of the row's own leg, for its slope (Angle cell).
    pub slope_status: GroundStatus,
    pub terrain: bool,
    pub follows: bool,
    pub checked: bool,
    pub skipped: bool,
    pub red_only: bool,
    pub rally: Option<usize>,
    /// A Terrain leg's slopes, following the ground. While loading: the last ones.
    pub follow: Option<Slopes>,
    /// A Terrain leg's angle as a plane with TERRAIN_ENABLE 0 flies it; None without home.
    pub above_home_angle: Option<f64>,
    /// The row's own leg first.
    pub passes: Vec<LegPass>,
}

/// The state of a leg over `ground` (one per sample, None where not known).
pub fn leg_state(w: &Want, ground: &[Option<f64>], status: GroundStatus, home_alt: Option<f64>, slope_min: Option<f64>) -> LegState {
    let above = w.terrain.then(|| above_home_leg(&w.a, &w.b, &w.samples, ground, home_alt)).flatten();
    let clearance = w
        .checked
        .then(|| straight_clearance(&w.a, &w.b, &w.samples, ground, home_alt, slope_min))
        .flatten();
    let follow = (w.terrain && status == GroundStatus::Ok)
        .then(|| flown_profile(&w.a, &w.b, &w.samples, &or_zero(ground), home_alt))
        .flatten();
    LegState {
        status,
        slope_status: status,
        terrain: w.terrain,
        follows: w.follows,
        checked: w.checked,
        skipped: w.skipped,
        red_only: w.red_only,
        rally: w.rally,
        follow: follow.map(|z| leg_slopes(&w.samples, &z)),
        above_home_angle: above.as_ref().map(|a| a.angle),
        passes: vec![LegPass {
            clearance,
            above_home: above.and_then(|a| a.clearance),
            start: w.a.at,
            curve_id: w.curve_id,
            assumed: w.assumed,
        }],
    }
}

impl LegState {
    /// Take in a later leg to the same row (`Want::extra`): the slope stays the row's own leg's.
    pub fn add_pass(&mut self, extra: LegState) {
        self.status = self.status.max(extra.status);
        self.terrain |= extra.terrain;
        self.checked |= extra.checked;
        self.above_home_angle = self.above_home_angle.or(extra.above_home_angle);
        self.passes.extend(extra.passes);
    }
}

// ---------------------------------------------------------------- climb limits (pitchLimits.ts)

/// The steepest angle one way and the parameter that sets it.
#[derive(Clone, PartialEq, Debug)]
pub struct AngleLimit {
    /// From level, positive.
    pub deg: f64,
    pub source: String,
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct ClimbLimits {
    pub climb: Option<AngleLimit>,
    pub descend: Option<AngleLimit>,
}

/// Whether the leg *to* this item is flown as a slope: takeoffs climb on their own pitch, VTOL legs
/// vertically, LOITER_TO_ALT changes altitude in its circle.
pub fn leg_is_sloped(to: &MissionItem) -> bool {
    !matches!(to.command, 22 | 31 | 84 | 85)
}

type Param<'a> = &'a dyn Fn(&str) -> Option<f64>;

fn pitch_limit(param: Param, deg: &str, cdeg: &str) -> Option<AngleLimit> {
    let get = |name: &str, scale: f64| {
        let v = param(name).filter(|v| v.is_finite() && *v != 0.0)?;
        Some(AngleLimit {
            deg: v.abs() / scale,
            source: name.into(),
        })
    };
    get(deg, 1.0).or_else(|| get(cdeg, 100.0))
}

/// The angle a vertical rate gives at the cruise airspeed, in still air.
fn rate_limit(param: Param, rate_name: &str) -> Option<AngleLimit> {
    let get = |name: &str| param(name).filter(|v| v.is_finite() && *v > 0.0);
    let (speed, speed_name) = match get("AIRSPEED_CRUISE") {
        Some(v) => (v, "AIRSPEED_CRUISE"),
        None => (get("TRIM_ARSPD_CM")? / 100.0, "TRIM_ARSPD_CM"),
    };
    Some(AngleLimit {
        deg: (get(rate_name)? / speed).min(1.0).asin().to_degrees(),
        source: format!("{rate_name} at {speed_name}"),
    })
}

/// A plane's limits from its parameters; None for other vehicles, or when none is known.
pub fn climb_limits(family: u8, param: Param) -> Option<ClimbLimits> {
    let tightest = |l: [Option<AngleLimit>; 3]| l.into_iter().flatten().min_by(|a, b| a.deg.total_cmp(&b.deg));
    if family != PLANE {
        return None;
    }
    let climb = tightest([
        pitch_limit(param, "PTCH_LIM_MAX_DEG", "LIM_PITCH_MAX"),
        pitch_limit(param, "TECS_PITCH_MAX", "TECS_PITCH_MAX_CD"),
        rate_limit(param, "TECS_CLMB_MAX"),
    ]);
    let descend = tightest([
        pitch_limit(param, "PTCH_LIM_MIN_DEG", "LIM_PITCH_MIN"),
        pitch_limit(param, "TECS_PITCH_MIN", "TECS_PITCH_MIN_CD"),
        rate_limit(param, "TECS_SINK_MAX"),
    ]);
    (climb.is_some() || descend.is_some()).then_some(ClimbLimits { climb, descend })
}

fn over(deg: f64, limit: &Option<AngleLimit>) -> Option<&AngleLimit> {
    limit.as_ref().filter(|l| deg > l.deg + 1e-6)
}

/// Why a leg of `angle` degrees (negative: descending) is too steep, or None when it isn't.
pub fn steep_leg(angle: Option<f64>, limits: Option<&ClimbLimits>) -> Option<String> {
    let (angle, limits) = (angle?, limits?);
    let (limit, what) = if angle >= 0.0 {
        (&limits.climb, "climb")
    } else {
        (&limits.descend, "descent")
    };
    let l = over(angle.abs(), limit)?;
    Some(format!(
        "Steeper than this vehicle can fly: a {:.1}° {what}, limit {:.1}° ({}). Move the waypoints apart or change the altitudes.",
        angle.abs(),
        l.deg,
        l.source
    ))
}

/// The same for a leg that follows the ground; `window`: SLOPE_WINDOW_M as shown.
pub fn steep_terrain_leg(slopes: &Slopes, window: &str, limits: Option<&ClimbLimits>) -> Option<String> {
    let limits = limits?;
    let climb = over(slopes.climb, &limits.climb).map(|l| (l, slopes.climb, "climb"));
    let (l, deg, what) = climb.or_else(|| over(slopes.descent, &limits.descend).map(|l| (l, slopes.descent, "descent")))?;
    Some(format!(
        "Steeper than this vehicle can fly where it follows the ground: a {deg:.1}° {what} over {window}, limit {:.1}° ({}). \
         Route the leg around the slope, or give the waypoint an Absolute altitude that clears it.",
        l.deg, l.source
    ))
}

// ---------------------------------------------------------------- terrain following off (terrainOff.ts)

/// The vehicle won't follow the ground on Terrain waypoints: its terrain system is off.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct TerrainOff {
    /// Plane: flies Terrain altitudes above home. Copter: terrain failsafe (RTL or Land).
    pub plane: bool,
    pub text: &'static str,
}

/// Whether a vehicle with these parameters (None: not known) has no terrain source.
pub fn terrain_off_for(family: u8, param: Param) -> Option<TerrainOff> {
    let off = |name| param(name) == Some(0.0);
    match family {
        PLANE if off("TERRAIN_ENABLE") => Some(TerrainOff {
            plane: true,
            text: "Terrain following is off on this plane (TERRAIN_ENABLE = 0): it won't arm with Terrain waypoints (\"terrain disabled\") unless its \
                   PARAMETERS arming check is off, and then flies their altitudes above home in a straight line. Set TERRAIN_ENABLE to 1, or give these \
                   waypoints Absolute or Relative altitudes.",
        }),
        COPTER if off("TERRAIN_ENABLE") && off("WPNAV_RFND_USE") => Some(TerrainOff {
            plane: false,
            text: "Terrain following is off on this copter (TERRAIN_ENABLE = 0, WPNAV_RFND_USE = 0): at a Terrain waypoint it triggers its terrain \
                   failsafe (\"Failsafe: Terrain data missing\") and returns home (RTL) or lands. Turn on TERRAIN_ENABLE or a rangefinder, or give these \
                   waypoints Absolute or Relative altitudes.",
        }),
        _ => None,
    }
}

pub fn has_terrain_waypoint(rows: &[Item]) -> bool {
    rows.iter().any(|r| r.item.frame == TERRAIN && has_position(&r.item))
}

/// Plans for the tests here and in the app. Always there, not behind a feature: Cargo would compile this
/// crate twice for it.
pub mod fixtures {
    use super::super::radii::LoiterDirection;
    use super::*;

    pub fn item(command: u16, lat: f64, lon: f64, alt: f64, frame: u8) -> Item {
        let item = MissionItem {
            command,
            frame,
            param1: 0.0,
            param2: 0.0,
            param3: 0.0,
            param4: 0.0,
            x: lat,
            y: lon,
            z: alt,
            autocontinue: true,
        };
        Item {
            uid: 0,
            item,
            locks: Vec::new(),
            survey: None,
            runway: None,
            tangent_entry: false,
            entry_point: false,
            poly: None,
        }
    }

    /// A Relative waypoint.
    pub fn wp(lat: f64, lon: f64, alt: f64) -> Item {
        item(16, lat, lon, alt, RELATIVE)
    }

    pub fn cmd(command: u16) -> Item {
        item(command, 0.0, 0.0, 0.0, RELATIVE)
    }

    /// 200 m MSL at 40, -87.
    pub fn home() -> MissionItem {
        item(16, 40.0, -87.0, 200.0, ABSOLUTE).item
    }

    #[allow(clippy::indexing_slicing)] // only tests use it
    pub fn jump(rows: &[Item], index: usize, from: usize, to: usize) -> JumpLine {
        let at = |r: usize| (rows[r].item.x, rows[r].item.y);
        JumpLine {
            index,
            from: at(from),
            to: at(to),
            from_row: Some(from),
            to_row: to,
            target_index: to,
            repeat: 1.0,
        }
    }

    /// A clockwise circle around a row.
    #[allow(clippy::indexing_slicing)] // only tests use it
    pub fn circle(rows: &[Item], index: usize, radius: f64) -> RadiusCircle {
        let at = (rows[index].item.x, rows[index].item.y);
        RadiusCircle {
            index,
            at,
            radius,
            kind: RadiusKind::Loiter,
            from_param: false,
            assumed: false,
            direction: Some(LoiterDirection::Cw),
        }
    }

    /// Whole loiters, left toward the next waypoint as a plane does (`crosses`), else where joined.
    pub fn paths(circles: &[RadiusCircle], crosses: bool) -> LoiterPaths {
        let path = |c: &RadiusCircle| LoiterPath {
            circle: *c,
            exit: None,
            turns: None,
            on_tangent: false,
            crosses,
            path: LegPath::GreatCircle,
        };
        circles.iter().map(|c| (c.index, path(c))).collect()
    }

    pub fn near(a: f64, b: f64, by: f64) {
        assert!((a - b).abs() < by, "{a} is not within {by} of {b}");
    }
}

#[cfg(test)]
mod tests {
    use super::super::geo;
    use super::super::profile::{RouteLeg, route_legs};
    use super::super::spline::jump_curve;
    use super::fixtures::*;
    use super::*;

    const NONE: &dyn Fn(&str) -> Option<f64> = &|_| None;

    fn model(family: u8) -> VehicleModel<'static> {
        VehicleModel {
            family,
            param: NONE,
            rally: &[],
        }
    }

    /// Two ends ~2.5 km apart along 40°N.
    fn a(alt: f64, frame: u8) -> LegEnd {
        LegEnd::new((40.0, -87.0), alt, frame)
    }
    fn b(alt: f64, frame: u8) -> LegEnd {
        LegEnd::new((40.0, -86.97), alt, frame)
    }
    fn leg() -> (Vec<Sample>, f64) {
        let s = leg_samples(a(0.0, 0).at, b(0.0, 0).at, LegPath::GreatCircle);
        let d = s[s.len() - 1].s;
        (s, d)
    }
    /// Ground known everywhere.
    fn over(s: &[Sample], f: impl Fn(&Sample) -> f64) -> Vec<Option<f64>> {
        s.iter().map(|q| Some(f(q))).collect()
    }
    fn walk(rows: &[Item], jumps: &[JumpLine], loiters: &LoiterPaths, v: Option<&VehicleModel>) -> Vec<Want> {
        legs_of(rows, &flown_visits(Some(&home()), rows, jumps, loiters, LegPath::GreatCircle, v), true)
    }
    fn to(legs: &[Want], row: usize) -> &Want {
        legs.iter().find(|w| w.to == row).unwrap()
    }
    fn wants(rows: &[Item], circles: &[RadiusCircle], jumps: &[JumpLine]) -> Vec<LoiterWant> {
        loiters_of(
            Some(&home()),
            rows,
            circles,
            &flown_visits(Some(&home()), rows, jumps, &paths(circles, false), LegPath::GreatCircle, None),
        )
    }

    #[test]
    fn samples_follow_the_great_circle() {
        let (s, d) = leg();
        assert!(d > 2500.0 && d / (s.len() - 1) as f64 <= 30.0);
        near(s[s.len() - 1].at.1, -86.97, 1e-6);
        assert!(
            leg_samples((0.0, 179.99), (0.0, -179.99), LegPath::GreatCircle)
                .iter()
                .all(|q| q.at.1.abs() > 179.98)
        );
        let (sf, dc) = ((37.6, -122.4), (38.9, -77.0));
        let s = leg_samples(sf, dc, LegPath::GreatCircle);
        near(s[(s.len() - 1) / 2].at.0, geo::great_circle_point(sf, dc, 0.5).0, 1e-3);
        // A plane's: checked where it is flown, 100 km or so south of that.
        let s = leg_samples(sf, dc, LegPath::ArduPlane);
        near(s[(s.len() - 1) / 2].at.0, 38.25, 0.01);
        near(s[s.len() - 1].s, LegPath::ArduPlane.length(sf, dc), 1e-6);
        for q in circle_samples((40.0, -87.0), 800.0) {
            near(distance_m((40.0, -87.0), q.at), 800.0, 15.0);
        }
    }

    #[test]
    fn stretches_below_the_ground() {
        let s: Vec<Sample> = (0..7)
            .map(|k| Sample {
                at: (40.0 + f64::from(k) * 1e-3, -87.0),
                s: f64::from(k) * 30.0,
            })
            .collect();
        let (z, g) = ([100.0; 7], [90.0, 110.0, 120.0, 95.0, 90.0, 105.0, 80.0].map(Some));
        let c = lowest_clearance(&s, &z, &g, false).unwrap();
        assert_eq!((c.m, c.lowest.along), (-20.0, 60.0));
        assert_eq!(c.impacts.iter().map(|i| i.along).collect::<Vec<_>>(), [30.0, 150.0]);
        assert!(lowest_clearance(&s, &z, &[Some(50.0); 7], false).unwrap().impacts.is_empty());
        // Below at both ends: on a circle one ridge across north.
        let ends = [120.0, 50.0, 50.0, 50.0, 50.0, 50.0, 120.0].map(Some);
        let impacts = |g: &[Option<f64>], circle| lowest_clearance(&s, &z, g, circle).unwrap().impacts.len();
        assert_eq!((impacts(&ends, true), impacts(&ends, false), impacts(&[Some(150.0); 7], true)), (1, 2, 1));
        // Only what is known counts; nothing known is no answer.
        assert_eq!(
            lowest_clearance(&s, &z, &[None, None, None, Some(95.0), None, None, None], true).unwrap().m,
            5.0
        );
        assert!(lowest_clearance(&s, &z, &[None; 7], false).is_none());
    }

    #[test]
    fn flown_over_a_ramp() {
        let (s, d) = leg();
        let ramp: Vec<f64> = s.iter().map(|q| 200.0 + 300.0 * q.s / d).collect();
        let fly = |a, b, home| flown_profile(&a, &b, &s, &ramp, home);
        let z = fly(a(100.0, TERRAIN), b(100.0, TERRAIN), None).unwrap();
        near(z[z.len() - 1], 600.0, 1e-6);
        near(leg_slopes(&s, &z).angle, 300f64.atan2(d).to_degrees(), 1e-3);
        // 200 m above the ground blends to 50 m above it.
        let z = fly(a(400.0, ABSOLUTE), b(50.0, TERRAIN), None).unwrap();
        let mid = s.len() / 2;
        near(z[mid] - ramp[mid], 200.0 - 150.0 * s[mid].s / d, 1e-6);
        // To a Relative waypoint: straight.
        assert!(
            fly(a(100.0, TERRAIN), b(50.0, RELATIVE), Some(250.0))
                .unwrap()
                .iter()
                .all(|h| (h - 300.0).abs() < 1e-9)
        );
        assert!(fly(a(100.0, RELATIVE), b(100.0, TERRAIN), None).is_none());
        // TERRAIN_ENABLE 0: above home, into the ramp's top.
        let g: Vec<Option<f64>> = ramp.iter().copied().map(Some).collect();
        let r = above_home_leg(&a(100.0, TERRAIN), &b(100.0, TERRAIN), &s, &g, Some(200.0)).unwrap();
        near(r.clearance.unwrap().m, -200.0, 1e-6);
        let r = above_home_leg(&a(400.0, ABSOLUTE), &b(100.0, TERRAIN), &s, &vec![None; s.len()], Some(200.0)).unwrap();
        near(r.angle, (-100f64).atan2(d).to_degrees(), 1e-6);
        assert!(r.clearance.is_none());
        assert!(above_home_leg(&a(100.0, TERRAIN), &b(100.0, TERRAIN), &s, &g, None).is_none());
    }

    #[test]
    fn straight_legs_over_a_hill() {
        let (s, d) = leg();
        let hill = over(&s, |q| if (q.s - d / 2.0).abs() < 100.0 { 250.0 } else { 100.0 });
        let m = |a, b, g: &[Option<f64>], home, slope| straight_clearance(&a, &b, &s, g, home, slope).map(|c| c.m);
        let (abs, rel) = (ABSOLUTE, RELATIVE);
        assert!(m(a(300.0, abs), b(200.0, abs), &hill, None, None).unwrap() < 0.0);
        near(m(a(100.0, rel), b(100.0, rel), &hill, Some(0.0), None).unwrap(), -150.0, 1e-6);
        assert!(m(a(100.0, rel), b(100.0, rel), &hill, None, None).is_none());
        near(m(a(100.0, TERRAIN), b(200.0, abs), &hill, None, None).unwrap(), -50.0, 1e-6);
        // A plane takes a descent under ALT_SLOPE_MIN at once; a climb never.
        let ridge = over(&s, |q| if q.s < 100.0 { 190.0 } else { 100.0 });
        assert!(m(a(210.0, abs), b(200.0, abs), &ridge, None, None).unwrap() > 19.0);
        near(m(a(210.0, abs), b(200.0, abs), &ridge, None, Some(15.0)).unwrap(), 10.0, 1e-6);
        near(m(a(210.0, abs), b(200.0, abs), &ridge, None, Some(0.0)).unwrap(), 10.0, 1e-6);
        assert!(m(a(240.0, abs), b(200.0, abs), &ridge, None, Some(15.0)).unwrap() > 40.0);
        near(m(a(200.0, abs), b(210.0, abs), &ridge, None, Some(15.0)).unwrap(), 10.0, 1e-6);
    }

    #[test]
    fn slopes_over_the_window() {
        let s: Vec<Sample> = (0..101)
            .map(|k| Sample {
                at: (0.0, 0.0),
                s: f64::from(k) * 20.0,
            })
            .collect();
        let height = |x: f64| match x {
            x if x < 400.0 => 0.0,
            x if x < 600.0 => (x - 400.0) / 2.0,
            x if x < 1400.0 => 100.0,
            x if x < 1600.0 => 100.0 - (x - 1400.0) / 4.0,
            _ => 50.0,
        };
        let r = leg_slopes(&s, &s.iter().map(|q| height(q.s)).collect::<Vec<_>>());
        near(r.climb, 100f64.atan2(SLOPE_WINDOW_M).to_degrees(), 1e-6);
        near(r.descent, 50f64.atan2(SLOPE_WINDOW_M).to_degrees(), 1e-6);
        // A cliff between two samples isn't a wall.
        let cliff: Vec<f64> = (0..101).map(|k| if k >= 50 { 30.0 } else { 0.0 }).collect();
        assert!(leg_slopes(&s, &cliff).climb < 10.0);
    }

    #[test]
    fn jumps_are_legs_of_their_own() {
        let rows = [wp(40.0, -86.99, 100.0), wp(40.02, -86.99, 100.0), wp(40.02, -86.95, 100.0), cmd(177)];
        let j = jump(&rows, 3, 2, 0);
        let none = LoiterPaths::new();
        let legs = walk(&rows, &[j], &none, None);
        let w = to(&legs, 3);
        assert!(w.checked && w.a.at == (40.02, -86.95) && w.b.at == (40.0, -86.99));
        let has = |rows: &[Item], j: JumpLine| walk(rows, &[j], &none, None).iter().any(|w| w.to == 3);
        assert!(!has(&rows, JumpLine { repeat: 0.0, ..j }));
        assert!(!has(&rows, jump(&rows, 3, 2, 2)), "to where it is");
        let mut land = rows.clone();
        land[0].item.command = 21;
        assert!(!has(&land, j));
        // A jump to a RETURN_TO_LAUNCH returns from there, and the mission ends.
        let rows = [
            wp(40.0, -86.99, 100.0),
            cmd(177),
            wp(40.02, -86.99, 100.0),
            cmd(mav_cmd::NAV_RETURN_TO_LAUNCH),
            wp(40.03, -86.99, 100.0),
        ];
        let v = flown_visits(Some(&home()), &rows, &[jump(&rows, 1, 0, 3)], &none, LegPath::GreatCircle, Some(&model(PLANE)));
        assert_eq!(
            v.iter().map(|v| (v.from, v.to, v.rtl)).collect::<Vec<_>>(),
            [(None, 0, false), (Some(0), 3, true)]
        );
    }

    #[test]
    fn a_hill_under_a_loiter() {
        let rows = [item(18, 40.0, -86.99, 100.0, RELATIVE)];
        let w = &wants(&rows, &[circle(&rows, 0, 800.0)], &[])[0];
        assert!(w.checked && !w.terrain && w.from.is_empty());
        let g = over(&w.samples, |q| if q.at.1 > -86.99 + 0.009 { 290.0 } else { 200.0 });
        let c = loiter_clearance(w, &g, &[], Some(200.0), false).unwrap();
        near(c.m, 10.0, 1e-6);
        assert!((45.0..135.0).contains(&c.lowest.bearing.unwrap()));
        assert!(loiter_clearance(w, &g, &[], None, false).is_none());
        // Acceptance circles and rover holds aren't flown around.
        let c = circle(&rows, 0, 800.0);
        assert!(
            wants(
                &rows,
                &[RadiusCircle { kind: RadiusKind::Accept, ..c }, RadiusCircle { direction: None, ..c }],
                &[]
            )
            .is_empty()
        );
        // A Terrain loiter follows the ground: checked above home only.
        let rows = [item(17, 40.0, -86.99, 60.0, TERRAIN)];
        let w = &wants(&rows, &[circle(&rows, 0, 800.0)], &[])[0];
        assert!(!w.checked && w.terrain);
        near(
            loiter_clearance(w, &over(&w.samples, |_| 280.0), &[], Some(200.0), true).unwrap().m,
            -20.0,
            1e-6,
        );
    }

    #[test]
    fn loiter_to_alt_counts_its_arrivals() {
        // 0 at 50 m, 1 jumps to 3, 2 at 200 m (skipped by the jump), 3 LOITER_TO_ALT 150 m.
        let rows = [
            wp(40.0, -86.97, 50.0),
            cmd(177),
            wp(40.0, -86.98, 200.0),
            item(31, 40.0, -86.99, 150.0, RELATIVE),
        ];
        let lowest = |jumps: &[JumpLine]| {
            let w = &wants(&rows, &[circle(&rows, 3, 800.0)], jumps)[0];
            loiter_clearance(w, &over(&w.samples, |_| 280.0), &[None], Some(200.0), false).unwrap().m
        };
        near(lowest(&[]), 70.0, 1e-6);
        near(lowest(&[jump(&rows, 1, 0, 3)]), -30.0, 1e-6);
        // A Terrain arrival counts over the ground where it was; not known yet, it is left out.
        let rows = [item(16, 40.0, -86.97, 50.0, TERRAIN), item(31, 40.0, -86.99, 200.0, RELATIVE)];
        let w = &wants(&rows, &[circle(&rows, 1, 800.0)], &[])[0];
        assert!(LoiterWant::source(&w.from[0]).is_some());
        let m = |source| loiter_clearance(w, &over(&w.samples, |_| 300.0), &[source], Some(200.0), false).unwrap().m;
        near(m(Some(200.0)), -50.0, 1e-6);
        near(m(None), 100.0, 1e-6);
    }

    #[test]
    fn held_altitudes() {
        for (command, alt) in [(31, 300.0), (85, 0.0)] {
            let rows = [wp(40.0, -87.01, 100.0), item(command, 40.0, -86.99, alt, RELATIVE)];
            let legs = walk(&rows, &[], &LoiterPaths::new(), None);
            let w = to(&legs, 1);
            assert!(w.checked && !w.follows && w.b.hold);
            near(
                straight_clearance(&w.a, &w.b, &w.samples, &over(&w.samples, |_| 250.0), Some(200.0), None)
                    .unwrap()
                    .m,
                50.0,
                1e-6,
            );
        }
    }

    #[test]
    fn a_loiter_jumped_back_to_is_left_from_its_new_side() {
        // W, L1, L2 (loiters), N, E, then a jump back to L1; the graph draws the same legs.
        let turns = |lat| item(18, lat, -86.99, 100.0, RELATIVE);
        let rows = [
            wp(40.0, -87.01, 100.0),
            turns(40.0),
            turns(40.03),
            wp(40.05, -86.99, 100.0),
            wp(40.0, -86.96, 100.0),
            cmd(177),
        ];
        let circles = [circle(&rows, 1, 500.0), circle(&rows, 2, 500.0)];
        let j = [jump(&rows, 5, 4, 1)];
        let loiters = paths(&circles, false);
        let legs = walk(&rows, &j, &loiters, None);
        let north: Vec<&Want> = legs.iter().filter(|w| w.to == 3).collect();
        assert!(north.len() == 2 && !north[0].extra && north[1].extra);
        assert!(distance_m(north[0].a.at, north[1].a.at) > 50.0);
        let route = route_legs(Some(&home()), &rows, &j, &loiters, LegPath::GreatCircle, None);
        let drawn: Vec<LatLon> = route.iter().filter(|l| l.to == 3).map(|l| l.a.at).collect();
        assert_eq!(drawn, [north[0].a.at, north[1].a.at]);
        // In at its west side, once round, out from there.
        let (inn, out) = (to(&legs, 1), to(&legs, 2));
        near(distance_m((40.0, -86.99), inn.b.at), 500.0, 1.0);
        assert!(inn.b.at.1 < -86.99 && out.a.at == inn.b.at);
        // With an exit point both visits leave from the same place: nothing more to check.
        let legs = walk(&rows, &j, &paths(&circles, true), None);
        assert_eq!(legs.iter().filter(|w| w.to == 3).count(), 1);
        assert!(to(&legs, 2).a.at.0 > 40.004);
    }

    #[test]
    fn skipped_loiters_and_no_home() {
        let rows = [
            wp(40.0, -87.01, 100.0),
            cmd(177),
            item(18, 40.0, -86.99, 100.0, RELATIVE),
            wp(40.02, -86.99, 100.0),
        ];
        let circles = [circle(&rows, 2, 500.0)];
        assert_eq!(wants(&rows, &circles, &[]).len(), 1);
        assert!(wants(&rows, &circles, &[jump(&rows, 1, 0, 3)]).is_empty());
        // Without home the first item is reached with no leg in, unless the mission ended before it.
        assert!(reached_rows(None, &rows[2..], &[]).contains(&0));
        assert!(reached_rows(None, &[cmd(mav_cmd::NAV_RETURN_TO_LAUNCH), rows[2].clone()], &[]).is_empty());
    }

    #[test]
    fn exits_of_planes() {
        // Without an exit tangent a plane leaves toward the next waypoint; a copter where it joined.
        let rows = [item(18, 40.0, -86.99, 100.0, RELATIVE), wp(40.05, -86.99, 100.0)];
        let circles = [circle(&rows, 0, 300.0)];
        let exit = loiter_paths(&rows, PLANE, LegPath::ArduPlane, &circles)[&0].exit.unwrap();
        assert!(exit.0 > 40.002 && (exit.1 + 86.99).abs() < 1e-6);
        assert!(loiter_paths(&rows, COPTER, LegPath::GreatCircle, &circles)[&0].exit.is_none());
    }

    /// In from the west, a 100 m loiter of `turns`, then a waypoint north of it: its route and arc.
    fn partial(turns: f64, family: u8) -> (Vec<RouteLeg>, Option<Vec<LatLon>>) {
        let mut rows = [wp(40.0, -87.0, 100.0), item(18, 40.0, -86.99, 100.0, RELATIVE), wp(40.01, -86.99, 100.0)];
        rows[1].item.param1 = turns;
        let l = loiter_paths(&rows, family, LegPath::of(family, None, None), &[circle(&rows, 1, 100.0)]);
        let visits = flown_visits(Some(&home()), &rows, &[], &l, LegPath::GreatCircle, None);
        (
            route_legs(Some(&home()), &rows, &[], &l, LegPath::GreatCircle, None),
            loiter_arc(&l[&1], &visits),
        )
    }

    #[test]
    fn less_than_a_turn_is_flown_on_to_the_exit() {
        // Joined in the west, 72 or 94 degrees round, left in the north: a quarter.
        for turns in [0.2, 0.26] {
            let (route, arc) = partial(turns, PLANE);
            let arc = arc.unwrap();
            let (first, last) = (arc[0], arc[arc.len() - 1]);
            near(distance_m((40.0, -86.99), first), 100.0, 0.5);
            assert!(first.1 < -86.99 && last.0 > 40.0008 && (last.1 + 86.99).abs() < 1e-6);
            let k = route.iter().position(|l| l.lap).unwrap();
            near(route[k].length(), std::f64::consts::FRAC_PI_2 * 100.0, 1.0);
            near(distance_m(route[k + 1].a.at, last), 0.0, 0.01);
        }
        // Half a turn ends in the east: on round to the north is more than a circle.
        assert!(partial(0.5, PLANE).1.is_none() && partial(2.0, PLANE).1.is_none() && partial(0.2, COPTER).1.is_none());
    }

    #[test]
    fn each_time_round_a_jump_is_left_toward_what_comes_next() {
        let rows = [
            wp(40.0, -87.01, 100.0),
            item(18, 40.0, -87.0, 100.0, RELATIVE),
            cmd(177),
            wp(40.0, -86.99, 100.0),
        ];
        let l = loiter_paths(&rows, PLANE, LegPath::ArduPlane, &[circle(&rows, 1, 100.0)]);
        let visits = flown_visits(None, &rows, &[jump(&rows, 2, 1, 0)], &l, LegPath::GreatCircle, None);
        let left: Vec<bool> = visits.iter().filter(|v| v.to == 1).map(|v| v.leave.at.1 < -87.0).collect();
        assert_eq!(left, [true, false]);
    }

    #[test]
    fn the_leg_home() {
        let rows = [wp(40.0, -86.99, 100.0), cmd(mav_cmd::NAV_RETURN_TO_LAUNCH), wp(40.02, -86.99, 100.0)];
        let none = LoiterPaths::new();
        let legs = walk(&rows, &[], &none, Some(&model(PLANE)));
        assert!(legs.len() == 1 && legs[0].to == 1 && legs[0].checked);
        assert_eq!(legs[0].b, LegEnd::new((40.0, -87.0), 100.0, RELATIVE));
        assert!(walk(&rows, &[], &none, None).is_empty());

        let (from, home) = (LegEnd::new((40.0, -86.99), 50.0, RELATIVE), LegEnd::new((40.0, -87.0), 200.0, ABSOLUTE));
        let leg = |family, param: &dyn Fn(&str) -> Option<f64>, from: LegEnd| rtl_leg(&from, &home, &VehicleModel { family, param, rally: &[] }).unwrap();
        let one = |name: &'static str, v: f64| move |n: &str| (n == name).then_some(v);
        assert_eq!(leg(PLANE, &one("RTL_ALTITUDE", 80.0), from).1.alt, 80.0);
        assert_eq!(leg(PLANE, &one("ALT_HOLD_RTL", 8000.0), from).1.alt, 80.0);
        assert!(leg(PLANE, &one("ALT_HOLD_RTL", -1.0), from).1.hold);
        assert!(leg(PLANE, &|_| Some(-1.0), from).1.hold);
        assert_eq!(leg(COPTER, &|n| (n == "RTL_ALT").then_some(3000.0), from).0.alt, 50.0); // already above 30 m
        assert_eq!(leg(COPTER, NONE, LegEnd { alt: 10.0, ..from }).0.alt, 15.0);
        let (a, b, _) = leg(
            COPTER,
            &|n| [("RTL_ALT_TYPE", 1.0), ("RTL_ALT_M", 40.0)].iter().find(|p| p.0 == n).map(|p| p.1),
            from,
        );
        assert_eq!((a.frame, b.frame, b.alt), (TERRAIN, TERRAIN, 40.0));
        assert!(rtl_leg(&from, &home, &model(4)).is_none());
    }

    #[test]
    fn returns_to_rally_points() {
        let (from, home) = (LegEnd::new((40.0, -86.99), 50.0, RELATIVE), LegEnd::new((40.0, -87.0), 200.0, ABSOLUTE));
        let rp = |lon, alt| item(5100, 40.0, lon, alt, RELATIVE);
        let two = [rp(-86.94, 80.0), rp(-86.97, 80.0)];
        let target = |family, params: &[(&str, f64)]| {
            let param = |n: &str| params.iter().find(|p| p.0 == n).map(|p| p.1);
            rtl_target(
                from.at,
                &home,
                &VehicleModel {
                    family,
                    param: &param,
                    rally: &two,
                },
            )
            .1
        };
        assert_eq!(target(PLANE, &[]), Some(1));
        assert_eq!(target(PLANE, &[("RALLY_LIMIT_KM", 1.0)]), None);
        assert_eq!(target(PLANE, &[("RALLY_LIMIT_KM", 0.0)]), Some(1));
        assert_eq!(target(PLANE, &[("RALLY_INCL_HOME", 1.0)]), None);
        assert_eq!(target(COPTER, &[("RALLY_LIMIT_KM", 0.0)]), None);
        assert_eq!(target(COPTER, &[("RALLY_LIMIT_KM", 0.0), ("RALLY_INCL_HOME", 0.0)]), Some(1));
        assert_eq!(rtl_leg(&from, &home, &VehicleModel { rally: &two, ..model(PLANE) }).unwrap().1.alt, 80.0);
        // A copter: the highest of the point's altitude, RTL_ALT_M and its own, capped by the cone.
        let alt = |lon, params: &[(&str, f64)]| {
            let all = [("RALLY_INCL_HOME", 0.0), ("RALLY_LIMIT_KM", 0.0)];
            let param = |n: &str| {
                params
                    .iter()
                    .chain(&all)
                    .find(|p| p.0 == n)
                    .map(|p| p.1)
                    .or((n == "RTL_CONE_SLOPE").then_some(0.0))
            };
            rtl_leg(
                &from,
                &home,
                &VehicleModel {
                    family: COPTER,
                    param: &param,
                    rally: &[rp(lon, 120.0)],
                },
            )
            .unwrap()
            .1
            .alt
        };
        assert_eq!(alt(-86.98, &[]), 120.0);
        assert_eq!(alt(-86.98, &[("RTL_ALT", 16000.0)]), 160.0);
        assert_eq!(alt(-86.98, &[("RTL_ALT_M", 150.0), ("RTL_ALT", 16000.0)]), 150.0);
        assert_eq!(alt(-86.98, &[("RTL_CLIMB_MIN_M", 100.0)]), 150.0);
        near(alt(-86.988, &[("RTL_CONE_SLOPE", 0.5)]), 85.3, 0.5);
        assert_eq!(alt(-86.9895, &[("RTL_CONE_SLOPE", 0.5)]), 50.0);
        assert_eq!(alt(-86.988, &[("RTL_CONE_SLOPE", 0.4)]), 120.0);
    }

    #[test]
    fn splines_are_checked_along_their_curve() {
        let spline = |lat, lon| item(mav_cmd::NAV_SPLINE_WAYPOINT, lat, lon, 100.0, RELATIVE);
        let none = LoiterPaths::new();
        let rows = [wp(40.01, -87.0, 100.0), spline(40.01, -86.98), wp(39.99, -86.98, 100.0)];
        let off = |family| {
            let legs = walk(&rows, &[], &none, Some(&model(family)));
            to(&legs, 1).samples.iter().map(|q| (q.at.0 - 40.01).abs() * 111_320.0).fold(0.0, f64::max)
        };
        assert!(off(COPTER) > 50.0 && off(PLANE) < 1.0);
        let copter = model(COPTER);
        let route = route_legs(Some(&home()), &rows, &[], &none, LegPath::GreatCircle, Some(&copter));
        assert_eq!(
            route.iter().find(|l| l.to == 1).unwrap().samples,
            to(&walk(&rows, &[], &none, Some(&copter)), 1).samples
        );
        // Flown again another way after a jump: checked again, and told apart.
        let rows = [
            wp(39.99, -87.0, 100.0),
            wp(40.0, -87.0, 100.0),
            spline(40.0, -86.98),
            wp(40.02, -86.98, 100.0),
            cmd(177),
        ];
        let legs = walk(&rows, &[jump(&rows, 4, 3, 1)], &none, Some(&copter));
        let ids: Vec<_> = legs.iter().filter(|w| w.to == 2).map(|w| w.curve_id).collect();
        assert!(ids.len() == 2 && ids[0].is_some() && ids[0] != ids[1]);
        // A jump to a spline waypoint: the map's curve is the one checked.
        let rows = [
            wp(40.0, -87.01, 100.0),
            wp(40.0, -87.0, 100.0),
            spline(40.01, -86.99),
            wp(40.02, -86.98, 100.0),
            cmd(177),
        ];
        let legs = walk(&rows, &[jump(&rows, 4, 3, 2)], &none, Some(&copter));
        let drawn = jump_curve(&geo::path(Some(&home()), &rows), &rows, Some(3), 2, true).unwrap();
        let mid = drawn[drawn.len() / 2];
        assert!(to(&legs, 4).samples.iter().any(|q| distance_m(q.at, mid) < 20.0));
    }

    #[test]
    fn assumed_radii_are_passed_on() {
        let rows = [
            wp(40.0, -87.01, 100.0),
            item(18, 40.0, -86.99, 100.0, RELATIVE),
            wp(40.02, -86.99, 100.0),
            cmd(mav_cmd::NAV_RETURN_TO_LAUNCH),
        ];
        let c = RadiusCircle {
            assumed: true,
            ..circle(&rows, 1, 60.0)
        };
        let legs = walk(&rows, &[], &paths(&[c], false), Some(&model(PLANE)));
        assert_eq!(legs.iter().filter(|w| w.assumed).map(|w| w.to).collect::<Vec<_>>(), [1, 2]);
        let rows = [rows[0].clone(), rows[1].clone(), cmd(mav_cmd::NAV_RETURN_TO_LAUNCH)];
        assert!(to(&walk(&rows, &[], &paths(&[c], false), Some(&model(PLANE))), 2).assumed);
    }

    #[test]
    fn climb_limits_of_a_plane() {
        let limits = |family, p: &[(&str, f64)]| climb_limits(family, &|n| p.iter().find(|q| q.0 == n).map(|q| q.1));
        let l = limits(PLANE, &[("PTCH_LIM_MAX_DEG", 20.0), ("PTCH_LIM_MIN_DEG", -25.0)]).unwrap();
        assert_eq!(
            l.climb,
            Some(AngleLimit {
                deg: 20.0,
                source: "PTCH_LIM_MAX_DEG".into()
            })
        );
        assert!(steep_leg(Some(28.0), Some(&l)).unwrap().contains("28.0° climb, limit 20.0° (PTCH_LIM_MAX_DEG)"));
        assert!(steep_leg(Some(-30.0), Some(&l)).unwrap().contains("30.0° descent, limit 25.0°"));
        assert!(
            steep_leg(Some(20.0), Some(&l))
                .or(steep_leg(Some(-24.0), Some(&l)))
                .or(steep_leg(None, Some(&l)))
                .or(steep_leg(Some(45.0), None))
                .is_none()
        );
        let s = Slopes {
            angle: 0.0,
            climb: 5.0,
            descent: 26.0,
        };
        assert!(steep_terrain_leg(&s, "200 m", Some(&l)).unwrap().contains("a 26.0° descent over 200 m"));
        let l = limits(PLANE, &[("LIM_PITCH_MAX", 2000.0), ("LIM_PITCH_MIN", -2500.0)]).unwrap();
        assert_eq!((l.climb.unwrap().deg, l.descend.unwrap().deg), (20.0, 25.0));
        // The tightest: asin(5 / 22) is under the pitch limit.
        let l = limits(PLANE, &[("PTCH_LIM_MAX_DEG", 20.0), ("TECS_CLMB_MAX", 5.0), ("AIRSPEED_CRUISE", 22.0)])
            .unwrap()
            .climb
            .unwrap();
        near(l.deg, 13.14, 0.05);
        assert_eq!(l.source, "TECS_CLMB_MAX at AIRSPEED_CRUISE");
        assert!(limits(COPTER, &[("PTCH_LIM_MAX_DEG", 20.0)]).or(limits(PLANE, &[])).is_none());
    }

    #[test]
    fn terrain_following_off() {
        let off = |family, p: &[(&str, f64)]| terrain_off_for(family, &|n| p.iter().find(|q| q.0 == n).map(|q| q.1)).map(|t| t.plane);
        assert_eq!(off(PLANE, &[("TERRAIN_ENABLE", 0.0)]), Some(true));
        assert_eq!(off(PLANE, &[("TERRAIN_ENABLE", 1.0)]).or(off(PLANE, &[])), None);
        assert_eq!(off(COPTER, &[("TERRAIN_ENABLE", 0.0), ("WPNAV_RFND_USE", 0.0)]), Some(false));
        assert_eq!(
            off(COPTER, &[("TERRAIN_ENABLE", 0.0)]).or(off(COPTER, &[("TERRAIN_ENABLE", 0.0), ("WPNAV_RFND_USE", 1.0)])),
            None
        );
        assert!(has_terrain_waypoint(&[wp(40.0, -87.0, 1.0), item(16, 40.0, -87.0, 1.0, TERRAIN)]));
        assert!(!has_terrain_waypoint(&[wp(40.0, -87.0, 1.0), item(16, 0.0, 0.0, 1.0, TERRAIN)]));
    }
}
