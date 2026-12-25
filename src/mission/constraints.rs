//! Waypoint constraints: a waypoint's position or altitude, or a leg's distance, bearing or climb
//! angle, can be locked. Every edit is then solved so the locks still hold while everything else
//! moves as little as possible (the weighted sum of squared movements, in meters, is the smallest).
//! As the app's src/mission/constraints.ts.
//!
//! Each point has three unknowns: meters east, north and up from where it is now. Locked positions
//! and altitudes are unknowns held fixed; leg locks are equations on them, c(x) = 0. The problem
//!   min ½ Σ w·(x − x₀)²   subject to   c(x) = 0
//! is solved by Newton steps on its KKT system. Only the points an edit can reach through locks
//! are solved, so an edit far from any lock is a plain move.

use mcs_mission::missionfile::LockAttr;

use super::geo::{EARTH_M as R, bearing_deg, distance_m};
use crate::plan::{ABSOLUTE, RELATIVE, TERRAIN};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SolvePoint {
    pub lat: f64,
    pub lon: f64,
    /// In the point's own frame.
    pub alt: f64,
    pub frame: u8,
    pub locks: Vec<LockAttr>,
    /// Never moved unless an edit sets it (home: it is where the vehicle is, not planned).
    pub fixed: bool,
    /// Held on a great circle: a runway's extended centerline.
    pub line: Option<Line>,
}

/// The great circle through a point at a bearing (degrees), and the glide paths along it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Line {
    pub lat: f64,
    pub lon: f64,
    pub bearing: f64,
    /// Points less than this far (m) along the line are on the first path, flown along it; the
    /// others on the second, flown back. None: their altitudes are free.
    pub split: f64,
    pub glide: [Option<GlidePath>; 2],
}

/// At `alt` (in the point's frame) `at` meters along the line, climbing by `tan` per meter back
/// from there; level past it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlidePath {
    pub alt: f64,
    pub tan: f64,
    pub at: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LegAttr {
    Dist,
    Bearing,
    Aoc,
}

#[derive(Clone, Debug, PartialEq)]
pub enum SolveEdit {
    /// A marker dragged there: it goes as near as its locks allow (a locked distance keeps it on
    /// its circle; a locked position doesn't move).
    Drag { point: usize, lat: f64, lon: f64 },
    /// Values typed in: set exactly, even over the point's own lock.
    Set {
        point: usize,
        lat: Option<f64>,
        lon: Option<f64>,
        alt: Option<f64>,
    },
    /// A value typed for the leg to `point` from the point before it (meters or degrees).
    Leg { point: usize, attr: LegAttr, value: f64 },
    /// Points (with latitude, longitude) sent somewhere at once, each as near as the locks allow:
    /// those held on a runway's approach when it moves, or when they are put on it.
    Move(Vec<(usize, f64, f64)>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Solved {
    /// Latitude, longitude, altitude of every point.
    pub points: Vec<(f64, f64, f64)>,
    /// Every lock (and the edit) holds. When false, nothing should be applied.
    pub ok: bool,
    /// Worst miss of a constraint, meters (a bearing as meters sideways at the leg's end).
    pub residual: f64,
    pub moved: Vec<usize>,
}

const M_PER_DEG: f64 = R * std::f64::consts::PI / 180.0;
/// Movement weights: what an edit prefers to move costs little, a drag target a lot.
const W_NORMAL: f64 = 1.0;
const W_CHEAP: f64 = 1e-6;
const W_TARGET: f64 = 1e4;
/// A constraint missed by more than this (m) means the locks conflict.
const TOLERANCE_M: f64 = 0.01;
/// Locks held this closely count as solved.
const CONVERGED_M: f64 = TOLERANCE_M / 100.0;
/// Legs shorter than this have no meaningful bearing or climb angle.
const MIN_LEG_M: f64 = 0.1;
/// A locked bearing is held as if its leg were at least this long (m).
const BEARING_ARM_M: f64 = 100.0;
/// Keeps redundant locks solvable. Each step solves J·dx − EPS·(λ − λ_before) = −c, so at the
/// solution the locks hold exactly, however hard a drag pulls.
const EPS: f64 = 1e-12;
const MAX_ITERS: usize = 150;
/// Iterations without the worst miss halving after which a solve gives up (the locks conflict).
const STALL_ITERS: usize = 20;
/// Steps of nothing in a row after which a solve stops trying.
const STILL_ITERS: usize = 5;

/// What makes two points' altitudes comparable (same frame: nothing; Relative with Absolute: home's
/// altitude). None when a climb angle can't be held between them: no home, or a Terrain end (the
/// autopilot follows the ground along that leg).
pub fn alt_offsets(a: u8, b: u8, home_alt: Option<f64>) -> Option<(f64, f64)> {
    let off = |frame| match frame {
        ABSOLUTE => Some(0.0),
        RELATIVE => home_alt,
        _ => None,
    };
    match a == TERRAIN || b == TERRAIN {
        true => None,
        false if a == b => Some((0.0, 0.0)),
        false => off(a).zip(off(b)),
    }
}

fn wrap180(d: f64) -> f64 {
    (d + 180.0).rem_euclid(360.0) - 180.0
}

// ---------------------------------------------------------------- derivatives

type Sym4 = [[f64; 4]; 4];

/// A function of a leg's two positions (φ1, λ1, φ2, λ2 in radians), with its gradient and Hessian
/// (zero when not asked for).
struct Jet4 {
    v: f64,
    g: [f64; 4],
    h: Sym4,
}

/// The symmetric matrix whose upper triangle is `f(i, j)`, i ≤ j.
fn sym(f: impl Fn(usize, usize) -> f64) -> Sym4 {
    std::array::from_fn(|i| std::array::from_fn(|j| f(i.min(j), i.max(j))))
}

/// Great-circle distance (m).
fn distance_jet([p1, l1, p2, l2]: [f64; 4], hess: bool) -> Jet4 {
    let (s, l) = (p2 - p1, l2 - l1);
    let ((s1, c1), (s2, c2)) = (p1.sin_cos(), p2.sin_cos());
    let ((sin_s, cos_s), (sin_l, cos_l)) = (s.sin_cos(), l.sin_cos());
    let hl = (l / 2.0).sin().powi(2);
    let a = (s / 2.0).sin().powi(2) + c1 * c2 * hl;
    let mut jet = Jet4 {
        v: 2.0 * R * a.sqrt().min(1.0).asin(),
        g: [0.0; 4],
        h: [[0.0; 4]; 4],
    };
    // d = 2R·asin(√a): no slope where the points meet (or are opposite).
    let aa = a * (1.0 - a);
    if aa.is_nan() || aa <= 1e-24 {
        return jet;
    }
    let d1 = R / aa.sqrt();
    let ga = [
        -0.5 * sin_s - s1 * c2 * hl,
        -0.5 * c1 * c2 * sin_l,
        0.5 * sin_s - c1 * s2 * hl,
        0.5 * c1 * c2 * sin_l,
    ];
    jet.g = ga.map(|g| d1 * g);
    if hess {
        let d2 = -0.5 * R * (1.0 - 2.0 * a) / (aa * aa.sqrt());
        let (pp, ll) = (0.5 * cos_s - c1 * c2 * hl, 0.5 * c1 * c2 * cos_l);
        let (pl, lp) = (0.5 * s1 * c2 * sin_l, 0.5 * c1 * s2 * sin_l);
        let ha = [
            [pp, pl, -0.5 * cos_s + s1 * s2 * hl, -pl],
            [0.0, ll, lp, -ll],
            [0.0, 0.0, pp, -lp],
            [0.0, 0.0, 0.0, ll],
        ];
        jet.h = sym(|i, j| d2 * ga[i] * ga[j] + d1 * ha[i][j]);
    }
    jet
}

/// The second point as seen from the first, for the angle δ between them and the bearing θ:
/// y = sin δ·sin θ (east), x = sin δ·cos θ (north).
fn east_north([p1, l1, p2, l2]: [f64; 4], hess: bool) -> (Jet4, Jet4) {
    let ((s1, c1), (s2, c2)) = (p1.sin_cos(), p2.sin_cos());
    let (sin_l, cos_l) = (l2 - l1).sin_cos();
    let zero = [[0.0; 4]; 4];
    let mut y = Jet4 {
        v: sin_l * c2,
        g: [0.0, -cos_l * c2, -sin_l * s2, cos_l * c2],
        h: zero,
    };
    let mut x = Jet4 {
        v: c1 * s2 - s1 * c2 * cos_l,
        g: [-s1 * s2 - c1 * c2 * cos_l, -s1 * c2 * sin_l, c1 * c2 + s1 * s2 * cos_l, s1 * c2 * sin_l],
        h: zero,
    };
    if hess {
        let (yl, yp) = (c2 * sin_l, cos_l * s2);
        let hy = [[0.0; 4], [0.0, -yl, yp, yl], [0.0, 0.0, -yl, -yp], [0.0, 0.0, 0.0, -yl]];
        let (pp, pl, ll, lp) = (s1 * c2 * cos_l - c1 * s2, c1 * c2 * sin_l, s1 * c2 * cos_l, s1 * s2 * sin_l);
        let hx = [
            [pp, -pl, c1 * s2 * cos_l - s1 * c2, pl],
            [0.0, ll, lp, -ll],
            [0.0, 0.0, pp, -lp],
            [0.0, 0.0, 0.0, ll],
        ];
        y.h = sym(|i, j| hy[i][j]);
        x.h = sym(|i, j| hx[i][j]);
    }
    (y, x)
}

/// Initial great-circle bearing (radians, −π..π).
fn bearing_jet(at: [f64; 4], hess: bool) -> Jet4 {
    let (y, x) = east_north(at, hess);
    let mut jet = Jet4 {
        v: y.v.atan2(x.v),
        g: [0.0; 4],
        h: [[0.0; 4]; 4],
    };
    let q = x.v * x.v + y.v * y.v;
    if q.is_nan() || q <= 1e-30 {
        return jet;
    }
    let g: [f64; 4] = std::array::from_fn(|i| (x.v * y.g[i] - y.v * x.g[i]) / q);
    jet.g = g;
    if hess {
        // Half of the derivative of q, over q. (The antisymmetric parts of ∂²atan2 cancel.)
        let dq: [f64; 4] = std::array::from_fn(|i| (x.v * x.g[i] + y.v * y.g[i]) / q);
        jet.h = sym(|i, j| (x.v * y.h[i][j] - y.v * x.h[i][j]) / q - g[i] * dq[j] - g[j] * dq[i]);
    }
    jet
}

/// How far (m) the second point is to the right of the great circle leaving the first at `bearing`
/// (radians). Smooth everywhere, even where the points meet (the bearing itself is not).
fn cross_track_jet(at: [f64; 4], bearing: f64, hess: bool) -> Jet4 {
    let (y, x) = east_north(at, hess);
    let (s, c) = bearing.sin_cos();
    let mix = |y: f64, x: f64| R * (y * c - x * s);
    let mut jet = Jet4 {
        v: mix(y.v, x.v),
        g: std::array::from_fn(|i| mix(y.g[i], x.g[i])),
        h: y.h,
    };
    if hess {
        jet.h = sym(|i, j| mix(y.h[i][j], x.h[i][j]));
    }
    jet
}

// ---------------------------------------------------------------- leg constraints

/// Latitude, longitude (degrees), altitude.
type Pos = (f64, f64, f64);

fn angles(a: Pos, b: Pos) -> [f64; 4] {
    [a.0, a.1, b.0, b.1].map(f64::to_radians)
}

fn length(a: Pos, b: Pos) -> f64 {
    distance_m((a.0, a.1), (b.0, b.1))
}

#[derive(Clone, Copy)]
enum Hold {
    Dist(f64),
    /// `deg`: the bearing to hold; `len`: the leg's length before the edit. A lock is solved as
    /// "on the great circle leaving at `deg`", which stays smooth on a short leg. A `typed` one is
    /// solved as the bearing: it starts far from its answer, and that circle also passes behind
    /// the first point, where the bearing is the opposite one.
    Bearing {
        deg: f64,
        len: f64,
        typed: bool,
    },
    /// `off`: what to add to the climb so the altitudes compare.
    Aoc {
        tan: f64,
        off: f64,
    },
    /// On this line: the point's own, as the two below; no leg's.
    Line(Line),
    /// On its glide path; `dir` 1: flown along the line, -1: back.
    Glide {
        line: Line,
        path: GlidePath,
        dir: f64,
    },
}

impl Line {
    /// How far ahead along the line a point is: how far to the right of the line turned 90° left.
    fn ahead(&self) -> f64 {
        self.bearing.to_radians() - std::f64::consts::FRAC_PI_2
    }

    fn along(&self, p: (f64, f64)) -> f64 {
        cross_track_jet(angles((self.lat, self.lon, 0.0), (p.0, p.1, 0.0)), self.ahead(), false).v
    }
}

/// A lock (or typed value) on the leg to point `b` from the one before it, or on `b` alone.
struct Constraint {
    b: usize,
    hold: Hold,
}

/// The miss in meters, and its derivatives in the leg's unknowns: east, north, up of its start,
/// then of its end.
struct Jet6 {
    v: f64,
    g: [f64; 6],
    h: [[f64; 6]; 6],
}

impl Constraint {
    /// What it is between.
    fn ends(&self, at: impl Fn(usize) -> Pos) -> (Pos, Pos) {
        (self.hold.origin().unwrap_or_else(|| at(self.b - 1)), at(self.b))
    }

    /// The first of its six unknowns: a point's own has only that point's.
    fn first(&self) -> usize {
        if self.hold.origin().is_some() { 3 } else { 0 }
    }
}

impl Hold {
    /// None: the leg has no such value to hold.
    fn new(a: &SolvePoint, b: &SolvePoint, attr: LegAttr, value: Option<f64>, home_alt: Option<f64>) -> Option<Hold> {
        let (pa, pb) = ((a.lat, a.lon), (b.lat, b.lon));
        let len = distance_m(pa, pb);
        if attr == LegAttr::Dist {
            return Some(Hold::Dist(value.unwrap_or(len)));
        }
        if len < MIN_LEG_M {
            return None;
        }
        if attr == LegAttr::Bearing {
            return Some(Hold::Bearing {
                deg: value.unwrap_or_else(|| bearing_deg(pa, pb)),
                len,
                typed: value.is_some(),
            });
        }
        let (oa, ob) = alt_offsets(a.frame, b.frame, home_alt)?;
        let off = ob - oa;
        let tan = value.map_or((b.alt - a.alt + off) / len, |deg| deg.to_radians().tan());
        Some(Hold::Aoc { tan, off })
    }

    /// The miss that is checked at the end, in meters. A bearing is checked as the bearing: on the
    /// circle but behind the start is the opposite one.
    fn miss(self, a: Pos, b: Pos) -> f64 {
        match self {
            Hold::Dist(d) => length(a, b) - d,
            Hold::Bearing { deg, len, .. } => wrap180(bearing_deg((a.0, a.1), (b.0, b.1)) - deg).to_radians() * len.max(BEARING_ARM_M),
            Hold::Aoc { tan, off } => b.2 - a.2 + off - length(a, b) * tan,
            Hold::Line(l) => cross_track_jet(angles(a, b), l.bearing.to_radians(), false).v,
            Hold::Glide { line, path, dir } => {
                let before = dir * (path.at - line.along((b.0, b.1)));
                b.2 - path.alt - path.tan * before.max(0.0)
            }
        }
    }

    /// Where its line starts, for a hold on one point: then it has nothing to do with the point
    /// before that.
    fn origin(self) -> Option<Pos> {
        match self {
            Hold::Line(l) | Hold::Glide { line: l, .. } => Some((l.lat, l.lon, 0.0)),
            _ => None,
        }
    }

    /// How far (m) the leg reaches in its direction: a bearing or climb angle needs MIN_LEG_M.
    fn reach(self, a: Pos, b: Pos) -> Option<f64> {
        match self {
            Hold::Dist(_) | Hold::Line(_) | Hold::Glide { .. } => None,
            Hold::Bearing { deg, .. } => {
                let (y, x) = east_north(angles(a, b), false);
                let (s, c) = deg.to_radians().sin_cos();
                Some(R * (x.v * c + y.v * s))
            }
            Hold::Aoc { .. } => Some(length(a, b)),
        }
    }

    /// `cos`: cosines of the latitudes the points' east meters are measured at.
    fn jet(self, a: Pos, b: Pos, cos: (f64, f64), hess: bool) -> Jet6 {
        let at = angles(a, b);
        // k: factor of the angles' derivatives; dz: of the climb's.
        let (v, jet, k, dz) = match self {
            Hold::Dist(d) => {
                let j = distance_jet(at, hess);
                (j.v - d, j, 1.0, 0.0)
            }
            Hold::Bearing { deg, len, typed: true } => {
                let j = bearing_jet(at, hess);
                (wrap180(j.v.to_degrees() - deg).to_radians() * len, j, len, 0.0)
            }
            Hold::Bearing { deg, .. } => {
                let j = cross_track_jet(at, deg.to_radians(), hess);
                (j.v, j, 1.0, 0.0)
            }
            Hold::Aoc { tan, off } => {
                let j = distance_jet(at, hess);
                (b.2 - a.2 + off - j.v * tan, j, -tan, 1.0)
            }
            Hold::Line(l) => {
                let j = cross_track_jet(at, l.bearing.to_radians(), hess);
                (j.v, j, 1.0, 0.0)
            }
            Hold::Glide { line, path, dir } => {
                let j = cross_track_jet(at, line.ahead(), hess);
                let before = dir * (path.at - j.v);
                let k = if before > 0.0 { dir * path.tan } else { 0.0 };
                (b.2 - path.alt - path.tan * before.max(0.0), j, k, 1.0)
            }
        };
        // Which angle each unknown moves, and by how much per meter.
        let moves = [(0, 1, 1.0 / (R * cos.0)), (1, 0, 1.0 / R), (3, 3, 1.0 / (R * cos.1)), (4, 2, 1.0 / R)];
        let mut out = Jet6 {
            v,
            g: [0.0, 0.0, -dz, 0.0, 0.0, dz],
            h: [[0.0; 6]; 6],
        };
        for (i, ai, si) in moves {
            out.g[i] = k * jet.g[ai] * si;
            if hess {
                for (j, aj, sj) in moves {
                    out.h[i][j] = k * jet.h[ai][aj] * si * sj;
                }
            }
        }
        out
    }
}

// ---------------------------------------------------------------- the solver

pub fn solve(points: &[SolvePoint], home_alt: Option<f64>, edit: &SolveEdit) -> Solved {
    // A leg with a locked bearing or climb angle can't be pulled down to nothing (it would have
    // none): one that would be keeps its length, and the edit is solved again, so a drag slides
    // along that limit instead of stopping at it.
    let mut hold = Vec::new();
    for _ in 0..3 {
        let (solved, collapsed) = solve_once(points, home_alt, edit, &hold);
        if collapsed.is_empty() {
            return solved;
        }
        hold.extend(collapsed);
        hold.sort_unstable();
        hold.dedup();
    }
    solve_once(points, home_alt, edit, &hold).0
}

/// A result, and the legs (by the point they go to) it would pull down to nothing.
type Attempt = (Solved, Vec<usize>);

fn solve_once(points: &[SolvePoint], home_alt: Option<f64>, edit: &SolveEdit, hold: &[usize]) -> Attempt {
    // A drag puts the point exactly on the cursor when the locks allow it; otherwise it is pulled
    // as near as they allow (and stops there).
    if matches!(edit, SolveEdit::Drag { .. }) {
        let exact = solve_with(points, home_alt, edit, true, hold);
        if exact.0.ok {
            return exact;
        }
    }
    solve_with(points, home_alt, edit, false, hold)
}

fn solve_with(points: &[SolvePoint], home_alt: Option<f64>, edit: &SolveEdit, exact_drag: bool, hold: &[usize]) -> Attempt {
    let n = points.len();
    let refused = || {
        let points = points.iter().map(|p| (p.lat, p.lon, p.alt)).collect();
        (
            Solved {
                points,
                ok: false,
                residual: f64::INFINITY,
                moved: Vec::new(),
            },
            Vec::new(),
        )
    };
    let (starts, finite) = match edit {
        SolveEdit::Drag { point, lat, lon } => (vec![*point], lat.is_finite() && lon.is_finite()),
        SolveEdit::Set { point, lat, lon, alt } => (vec![*point], [lat, lon, alt].into_iter().flatten().all(|v| v.is_finite())),
        SolveEdit::Leg { point, value, .. } => (vec![*point], value.is_finite()),
        SolveEdit::Move(to) => (
            to.iter().map(|t| t.0).collect(),
            to.iter().all(|(_, lat, lon)| lat.is_finite() && lon.is_finite()),
        ),
    };
    let Some(&point) = starts.first().filter(|_| finite && starts.iter().all(|p| *p < n)) else {
        return refused();
    };
    let has = |p: usize, l| points[p].locks.contains(&l);

    // ---- unknowns: x[3p] east, x[3p + 1] north, x[3p + 2] up (m, from where the point is now)
    let cos: Vec<f64> = points.iter().map(|p| p.lat.to_radians().cos().max(1e-6)).collect();
    let mut x = vec![0.0; 3 * n];
    let mut x0 = vec![0.0; 3 * n];
    let mut w = vec![W_NORMAL; 3 * n];
    let mut fixed = vec![false; 3 * n];
    for (p, q) in points.iter().enumerate() {
        fixed[3 * p] = q.fixed || has(p, LockAttr::Pos);
        fixed[3 * p + 1] = fixed[3 * p];
        fixed[3 * p + 2] = q.fixed || has(p, LockAttr::Alt);
    }
    let at = |x: &[f64], p: usize| -> Pos {
        let q = &points[p];
        (q.lat + x[3 * p + 1] / M_PER_DEG, q.lon + x[3 * p] / (M_PER_DEG * cos[p]), q.alt + x[3 * p + 2])
    };
    let edited = &points[point];
    let east = |lon: f64| wrap180(lon - edited.lon) * M_PER_DEG * cos[point];
    let north = |lat: f64| (lat - edited.lat) * M_PER_DEG;
    let e3 = 3 * point;
    match *edit {
        SolveEdit::Move(ref to) => {
            for &(p, lat, lon) in to {
                let v = 3 * p;
                if !fixed[v] {
                    w[v..v + 2].fill(W_TARGET);
                    x0[v] = wrap180(lon - points[p].lon) * M_PER_DEG * cos[p];
                    x0[v + 1] = (lat - points[p].lat) * M_PER_DEG;
                    // Starting there: sent together, their locks hold already (a leg turned right
                    // round would else be found the wrong way round, from where it is).
                    (x[v], x[v + 1]) = (x0[v], x0[v + 1]);
                }
                w[v + 2] = W_CHEAP;
            }
        }
        SolveEdit::Drag { lat, lon, .. } if !edited.fixed => {
            // On the cursor (or pulled hard toward it), but its own locks stay; its altitude gives
            // way first (a locked climb angle on a leg that got longer).
            for (v, to) in [(e3, east(lon)), (e3 + 1, north(lat))] {
                if fixed[v] {
                    continue;
                }
                if exact_drag {
                    (fixed[v], x[v]) = (true, to);
                } else {
                    (w[v], x0[v]) = (W_TARGET, to);
                }
            }
            w[e3 + 2] = W_CHEAP;
        }
        SolveEdit::Leg { .. } => {}
        // Typed values (and moving home): held exactly where they were put.
        SolveEdit::Drag { lat, lon, .. } => {
            (fixed[e3], x[e3]) = (true, east(lon));
            (fixed[e3 + 1], x[e3 + 1]) = (true, north(lat));
        }
        SolveEdit::Set { lat, lon, alt, .. } => {
            for (v, to) in [(e3, lon.map(east)), (e3 + 1, lat.map(north)), (e3 + 2, alt.map(|z| z - edited.alt))] {
                if let Some(to) = to {
                    (fixed[v], x[v]) = (true, to);
                }
            }
        }
    }

    // ---- constraints: every leg lock, kept at its value now; the typed leg value
    let mut cons: Vec<Constraint> = Vec::new();
    let leg = |b: usize, attr, value| {
        let a = b.checked_sub(1)?;
        Some(Constraint {
            b,
            hold: Hold::new(&points[a], points.get(b)?, attr, value, home_alt)?,
        })
    };
    let mut typed = None;
    if let SolveEdit::Leg { attr, value, .. } = *edit {
        typed = Some(attr);
        let Some(c) = leg(point, attr, Some(value)) else { return refused() };
        cons.push(c);
        // A new bearing turns the leg: its length stays (the nearest point on the new bearing
        // would otherwise be near its start, shrinking the leg).
        if attr == LegAttr::Bearing && !has(point, LockAttr::Dist) {
            cons.extend(leg(point, LegAttr::Dist, None));
        }
        // What the edit should move: the far end of the leg.
        if attr == LegAttr::Aoc {
            w[e3 + 2] = W_CHEAP;
        } else {
            w[e3..e3 + 2].fill(W_CHEAP);
        }
    }
    let is_typed = |p, attr| p == point && typed == Some(attr);
    for p in 1..n {
        for (lock, attr) in [
            (LockAttr::Dist, LegAttr::Dist),
            (LockAttr::Bearing, LegAttr::Bearing),
            (LockAttr::Aoc, LegAttr::Aoc),
        ] {
            if has(p, lock) && !is_typed(p, attr) {
                cons.extend(leg(p, attr, None));
            }
        }
    }
    for (p, l) in points.iter().enumerate().filter(|(_, q)| !q.fixed).filter_map(|(p, q)| Some((p, q.line?))) {
        cons.push(Constraint { b: p, hold: Hold::Line(l) });
        // The path of the end it is nearer to where the edit puts it, for the whole solve: it never
        // jumps over the runway to the other one looking for an altitude.
        let to = match *edit {
            SolveEdit::Drag { point, lat, lon } if p == point && !has(p, LockAttr::Pos) => (lat, lon),
            _ => (at(&x, p).0, at(&x, p).1),
        };
        let near = l.along(to) < l.split;
        if let Some(path) = l.glide[usize::from(!near)] {
            let dir = if near { 1.0 } else { -1.0 };
            cons.push(Constraint {
                b: p,
                hold: Hold::Glide { line: l, path, dir },
            });
        }
    }
    let held = hold.iter().filter(|b| !has(**b, LockAttr::Dist) && !is_typed(**b, LegAttr::Dist));
    cons.extend(held.filter_map(|b| leg(*b, LegAttr::Dist, None)));

    // ---- only what the edit can reach: from its points along constraints, not through a point
    // that can't move at all. A lock between points not both reached has nothing to change here.
    let mut linked = vec![false; n + 1]; // point b to the one before it
    for c in cons.iter().filter(|c| c.first() == 0) {
        linked[c.b] = true;
    }
    let mut reached = vec![false; n];
    let mut queue = starts;
    if typed.is_some() {
        queue.push(point - 1);
    }
    let begun = queue.len();
    let mut next = 0;
    while let Some(&p) = queue.get(next) {
        let passes = next < begun || !fixed[3 * p..3 * p + 3].iter().all(|f| *f);
        next += 1;
        if std::mem::replace(&mut reached[p], true) || !passes {
            continue;
        }
        if linked[p] {
            queue.push(p - 1);
        }
        if linked[p + 1] {
            queue.push(p + 1);
        }
    }
    cons.retain(|c| reached[c.b] && (c.first() > 0 || reached[c.b - 1]));
    cons.sort_by_key(|c| c.b);

    // ---- Newton steps on the KKT system (with the Lagrangian's Hessian):
    //   [H  Jᵀ ] [dx]   [−W r]      H = W + Σ λₖ ∇²cₖ,  r = x − x₀
    //   [J  −ε ] [λ ] = [−c  ]
    // The constraints' curvature (Σ λ ∇²c) matters: without it, pulling a point far beyond a
    // locked distance makes the steps swing ever wider around the circle instead of settling.
    // Rows go along the route, each constraint after its leg's end, which keeps the matrix banded.
    const NONE: usize = usize::MAX;
    let mut row_of = vec![NONE; 3 * n];
    let mut free = Vec::new();
    let mut con_row = Vec::with_capacity(cons.len());
    let mut is_var = Vec::new();
    for p in (0..n).filter(|p| reached[*p]) {
        for v in (3 * p..3 * p + 3).filter(|v| !fixed[*v]) {
            row_of[v] = is_var.len();
            free.push(v);
            is_var.push(true);
        }
        while cons.get(con_row.len()).is_some_and(|c| c.b == p) {
            con_row.push(is_var.len());
            is_var.push(false);
        }
    }
    // Each constraint's free unknowns: (row, place in the leg's six, weight).
    let con_vars: Vec<Vec<(usize, usize, f64)>> = cons
        .iter()
        .map(|c| {
            (c.first()..6)
                .map(|k| (3 * c.b + k - 3, k))
                .filter(|(v, _)| !fixed[*v])
                .map(|(v, k)| (row_of[v], k, w[v]))
                .collect()
        })
        .collect();
    let mut first: Vec<usize> = (0..is_var.len()).collect();
    for (row, vars) in con_row.iter().zip(&con_vars) {
        let Some(&(start, ..)) = vars.first() else { continue };
        for r in vars.iter().map(|v| v.0).chain([*row]) {
            first[r] = first[r].min(start);
        }
    }
    let mut kkt = Banded::new(is_var, first);

    let mut lambda = vec![0.0; cons.len()];
    let mut stiff = vec![false; cons.len()];
    let mut sol = vec![0.0; kkt.d.len()];
    let mut last_damp = 0.0;
    // Exactly on the cursor when the locks can't allow it: the miss stops shrinking. Give up once
    // it hasn't halved in a while (the pull toward the cursor, which always has an answer, goes on).
    let (mut best, mut best_at, mut still) = (f64::INFINITY, 0, 0);
    for iter in 0..MAX_ITERS {
        kkt.clear();
        for &v in &free {
            kkt.add(row_of[v], row_of[v], w[v]);
            kkt.rhs[row_of[v]] = -w[v] * (x[v] - x0[v]);
        }
        let mut worst: f64 = 0.0;
        for (k, c) in cons.iter().enumerate() {
            let (a, b) = c.ends(|p| at(&x, p));
            let jet = c.hold.jet(a, b, (cos[c.b.saturating_sub(1)], cos[c.b]), lambda[k] != 0.0);
            let row = con_row[k];
            kkt.rhs[row] = if jet.v.is_finite() { -jet.v - EPS * lambda[k] } else { 0.0 };
            worst = worse(worst, jet.v);
            kkt.add(row, row, -EPS);
            let mut reach = 0.0; // Σ g²/w: how much the free unknowns can change this constraint
            for &(r, i, w) in &con_vars[k] {
                kkt.add(row, r, jet.g[i]);
                reach += jet.g[i] * jet.g[i] / w;
            }
            // A lock its free unknowns can't change (a distance whose only free unknown is a
            // latitude on an east-west leg): its multiplier is noise, so its curvature is left out.
            stiff[k] = reach < 1e-12;
            if lambda[k] == 0.0 || stiff[k] {
                continue;
            }
            for (n, &(ra, a, _)) in con_vars[k].iter().enumerate() {
                for &(rb, b, _) in &con_vars[k][..=n] {
                    kkt.add(ra, rb, lambda[k] * jet.h[a][b]);
                }
            }
        }
        // Where the curvature makes H indefinite (far from the solution), damp it until it isn't:
        // a shorter step downhill. From a tenth of what the last step needed, not from none each
        // time: the curvature changes little between steps.
        let mut damp = if last_damp >= 1e-2 { last_damp / 10.0 } else { 0.0 };
        while !kkt.solve(damp, &mut sol) {
            damp = if damp > 0.0 { damp * 10.0 } else { 1e-3 };
            if damp > 1e12 {
                return refused();
            }
        }
        last_damp = damp;
        if free.iter().any(|v| !sol[row_of[*v]].is_finite()) {
            return refused();
        }
        // No step changes a locked leg by more than half its length: far from the solution a full
        // step can overshoot onto the wrong side of a circle. Moving a whole chain is not limited
        // (one short leg in it would make a long drag crawl).
        let step_of = |v: usize| if row_of[v] == NONE { 0.0 } else { sol[row_of[v]] };
        let mut scale: f64 = 1.0;
        for c in cons.iter().filter(|c| c.first() == 0) {
            let (a, b) = (3 * c.b - 3, 3 * c.b);
            let rel = (step_of(b) - step_of(a)).hypot(step_of(b + 1) - step_of(a + 1));
            if rel > 0.0 {
                scale = scale.min(0.5 * length(at(&x, c.b - 1), at(&x, c.b)).max(1.0) / rel);
            }
        }
        let mut step: f64 = 0.0;
        for &v in &free {
            step = step.max(sol[row_of[v]].abs());
            x[v] += scale * sol[row_of[v]];
        }
        for (k, l) in lambda.iter_mut().enumerate() {
            *l = if stiff[k] { 0.0 } else { sol[con_row[k]] };
        }
        // Done: the steps are nothing, and the locks hold. Steps of nothing that leave it missing
        // (a hard pull against rigid locks) won't get closer; whether it is close enough is
        // decided below.
        still = if step * scale < 1e-7 { still + 1 } else { 0 };
        if still > 0 && (worst < CONVERGED_M || exact_drag || still >= STILL_ITERS) {
            break;
        }
        if worst < 0.5 * best {
            (best, best_at) = (worst, iter);
        } else if exact_drag && worst > TOLERANCE_M && iter - best_at >= STALL_ITERS {
            break;
        }
    }

    // Sub-millimeter moves are left out: an edit changes only what it has to.
    let mut moved = Vec::new();
    for (p, d) in x.as_chunks_mut::<3>().0.iter_mut().enumerate() {
        if d.iter().all(|d| d.abs() < 1e-3) {
            d.fill(0.0);
        } else {
            moved.push(p);
        }
    }
    let mut residual = 0.0;
    let mut collapsed = Vec::new();
    for c in &cons {
        let (a, b) = c.ends(|p| at(&x, p));
        residual = worse(residual, c.hold.miss(a, b));
        if c.hold.reach(a, b).is_some_and(|m| m < MIN_LEG_M) {
            collapsed.push(c.b);
        }
    }
    let ok = residual <= TOLERANCE_M && collapsed.is_empty();
    (
        Solved {
            points: (0..n).map(|p| at(&x, p)).collect(),
            ok,
            residual,
            moved,
        },
        collapsed,
    )
}

/// The larger miss; one that can't be told is the worst.
fn worse(worst: f64, miss: f64) -> f64 {
    if miss.is_nan() { f64::INFINITY } else { worst.max(miss.abs()) }
}

/// A symmetric system solved by LDLᵀ without pivoting: positive definite on the unknowns' rows and
/// negative on the constraints', which makes that stable in any order. Lower triangle only, in a
/// flat band; each row starts at its `first` column (the factor has nothing before it either).
struct Banded {
    is_var: Vec<bool>,
    first: Vec<usize>,
    band: usize,
    a: Vec<f64>,
    l: Vec<f64>,
    d: Vec<f64>,
    rhs: Vec<f64>,
}

impl Banded {
    fn new(is_var: Vec<bool>, first: Vec<usize>) -> Self {
        let n = is_var.len();
        let band = first.iter().enumerate().map(|(i, f)| i - f).max().unwrap_or(0);
        let size = n * (band + 1);
        Banded {
            is_var,
            first,
            band,
            a: vec![0.0; size],
            l: vec![0.0; size],
            d: vec![0.0; n],
            rhs: vec![0.0; n],
        }
    }

    fn clear(&mut self) {
        self.a.fill(0.0);
        self.rhs.fill(0.0);
    }

    /// Where row `i` has its column `j` (i − band ≤ j ≤ i).
    fn at(&self, i: usize, j: usize) -> usize {
        i * self.band + self.band + j
    }

    fn add(&mut self, i: usize, j: usize, v: f64) {
        if v.is_finite() {
            let at = self.at(i.max(j), i.min(j));
            self.a[at] += v;
        }
    }

    /// Solves into `out` with `damp` added to every unknown's diagonal (the same for all: they are
    /// all meters). False when a pivot has the wrong sign: not positive definite, damp it more.
    fn solve(&mut self, damp: f64, out: &mut [f64]) -> bool {
        let n = self.d.len();
        for i in 0..n {
            let (first, row) = (self.first[i], self.at(i, 0));
            let (above, own) = self.l.split_at_mut(i * (self.band + 1));
            let skipped = above.len();
            for j in first..i {
                let from = first.max(self.first[j]);
                let other = j * self.band + self.band;
                let dot: f64 = own[row + from - skipped..row + j - skipped]
                    .iter()
                    .zip(&above[other + from..other + j])
                    .map(|(a, b)| a * b)
                    .sum();
                own[row + j - skipped] = self.a[row + j] - dot;
            }
            let mut d = self.a[row + i] + if self.is_var[i] { damp } else { 0.0 };
            for j in first..i {
                let v = &mut own[row + j - skipped];
                let l = *v / self.d[j];
                d -= *v * l;
                *v = l;
            }
            if d == 0.0 || d.is_nan() || (d > 0.0) != self.is_var[i] {
                return false;
            }
            self.d[i] = d;
        }
        out.copy_from_slice(&self.rhs);
        for i in 0..n {
            for j in self.first[i]..i {
                out[i] -= self.l[self.at(i, j)] * out[j];
            }
        }
        for (v, d) in out.iter_mut().zip(&self.d) {
            *v /= d;
        }
        for i in (0..n).rev() {
            for j in self.first[i]..i {
                out[j] -= self.l[self.at(i, j)] * out[i];
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::LockAttr::*;
    use super::*;

    const ALL: [LockAttr; 5] = [Pos, Alt, Dist, Bearing, Aoc];

    fn pt(lat: f64, lon: f64, alt: f64, locks: &[LockAttr]) -> SolvePoint {
        SolvePoint {
            lat,
            lon,
            alt,
            frame: RELATIVE,
            locks: locks.to_vec(),
            ..SolvePoint::default()
        }
    }

    /// Points on a line east along 40°N, ~850 m apart, 100 m up.
    fn line(n: usize, locks: &[(usize, &[LockAttr])]) -> Vec<SolvePoint> {
        let of = |i| locks.iter().find(|(p, _)| *p == i).map_or(&[][..], |(_, l)| l);
        (0..n).map(|i| pt(40.0, -87.0 + i as f64 * 0.01, 100.0, of(i))).collect()
    }

    fn drag(pts: &[SolvePoint], point: usize, lat: f64, lon: f64) -> Solved {
        solve(pts, Some(0.0), &SolveEdit::Drag { point, lat, lon })
    }

    fn type_leg(pts: &[SolvePoint], point: usize, attr: LegAttr, value: f64) -> Solved {
        solve(pts, Some(0.0), &SolveEdit::Leg { point, attr, value })
    }

    /// Where the points are after an edit.
    fn applied(pts: &[SolvePoint], r: &Solved) -> Vec<SolvePoint> {
        let to = |(p, &(lat, lon, alt)): (&SolvePoint, &(f64, f64, f64))| SolvePoint { lat, lon, alt, ..p.clone() };
        pts.iter().zip(&r.points).map(to).collect()
    }

    fn dist(a: &SolvePoint, b: &SolvePoint) -> f64 {
        distance_m((a.lat, a.lon), (b.lat, b.lon))
    }

    fn brg(a: &SolvePoint, b: &SolvePoint) -> f64 {
        bearing_deg((a.lat, a.lon), (b.lat, b.lon))
    }

    #[track_caller]
    fn near(a: f64, b: f64, tol: f64) {
        assert!((a - b).abs() < tol, "{a} is not within {tol} of {b}");
    }

    #[track_caller]
    fn at_cursor(p: &SolvePoint, lat: f64, lon: f64) {
        near(distance_m((p.lat, p.lon), (lat, lon)), 0.0, 0.01);
    }

    #[test]
    fn drags_move_only_what_locks_pull_along() {
        let r = drag(&line(4, &[]), 2, 40.005, -86.98);
        assert!(r.ok && r.moved == [2]);
        // A locked distance pulls the waypoint before it along, and stops there.
        let pts = line(4, &[(2, &[Dist])]);
        let r = drag(&pts, 2, 40.004, -86.975);
        let q = applied(&pts, &r);
        assert!(r.ok && r.moved == [1, 2]);
        near(dist(&q[1], &q[2]), dist(&pts[1], &pts[2]), 0.005);
        at_cursor(&q[2], 40.004, -86.975);
        // A distance and bearing make the leg rigid.
        let pts = line(3, &[(2, &[Bearing, Dist])]);
        let r = drag(&pts, 2, 40.002, -86.97);
        let q = applied(&pts, &r);
        assert!(r.ok && r.moved == [1, 2]);
        near(dist(&q[1], &q[2]), dist(&pts[1], &pts[2]), 0.005);
        near(brg(&q[1], &q[2]), brg(&pts[1], &pts[2]), 5e-4);
    }

    #[test]
    fn pinned_points_hold_a_drag_back() {
        // On its circle around the pinned one, as near the cursor as it can be.
        let pts = line(3, &[(1, &[Pos]), (2, &[Dist])]);
        let r = drag(&pts, 2, 40.01, -86.98);
        let q = applied(&pts, &r);
        assert!(r.ok && r.moved == [2]);
        near(dist(&q[1], &q[2]), dist(&pts[1], &pts[2]), 0.005);
        assert!((20.0..70.0).contains(&brg(&q[1], &q[2])));
        // However hard it pulls.
        for far in [0.01, 1.0, 4.0] {
            let r = drag(&pts, 2, 40.2, -86.98 + far);
            assert!(r.ok && r.residual < 1e-6);
        }
        // A locked position stays put, and so do its neighbors.
        let r = drag(&pts, 1, 40.01, -86.995);
        assert!(r.ok && r.moved.is_empty());
        // Between two pinned points at locked distances: it can only stay.
        let mut pts = line(3, &[(0, &[Pos]), (1, &[Dist]), (2, &[Pos, Dist])]);
        pts[1].lat = 40.002;
        let r = drag(&pts, 1, 40.0025, -86.99);
        assert!(r.ok);
        near(dist(&applied(&pts, &r)[1], &pts[1]), 0.0, 0.01);
    }

    #[test]
    fn typed_leg_values() {
        let pts = line(4, &[]);
        let r = type_leg(&pts, 2, LegAttr::Dist, 500.0);
        let q = applied(&pts, &r);
        assert!(r.ok && r.moved == [2]);
        near(dist(&q[1], &q[2]), 500.0, 0.005);
        near(brg(&q[1], &q[2]), brg(&pts[1], &pts[2]), 0.005);
        // A bearing turns the leg around its start, keeping its length.
        let r = type_leg(&pts, 2, LegAttr::Bearing, 180.0);
        let q = applied(&pts, &r);
        assert!(r.ok && r.moved == [2]);
        near(brg(&q[1], &q[2]), 180.0, 5e-4);
        near(dist(&q[1], &q[2]), dist(&pts[1], &pts[2]), 0.005);
        // With its end pinned, the start moves.
        let pinned = line(3, &[(2, &[Pos])]);
        let r = type_leg(&pinned, 2, LegAttr::Bearing, 45.0);
        let q = applied(&pinned, &r);
        assert!(r.ok && r.moved == [1]);
        near(brg(&q[1], &q[2]), 45.0, 5e-4);
        // Refused when the locks can't allow it, or there is no leg.
        assert!(!type_leg(&line(3, &[(1, &[Pos]), (2, &[Pos])]), 2, LegAttr::Dist, 300.0).ok);
        assert!(!type_leg(&pts, 0, LegAttr::Dist, 300.0).ok);
        assert!(!type_leg(&pts, 4, LegAttr::Dist, 300.0).ok);
    }

    #[test]
    fn climb_angles() {
        let pts = line(3, &[]);
        let r = type_leg(&pts, 1, LegAttr::Aoc, 5.0);
        let q = applied(&pts, &r);
        assert!(r.ok);
        near(q[1].alt, 100.0 + dist(&pts[0], &pts[1]) * 5f64.to_radians().tan(), 0.005);
        near(dist(&q[1], &pts[1]), 0.0, 1e-3);
        // Kept when the leg is stretched; with a locked altitude too it can't be.
        for (locks, stretches) in [(&[Aoc][..], true), (&[Alt, Aoc], false)] {
            let mut pts = line(2, &[(0, &[Pos, Alt]), (1, locks)]);
            pts[1].alt = 150.0;
            let r = drag(&pts, 1, 40.0, -86.97);
            let q = applied(&pts, &r);
            let (d0, d) = (dist(&pts[0], &pts[1]), dist(&q[0], &q[1]));
            assert!(r.ok);
            near(q[1].alt - 100.0, d * 50.0 / d0, 0.005);
            assert_eq!(d > 1.1 * d0, stretches);
        }
        // Not with a Terrain end (it follows the ground).
        for frames in [[RELATIVE, TERRAIN], [TERRAIN, RELATIVE], [TERRAIN, TERRAIN]] {
            let mut pts = line(2, &[]);
            (pts[0].frame, pts[1].frame) = (frames[0], frames[1]);
            assert!(!type_leg(&pts, 1, LegAttr::Aoc, 5.0).ok);
        }
        assert_eq!(alt_offsets(ABSOLUTE, RELATIVE, Some(200.0)), Some((0.0, 200.0)));
        assert_eq!(alt_offsets(ABSOLUTE, RELATIVE, None), None);
    }

    #[test]
    fn home_moves_only_by_hand_and_takes_locked_legs_along() {
        let mut pts = line(3, &[(1, &[Dist, Bearing])]);
        pts[0].fixed = true;
        assert!(!drag(&pts, 1, 40.003, -86.99).moved.contains(&0));
        let r = drag(&pts, 0, 40.002, -87.0);
        let q = applied(&pts, &r);
        assert!(r.ok);
        at_cursor(&q[0], 40.002, -87.0);
        near(distance_m((q[1].lat, q[1].lon), (40.002, -86.99)), 0.0, 0.05);
        // Typed over its own lock.
        let pts = line(2, &[(1, &[Pos, Alt])]);
        let r = solve(
            &pts,
            None,
            &SolveEdit::Set {
                point: 1,
                lat: Some(40.01),
                lon: None,
                alt: Some(70.0),
            },
        );
        assert!(r.ok && r.moved == [1]);
        near(r.points[1].0, 40.01, 1e-9);
        near(r.points[1].2, 70.0, 1e-9);
    }

    /// Legs before and after a run of drags: locks held?
    #[track_caller]
    fn check_locks(before: &[SolvePoint], after: &[SolvePoint]) {
        for i in 1..after.len() {
            let (b, a) = (&before[i - 1..=i], &after[i - 1..=i]);
            let has = |l| a[1].locks.contains(&l);
            if has(Dist) {
                near(dist(&a[0], &a[1]), dist(&b[0], &b[1]), 0.05);
            }
            if has(Bearing) && dist(&b[0], &b[1]) > 1.0 {
                near(wrap180(brg(&a[0], &a[1]) - brg(&b[0], &b[1])), 0.0, 0.01);
            }
            if has(Alt) {
                assert_eq!(a[1].alt, b[1].alt);
            }
        }
    }

    #[test]
    fn random_missions_and_locks() {
        let mut seed = 12345.0;
        let mut rnd = || {
            seed = (seed * 1103515245.0 + 12345.0) % 2147483648.0;
            seed / 2147483648.0
        };
        let (mut frames, mut stopped) = (0, 0);
        for _ in 0..40 {
            let n = 6 + (rnd() * 6.0) as usize;
            let mut pts: Vec<_> = (0..n)
                .map(|_| {
                    let mut p = pt(40.0 + rnd() * 0.05, -87.0 + rnd() * 0.05, 50.0 + rnd() * 100.0, &[]);
                    p.locks = ALL.into_iter().filter(|_| rnd() < 0.25).collect();
                    p
                })
                .collect();
            let before = pts.clone();
            let k = (rnd() * n as f64) as usize;
            let (mut lat, mut lon) = (pts[k].lat, pts[k].lon);
            for _ in 0..25 {
                // A rope: each move solves from where the points are now.
                lat += (rnd() - 0.5) * 0.004;
                lon += (rnd() - 0.5) * 0.004;
                let r = drag(&pts, k, lat, lon);
                frames += 1;
                if r.ok {
                    pts = applied(&pts, &r);
                } else {
                    stopped += 1;
                }
            }
            check_locks(&before, &pts);
        }
        assert!(stopped * 20 < frames, "{stopped} of {frames} stopped");
    }

    #[test]
    fn long_missions_with_any_locks() {
        let (mut frames, mut stopped) = (0, 0);
        for trial in 0..16 {
            let mut seed = f64::from(trial + 7);
            let mut rnd = || {
                seed = (seed * 16807.0) % 2147483647.0;
                seed / 2147483647.0
            };
            let n = 20 + (rnd() * 40.0) as usize;
            let scale = if trial % 2 == 1 { 0.01 } else { 0.4 }; // ~1 km or ~40 km legs
            let share = 0.2 + rnd() * 0.7;
            let mut pts: Vec<_> = (0..n)
                .map(|i| {
                    let mut p = pt(
                        41.0 + rnd() * scale * 3.0,
                        -82.0 + i as f64 * scale + rnd() * scale / 2.0,
                        50.0 + rnd() * 200.0,
                        &[],
                    );
                    p.locks = ALL.into_iter().filter(|a| rnd() < if *a == Pos { 0.03 } else { share }).collect();
                    p.fixed = i == 0;
                    p
                })
                .collect();
            let before = pts.clone();
            let k = 1 + (rnd() * (n - 1) as f64) as usize;
            let (dlat, dlon) = ((rnd() - 0.5) * scale * 0.2, (rnd() - 0.5) * scale * 0.2);
            let (mut lat, mut lon) = (pts[k].lat, pts[k].lon);
            for _ in 0..25 {
                lat += dlat;
                lon += dlon;
                let r = drag(&pts, k, lat, lon);
                frames += 1;
                if r.ok {
                    pts = applied(&pts, &r);
                } else {
                    stopped += 1;
                }
            }
            check_locks(&before, &pts);
        }
        assert!(stopped * 20 < frames, "{stopped} of {frames} stopped");
    }

    #[test]
    fn a_leg_pulled_down_to_nothing_slides_along_that_limit() {
        // Bearings locked all along a zigzag from home: the dragged point follows the cursor,
        // though on the way legs reach zero length.
        let mut pts: Vec<_> = (0..31)
            .map(|i| pt(41.0 + f64::from(i).sin() * 0.5, -82.0 + f64::from(i) * 0.4, 100.0, &[Bearing]))
            .collect();
        pts[0].locks.clear();
        pts[0].fixed = true;
        let before = pts.clone();
        for f in 1..=40 {
            let to = (before[15].lat + f64::from(f) * 0.01, before[15].lon + f64::from(f) * 0.012);
            let r = drag(&pts, 15, to.0, to.1);
            assert!(r.ok);
            pts = applied(&pts, &r);
            at_cursor(&pts[15], to.0, to.1);
        }
        for i in 1..pts.len() {
            if dist(&pts[i - 1], &pts[i]) > 1.0 {
                near(wrap180(brg(&pts[i - 1], &pts[i]) - brg(&before[i - 1], &before[i])), 0.0, 0.01);
            }
        }
    }

    #[test]
    fn a_long_locked_chain_is_quick_enough_to_drag() {
        let mut pts = line(300, &[]);
        pts.iter_mut().for_each(|p| p.locks.push(Dist));
        let t = std::time::Instant::now();
        assert!(drag(&pts, 150, 40.01, pts[150].lon).ok);
        assert!(t.elapsed().as_millis() < 1000, "{:?}", t.elapsed()); // loose: any PC, unoptimized
    }

    #[test]
    fn derivatives_match_finite_differences() {
        let fns: [fn([f64; 4]) -> Jet4; 3] = [|v| distance_jet(v, true), |v| bearing_jet(v, true), |v| cross_track_jet(v, 0.7, true)];
        for f in fns {
            for v in [
                [0.7, -1.4, 0.72, -1.38],
                [0.5, 0.1, 0.49, 0.1001],
                [-0.3, 2.0, 0.4, 2.5],
                [0.1, -0.001, 0.1002, 0.001],
            ] {
                let jet = f(v);
                let e = 1e-7;
                for i in 0..4 {
                    let (mut p, mut m) = (v, v);
                    p[i] += e;
                    m[i] -= e;
                    let (p, m) = (f(p), f(m));
                    near((p.v - m.v) / (2.0 * e), jet.g[i], 1e-6 * (jet.g[i].abs() + 1.0));
                    for j in 0..4 {
                        near((p.g[j] - m.g[j]) / (2.0 * e), jet.h[i][j], 1e-5 * (jet.h[i][j].abs() + 1.0));
                    }
                }
            }
        }
    }
}
