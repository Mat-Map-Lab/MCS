//! Survey patterns: the path that covers an area (lines, a crosshatch, a zigzag, rings, a spiral, a
//! sector or an expanding square search) or goes along a line, and the mission items that fly it
//! (src/mission/survey.ts). `survey_rows` keeps them in the mission.
//!
//! Worked in a flat local frame (meters east / north of the area's center): fine for the size of an
//! area a vehicle surveys. Lines cut a concave area where it is crossed and are flown end to end
//! across any gap.

pub mod contour;
mod loiters;

pub use mcs_mission::mav_cmd::DO_SET_CAM_TRIGG_DIST as CAM_TRIGG_DIST;
use std::f64::consts::{PI, TAU};

use mcs_geo::EQUATOR_M_PER_DEG as M_PER_DEG;
use mcs_mission::MissionItem;
use mcs_mission::mav_cmd::{DO_CHANGE_SPEED as CHANGE_SPEED, NAV_WAYPOINT};
use mcs_mission::mission_commands::PLANE;
use mcs_mission::missionfile::{RingOrder, RingTurn, Survey, SurveyCircle, SurveyContour, SurveyLine, SurveyPattern, SurveySettings, SurveyStart};

use super::fallbacks::loiter_radius_flown;
use super::geo::{unwrap_lon, wrap_lon};
use crate::plan::{ABSOLUTE, set_field};

pub use loiters::{MAX_LAPS, MAX_TURN_RADIUS, MIN_TURN_RADIUS, Maker, Stop, line_items, loiter_flies, loop_items, racetrack_items, ring_items};
use loiters::{figure8, hand_of, racetrack};

/// [lat, lon] in degrees.
pub type Point = [f64; 2];

/// Settings of a new survey (altitude and frame come from the plan's defaults).
pub fn default_settings(alt: f64, frame: u8) -> SurveySettings {
    SurveySettings {
        alt,
        frame,
        // New ones only: a search in an older file keeps the direction it was saved with.
        angle_follows_drift: true,
        ..Default::default()
    }
}

/// Patterns flown on a grid of lines (angle, overshoot, start corner).
pub fn is_grid(p: SurveyPattern) -> bool {
    matches!(p, SurveyPattern::Lines | SurveyPattern::Crosshatch | SurveyPattern::Zigzag)
}
/// Patterns made of rings inside the boundary (direction, in or out).
pub fn is_rings(p: SurveyPattern) -> bool {
    matches!(p, SurveyPattern::Concentric | SurveyPattern::Spiral)
}
/// Searches from a center, which can drift while they are flown.
pub fn is_search(p: SurveyPattern) -> bool {
    matches!(p, SurveyPattern::Sector | SurveyPattern::Square)
}
/// What drifts while it is flown, once it has a drift: a search, or lines set to.
fn follows(s: &SurveySettings) -> bool {
    is_search(s.pattern) || (s.lines_drift && matches!(s.pattern, SurveyPattern::Lines | SurveyPattern::Crosshatch))
}
/// The same of a survey: lines along a line stay on it.
pub fn can_drift(v: &Survey) -> bool {
    follows(&v.settings) && (v.line.is_none() || is_search(v.settings.pattern))
}
/// Whether a survey can fly a pattern: loops go along a line; crosshatch, rings and contours cover
/// an area.
pub fn flies_pattern(v: &Survey, p: SurveyPattern) -> bool {
    match v.line {
        Some(_) => !matches!(p, SurveyPattern::Crosshatch | SurveyPattern::Contour) && !is_rings(p),
        None => !ends_only(p),
    }
}
/// A racetrack or figure 8: a loiter at each end of the line, lapped.
pub fn is_loiter_track(p: SurveyPattern) -> bool {
    matches!(p, SurveyPattern::Racetrack | SurveyPattern::Figure8)
}
/// Patterns flown only along a line, and started from either end of it (not from a side): loops, a
/// racetrack, a figure 8.
pub fn ends_only(p: SurveyPattern) -> bool {
    p == SurveyPattern::Loops || is_loiter_track(p)
}

/// Most lines skipped between passes.
pub const MAX_SKIP: u32 = 20;
/// Passes a sector search can make through the center. Odd: only then does flying each pass and
/// the edge to the next one end back at the center with every spoke flown.
pub const SECTOR_PASSES: [u32; 7] = [3, 5, 7, 9, 11, 13, 15];
/// Smallest spacing accepted (m): finer than this a survey would make thousands of waypoints.
pub const MIN_SPACING: f64 = 0.5;
/// Most waypoints one survey makes; past it nothing is generated (the editor says why).
pub const MAX_POINTS: usize = 2000;
/// Radius and spacing of a new circular area, and the radii accepted (m).
pub const DEFAULT_RADIUS: f64 = 250.0;
pub const DEFAULT_CIRCLE_SPACING: f64 = 50.0;
pub const MIN_RADIUS: f64 = 1.0;
pub const MAX_RADIUS: f64 = 100_000.0;
/// Width of a new survey line's strip, and the widths accepted (m).
pub const DEFAULT_WIDTH: f64 = 100.0;
pub const MIN_WIDTH: f64 = 1.0;
pub const MAX_WIDTH: f64 = 100_000.0;
/// Corners of a circular area's outline: what is drawn, and what lines are cut to (at most 0.4 %
/// inside the circle). Rings, spirals and sector searches follow the circle itself.
const CIRCLE_CORNERS: usize = 36;

// ---------------------------------------------------------------- local frame

/// Meters east, north.
type Xy = [f64; 2];

struct Frame {
    lat0: f64,
    lon0: f64,
    /// Longitudes are continuous with this one, so an area across the antimeridian (179.99 and
    /// -179.99) is centered on it, not on 0.
    near: f64,
    kx: f64,
}

impl Frame {
    fn at(area: &[Point]) -> Self {
        let near = area.first().map_or(0.0, |p| p[1]);
        let n = area.len().max(1) as f64;
        let lat0 = area.iter().map(|p| p[0]).sum::<f64>() / n;
        let lon0 = area.iter().map(|p| unwrap_lon(near, p[1])).sum::<f64>() / n;
        Frame {
            lat0,
            lon0,
            near,
            kx: M_PER_DEG * lat0.to_radians().cos(),
        }
    }

    fn xy(&self, p: Point) -> Xy {
        [(unwrap_lon(self.near, p[1]) - self.lon0) * self.kx, (p[0] - self.lat0) * M_PER_DEG]
    }

    fn lat_lon(&self, [x, y]: Xy) -> Point {
        [self.lat0 + y / M_PER_DEG, wrap_lon(self.lon0 + x / self.kx)]
    }

    fn all_xy(&self, p: &[Point]) -> Vec<Xy> {
        p.iter().map(|p| self.xy(*p)).collect()
    }

    fn all_lat_lon(&self, p: &[Xy]) -> Vec<Point> {
        p.iter().map(|p| self.lat_lon(*p)).collect()
    }
}

fn sub(a: Xy, b: Xy) -> Xy {
    [a[0] - b[0], a[1] - b[1]]
}
fn add(a: Xy, b: Xy) -> Xy {
    [a[0] + b[0], a[1] + b[1]]
}
fn mul(a: Xy, k: f64) -> Xy {
    [a[0] * k, a[1] * k]
}
fn dot(a: Xy, b: Xy) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}
fn cross(a: Xy, b: Xy) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}
fn dist(a: Xy, b: Xy) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}
fn unit(a: Xy) -> Xy {
    mul(a, 1.0 / a[0].hypot(a[1]))
}
/// `u` turned a quarter to the left.
fn left(u: Xy) -> Xy {
    [-u[1], u[0]]
}
/// The unit vector of a compass direction.
fn heading(deg: f64) -> Xy {
    let (s, c) = deg.to_radians().sin_cos();
    [s, c]
}

/// Each corner with the next one, round the polygon.
fn edges(poly: &[Xy]) -> impl Iterator<Item = (Xy, Xy)> + '_ {
    poly.iter().zip(poly.iter().cycle().skip(1)).map(|(a, b)| (*a, *b))
}

/// Twice the signed area: > 0 counterclockwise (x east, y north).
fn signed_area2(poly: &[Xy]) -> f64 {
    edges(poly).map(|(a, b)| cross(a, b)).sum()
}

fn reversed<T: Clone>(v: &[T]) -> Vec<T> {
    v.iter().rev().cloned().collect()
}

fn counterclockwise(poly: &[Xy]) -> Vec<Xy> {
    if signed_area2(poly) > 0.0 { poly.to_vec() } else { reversed(poly) }
}

/// The index in `items` nearest `to` by `at`; the first of equals.
fn nearest<T>(items: &[T], to: Xy, at: impl Fn(&T) -> Xy) -> Option<usize> {
    let far = items.iter().map(|i| dist(at(i), to)).enumerate();
    far.min_by(|a, b| a.1.total_cmp(&b.1)).map(|(i, _)| i)
}

// ---------------------------------------------------------------- areas

/// The area's corners without repeats (a closed ring's last point, double clicks).
fn clean_area(area: &[Point]) -> Vec<Point> {
    let same = |a: &Point, b: &Point| (a[0] - b[0]).abs() <= 1e-9 && (a[1] - b[1]).abs() <= 1e-9;
    let mut out: Vec<Point> = area.to_vec();
    out.dedup_by(|p, last| same(p, last));
    while let [first, .., last] = out.as_slice()
        && same(first, last)
    {
        out.pop();
    }
    out
}

/// The outline of a circular area, clockwise from north.
pub fn circle_area(c: &SurveyCircle) -> Vec<Point> {
    let f = Frame::at(&[[c.lat, c.lon]]);
    (0..CIRCLE_CORNERS)
        .map(|k| f.lat_lon(mul(heading(360.0 * k as f64 / CIRCLE_CORNERS as f64), c.radius)))
        .collect()
}

/// The outline of the strip along a line (its points themselves until it has two apart).
pub fn line_area(l: &SurveyLine) -> Vec<Point> {
    if l.points.len() < 2 {
        return l.points.clone();
    }
    let f = Frame::at(&l.points);
    let line = clean_line(f.all_xy(&l.points));
    if line.len() < 2 {
        return l.points.iter().take(1).copied().collect();
    }
    let mut out = offset_line(&line, l.width / 2.0);
    out.extend(offset_line(&line, -l.width / 2.0).into_iter().rev());
    f.all_lat_lon(&out)
}

/// The points a survey's area is dragged by on the maps: its corners, a line's points, or a
/// circle's center and the point east of it on its edge (`survey_rows::move_handle` takes the same
/// numbers).
pub fn survey_handles(v: &Survey) -> Vec<Point> {
    match (&v.line, &v.circle) {
        (Some(l), _) => l.points.clone(),
        (None, Some(c)) => vec![[c.lat, c.lon], Frame::at(&[[c.lat, c.lon]]).lat_lon([c.radius, 0.0])],
        (None, None) => v.area.clone(),
    }
}

/// Where a search drifts toward, degrees true: along a line as that starts out.
pub fn drift_toward(v: &Survey) -> f64 {
    match v.line.as_ref().map(|l| l.points.as_slice()) {
        Some([a, b, ..]) => crate::geo::bearing_deg((a[0], a[1]), (b[0], b[1])),
        _ => v.settings.drift_dir,
    }
}

/// The direction of a survey's lines or first leg as flown, degrees true: a drifting search's first
/// leg, and lines that drift, go down the drift unless it was set apart from it. Why: docs/search-patterns.md.
pub fn first_leg(v: &Survey) -> f64 {
    let s = &v.settings;
    if s.angle_follows_drift && can_drift(v) && s.drift_speed > 0.0 {
        drift_toward(v)
    } else {
        s.angle
    }
}

/// Set that direction. A search's then stays there, whichever way it drifts.
pub fn set_first_leg(v: &mut Survey, deg: f64) {
    v.settings.angle = deg.rem_euclid(360.0);
    if can_drift(v) {
        v.settings.angle_follows_drift = false;
    }
}

/// The first leg goes down the drift, or stays where it is now.
pub fn follow_drift(v: &mut Survey, on: bool) {
    v.settings.angle = first_leg(v);
    v.settings.angle_follows_drift = on;
}

/// Where a search starts and what drifts is then (its datum): a circle's center, an area's, or a
/// line's first point. None: nothing that drifts, or nothing drawn yet.
pub fn search_center(v: &Survey) -> Option<Point> {
    if !can_drift(v) {
        return None;
    }
    if let Some(l) = &v.line {
        return l.points.first().copied();
    }
    if let Some(c) = &v.circle {
        return Some([c.lat, c.lon]);
    }
    let a = clean_area(&v.area);
    let f = Frame::at(&a);
    let c = (a.len() >= 3).then(|| centroid(&f.all_xy(&a)))?;
    c.iter().all(|x| x.is_finite()).then(|| f.lat_lon(c))
}

/// Where the center of a search over an area has drifted to when its `path` is flown, and how long
/// that takes, s.
pub fn drift_end(v: &Survey, path: &SurveyPath) -> Option<(Point, f64)> {
    let s = &v.settings;
    let [lat, lon] = search_center(v).filter(|_| v.line.is_none() && s.speed > 0.0 && s.drift_speed > 0.0)?;
    let legs = path.points.array_windows().map(|[a, b]| crate::geo::distance_m((a[0], a[1]), (b[0], b[1])));
    let seconds = legs.sum::<f64>() / s.speed;
    let end = crate::geo::destination((lat, lon), s.drift_dir, s.drift_speed * seconds);
    (seconds > 0.0).then_some(([end.0, end.1], seconds))
}

/// The radius that puts a circle's edge at `p`, in whole meters.
pub fn radius_to(c: &SurveyCircle, p: Point) -> f64 {
    let [x, y] = Frame::at(&[[c.lat, c.lon]]).xy(p);
    x.hypot(y).round().clamp(MIN_RADIUS, MAX_RADIUS)
}

/// Area in square meters (0 for fewer than 3 corners).
pub fn area_m2(area: &[Point]) -> f64 {
    let a = clean_area(area);
    if a.len() < 3 {
        return 0.0;
    }
    signed_area2(&Frame::at(&a).all_xy(&a)).abs() / 2.0
}

/// Degrees true of the area's longest edge (lines along it need the fewest turns).
pub fn longest_edge_angle(area: &[Point]) -> Option<f64> {
    let a = clean_area(area);
    if a.len() < 2 {
        return None;
    }
    let mut best = (-1.0, 0.0);
    for (p, q) in edges(&Frame::at(&a).all_xy(&a)) {
        let d = dist(p, q);
        if d > best.0 {
            best = (d, (q[0] - p[0]).atan2(q[1] - p[1]).to_degrees().rem_euclid(180.0));
        }
    }
    Some((best.1 * 10.0).round() / 10.0)
}

// ---------------------------------------------------------------- lines to follow

/// The line without points on top of each other.
fn clean_line(mut line: Vec<Xy>) -> Vec<Xy> {
    line.dedup_by(|p, last| dist(*p, *last) <= 0.01);
    line
}

/// The line moved sideways by `d` (positive: to its left). A stretch too short to turn inside a
/// bend is left out, and a very sharp bend is flown round with two corners on its outside.
fn offset_line(line: &[Xy], d: f64) -> Vec<Xy> {
    struct Edge {
        a: Xy,
        b: Xy,
        u: Xy,
    }
    let edge = |[a, b]: &[Xy; 2]| {
        let u = unit(sub(*b, *a));
        let side = mul(left(u), d);
        Edge {
            a: add(*a, side),
            b: add(*b, side),
            u,
        }
    };
    // Where one edge ends and the next starts.
    let bend = |[p, q]: &[Edge; 2]| {
        let den = cross(p.u, q.u);
        let parallel = den.abs() < 1e-9;
        if dot(p.u, q.u) < -0.5 && (den * d < 0.0 || parallel) {
            (add(p.b, mul(p.u, d.abs())), sub(q.a, mul(q.u, d.abs())))
        } else {
            let x = if parallel { q.a } else { add(p.a, mul(p.u, cross(sub(q.a, p.a), q.u) / den)) };
            (x, x)
        }
    };
    let mut edges: Vec<Edge> = line.array_windows().map(edge).collect();
    loop {
        let bends: Vec<(Xy, Xy)> = edges.array_windows().map(bend).collect();
        let starts = edges.first().map(|e| e.a).into_iter().chain(bends.iter().map(|b| b.1));
        let stops = bends.iter().map(|b| b.0).chain(edges.last().map(|e| e.b));
        let ends: Vec<(Xy, Xy)> = starts.zip(stops).collect();
        let turned = edges.iter().zip(&ends).position(|(e, (from, to))| dot(sub(*to, *from), e.u) <= 0.0);
        match turned.filter(|_| edges.len() > 1) {
            Some(i) => drop(edges.remove(i)),
            None => return clean_line(ends.into_iter().flat_map(|(from, to)| [from, to]).collect()),
        }
    }
}

/// The point `m` meters along the line and the direction there; before its start or past its end,
/// straight on.
fn along_line(line: &[Xy], m: f64) -> (Xy, Xy) {
    let mut rest = m;
    for (i, [a, b]) in line.array_windows().enumerate() {
        let len = dist(*a, *b);
        let u = unit(sub(*b, *a));
        if rest <= len || i + 2 == line.len() {
            return (add(*a, mul(u, rest)), u);
        }
        rest -= len;
    }
    (line.first().copied().unwrap_or_default(), [0.0; 2])
}

fn length_of(line: &[Xy]) -> f64 {
    line.array_windows().map(|[a, b]| dist(*a, *b)).sum()
}

/// Waypoints in the order flown, and how many passes, legs, rings or runs they are.
type Flown = (Vec<Xy>, usize);

/// The same, and what a plane flies parts of it by instead (`SurveyPath`).
#[derive(Default)]
struct Along {
    pts: Vec<Xy>,
    passes: usize,
    loiters: Vec<Stop>,
    lead: Vec<Xy>,
    lines: Vec<Vec<Xy>>,
}

/// Lines, a zigzag, loops, a racetrack or a figure 8 along a line, `wide` across, from corner
/// `start` (`SurveySettings`). None: too many waypoints.
fn fly_line(line: &[Xy], s: &SurveySettings, wide: f64, start: u8) -> Option<Along> {
    let from_end = start & 2 != 0;
    let way = if from_end { reversed(line) } else { line.to_vec() };
    // Side 0 is the line's own left, whichever end it is flown from.
    let side = if (start & 1 != 0) == from_end { 1.0 } else { -1.0 };
    let length = length_of(line);
    match s.pattern {
        SurveyPattern::Zigzag => {
            let n = (2.0 * length / s.spacing).round().max(1.0);
            if n > MAX_POINTS as f64 {
                return None;
            }
            let turn = |k: usize| {
                let (p, u) = along_line(&way, k as f64 * length / n);
                add(p, mul(left(u), (if k % 2 == 1 { -side } else { side }) * wide / 2.0))
            };
            Some(Along {
                pts: (0..=n as usize).map(turn).collect(),
                passes: n as usize,
                ..Default::default()
            })
        }
        SurveyPattern::Loops => fly_loops(&way, s, wide / 2.0, length),
        SurveyPattern::Racetrack | SurveyPattern::Figure8 => {
            let fly = if s.pattern == SurveyPattern::Figure8 { figure8 } else { racetrack };
            let (pts, loiters) = fly(&way, wide / 2.0, hand_of(s));
            Some(Along {
                pts,
                passes: s.laps.max(0) as usize,
                loiters,
                ..Default::default()
            })
        }
        _ => {
            let n = (wide / s.spacing + 1e-9).floor() + 1.0;
            if n > MAX_POINTS as f64 {
                return None;
            }
            let over = s.overshoot.max(0.0);
            let mut lines = Vec::new();
            for (i, k) in line_order(n as usize, s.skip.min(MAX_SKIP)).into_iter().enumerate() {
                let mut pass = offset_line(&way, side * ((n - 1.0) / 2.0 - k as f64) * s.spacing);
                let (first, last) = (along_line(&pass, 0.0).1, along_line(&pass, f64::INFINITY).1);
                if let Some(p) = pass.first_mut() {
                    *p = sub(*p, mul(first, over));
                }
                if let Some(p) = pass.last_mut() {
                    *p = add(*p, mul(last, over));
                }
                if i % 2 == 1 {
                    pass.reverse();
                }
                lines.push(pass);
            }
            Some(Along {
                pts: lines.concat(),
                passes: n as usize,
                lines,
                ..Default::default()
            })
        }
    }
}

/// Along one edge of the strip (`r`: half its width); every `spacing` a full circle across to the
/// other edge. By waypoints; a plane's are loiters (`loop_items`).
fn fly_loops(way: &[Xy], s: &SurveySettings, r: f64, length: f64) -> Option<Along> {
    let hand = hand_of(s);
    let n = (length / s.spacing + 1e-9).floor() + 1.0;
    let round = points_round(r, r);
    if n * round as f64 > MAX_POINTS as f64 {
        return None;
    }
    let first = (length - (n - 1.0) * s.spacing) / 2.0;
    let at: Vec<f64> = (0..n as usize).map(|k| first + k as f64 * s.spacing).collect();
    let circle = |m: f64| {
        let (p, u) = along_line(way, m);
        let out = mul(left(u), hand * r);
        let on = |k: usize| {
            let (sin, cos) = (-hand * TAU * (k % round) as f64 / round as f64).sin_cos();
            add(p, [out[0] * cos - out[1] * sin, out[0] * sin + out[1] * cos])
        };
        (m, (0..=round).map(on).collect::<Vec<Xy>>(), Some(p))
    };
    let mut steps: Vec<(f64, Vec<Xy>, Option<Xy>)> = at.iter().map(|m| circle(*m)).collect();
    // The line's bends, on the same edge, except one that a loop is too close to.
    let mut m = 0.0;
    for [before, bend, after] in way.array_windows() {
        m += dist(*before, *bend);
        let (ua, ub) = (unit(sub(*bend, *before)), unit(sub(*after, *bend)));
        let mid = add(ua, ub);
        let len = mid[0].hypot(mid[1]);
        if len < 0.2 {
            continue; // turning back on itself: the loops themselves lead round
        }
        let reach = r * cross(ua, ub).abs() / (1.0 + dot(ua, ub));
        if at.iter().any(|x| (x - m).abs() <= reach + 0.01) {
            continue;
        }
        steps.push((m, vec![add(*bend, mul(left(mul(mid, 1.0 / len)), hand * (2.0 * r).min(2.0 * r / len)))], None));
    }
    steps.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out = Along {
        passes: n as usize,
        ..Default::default()
    };
    for (_, pts, center) in steps {
        match (center, out.loiters.last_mut()) {
            (Some(center), _) => out.loiters.extend(pts.first().map(|on| Stop {
                center,
                entry: *on,
                exit: *on,
                turns: 1.0,
                hand,
                via: Vec::new(),
            })),
            (None, Some(l)) => l.via.extend(&pts),
            (None, None) => out.lead.extend(&pts),
        }
        out.pts.extend(pts);
    }
    Some(out)
}

// ---------------------------------------------------------------- drift

/// The waypoints of a search or of lines moved with their drifting center: each to where its place in the pattern is
/// by the time the vehicle gets there, flying straight at `speed`. The center is where it was drawn
/// when the search starts (at the first waypoint). `moved`: how far it has gone after it drifted
/// that many meters. `drift` is slower than `speed`. `far`: the search is flown again and again
/// until the center has drifted that far; it stays there while the last one is finished.
fn drift_with(pattern: &[Xy], speed: f64, drift: f64, moved: impl Fn(f64) -> Xy, far: Option<f64>) -> Flown {
    let (Some(&first), Some(&last)) = (pattern.first(), pattern.last()) else {
        return (Vec::new(), 0);
    };
    let (mut t, mut at, mut pts) = (0.0, first, vec![first]);
    // A pattern that ends on its center goes straight on into the next.
    let closed = dist(first, last) < 1e-6;
    let place = |m: f64| moved(far.map_or(m, |far| m.min(far)));
    for run in 1.. {
        for p in pattern.iter().skip(usize::from(run == 1 || closed)) {
            let then = |dt: f64| add(*p, place(drift * (t + dt)));
            // The center can't outrun the vehicle, so there is one time at which both are there.
            let (mut lo, mut hi) = (0.0, dist(then(0.0), at) / (speed - drift));
            for _ in 0..50 {
                let mid = (lo + hi) / 2.0;
                if speed * mid < dist(then(mid), at) {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
            at = then(hi);
            t += hi;
            pts.push(at);
        }
        if far.is_none_or(|far| drift * t >= far - 1e-6) || pts.len() > MAX_POINTS {
            return (pts, run);
        }
    }
    (pts, 0)
}

// ---------------------------------------------------------------- lines

#[derive(Clone, Copy)]
struct Line {
    /// Its offset across, and its two ends as positions along.
    v: f64,
    u0: f64,
    u1: f64,
}

struct Grid {
    /// Unit vectors: along the lines, and across them.
    along: Xy,
    across: Xy,
    /// In order across.
    lines: Vec<Line>,
}

/// One of the four ways to fly a grid: first line at the low or high side (across), first flown
/// along or against `along`.
struct Corner {
    from_high: bool,
    reverse: bool,
    start: Xy,
}

impl Grid {
    /// Lines across the polygon, `spacing` apart; None when there would be more than MAX_POINTS.
    fn new(poly: &[Xy], angle: f64, spacing: f64, margin: f64, overshoot: f64) -> Option<Self> {
        let along = heading(angle);
        let across = [along[1], -along[0]];
        let vs = poly.iter().map(|p| dot(*p, across));
        let (vmin, vmax) = vs.fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| (lo.min(v), hi.max(v)));
        let (lo, hi) = (vmin + margin, vmax - margin);
        let mut lines = Vec::new();
        if hi < lo {
            return Some(Grid { along, across, lines });
        }
        // Whole spacings, the block centered between the first and last allowed offsets. A width a
        // hair (0.1 % of the spacing) short of a whole number of spacings still gets its last line:
        // the flat frame isn't exact to the millimeter.
        let n = ((hi - lo) / spacing + 1e-3).floor() + 1.0;
        if n > MAX_POINTS as f64 {
            return None;
        }
        let first = lo + (hi - lo - (n - 1.0) * spacing) / 2.0;
        // A line on the very edge (margin 0) is cut a hair inside it, so it still crosses two edges.
        let eps = ((vmax - vmin) / 4.0).min(1e-3);
        for k in 0..n as usize {
            let v = first + k as f64 * spacing;
            let vc = v.max(vmin + eps).min(vmax - eps);
            // Where this line crosses the boundary; flown from the first crossing to the last.
            let (mut u0, mut u1, mut crossings) = (f64::INFINITY, f64::NEG_INFINITY, 0);
            for (a, b) in edges(poly) {
                let (va, vb) = (dot(a, across), dot(b, across));
                if (va <= vc && vc < vb) || (vb <= vc && vc < va) {
                    let u = dot(a, along) + (vc - va) / (vb - va) * (dot(b, along) - dot(a, along));
                    (u0, u1, crossings) = (u0.min(u), u1.max(u), crossings + 1);
                }
            }
            if crossings >= 2 {
                lines.push(Line {
                    v,
                    u0: u0 - overshoot,
                    u1: u1 + overshoot,
                });
            }
        }
        Some(Grid { along, across, lines })
    }

    /// The grid the survey's lines are flown on, or its zigzag turns on. Zigzag turns are half a
    /// spacing apart across, so those on the same side are `spacing` apart and no gap between legs
    /// is wider than between lines.
    fn of(poly: &[Xy], s: &SurveySettings) -> Option<Self> {
        let spacing = if s.pattern == SurveyPattern::Zigzag { s.spacing / 2.0 } else { s.spacing };
        Grid::new(poly, s.angle, spacing, s.margin.max(0.0), s.overshoot.max(0.0))
    }

    fn at(&self, u: f64, v: f64) -> Xy {
        add(mul(self.along, u), mul(self.across, v))
    }

    fn corners(&self) -> Vec<Corner> {
        let (Some(low), Some(high)) = (self.lines.first(), self.lines.last()) else {
            return Vec::new();
        };
        let corner = |(from_high, reverse)| {
            let l: &Line = if from_high { high } else { low };
            Corner {
                from_high,
                reverse,
                start: self.at(if reverse { l.u1 } else { l.u0 }, l.v),
            }
        };
        [(false, false), (false, true), (true, false), (true, true)].map(corner).into()
    }

    /// Flown from corner `start`, or the one nearest `from`: line by line, or as a zigzag of one
    /// turn per line at alternate ends, joined by diagonal legs.
    fn fly(&self, start: SurveyStart, from: Option<Xy>, zigzag: bool, skip: u32) -> Vec<Xy> {
        let corners = self.corners();
        let pick = match (start, from) {
            (SurveyStart::Corner(c), _) => usize::from(c),
            (SurveyStart::Auto, Some(from)) => nearest(&corners, from, |c| c.start).unwrap_or(0),
            (SurveyStart::Auto, None) => 0,
        };
        let Some(c) = corners.get(pick).or(corners.first()) else { return Vec::new() };
        let lines = if c.from_high { reversed(&self.lines) } else { self.lines.clone() };
        let flip = |k: usize| (k % 2 == 1) != c.reverse;
        // An area too narrow for a zigzag's second turn is flown along its one line.
        if zigzag && lines.len() >= 2 {
            return lines.iter().enumerate().map(|(k, l)| self.at(if flip(k) { l.u1 } else { l.u0 }, l.v)).collect();
        }
        let order = line_order(lines.len(), if zigzag { 0 } else { skip });
        let ends = |(k, i): (usize, usize)| {
            let l = lines.get(i)?;
            let (a, b) = (self.at(l.u0, l.v), self.at(l.u1, l.v));
            Some(if flip(k) { [b, a] } else { [a, b] })
        };
        order.into_iter().enumerate().filter_map(ends).flatten().collect()
    }
}

/// The order `n` lines are flown in, skipping `skip` between one and the next: every turn is at
/// least skip + 1 lines wide, or the widest possible from the first line when there are too few.
/// Lines go in blocks of at least 2d + 1 (d = skip + 1), each flown by alternating between its two
/// halves (0, 4, 1, 5, 2, 6, 3); a block starts in the half that keeps the turn into it wide.
pub fn line_order(n: usize, skip: u32) -> Vec<usize> {
    let d = (skip as usize).saturating_add(1).min(n.saturating_sub(1) / 2);
    if d <= 1 {
        return (0..n).collect();
    }
    let blocks = n / (2 * d + 1);
    let mut out = Vec::with_capacity(n);
    let mut low_first = true;
    for b in 0..blocks {
        let base = b * n / blocks;
        let end = (b + 1) * n / blocks;
        let size = end - base;
        // The half flown first has the odd line.
        let half = if low_first { size.div_ceil(2) } else { size / 2 };
        let (first, second) = if low_first { (base, base + half) } else { (base + half, base) };
        for i in 0..size.div_ceil(2) {
            out.push(first + i);
            if out.len() < end {
                out.push(second + i);
            }
        }
        // Ended on the block's last line: the next one starts in its upper half.
        low_first = out.last() != Some(&(end - 1));
    }
    out
}

/// The grid's four start corners as compass points of the area ("NW", "SE"…), in `SurveyStart`
/// order, for naming them in the editor; empty when there are no lines.
pub fn start_corner_names(area: &[Point], s: &SurveySettings) -> Vec<&'static str> {
    const NAMES: [&str; 8] = ["N", "NE", "E", "SE", "S", "SW", "W", "NW"];
    let corners = clean_area(area);
    if corners.len() < 3 || !is_grid(s.pattern) || !spacing_ok(s) {
        return Vec::new();
    }
    let Some(g) = Grid::of(&Frame::at(&corners).all_xy(&corners), s) else {
        return Vec::new();
    };
    // The frame's origin is the area's center.
    let name = |c: &Corner| {
        let eighth = (c.start[0].atan2(c.start[1]).to_degrees().rem_euclid(360.0) / 45.0).round() as usize;
        NAMES.get(eighth % NAMES.len()).copied().unwrap_or_default()
    };
    g.corners().iter().map(name).collect()
}

fn spacing_ok(s: &SurveySettings) -> bool {
    s.spacing >= MIN_SPACING
}

// ---------------------------------------------------------------- rings

/// The polygon moved inward by `d` (counterclockwise input), edges that shrink to nothing dropped;
/// None once nothing is left or it would cross itself (a narrow waist splitting it).
pub fn inset_polygon(poly: &[Xy], d: f64) -> Option<Vec<Xy>> {
    if d <= 0.0 {
        return Some(poly.to_vec());
    }
    // Each edge as a line moved inward (left of a counterclockwise edge): a point and a direction.
    let mut lines: Vec<(Xy, Xy)> = edges(poly)
        .map(|(p, q)| {
            let u = unit(sub(q, p));
            (add(p, mul(left(u), d)), u)
        })
        .collect();
    let corner = |a: (Xy, Xy), b: (Xy, Xy)| {
        let den = cross(a.1, b.1);
        if den.abs() < 1e-9 {
            return b.0; // parallel: carry on along the next edge
        }
        add(a.0, mul(a.1, cross(sub(b.0, a.0), b.1) / den))
    };
    while lines.len() >= 3 {
        let mut before = *lines.last()?;
        let verts: Vec<Xy> = lines.iter().map(|l| corner(std::mem::replace(&mut before, *l), *l)).collect();
        // An edge whose ends crossed over has shrunk past nothing: drop it and join its neighbors.
        let flipped = edges(&verts).zip(&lines).position(|((p, q), l)| dot(sub(q, p), l.1) <= 1e-9);
        let Some(i) = flipped else {
            let good = signed_area2(&verts) > 1e-6 && !self_intersects(&verts) && inside_by(poly, &verts, d);
            return good.then_some(verts);
        };
        lines.remove(i);
    }
    None
}

/// Segments ab and cd meet: cross, touch (an end on the other) or overlap along a line. Parallel
/// segments apart don't. (Meters: anything within a millimeter counts as on the line.)
fn segments_cross(a: Xy, b: Xy, c: Xy, d: Xy) -> bool {
    let side = |p: Xy, q: Xy, r: Xy| {
        let v = cross(sub(q, p), sub(r, p));
        if v.abs() <= 1e-3 * dist(p, q).max(1.0) { 0 } else { v.signum() as i32 }
    };
    let between = |p: f64, q: f64, r: f64| p.min(q) - 1e-3 <= r && r <= p.max(q) + 1e-3;
    let within = |p: Xy, q: Xy, r: Xy| between(p[0], q[0], r[0]) && between(p[1], q[1], r[1]);
    let (o1, o2, o3, o4) = (side(a, b, c), side(a, b, d), side(c, d, a), side(c, d, b));
    (o1 != o2 && o3 != o4) || (o1 == 0 && within(a, b, c)) || (o2 == 0 && within(a, b, d)) || (o3 == 0 && within(c, d, a)) || (o4 == 0 && within(c, d, b))
}

fn self_intersects(poly: &[Xy]) -> bool {
    let n = poly.len();
    // The first and last edges are neighbors through the closing corner.
    edges(poly).enumerate().any(|(i, (a, b))| {
        let mut others = edges(poly).enumerate().skip(i + 2);
        others.any(|(j, (c, d))| !(i == 0 && j == n - 1) && segments_cross(a, b, c, d))
    })
}

fn to_segment(p: Xy, a: Xy, b: Xy) -> f64 {
    let ab = sub(b, a);
    let t = (dot(sub(p, a), ab) / dot(ab, ab).max(1e-12)).clamp(0.0, 1.0);
    dist(p, add(a, mul(ab, t)))
}

/// Every corner of `ring` is inside `poly` and at least `d` from each of its edges (to a
/// millimeter): an inset whose dropped edges left it reaching outside the area fails.
fn inside_by(poly: &[Xy], ring: &[Xy], d: f64) -> bool {
    let crosses = |p: Xy, a: Xy, b: Xy| (a[1] > p[1]) != (b[1] > p[1]) && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0];
    let inside = |p: Xy| edges(poly).filter(|(a, b)| crosses(p, *b, *a)).count() % 2 == 1;
    ring.iter().all(|&p| inside(p) && edges(poly).all(|(a, b)| to_segment(p, a, b) >= d - 1e-3))
}

/// The rings inside the boundary, `spacing` apart, from the outside in or the inside out.
fn fly_rings(poly: &[Xy], s: &SurveySettings, margin: f64, from: Option<Xy>) -> Flown {
    let ccw = counterclockwise(poly);
    let (mut rings, mut count): (Vec<Vec<Xy>>, usize) = (Vec::new(), 0);
    while count <= MAX_POINTS {
        let Some(mut r) = inset_polygon(&ccw, margin + rings.len() as f64 * s.spacing) else {
            break;
        };
        if s.turn == RingTurn::Cw {
            r.reverse();
        }
        count += r.len() + 1;
        rings.push(r);
    }
    if s.rings == RingOrder::Outward {
        rings.reverse();
    }
    let (mut pts, mut prev) = (Vec::with_capacity(count), from);
    for ring in &mut rings {
        // Join each ring where it is nearest the point before, and close it.
        let first = prev.and_then(|p| nearest(ring, p, |q| *q)).unwrap_or(0);
        ring.rotate_left(first);
        pts.extend_from_slice(ring);
        pts.extend(ring.first());
        prev = ring.first().copied();
    }
    (pts, rings.len())
}

/// How deep the polygon (counterclockwise) can be inset before nothing is left. None: so deep that a
/// spiral has far more than MAX_POINTS (going once round has a point for each side left there); each
/// inset takes the square of the corners, so looking on could take a minute.
fn depth_of(ccw: &[Xy], step: f64) -> Option<f64> {
    let (mut lo, mut points) = (0.0, 0);
    while let Some(ring) = inset_polygon(ccw, lo + step) {
        lo += step;
        points += ring.len();
        if points > 2 * MAX_POINTS {
            return None;
        }
    }
    let mut hi = lo + step;
    for _ in 0..12 {
        let mid = (lo + hi) / 2.0;
        if inset_polygon(ccw, mid).is_some() {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    Some(lo)
}

/// One line winding into the polygon from its corner `start`, and how deep it gets. Each edge is
/// flown parallel to its side, a little deeper than the edge before it: going once round adds
/// exactly `spacing`, shared between the corners by how much each turns. So there is no jump from
/// one turn to the next, and every pass is `spacing` inside the one before it. With many corners it
/// is a round spiral.
fn wind_in(poly: &[Xy], spacing: f64, end: f64, start: usize) -> (Vec<Xy>, f64) {
    /// An edge: its place, the corner it starts at and its direction.
    #[derive(Clone, Copy)]
    struct Edge {
        n: usize,
        p: Xy,
        u: Xy,
    }
    #[derive(Clone, Copy)]
    struct Pass {
        edge: Edge,
        depth: f64,
        from: Xy,
    }
    let n = poly.len();
    let sign = if signed_area2(poly) > 0.0 { 1.0 } else { -1.0 };
    let sides = edges(poly).enumerate().map(|(n, (p, q))| Edge { n, p, u: unit(sub(q, p)) });
    let sides: Vec<Edge> = sides.collect();
    let on = |e: Edge, d: f64| add(e.p, mul(left(e.u), sign * d));
    // Where edge `i` at depth `di` meets edge `j` at `dj` (None: they run back along each other).
    let meet = |i: Edge, di: f64, j: Edge, dj: f64| {
        let den = cross(i.u, j.u);
        if den.abs() < 1e-9 {
            return (dot(i.u, j.u) > 0.0).then(|| on(j, dj));
        }
        Some(add(on(i, di), mul(i.u, cross(sub(on(j, dj), on(i, di)), j.u) / den)))
    };
    let mut next: Vec<usize> = (0..n).map(|i| (i + 1) % n).collect();
    let mut prev: Vec<usize> = (0..n).map(|i| (i + n - 1) % n).collect();
    // The edge beside this one, by `next` or `prev`.
    let beside = |by: &[usize], e: Edge| sides.get(*by.get(e.n)?).copied();
    let turn = |i: Edge, j: Edge| (sign * cross(i.u, j.u).atan2(dot(i.u, j.u))).max(0.0);
    let mut left_over = n;
    let mut all: f64 = sides.iter().zip(sides.iter().cycle().skip(1)).map(|(i, j)| turn(*i, *j)).sum();
    let mut flown: Vec<Pass> = Vec::new();
    let Some(&first) = sides.get(start) else { return (Vec::new(), 0.0) };
    let mut at = Pass {
        edge: first,
        depth: 0.0,
        from: first.p,
    };
    while flown.len() <= MAX_POINTS {
        let i = at.edge;
        let Some(j) = beside(&next, i) else { break };
        let depth = at.depth + spacing * turn(i, j) / all;
        let Some(to) = meet(i, at.depth, j, depth) else { break };
        if dot(sub(to, at.from), i.u) <= 1e-6 {
            // This edge has shrunk to nothing this deep: the one before it runs on to the one after.
            left_over -= 1;
            if left_over < 3 {
                break;
            }
            let Some(before) = beside(&prev, i) else { break };
            let (Some(after), Some(back)) = (next.get_mut(before.n), prev.get_mut(j.n)) else {
                break;
            };
            (*after, *back) = (j.n, before.n);
            all = std::iter::successors(Some(j), |k| beside(&next, *k))
                .take(left_over)
                .filter_map(|k| Some(turn(k, beside(&next, k)?)))
                .sum();
            at = flown.pop().unwrap_or_else(|| {
                let from = meet(before, at.depth, j, at.depth).unwrap_or_else(|| on(j, at.depth));
                Pass {
                    edge: j,
                    depth: at.depth,
                    from,
                }
            });
            continue;
        }
        flown.push(at);
        at = Pass { edge: j, depth, from: to };
        if depth > end {
            break;
        }
    }
    (flown.iter().map(|f| f.from).chain([at.from]).collect(), at.depth)
}

/// A spiral over a polygon, ending where the middle is within reach. "Outward" is the same path
/// flown backward. None: too many waypoints.
fn fly_spiral(poly: &[Xy], s: &SurveySettings, margin: f64, from: Option<Xy>) -> Option<Flown> {
    let outward = s.rings == RingOrder::Outward;
    let Some(ccw) = inset_polygon(&counterclockwise(poly), margin) else {
        return Some((Vec::new(), 0));
    };
    let outer = if outward == (s.turn == RingTurn::Cw) { ccw.clone() } else { reversed(&ccw) };
    let depth = depth_of(&ccw, s.spacing)?;
    let end = (depth - s.spacing / 16.0).max(depth / 2.0);
    let wind = |start: usize| wind_in(&outer, s.spacing, end, start);
    let sign = signed_area2(&outer).signum();
    let n = outer.len();
    let round = |from: usize| outer.iter().copied().cycle().skip(from);
    let bends = round(n.saturating_sub(1)).zip(outer.iter().copied()).zip(round(1)).enumerate();
    // Each corner that bends outward, and its place.
    let convex: Vec<(usize, Xy)> = bends
        .filter(|(_, ((before, p), after))| sign * cross(sub(*p, *before), sub(*after, *p)) > 0.0)
        .map(|(i, ((_, p), _))| (i, p))
        .collect();
    let near = from.and_then(|p| nearest(&convex, p, |c| c.1)).unwrap_or(0);
    let Some(&(near, _)) = convex.get(near) else {
        return Some((Vec::new(), 0));
    };
    let mut best = wind(near);
    if let Some(from) = from.filter(|_| outward) {
        // It starts in the middle, wherever the corner it ends at puts that: at most 16 are tried
        // (an area traced from a KML can have hundreds of corners).
        let first = |w: &(Vec<Xy>, f64)| w.0.last().map_or(f64::INFINITY, |p| dist(*p, from));
        for &(k, _) in convex.iter().step_by(convex.len().div_ceil(16).max(1)) {
            let w = wind(k);
            if first(&w) < first(&best) {
                best = w;
            }
        }
    }
    let (mut pts, depth) = best;
    if outward {
        pts.reverse();
    }
    Some((pts, (depth / s.spacing).round().max(1.0) as usize))
}

// ---------------------------------------------------------------- circles

/// Waypoints round a circle of radius `r`: enough that the straight legs stay within a tenth of the
/// spacing of it, up to 24 (every ring is cut the same way then, so the gaps stay even).
fn points_round(r: f64, spacing: f64) -> usize {
    (PI / (1.0 - (0.1 * spacing / r).min(1.0)).acos()).ceil().clamp(8.0, 24.0) as usize
}

/// A round area.
#[derive(Clone, Copy)]
struct Disc {
    center: Xy,
    radius: f64,
}

/// Rings or a spiral over a circular area, from the side nearest `from`. The spiral's radius shrinks
/// evenly with the angle flown, by `spacing` each time round (an Archimedean spiral).
fn fly_round(disc: Disc, s: &SurveySettings, margin: f64, from: Option<Xy>) -> Flown {
    let outward = s.rings == RingOrder::Outward;
    let top = disc.radius - margin;
    let inner = s.spacing / 4.0;
    if top <= 0.0 {
        return (Vec::new(), 0);
    }
    let b0 = from.map_or(0.0, |f| (f[0] - disc.center[0]).atan2(f[1] - disc.center[1]));
    let on = |r: f64, a: f64| add(disc.center, [r * (b0 + a).sin(), r * (b0 + a).cos()]);
    let way = if s.turn == RingTurn::Ccw { -1.0 } else { 1.0 };
    let mut pts = Vec::new();
    if s.pattern == SurveyPattern::Spiral {
        // Outward is flown backward, so it winds in the other way round.
        let dir = if outward { -way } else { way };
        let total = ((top - inner) / s.spacing * TAU).max(0.0);
        let mut a = 0.0;
        while a < total && pts.len() <= MAX_POINTS {
            let r = top - s.spacing * a / TAU;
            pts.push(on(r, dir * a));
            a += TAU / points_round(r, s.spacing) as f64;
        }
        pts.push(on(top.min(inner), dir * total));
        if outward {
            pts.reverse();
        }
        return (pts, (total / TAU).round().max(1.0) as usize);
    }
    let ring = |k: usize| top - k as f64 * s.spacing;
    let mut radii: Vec<f64> = (0..=MAX_POINTS).map(ring).take_while(|r| *r > inner).collect();
    if radii.is_empty() {
        radii.push(top);
    }
    if outward {
        radii.reverse();
    }
    for &r in &radii {
        let n = points_round(r, s.spacing);
        pts.extend((0..=n).map(|k| on(r, way * TAU * (k % n) as f64 / n as f64)));
        if pts.len() > MAX_POINTS {
            break;
        }
    }
    (pts, radii.len())
}

// ---------------------------------------------------------------- searches from the center

/// The centroid of the area (not of its corners: extra corners along one side don't move it).
fn centroid(poly: &[Xy]) -> Xy {
    let sum = edges(poly).fold([0.0; 2], |c, (p, q)| add(c, mul(add(p, q), cross(p, q))));
    mul(sum, 1.0 / (3.0 * signed_area2(poly)))
}

/// An expanding square search from the area's center: legs of 1, 1, 2, 2, 3, 3… spacings, the first
/// along `angle`, each turn 90° (to the right when clockwise, the standard: USCG Auxiliary
/// "Expanding Square Search"). It ends where a leg would leave the area (or come within `margin` of
/// its edge), after the part of that leg that fits. None: the center is outside the area.
fn fly_square(poly: &[Xy], s: &SurveySettings, margin: f64, disc: Option<Disc>) -> Option<Flown> {
    let c = disc.map_or_else(|| centroid(poly), |d| d.center);
    if !inside_by(poly, &[c], 0.0) {
        return None;
    }
    // The leg stays inside, `margin` from the edge (`a` does already).
    let fits = |a: Xy, b: Xy| {
        if let Some(d) = disc {
            return dist(b, c) <= d.radius - margin + 1e-3;
        }
        let ab = sub(b, a);
        inside_by(poly, &[b], margin)
            && edges(poly).all(|(p, q)| {
                // An edge crossing the leg, or a corner that reaches in too close to it.
                let e = sub(q, p);
                let crossed = cross(ab, sub(p, a)) * cross(ab, sub(q, a)) < 0.0 && cross(e, sub(a, p)) * cross(e, sub(b, p)) < 0.0;
                !crossed && to_segment(p, a, b) >= margin - 1e-3
            })
    };
    if disc.map_or_else(|| !inside_by(poly, &[c], margin), |d| d.radius < margin) {
        return Some((Vec::new(), 0));
    }
    let hand = if s.turn == RingTurn::Ccw { -90.0 } else { 90.0 };
    let (mut pts, mut a) = (vec![c], c);
    for k in 0..=MAX_POINTS {
        let u = heading(s.angle + hand * (k % 4) as f64);
        let full = s.spacing * (k / 2 + 1) as f64;
        let to = |m: f64| add(a, mul(u, m));
        if fits(a, to(full)) {
            a = to(full);
            pts.push(a);
            continue;
        }
        let (mut lo, mut hi) = (0.0, full);
        for _ in 0..24 {
            let mid = (lo + hi) / 2.0;
            if fits(a, to(mid)) {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        // A stub shorter than half a spacing shows nothing the leg before it didn't.
        if lo >= s.spacing / 2.0 {
            pts.push(to(lo));
        }
        break;
    }
    let legs = pts.len() - 1;
    Some((pts, legs))
}

/// A sector search from the area's center: out, along the edge to the next spoke, back through the
/// center and out the other side, and so on, ending at the center. With 3 passes over a round area
/// it is the standard pattern: nine legs, every turn 120° and to the right when clockwise, the first
/// along `angle`; a second search is flown turned 30° (OpenCPN's SAR manual,
/// opencpn-manuals.github.io/main/sar; USCG Auxiliary "Sector Search"). Spokes reach the edge of
/// whatever area is drawn, less the margin. None: the center is outside the area (concave).
fn fly_sector(poly: &[Xy], s: &SurveySettings, margin: f64, disc: Option<Disc>) -> Option<Flown> {
    let passes = SECTOR_PASSES.into_iter().min_by_key(|n| n.abs_diff(s.sectors)).unwrap_or(SECTOR_PASSES[0]) as usize;
    let c = disc.map_or_else(|| centroid(poly), |d| d.center);
    if !inside_by(poly, &[c], 0.0) {
        return None;
    }
    let hand = if s.turn == RingTurn::Ccw { -1.0 } else { 1.0 };
    let spoke = |k: usize| {
        let u = heading(s.angle + hand * k as f64 * 180.0 / passes as f64);
        // The farthest crossing: a concave area's spokes go on across a gap, as lines do.
        let crossing = |(a, b): (Xy, Xy)| {
            let e = sub(b, a);
            let den = cross(u, e);
            let on = cross(sub(a, c), u) / den;
            (den.abs() >= 1e-12 && (-1e-9..=1.0 + 1e-9).contains(&on)).then(|| cross(sub(a, c), e) / den)
        };
        let far = disc.map_or_else(|| edges(poly).filter_map(crossing).fold(0.0, f64::max), |d| d.radius);
        (far > margin).then(|| add(c, mul(u, far - margin)))
    };
    let mut pts = vec![c];
    for k in 0..passes {
        // Each pass comes out on the far side: every second pair of spokes is across the center.
        let first = if k % 2 == 1 { passes + k } else { k };
        let (Some(a), Some(b)) = (spoke(first), spoke(first + 1)) else {
            return Some((Vec::new(), 0));
        };
        pts.extend([a, b]);
    }
    pts.push(c);
    Some((pts, passes))
}

// ---------------------------------------------------------------- the path

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SurveyPath {
    /// Waypoints in the order flown.
    pub points: Vec<Point>,
    /// Lines, zigzag or square search legs, rings or passes through the center flown.
    pub passes: usize,
    /// Why there is no path (too few corners, too many waypoints).
    pub problem: Option<String>,
    /// A racetrack's or figure 8's two ends, or the loops, in the order flown.
    pub loiters: Vec<Stop>,
    /// Loops: the bends flown before the first one.
    pub lead: Vec<Point>,
    /// Lines and crosshatch: `points` line by line.
    pub lines: Vec<Vec<Point>>,
}

/// The path survey `v` makes. `from`: the point flown from just before it (the waypoint before it
/// in the mission, or home), for "start nearest". Rings, spirals and searches of a circle follow it
/// rather than its outline. Along a line, a search is flown at its first point, as wide as the
/// strip, and one that drifts again and again until its center is at the line's end.
pub fn path_for(v: &Survey, from: Option<Point>) -> SurveyPath {
    fly(v, from).unwrap_or_else(|problem| SurveyPath {
        problem: Some(problem),
        ..Default::default()
    })
}

fn fly(v: &Survey, from: Option<Point>) -> Result<SurveyPath, String> {
    let too_many = || format!("Over {MAX_POINTS} waypoints: widen the spacing");
    let no_room = "Nothing fits inside the area: lower the edge margin";
    let s = &SurveySettings {
        angle: first_leg(v),
        ..v.settings.clone()
    };
    let corners = v.line.as_ref().map_or_else(|| clean_area(&v.area), |l| l.points.clone());
    if corners.len() < if v.line.is_some() { 2 } else { 3 } {
        return Err(if v.line.is_some() {
            "Draw at least 2 points"
        } else {
            "Draw at least 3 corners"
        }
        .into());
    }
    if s.pattern == SurveyPattern::Contour {
        // Worked out from the terrain (`contour`), off this thread.
        let c = v.contour.as_ref().ok_or("Working out the contours from the terrain")?;
        return Ok(SurveyPath {
            points: c.points.iter().map(|[lat, lon, _]| [*lat, *lon]).collect(),
            passes: c.circuits as usize,
            ..Default::default()
        });
    }
    let track = is_loiter_track(s.pattern);
    if s.pattern != SurveyPattern::Sector && !track && !spacing_ok(s) {
        return Err(format!("Spacing must be at least {MIN_SPACING} m"));
    }
    let f = Frame::at(&corners);
    let along = v.line.as_ref().map(|l| (l, clean_line(f.all_xy(&corners))));
    if along.as_ref().is_some_and(|(_, line)| line.len() < 2) {
        return Err("Draw at least 2 points".into());
    }
    let from = from.map(|p| f.xy(p));
    let margin = s.margin.max(0.0);
    let search = is_search(s.pattern);
    let drifts = can_drift(v) && s.drift_speed > 0.0;
    if drifts && s.speed <= 0.0 {
        return Err("Set the search speed: where the center has drifted to depends on it".into());
    }
    if drifts && s.drift_speed >= s.speed {
        return Err("The drift must be slower than the search speed".into());
    }
    let mut by = Along::default();
    let (mut pts, mut passes) = match &along {
        Some((l, line)) if !search => {
            // A racetrack's loiters are the strip's width across: no margin.
            let wide = if track { l.width } else { l.width - 2.0 * margin };
            if s.pattern == SurveyPattern::Figure8 {
                let ends = line.first().zip(line.last()).map_or(f64::NAN, |(a, b)| dist(*a, *b));
                if ends.is_nan() || ends <= 2.0 * loiter_radius_flown(wide / 2.0) + 0.01 {
                    return Err("For a figure 8 the line's ends must be more than the turn diameter apart".into());
                }
            }
            if wide < 0.0 || (wide == 0.0 && s.pattern != SurveyPattern::Lines) {
                return Err(no_room.into());
            }
            let along = fly_along(line, s, wide, from).ok_or_else(too_many)?;
            if along.pts.is_empty() && s.pattern == SurveyPattern::Racetrack {
                return Err("The line bends too sharply for a racetrack with this turn radius".into());
            }
            by = Along { pts: Vec::new(), ..along };
            (along.pts, along.passes)
        }
        _ => {
            let first = along.as_ref().and_then(|(l, _)| Some((l.points.first()?, l.width)));
            let circle = first.map(|([lat, lon], width)| SurveyCircle {
                lat: *lat,
                lon: *lon,
                radius: width / 2.0,
            });
            let poly = f.all_xy(&circle.as_ref().map_or(corners, circle_area));
            if signed_area2(&poly).abs() < 1e-6 {
                return Err("The area has no size".into());
            }
            let disc = circle.or(v.circle).map(|c| Disc {
                center: f.xy([c.lat, c.lon]),
                radius: c.radius,
            });
            fly_area(&poly, disc, s, margin, from)?.ok_or_else(too_many)?
        }
    };
    if pts.len() > MAX_POINTS {
        return Err(too_many());
    }
    if pts.is_empty() || pts.iter().flatten().any(|c| !c.is_finite()) {
        return Err(no_room.into());
    }
    if drifts {
        let toward = heading(s.drift_dir);
        let runs;
        (pts, runs) = match along.as_ref().and_then(|(_, line)| Some((line, *line.first()?))) {
            Some((line, first)) => drift_with(&pts, s.speed, s.drift_speed, |m| sub(along_line(line, m).0, first), Some(length_of(line))),
            None => drift_with(&pts, s.speed, s.drift_speed, |m| mul(toward, m), None),
        };
        if pts.len() > MAX_POINTS {
            return Err(format!(
                "Over {MAX_POINTS} waypoints to the end of the line: raise the drift speed or the width"
            ));
        }
        passes *= runs;
    }
    let points = f.all_lat_lon(&pts);
    // Over an area each line is its two ends.
    let lines = if v.line.is_none() && matches!(s.pattern, SurveyPattern::Lines | SurveyPattern::Crosshatch) {
        points.chunks(2).map(<[Point]>::to_vec).collect()
    } else {
        by.lines.iter().map(|l| f.all_lat_lon(l)).collect()
    };
    Ok(SurveyPath {
        points,
        passes,
        problem: None,
        loiters: by.loiters.iter().map(|l| l.lat_lon(&f)).collect(),
        lead: f.all_lat_lon(&by.lead),
        lines,
    })
}

/// Along a line, from the end and side set or the ones nearest `from`. None: too many waypoints.
fn fly_along(line: &[Xy], s: &SurveySettings, wide: f64, from: Option<Xy>) -> Option<Along> {
    let starts: &[u8] = match s.start {
        SurveyStart::Corner(c) => &[c],
        SurveyStart::Auto if ends_only(s.pattern) => &[0, 2],
        SurveyStart::Auto => &[0, 1, 2, 3],
    };
    let (&first, others) = starts.split_first()?;
    let mut best = fly_line(line, s, wide, first)?;
    for &k in others {
        let Some(from) = from else { break };
        let way = fly_line(line, s, wide, k)?;
        if let (Some(a), Some(b)) = (way.pts.first(), best.pts.first())
            && dist(*a, from) < dist(*b, from) - 1e-6
        {
            best = way;
        }
    }
    Some(best)
}

/// Over an area. Ok(None): too many waypoints.
fn fly_area(poly: &[Xy], disc: Option<Disc>, s: &SurveySettings, margin: f64, from: Option<Xy>) -> Result<Option<Flown>, String> {
    let outside = || "The area's center is outside it: draw an area that surrounds its center".to_string();
    Ok(Some(match (s.pattern, disc) {
        (SurveyPattern::Concentric | SurveyPattern::Spiral, Some(d)) => fly_round(d, s, margin, from),
        (SurveyPattern::Concentric, None) => fly_rings(poly, s, margin, from),
        (SurveyPattern::Spiral, None) => return Ok(fly_spiral(poly, s, margin, from)),
        (SurveyPattern::Sector, _) => fly_sector(poly, s, margin, disc).ok_or_else(outside)?,
        (SurveyPattern::Square, _) => {
            let square = fly_square(poly, s, margin, disc).ok_or_else(outside)?;
            if square.1 < 2 {
                return Err("The first two legs don't fit inside the area: lower the spacing or the edge margin".into());
            }
            square
        }
        _ => {
            let Some(g) = Grid::of(poly, s) else { return Ok(None) };
            let (zigzag, skip) = (s.pattern == SurveyPattern::Zigzag, s.skip.min(MAX_SKIP));
            let mut pts = g.fly(s.start, from, zigzag, skip);
            let mut passes = if zigzag { pts.len().saturating_sub(1) } else { g.lines.len() };
            if s.pattern == SurveyPattern::Crosshatch {
                let Some(g) = Grid::new(poly, s.angle + 90.0, s.spacing, margin, s.overshoot.max(0.0)) else {
                    return Ok(None);
                };
                pts.extend(g.fly(SurveyStart::Auto, pts.last().copied().or(from), false, skip));
                passes += g.lines.len();
            }
            (pts, passes)
        }
    }))
}

// ---------------------------------------------------------------- mission items

/// The survey as mission items: a waypoint per path point, and with a camera distance
/// DO_SET_CAM_TRIGG_DIST right after the first waypoint and DO_SET_CAM_TRIGG_DIST 0 after the last.
/// ArduPilot runs a DO command once the NAV command before it is done ("CONDITION and DO commands
/// are associated with the preceding NAV command"), so the camera starts as the first pass is flown
/// and stops once the last waypoint is reached; "Providing a distance of zero will stop the camera
/// shutter from being triggered"
/// (ardupilot.org/plane/docs/common-mavlink-mission-command-messages-mav_cmd.html).
/// `waypoint` makes a waypoint with the plan's creation defaults (WP radius).
pub fn survey_items(points: &[Point], s: &SurveySettings, family: u8, waypoint: &dyn Fn(f64, f64) -> MissionItem) -> Vec<MissionItem> {
    let mk = Maker { s, family, waypoint };
    let mut items: Vec<MissionItem> = points.iter().map(|p| mk.at(*p)).collect();
    if !items.is_empty() && follows(s) && s.speed > 0.0 {
        // After the first waypoint: a DO command runs once the waypoint before it is reached. A
        // plane's airspeed, the others' ground speed; its throttle unchanged.
        let kind = if family == PLANE { 0.0 } else { 1.0 };
        items.insert(1, mk.command(CHANGE_SPEED, &[("speedType", kind), ("throttle", -1.0), ("speed", s.speed)]));
    }
    mk.camera(items)
}

/// A contour search's waypoints. Each circuit is level, so they are altitudes above mean sea level,
/// worked out from the terrain: also for vehicles that can't follow it themselves. They are at the
/// altitude the path was worked out for: at a lower one its straight legs could go through the ground.
pub fn contour_items(c: &SurveyContour, s: &SurveySettings, family: u8, waypoint: &dyn Fn(f64, f64) -> MissionItem) -> Vec<MissionItem> {
    let mk = Maker { s, family, waypoint };
    let at = |[lat, lon, base]: &[f64; 3]| MissionItem {
        frame: ABSOLUTE,
        z: base + c.alt,
        ..mk.at([*lat, *lon])
    };
    mk.camera(c.points.iter().map(at).collect())
}

#[cfg(test)]
mod tests {
    use mcs_mission::mission_commands::COPTER;

    use super::*;
    use crate::geo::{bearing_deg, distance_m};
    use crate::plan::get_field;

    // Meigs Field.
    const LAT0: f64 = 41.8586;
    const LON0: f64 = -87.6075;
    /// A point `e` m east and `n` m north of LAT0 / LON0.
    fn pt(e: f64, n: f64) -> Point {
        [LAT0 + n / M_PER_DEG, LON0 + e / (M_PER_DEG * LAT0.to_radians().cos())]
    }
    fn en(p: &Point) -> Xy {
        [(p[1] - LON0) * M_PER_DEG * LAT0.to_radians().cos(), (p[0] - LAT0) * M_PER_DEG]
    }
    /// East, north of each point, one after the other.
    fn pts(p: &[f64]) -> Vec<Point> {
        p.as_chunks().0.iter().map(|[e, n]| pt(*e, *n)).collect()
    }
    /// A 200 m square, corners SW, SE, NE, NW.
    fn square() -> Vec<Point> {
        pts(&[0., 0., 200., 0., 200., 200., 0., 200.])
    }
    fn settings(pattern: SurveyPattern) -> SurveySettings {
        SurveySettings {
            pattern,
            spacing: 50.0,
            ..default_settings(50.0, 3)
        }
    }
    fn with(pattern: SurveyPattern, change: impl FnOnce(&mut SurveySettings)) -> SurveySettings {
        let mut s = settings(pattern);
        change(&mut s);
        s
    }
    fn survey(area: Vec<Point>, settings: SurveySettings) -> Survey {
        Survey {
            id: 1,
            name: String::new(),
            area,
            circle: None,
            line: None,
            contour: None,
            settings,
            hidden: false,
        }
    }
    fn round(radius: f64, settings: SurveySettings) -> Survey {
        let c = SurveyCircle { lat: LAT0, lon: LON0, radius };
        Survey {
            circle: Some(c),
            ..survey(circle_area(&c), settings)
        }
    }
    fn along(points: Vec<Point>, width: f64, settings: SurveySettings) -> Survey {
        let l = SurveyLine { points, width };
        Survey {
            area: line_area(&l),
            line: Some(l),
            contour: None,
            ..survey(vec![], settings)
        }
    }
    /// Lines that drift are the lines drawn, as seen from what drifts; without their switch nothing
    /// changes, whatever drift an older file has.
    #[test]
    fn lines_follow_the_drift_when_they_are_set_to() {
        let still = |s: &mut SurveySettings| (s.speed, s.drift_speed, s.drift_dir, s.angle_follows_drift) = (10.0, 0.5, 90.0, true);
        let (old, plain) = (
            survey(square(), with(SurveyPattern::Lines, still)),
            survey(square(), settings(SurveyPattern::Lines)),
        );
        assert_eq!(path_for(&old, None).points, path_for(&plain, None).points);
        assert!(search_center(&old).is_none());

        let mut v = old.clone();
        v.settings.lines_drift = true;
        let drawn = Survey {
            settings: with(SurveyPattern::Lines, |s| s.angle = 90.0),
            ..v.clone()
        };
        let (moved, drawn) = (xy(&v, None), xy(&drawn, None));
        assert_eq!(moved.len(), drawn.len());
        let mut t = 0.0;
        for (i, (m, d)) in moved.iter().zip(&drawn).enumerate() {
            t += i.checked_sub(1).map_or(0.0, |k| dist(moved[k], *m) / 10.0);
            near(m[0] - d[0], 0.5 * t, 0.05);
            near(m[1], d[1], 0.05);
        }
        let end = drift_end(&v, &path_for(&v, None)).unwrap();
        // Measured round the earth, not in the flat frame.
        near(end.1, t, 0.5);
        let items = survey_items(&path_for(&v, None).points, &v.settings, 2, &|x, y| crate::plan::new_waypoint(x, y, 2));
        assert_eq!(items[1].command, CHANGE_SPEED);
        v.settings.speed = 0.0;
        assert!(problem(&v).contains("search speed"));
    }
    fn xy(v: &Survey, from: Option<Point>) -> Vec<Xy> {
        let p = path_for(v, from);
        assert_eq!(p.problem, None);
        p.points.iter().map(en).collect()
    }
    fn problem(v: &Survey) -> String {
        path_for(v, None).problem.unwrap_or_default()
    }
    #[track_caller]
    fn near(a: f64, b: f64, tol: f64) {
        assert!((a - b).abs() < tol, "{a} is not {b}");
    }
    fn range(v: &[Xy], i: usize) -> (f64, f64) {
        v.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |r, p| (r.0.min(p[i]), r.1.max(p[i])))
    }
    fn to_path(q: Xy, path: &[Xy]) -> f64 {
        path.windows(2).map(|w| to_segment(q, w[0], w[1])).fold(f64::INFINITY, f64::min)
    }
    fn flat(p: &[f64]) -> Vec<Xy> {
        p.as_chunks().0.to_vec()
    }
    fn hypot(p: Xy) -> f64 {
        p[0].hypot(p[1])
    }
    fn ll(p: Point) -> (f64, f64) {
        (p[0], p[1])
    }
    use SurveyPattern::*;

    #[test]
    fn lines_cover_the_area_back_and_forth() {
        let v = survey(square(), settings(Lines));
        assert_eq!(path_for(&v, None).passes, 5);
        let p = xy(&v, None);
        assert_eq!(p.len(), 10);
        for k in 0..5 {
            near(p[2 * k][0], p[2 * k + 1][0], 0.5);
            near((p[2 * k][1] - p[2 * k + 1][1]).abs(), 200.0, 0.5);
            if k > 0 {
                near((p[2 * k][0] - p[2 * k - 2][0]).abs(), 50.0, 0.5);
                near(p[2 * k][1], p[2 * k - 1][1], 0.5);
            }
        }
        for pattern in [Lines, Zigzag] {
            let p = xy(&survey(square(), with(pattern, |s| (s.overshoot, s.margin) = (20.0, 25.0))), None);
            let ((w, e), (s, n)) = (range(&p, 0), range(&p, 1));
            near(s, -20.0, 0.5);
            near(n, 220.0, 0.5);
            assert!(w >= 24.5 && e <= 175.5);
        }
        let east = path_for(&survey(square(), with(Lines, |s| s.angle = 90.0)), None).points;
        near(bearing_deg(ll(east[0]), ll(east[1])) % 180.0, 90.0, 0.5);
    }

    #[test]
    fn lines_start_nearest_or_at_the_corner_named() {
        let from = Some(pt(260.0, -40.0)); // past the SE corner
        let first = xy(&survey(square(), settings(Lines)), from)[0];
        near(dist(first, [200.0, 0.0]), 0.0, 1.0);
        for pattern in [Lines, Zigzag] {
            let names = start_corner_names(&square(), &settings(pattern));
            assert_eq!(names.len(), 4);
            for (c, name) in names.iter().enumerate() {
                let s = with(pattern, |s| s.start = SurveyStart::Corner(c as u8));
                let [e, n] = xy(&survey(square(), s), from)[0];
                assert_eq!(*name, format!("{}{}", if n > 100.0 { "N" } else { "S" }, if e > 100.0 { "E" } else { "W" }));
            }
        }
    }

    #[test]
    fn concave_crosshatch_and_zigzag() {
        // A U open to the north: lines north-south over the gap still go edge to edge.
        let u = pts(&[0., 0., 300., 0., 300., 300., 200., 300., 200., 100., 100., 100., 100., 300., 0., 300.]);
        let p = xy(&survey(u, with(Lines, |s| s.spacing = 100.0)), None);
        assert_eq!(p.len(), 8);
        near((p[3][1] - p[2][1]).abs(), 300.0, 0.5);

        let p = path_for(&survey(square(), settings(Crosshatch)), None);
        assert_eq!((p.passes, p.points.len()), (10, 20));
        near(bearing_deg(ll(p.points[10]), ll(p.points[11])) % 180.0, 90.0, 0.5);
        near(distance_m(ll(p.points[9]), ll(p.points[10])), 0.0, 1.0);

        // 200 m across, a turn every 25 m: 9 turns, 8 legs.
        let p = xy(&survey(square(), settings(Zigzag)), None);
        assert_eq!(p.len(), 9);
        for w in p.windows(2) {
            near((w[1][0] - w[0][0]).abs(), 25.0, 0.5);
            near((w[1][1] - w[0][1]).abs(), 200.0, 0.5);
        }
        let strip = pts(&[0., 0., 20., 0., 20., 200., 0., 200.]);
        assert_eq!(path_for(&survey(strip, settings(Zigzag)), None).points.len(), 2);
    }

    #[test]
    fn rings() {
        let ring = |turn, rings| xy(&survey(square(), with(Concentric, |s| (s.turn, s.rings) = (turn, rings))), None);
        let p = ring(RingTurn::Cw, RingOrder::Inward);
        assert_eq!(p.len(), 10); // insets 0 and 50 m; 100 m leaves nothing
        near(dist(p[0], p[4]), 0.0, 0.01);
        near(dist(p[5], p[9]), 0.0, 0.01);
        near(range(&p[5..], 0).0, 50.0, 0.5);
        near(range(&p[5..], 1).1, 150.0, 0.5);
        assert!(signed_area2(&p[..4]) < 0.0);
        assert!(signed_area2(&ring(RingTurn::Ccw, RingOrder::Inward)[..4]) > 0.0);
        near(range(&ring(RingTurn::Cw, RingOrder::Outward)[..5], 0).0, 50.0, 0.5);

        let v = round(250.0, settings(Concentric));
        assert_eq!(path_for(&v, None).passes, 5);
        let p = xy(&v, None);
        let mut r: Vec<i64> = p.iter().map(|q| hypot(*q).round() as i64).collect();
        r.dedup();
        assert_eq!(r, [250, 200, 150, 100, 50]);
        assert!(p.len() <= 100);
    }

    #[test]
    fn insets() {
        let l = flat(&[0., 0., 200., 0., 200., 40., 40., 40., 40., 200., 0., 200.]);
        let r = inset_polygon(&l, 10.0).unwrap();
        assert_eq!(r.len(), 6);
        near(dist(r[0], [10.0, 10.0]), 0.0, 1e-6);
        assert!(inset_polygon(&l, 25.0).is_none());
        // Inset by 10 m, the notch's floor lies on the bottom edge's inset: the area would split.
        let notch = flat(&[0., 0., 300., 0., 300., 100., 160., 100., 160., 20., 140., 20., 140., 100., 0., 100.]);
        assert!(inset_polygon(&notch, 5.0).is_some() && inset_polygon(&notch, 10.0).is_none());
        // Dropping two short edges left a triangle reaching ~54 m past the area's top.
        let poly = counterclockwise(&flat(&[42., 5., -79., -19., -66., -73., 32., -20., 26., -9.]));
        assert!(inset_polygon(&poly, 5.0).is_some() && inset_polygon(&poly, 40.0).is_none());
    }

    #[test]
    fn skipped_lines_are_flown_later() {
        assert_eq!(line_order(5, 0), [0, 1, 2, 3, 4]);
        assert_eq!(line_order(7, 2), [0, 4, 1, 5, 2, 6, 3]);
        for n in 1..=80 {
            for skip in 0..=8 {
                let o = line_order(n, skip);
                let mut sorted = o.clone();
                sorted.sort_unstable();
                assert!(o[0] == 0 && sorted.into_iter().eq(0..n));
                let want = (skip as usize + 1).min((n - 1) / 2).max(1);
                assert!(o.windows(2).all(|w| w[0].abs_diff(w[1]) >= want), "{n} lines, skip {skip}: {o:?}");
            }
        }
        for pattern in [Lines, Crosshatch] {
            let fly = |skip| xy(&survey(square(), with(pattern, |s| (s.spacing, s.skip) = (25.0, skip))), None);
            let key = |p: Vec<Xy>| {
                let mut k: Vec<_> = p.iter().map(|q| (q[0].round() as i64, q[1].round() as i64)).collect();
                k.sort_unstable();
                k
            };
            let p = fly(2);
            assert!((1..9).all(|k| (p[2 * k][0] - p[2 * k - 1][0]).abs() > 74.0));
            assert_eq!(key(p), key(fly(0)));
        }
    }

    #[test]
    fn round_spirals() {
        for (turn, sign) in [(RingTurn::Cw, -1.0), (RingTurn::Ccw, 1.0)] {
            let s = with(Spiral, |s| (s.turn, s.spacing) = (turn, 30.0));
            let p = xy(&round(200.0, s.clone()), Some(pt(500.0, 0.0)));
            near(dist(p[0], [200.0, 0.0]), 0.0, 0.5); // on the side it comes from
            let mut flown = 0.0;
            for w in p.windows(2) {
                let step = cross(w[0], w[1]).atan2(dot(w[0], w[1]));
                assert!(step * sign > 0.0);
                flown += step.abs();
                near(hypot(w[1]), 200.0 - 30.0 * flown / TAU, 0.6);
            }
            near(hypot(p[p.len() - 1]), 7.5, 0.1);
            assert!(p.len() < 140);
            let p = xy(
                &round(
                    200.0,
                    SurveySettings {
                        rings: RingOrder::Outward,
                        ..s
                    },
                ),
                None,
            );
            let [a, b] = [p[p.len() - 2], p[p.len() - 1]];
            assert!(hypot(p[0]) < 8.0 && cross(a, b) * sign > 0.0);
            near(hypot(b), 200.0, 0.5);
        }
    }

    #[test]
    fn a_square_spiral_is_parallel_to_the_sides() {
        let s = with(Spiral, |s| (s.spacing, s.turn) = (40.0, RingTurn::Ccw));
        let p = xy(&survey(square(), s), Some(pt(-10.0, -10.0)));
        near(hypot(p[0]), 0.0, 0.5);
        for (i, w) in p.windows(2).enumerate() {
            let [dx, dy] = sub(w[1], w[0]);
            assert!(dx.abs().min(dy.abs()) < 0.01);
            let depth = [w[1][1], 200.0 - w[1][0], 200.0 - w[1][1], w[1][0]][i % 4];
            near(depth, (40 * (i / 4) + 10 * (i % 4)) as f64, 0.1);
        }
    }

    #[test]
    fn spirals_cover_the_area() {
        type Inside = fn(f64, f64) -> f64;
        let areas: [(Survey, Inside); 2] = [
            (round(200.0, settings(Spiral)), |e, n| 200.0 - e.hypot(n)),
            (survey(square(), settings(Spiral)), |e, n| e.min(n).min(200.0 - e).min(200.0 - n)),
        ];
        for (mut v, inside) in areas {
            for rings in [RingOrder::Inward, RingOrder::Outward] {
                v.settings = with(Spiral, |s| (s.spacing, s.rings) = (30.0, rings));
                let p = xy(&v, Some(pt(0.0, -400.0)));
                for (e, n) in (-22..=22).flat_map(|e| (-22..=22).map(move |n| (9.0 * e as f64, 9.0 * n as f64))) {
                    let d = inside(e, n);
                    // Half a gap between passes; at the edge up to a whole one, where it leaves it.
                    assert!(d < 0.0 || to_path([e, n], &p) < if d < 30.0 { 31.0 } else { 18.0 }, "{e}, {n}");
                }
            }
        }
    }

    /// Far too tight a spiral over an outline with many corners is refused soon, a smooth or a jagged one.
    #[test]
    fn a_spiral_without_end_is_refused_soon() {
        for jag in [0.0, 3.0] {
            let corner = |k: usize| {
                let (a, r) = (TAU * k as f64 / 500.0, 1000.0 + jag * (k % 2) as f64);
                pt(r * a.sin(), r * a.cos())
            };
            let v = survey((0..500).map(corner).collect(), with(Spiral, |s| s.spacing = MIN_SPACING));
            let started = std::time::Instant::now();
            let path = path_for(&v, None);
            println!("jag {jag}: {:?} {:?}", started.elapsed(), path.problem);
            assert!(path.problem.is_some_and(|p| p.contains("waypoints")));
        }
    }

    #[test]
    fn spirals_stay_inside_irregular_areas() {
        let areas = [
            pts(&[0., 0., 300., 0., 320., 40., 150., 260.]),
            pts(&[0., 0., 300., 0., 300., 15., 290., 200., 0., 180., -10., 90.]),
            pts(&[0., 0., 400., 0., 400., 150., 150., 150., 150., 400., 0., 400.]),
        ];
        for area in areas {
            let poly: Vec<Xy> = area.iter().map(en).collect();
            let closed: Vec<Xy> = poly.iter().chain(&poly[..1]).copied().collect();
            for (turn, start) in [RingTurn::Cw, RingTurn::Ccw].into_iter().flat_map(|t| area.iter().map(move |a| (t, *a))) {
                let p = xy(&survey(area.clone(), with(Spiral, |s| (s.spacing, s.turn) = (12.0, turn))), Some(start));
                assert!(p.len() > 12);
                for w in p.windows(2) {
                    assert!(dist(w[0], w[1]) > 0.01);
                    for k in 0..=10 {
                        let q = add(w[0], mul(sub(w[1], w[0]), k as f64 / 10.0));
                        assert!(inside_by(&poly, &[q], 0.0) || to_path(q, &closed) < 0.1);
                    }
                }
            }
        }
    }

    #[test]
    fn sector_search() {
        let p = path_for(&round(200.0, with(Sector, |s| (s.angle, s.spacing) = (40.0, 0.0))), None);
        assert_eq!((p.passes, p.points.len()), (3, 8)); // the two legs through the center as one each
        let legs: Vec<_> = p
            .points
            .windows(2)
            .map(|w| (distance_m(ll(w[0]), ll(w[1])), bearing_deg(ll(w[0]), ll(w[1]))))
            .collect();
        near(legs[0].1, 40.0, 0.5);
        for (l, d) in legs.iter().zip([200., 200., 400., 200., 400., 200., 200.]) {
            near(l.0, d, 2.0);
        }
        assert!(legs.windows(2).all(|w| ((w[1].1 - w[0].1).rem_euclid(360.0) - 120.0).abs() < 0.5));
        for sectors in SECTOR_PASSES {
            for (turn, sign) in [(RingTurn::Cw, 1.0), (RingTurn::Ccw, -1.0)] {
                let p = xy(&round(200.0, with(Sector, |s| (s.sectors, s.turn, s.margin) = (sectors, turn, 20.0))), None);
                let ends = &p[1..p.len() - 1];
                let n = 2 * sectors as usize;
                let spokes: std::collections::BTreeSet<_> = ends
                    .iter()
                    .map(|q| ((q[0].atan2(q[1]).to_degrees() + 360.0) * n as f64 / 360.0).round() as usize % n)
                    .collect();
                assert!(ends.len() == n && spokes.len() == n && ends[1][0] * sign > 0.0);
                ends.iter().for_each(|q| near(hypot(*q), 180.0, 0.5));
            }
        }
        let u = pts(&[0., 0., 300., 0., 300., 300., 280., 300., 280., 20., 20., 20., 20., 300., 0., 300.]);
        assert!(problem(&survey(u, settings(Sector))).contains("center is outside"));
        assert!(problem(&round(200.0, with(Sector, |s| s.margin = 300.0))).contains("margin"));
    }

    #[test]
    fn square_search() {
        for (turn, by) in [(RingTurn::Cw, 90.0), (RingTurn::Ccw, 270.0)] {
            let p = path_for(&round(250.0, with(Square, |s| (s.turn, s.angle) = (turn, 30.0))), None);
            assert!(p.passes == p.points.len() - 1 && p.passes > 10);
            let legs: Vec<_> = p
                .points
                .windows(2)
                .map(|w| (distance_m(ll(w[0]), ll(w[1])), bearing_deg(ll(w[0]), ll(w[1]))))
                .collect();
            near(legs[0].1, 30.0, 0.5);
            for (i, l) in legs.iter().enumerate() {
                let full = 50.0 * (i / 2 + 1) as f64;
                // The last one is cut short by the edge.
                assert!(l.0 < full + 1.0 && (i == legs.len() - 1 || l.0 > full - 1.0));
                if i > 0 {
                    near((l.1 - legs[i - 1].1).rem_euclid(360.0), by, 0.2);
                }
            }
        }
        assert!(xy(&round(250.0, with(Square, |s| s.margin = 40.0)), None).iter().all(|q| hypot(*q) < 210.1));
        let p = xy(&survey(square(), with(Square, |s| (s.spacing, s.margin) = (15.0, 10.0))), None);
        assert!(p.iter().flatten().all(|v| (v - 100.0).abs() < 90.1));
        // A slot from the top down to 20 m above the center is never crossed.
        let slot = pts(&[0., 0., 400., 0., 400., 300., 230., 300., 230., 170., 220., 170., 220., 300., 0., 300.]);
        let p = xy(&survey(slot, with(Square, |s| s.spacing = 40.0)), None);
        assert!(p.len() > 2);
        for (w, k) in p.windows(2).flat_map(|w| (0..100).map(move |k| (w, k as f64 / 100.0))) {
            let [e, n] = add(w[0], mul(sub(w[1], w[0]), k));
            assert!(!(e > 220.1 && e < 229.9 && n > 170.1));
        }
        for (spacing, margin, text) in [
            (400.0, 0.0, "first two legs"),
            (50.0, 300.0, "margin"),
            (0.1, 0.0, "Spacing must be at least 0.5 m"),
        ] {
            assert!(problem(&round(250.0, with(Square, |s| (s.spacing, s.margin) = (spacing, margin)))).contains(text));
        }
    }

    fn bent() -> Vec<Point> {
        pts(&[0., 0., 600., 0., 900., 400., 900., 900.])
    }

    #[test]
    fn passes_along_a_line() {
        let line: Vec<Xy> = bent().iter().map(en).collect();
        let at = |start| with(Lines, |s| (s.spacing, s.start) = (25.0, start));
        let p = xy(&along(bent(), 100.0, at(SurveyStart::Corner(0))), None);
        assert_eq!(p.len(), 5 * 4);
        for (k, pass) in p.chunks(4).enumerate() {
            for w in pass.windows(2) {
                near(to_path(mul(add(w[0], w[1]), 0.5), &line), (50.0 - 25.0 * k as f64).abs(), 0.5);
            }
        }
        // Left of the line first (north of its first, eastbound leg), then back the other way.
        near(dist(p[0], [0.0, 50.0]), 0.0, 0.5);
        near(p[4][1], 900.0, 0.5);
        // Narrower than the spacing: the line itself.
        let p = xy(&along(bent(), 100.0, with(Lines, |s| s.spacing = 200.0)), None);
        assert!(p.len() == 4 && p.iter().zip(&line).all(|(a, b)| dist(*a, *b) < 0.5));
        // Left and right as seen from the first point, whichever end is first.
        let first = |start, from| xy(&along(bent(), 100.0, with(Lines, |s| (s.spacing, s.start) = (50.0, start))), from)[0];
        near(first(SurveyStart::Auto, Some(pt(1000.0, 1000.0)))[0], 950.0, 0.5);
        near(first(SurveyStart::Corner(1), None)[1], -50.0, 0.5);
        near(first(SurveyStart::Corner(2), None)[0], 850.0, 0.5);
        near(first(SurveyStart::Corner(3), None)[0], 950.0, 0.5);
        let over = SurveySettings {
            overshoot: 30.0,
            ..at(SurveyStart::Corner(0))
        };
        near(xy(&along(bent(), 100.0, over), None)[0][0], -30.0, 0.5);
        // A stretch too short for its bend is left out.
        let kink = pts(&[0., 0., 300., 0., 300., 10., 600., 10.]);
        let line: Vec<Xy> = kink.iter().map(en).collect();
        assert!(xy(&along(kink, 100.0, settings(Lines)), None).iter().all(|q| to_path(*q, &line) < 75.0));
    }

    #[test]
    fn zigzag_and_loops_along_a_line() {
        let straight = || pts(&[0., 0., 600., 0.]);
        let s = with(Zigzag, |s| (s.spacing, s.start) = (100.0, SurveyStart::Corner(0)));
        let p = xy(&along(straight(), 100.0, s), None);
        assert_eq!(p.len(), 13);
        for (i, q) in p.iter().enumerate() {
            near(dist(*q, [50.0 * i as f64, if i % 2 == 1 { -50.0 } else { 50.0 }]), 0.0, 0.5);
        }
        for (turn, side) in [(RingTurn::Cw, 50.0), (RingTurn::Ccw, -50.0)] {
            let s = with(Loops, |s| (s.spacing, s.start, s.turn) = (200.0, SurveyStart::Corner(0), turn));
            let p = xy(&along(straight(), 100.0, s), None);
            assert_eq!(p.len(), 4 * 9);
            for (k, l) in p.chunks(9).enumerate() {
                assert!(l.iter().all(|q| (dist(*q, [200.0 * k as f64, 0.0]) - 50.0).abs() < 0.5));
                near(l[0][1], side, 0.5);
                near(dist(l[0], l[8]), 0.0, 0.5);
                assert!(l[1][0] > l[0][0], "leaves the way it is going");
            }
        }
        let line: Vec<Xy> = bent().iter().map(en).collect();
        let p = xy(&along(bent(), 100.0, with(Loops, |s| s.spacing = 120.0)), None);
        assert!(p.iter().all(|q| to_path(*q, &line) < 75.0));

        assert!(problem(&along(bent()[..1].to_vec(), 100.0, settings(Lines))).contains("2 points"));
        assert!(problem(&along(vec![pt(0., 0.); 2], 100.0, settings(Lines))).contains("2 points"));
        assert!(problem(&along(bent(), 100.0, with(Lines, |s| s.margin = 60.0))).contains("margin"));
        assert!(problem(&along(bent(), 100.0, with(Loops, |s| s.spacing = 0.5))).contains("waypoints"));
    }

    /// Flown at `speed`: where each waypoint is from the center as it has drifted by then.
    fn from_center(p: &[Point], speed: f64, center: impl Fn(f64) -> Xy) -> Vec<Xy> {
        let mut t = 0.0;
        let mut last = p[0];
        let mut at = |q: &Point| {
            t += distance_m(ll(last), ll(*q)) / speed;
            last = *q;
            sub(en(q), center(t))
        };
        p.iter().map(&mut at).collect()
    }

    #[test]
    fn searches_drift() {
        for pattern in [Sector, Square] {
            let still = xy(&round(250.0, settings(pattern)), None);
            let s = with(pattern, |s| {
                (s.speed, s.drift_speed, s.drift_dir, s.angle_follows_drift) = (10.0, 3.0, 90.0, false)
            });
            let p = path_for(&round(250.0, s), None).points;
            assert_eq!(p.len(), still.len());
            assert!(from_center(&p, 10.0, |t| [3.0 * t, 0.0]).iter().zip(&still).all(|(a, b)| dist(*a, *b) < 2.0));
        }
        // Along a line: again and again to its end, the last one finished round it.
        let points = pts(&[0., 0., 300., 0., 300., 4000.]);
        let s = with(Sector, |s| {
            (s.speed, s.drift_speed, s.drift_dir, s.angle_follows_drift) = (10.0, 2.0, 200.0, false)
        });
        let p = path_for(&along(points.clone(), 500.0, s.clone()), None);
        let still = xy(&along(points.clone(), 500.0, SurveySettings { drift_speed: 0.0, ..s.clone() }), None);
        let lap = still.len() - 1;
        let runs = (p.points.len() - 1) / lap;
        assert!(runs > 2 && (p.points.len() - 1).is_multiple_of(lap) && p.passes == 3 * runs);
        let center = |t: f64| {
            if 2.0 * t < 300.0 {
                [2.0 * t, 0.0]
            } else {
                [300.0, (2.0 * t - 300.0).min(4000.0)]
            }
        };
        for (i, q) in from_center(&p.points, 10.0, center).iter().enumerate() {
            near(dist(*q, still[i % lap]), 0.0, 8.0);
        }
        near(dist(en(&p.points[runs * lap]), [300.0, 4000.0]), 0.0, 1.0);
        assert!(problem(&along(points, 500.0, SurveySettings { drift_speed: 0.01, ..s })).contains("end of the line"));

        let at = |pattern, speed, drift_speed| round(250.0, with(pattern, |s| (s.speed, s.drift_speed) = (speed, drift_speed)));
        assert!(problem(&at(Sector, 0.0, 2.0)).contains("search speed"));
        assert!(problem(&at(Sector, 5.0, 5.0)).contains("slower"));
        assert_eq!(path_for(&at(Lines, 0.0, 5.0), None), path_for(&at(Lines, 0.0, 0.0), None));
    }

    /// The first leg goes down the drift, until it is set apart from it.
    #[test]
    fn the_first_leg_follows_the_drift() {
        let s = with(Square, |s| {
            (s.angle, s.speed, s.drift_speed, s.drift_dir, s.angle_follows_drift) = (20.0, 10.0, 1.0, 120.0, true);
        });
        let mut v = round(250.0, s);
        let leg = |v: &Survey| {
            let p = path_for(v, None).points;
            bearing_deg(ll(p[0]), ll(p[1]))
        };
        near(leg(&v), 120.0, 0.5);
        let path = path_for(&v, None);
        let (end, seconds) = drift_end(&v, &path).unwrap();
        let center = search_center(&v).unwrap();
        near(bearing_deg(ll(center), ll(end)), 120.0, 0.1);
        near(distance_m(ll(center), ll(end)), seconds, 1.0); // at 1 m/s
        // Without a drift there is nothing to follow.
        v.settings.drift_speed = 0.0;
        near(leg(&v), 20.0, 0.5);
        assert!(drift_end(&v, &path).is_none());
        v.settings.drift_speed = 1.0;
        // Unticked, it stays where it is.
        follow_drift(&mut v, false);
        v.settings.drift_dir = 300.0;
        assert_eq!(first_leg(&v), 120.0);
        follow_drift(&mut v, true);
        assert_eq!(first_leg(&v), 300.0);
        set_first_leg(&mut v, -30.0);
        assert_eq!((first_leg(&v), v.settings.angle_follows_drift), (330.0, false));
        // Along a line it is the line that says where it drifts.
        let line = along(
            pts(&[0., 0., 300., 0.]),
            100.0,
            with(Sector, |s| (s.drift_speed, s.drift_dir, s.angle_follows_drift) = (1.0, 200.0, true)),
        );
        near(first_leg(&line), 90.0, 0.1);
    }

    #[test]
    fn limits_and_measures() {
        assert!(problem(&survey(square()[..2].to_vec(), settings(Lines))).contains("3 corners"));
        assert!(problem(&survey(square(), with(Lines, |s| s.spacing = 0.1))).contains("Spacing"));
        assert!(problem(&survey(square(), with(Lines, |s| s.margin = 150.0))).contains("margin"));
        let big = pts(&[0., 0., 20000., 0., 20000., 20000., 0., 20000.]);
        for pattern in [Lines, Crosshatch, Zigzag, Concentric, Spiral, Square] {
            assert_eq!(
                problem(&survey(big.clone(), with(pattern, |s| s.spacing = 1.0))),
                "Over 2000 waypoints: widen the spacing"
            );
        }
        near(area_m2(&square()), 40000.0, 5.0);
        near(longest_edge_angle(&pts(&[0., 0., 300., 0., 300., 50., 0., 50.])).unwrap(), 90.0, 0.5);
        // Across the antimeridian: the small area it is, about 111 m wide at 60° N.
        let n = 60.0 + 200.0 / M_PER_DEG;
        let area = vec![[60.0, 179.999], [60.0, -179.999], [n, -179.999], [n, 179.999]];
        let p = path_for(&survey(area, with(Lines, |s| s.spacing = 20.0)), None);
        assert!(p.passes == 6 && p.points.iter().all(|p| p[1].abs() > 179.998 && p[1].abs() <= 180.0));
    }

    #[test]
    fn items() {
        let wp = |lat, lon| MissionItem {
            command: 16,
            param2: 7.0,
            z: 100.0,
            ..MissionItem::home(lat, lon, 0.0)
        };
        let make = |s: SurveySettings, family| survey_items(&square(), &s, family, &wp);
        let plain = make(with(Lines, |s| (s.alt, s.frame) = (60.0, 10)), PLANE);
        assert!(plain.len() == 4 && plain.iter().all(|i| (i.command, i.z, i.frame, i.param2) == (16, 60.0, 10, 7.0)));
        let cam = make(with(Lines, |s| (s.cam_dist, s.speed) = (12.0, 9.0)), PLANE);
        assert_eq!(cam.iter().map(|i| i.command).collect::<Vec<_>>(), [16, 206, 16, 16, 16, 206]);
        assert_eq!([1, 5].map(|i: usize| get_field(&cam[i], "distance", PLANE)), [Some(12.0), Some(0.0)]);
        let speed = |family| {
            let i = &make(with(Sector, |s| s.speed = 9.0), family)[1];
            (i.command, i.param1, i.param2, i.param3)
        };
        assert_eq!((speed(PLANE), speed(COPTER)), ((178, 0.0, 9.0, -1.0), (178, 1.0, 9.0, 0.0)));
    }
}
