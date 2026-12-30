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

use mcs_geo::{M_PER_DEG, wrap180};

use super::geo::EARTH_M as R;
use super::leg_path::LegPath;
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
    /// How the leg to it is flown: its length, bearing and climb are along that.
    pub path: LegPath,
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

// ---------------------------------------------------------------- derivatives

type Sym4 = [[f64; 4]; 4];

/// A function of a leg's two positions (φ1, λ1, φ2, λ2 in radians), with its gradient and Hessian
/// (zero when not asked for).
struct Jet4 {
    v: f64,
    g: [f64; 4],
    h: Sym4,
}

/// Two lists of four, item by item.
fn zip4<A, B, T>(a: [A; 4], b: [B; 4], f: impl Fn(A, B) -> T) -> [T; 4] {
    let ([a0, a1, a2, a3], [b0, b1, b2, b3]) = (a, b);
    [f(a0, b0), f(a1, b1), f(a2, b2), f(a3, b3)]
}

/// The symmetric matrix with this one's upper triangle.
fn sym([[a, b, c, d], [_, e, f, g], [_, _, h, i], [_, _, _, j]]: Sym4) -> Sym4 {
    [[a, b, c, d], [b, e, f, g], [c, f, h, i], [d, g, i, j]]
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
        jet.h = sym(zip4(ga, ha, |gi, row| zip4(ga, row, |gj, h| d2 * gi * gj + d1 * h)));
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
        y.h = sym(hy);
        x.h = sym(hx);
    }
    (y, x)
}

/// The same for ArduPilot's lines, as `leg_path` has them: the second point's place
/// from the first (y east, x north, radians), flat at the latitude half way.
fn flat_east_north(path: LegPath, [p1, l1, p2, l2]: [f64; 4], hess: bool) -> (Jet4, Jet4) {
    let (s, c) = f64::midpoint(p1, p2).sin_cos();
    let l = path.turn(l1.to_degrees(), l2.to_degrees()).to_radians();
    let zero = [[0.0; 4]; 4];
    let mut y = Jet4 {
        v: l * c,
        g: [-l * s / 2.0, -c, -l * s / 2.0, c],
        h: zero,
    };
    let x = Jet4 {
        v: p2 - p1,
        g: [-1.0, 0.0, 1.0, 0.0],
        h: zero,
    };
    if hess {
        let (pp, pl) = (-l * c / 4.0, s / 2.0);
        y.h = sym([[pp, pl, pp, -pl], [0.0, 0.0, pl, 0.0], [0.0, 0.0, pp, -pl], [0.0; 4]]);
    }
    (y, x)
}

/// Where a leg's second point is from its first, the way the leg goes.
fn leg_east_north(path: LegPath, at: [f64; 4], hess: bool) -> (Jet4, Jet4) {
    match path {
        LegPath::GreatCircle => east_north(at, hess),
        LegPath::ArduPlane | LegPath::FromOrigin(_) => flat_east_north(path, at, hess),
    }
}

/// A leg's length (m).
fn length_jet(path: LegPath, at: [f64; 4], hess: bool) -> Jet4 {
    if path == LegPath::GreatCircle {
        return distance_jet(at, hess);
    }
    let (y, x) = flat_east_north(path, at, hess);
    let d = x.v.hypot(y.v);
    let mut jet = Jet4 {
        v: R * d,
        g: [0.0; 4],
        h: [[0.0; 4]; 4],
    };
    // No slope where the points meet.
    if d.is_nan() || d <= 1e-12 {
        return jet;
    }
    let g = zip4(y.g, x.g, |yg, xg| (y.v * yg + x.v * xg) / d);
    jet.g = g.map(|g| R * g);
    if hess {
        let slopes = zip4(y.g, x.g, |yg, xg| (yg, xg));
        let slopes = zip4(g, slopes, |g, (yg, xg)| (g, yg, xg));
        let curves = zip4(y.h, x.h, |yh, xh| zip4(yh, xh, |yh, xh| y.v * yh + x.v * xh));
        jet.h = sym(zip4(slopes, curves, |(gi, yi, xi), row| {
            zip4(slopes, row, |(gj, yj, xj), h| R * (yi * yj + xi * xj + h - gi * gj) / d)
        }));
    }
    jet
}

/// The bearing a leg starts out at (radians, −π..π).
fn bearing_jet(path: LegPath, at: [f64; 4], hess: bool) -> Jet4 {
    let (y, x) = leg_east_north(path, at, hess);
    let mut jet = Jet4 {
        v: y.v.atan2(x.v),
        g: [0.0; 4],
        h: [[0.0; 4]; 4],
    };
    let q = x.v * x.v + y.v * y.v;
    if q.is_nan() || q <= 1e-30 {
        return jet;
    }
    let g = zip4(y.g, x.g, |yg, xg| (x.v * yg - y.v * xg) / q);
    jet.g = g;
    if hess {
        // Half of the derivative of q, over q. (The antisymmetric parts of ∂²atan2 cancel.)
        let slopes = zip4(y.g, x.g, |yg, xg| (x.v * xg + y.v * yg) / q);
        let slopes = zip4(g, slopes, |g, dq| (g, dq));
        let curves = zip4(y.h, x.h, |yh, xh| zip4(yh, xh, |yh, xh| (x.v * yh - y.v * xh) / q));
        jet.h = sym(zip4(slopes, curves, |(gi, dqi), row| zip4(slopes, row, |(gj, dqj), h| h - gi * dqj - gj * dqi)));
    }
    jet
}

/// How far (m) the second point is to the right of the line leaving the first at `bearing`
/// (radians). Smooth everywhere, even where the points meet (the bearing itself is not).
fn cross_track_jet(path: LegPath, at: [f64; 4], bearing: f64, hess: bool) -> Jet4 {
    let (y, x) = leg_east_north(path, at, hess);
    let (s, c) = bearing.sin_cos();
    let mix = |y: f64, x: f64| R * (y * c - x * s);
    let mut jet = Jet4 {
        v: mix(y.v, x.v),
        g: zip4(y.g, x.g, mix),
        h: y.h,
    };
    if hess {
        jet.h = zip4(y.h, x.h, |yh, xh| zip4(yh, xh, mix));
    }
    jet
}

// ---------------------------------------------------------------- leg constraints

/// Latitude, longitude (degrees), altitude.
type Pos = (f64, f64, f64);

fn angles(a: Pos, b: Pos) -> [f64; 4] {
    [a.0, a.1, b.0, b.1].map(f64::to_radians)
}

fn length(path: LegPath, a: Pos, b: Pos) -> f64 {
    path.length((a.0, a.1), (b.0, b.1))
}

#[derive(Clone, Copy)]
enum Hold {
    Dist(f64),
    /// `deg`: the bearing to hold; `len`: the leg's length before the edit. A lock is solved as
    /// "on the line leaving at `deg`", which stays smooth on a short leg. A `typed` one is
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
        cross_track_jet(LegPath::GreatCircle, angles((self.lat, self.lon, 0.0), (p.0, p.1, 0.0)), self.ahead(), false).v
    }
}

/// A lock (or typed value) on the leg to point `b` from the one before it, or on `b` alone.
struct Constraint {
    b: usize,
    hold: Hold,
    /// How its leg is flown.
    path: LegPath,
}

/// The miss in meters, and its derivatives in the leg's unknowns: east, north, up of its start,
/// then of its end.
struct Jet6 {
    v: f64,
    g: [f64; 6],
    h: [[f64; 6]; 6],
}

impl Constraint {
    /// The points of its leg: point `b`, and the one before it (`b` again for the first).
    fn nodes<'n, 'p>(&self, nodes: &'n [Node<'p>]) -> Option<(&'n Node<'p>, &'n Node<'p>)> {
        Some((nodes.get(self.b.saturating_sub(1))?, nodes.get(self.b)?))
    }

    /// What it is between.
    fn ends(&self, nodes: &[Node]) -> Option<(Pos, Pos)> {
        let (a, b) = self.nodes(nodes)?;
        Some((self.hold.origin().unwrap_or_else(|| a.at()), b.at()))
    }

    /// On point `b` alone: it has only that point's unknowns.
    fn own(&self) -> bool {
        self.hold.origin().is_some()
    }
}

impl Hold {
    /// None: the leg has no such value to hold.
    fn new(a: &SolvePoint, b: &SolvePoint, attr: LegAttr, value: Option<f64>, home_alt: Option<f64>) -> Option<Hold> {
        let (pa, pb) = ((a.lat, a.lon), (b.lat, b.lon));
        let len = b.path.length(pa, pb);
        if attr == LegAttr::Dist {
            return Some(Hold::Dist(value.unwrap_or(len)));
        }
        if len < MIN_LEG_M {
            return None;
        }
        if attr == LegAttr::Bearing {
            return Some(Hold::Bearing {
                deg: value.unwrap_or_else(|| b.path.bearing(pa, pb)),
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
    fn miss(self, path: LegPath, a: Pos, b: Pos) -> f64 {
        match self {
            Hold::Dist(d) => length(path, a, b) - d,
            Hold::Bearing { deg, len, .. } => wrap180(path.bearing((a.0, a.1), (b.0, b.1)) - deg).to_radians() * len.max(BEARING_ARM_M),
            Hold::Aoc { tan, off } => b.2 - a.2 + off - length(path, a, b) * tan,
            Hold::Line(l) => cross_track_jet(LegPath::GreatCircle, angles(a, b), l.bearing.to_radians(), false).v,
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
    fn reach(self, path: LegPath, a: Pos, b: Pos) -> Option<f64> {
        match self {
            Hold::Dist(_) | Hold::Line(_) | Hold::Glide { .. } => None,
            Hold::Bearing { deg, .. } => {
                let (y, x) = leg_east_north(path, angles(a, b), false);
                let (s, c) = deg.to_radians().sin_cos();
                Some(R * (x.v * c + y.v * s))
            }
            Hold::Aoc { .. } => Some(length(path, a, b)),
        }
    }

    /// `cos`: cosines of the latitudes the points' east meters are measured at.
    fn jet(self, path: LegPath, a: Pos, b: Pos, cos: (f64, f64), hess: bool) -> Jet6 {
        let at = angles(a, b);
        // k: factor of the angles' derivatives; dz: of the climb's.
        let (v, jet, k, dz) = match self {
            Hold::Dist(d) => {
                let j = length_jet(path, at, hess);
                (j.v - d, j, 1.0, 0.0)
            }
            Hold::Bearing { deg, len, typed: true } => {
                let j = bearing_jet(path, at, hess);
                (wrap180(j.v.to_degrees() - deg).to_radians() * len, j, len, 0.0)
            }
            Hold::Bearing { deg, .. } => {
                let j = cross_track_jet(path, at, deg.to_radians(), hess);
                (j.v, j, 1.0, 0.0)
            }
            Hold::Aoc { tan, off } => {
                let j = length_jet(path, at, hess);
                (b.2 - a.2 + off - j.v * tan, j, -tan, 1.0)
            }
            Hold::Line(l) => {
                let j = cross_track_jet(LegPath::GreatCircle, at, l.bearing.to_radians(), hess);
                (j.v, j, 1.0, 0.0)
            }
            Hold::Glide { line, path, dir } => {
                let j = cross_track_jet(LegPath::GreatCircle, at, line.ahead(), hess);
                let before = dir * (path.at - j.v);
                let k = if before > 0.0 { dir * path.tan } else { 0.0 };
                (b.2 - path.alt - path.tan * before.max(0.0), j, k, 1.0)
            }
        };
        // Which angle each unknown moves, and by how much per meter.
        let (e1, e2, n) = (1.0 / (R * cos.0), 1.0 / (R * cos.1), 1.0 / R);
        let [lat1, lon1, lat2, lon2] = jet.g;
        let mut out = Jet6 {
            v,
            g: [k * lon1 * e1, k * lat1 * n, -dz, k * lon2 * e2, k * lat2 * n, dz],
            h: [[0.0; 6]; 6],
        };
        if hess {
            let row = |[lat1, lon1, lat2, lon2]: [f64; 4], s: f64| [k * lon1 * s * e1, k * lat1 * s * n, 0.0, k * lon2 * s * e2, k * lat2 * s * n, 0.0];
            let [lat1, lon1, lat2, lon2] = jet.h;
            out.h = [row(lon1, e1), row(lat1, n), [0.0; 6], row(lon2, e2), row(lat2, n), [0.0; 6]];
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
    try_solve(points, home_alt, edit, exact_drag, hold).unwrap_or_else(refused)
}

/// One of a point's three unknowns.
#[derive(Clone, Copy)]
struct Unknown {
    /// Meters from where the point is now.
    x: f64,
    /// Where it is pulled to, and how hard.
    x0: f64,
    w: f64,
    fixed: bool,
    /// Its row in the system; None: not solved for.
    row: Option<usize>,
}

/// A point while it is solved.
struct Node<'p> {
    q: &'p SolvePoint,
    /// Cosine of the latitude its east meters are measured at.
    cos: f64,
    /// East, north, up.
    u: [Unknown; 3],
    /// A lock is on the leg to it.
    linked: bool,
    reached: bool,
}

impl<'p> Node<'p> {
    fn new(q: &'p SolvePoint) -> Self {
        let unknown = |fixed| Unknown {
            x: 0.0,
            x0: 0.0,
            w: W_NORMAL,
            fixed,
            row: None,
        };
        let (pos, alt) = (
            unknown(q.fixed || q.locks.contains(&LockAttr::Pos)),
            unknown(q.fixed || q.locks.contains(&LockAttr::Alt)),
        );
        Node {
            q,
            cos: q.lat.to_radians().cos().max(1e-6),
            u: [pos, pos, alt],
            linked: false,
            reached: false,
        }
    }

    fn at(&self) -> Pos {
        let [x, y, z] = self.u.map(|u| u.x);
        (self.q.lat + y / M_PER_DEG, self.q.lon + x / (M_PER_DEG * self.cos), self.q.alt + z)
    }

    /// Meters east of and north of where it is now.
    fn east(&self, lon: f64) -> f64 {
        wrap180(lon - self.q.lon) * M_PER_DEG * self.cos
    }

    fn north(&self, lat: f64) -> f64 {
        (lat - self.q.lat) * M_PER_DEG
    }
}

/// A constraint in the system.
struct Kept {
    c: Constraint,
    row: usize,
    /// Its leg's six unknowns, those that are free: (row, weight).
    vars: [Option<(usize, f64)>; 6],
    cos: (f64, f64),
    lambda: f64,
    stiff: bool,
}

/// None: refused. So is anything that isn't where it should be: no edit is applied on a guess.
fn try_solve(points: &[SolvePoint], home_alt: Option<f64>, edit: &SolveEdit, exact_drag: bool, hold: &[usize]) -> Option<Attempt> {
    let n = points.len();
    let (starts, finite) = match edit {
        SolveEdit::Drag { point, lat, lon } => (vec![*point], lat.is_finite() && lon.is_finite()),
        SolveEdit::Set { point, lat, lon, alt } => (vec![*point], [lat, lon, alt].into_iter().flatten().all(|v| v.is_finite())),
        SolveEdit::Leg { point, value, .. } => (vec![*point], value.is_finite()),
        SolveEdit::Move(to) => (
            to.iter().map(|t| t.0).collect(),
            to.iter().all(|(_, lat, lon)| lat.is_finite() && lon.is_finite()),
        ),
    };
    let &point = starts.first().filter(|_| finite && starts.iter().all(|p| *p < n))?;
    let has = |p: usize, l| points.get(p).is_some_and(|q| q.locks.contains(&l));

    // ---- unknowns: each point's meters east, north and up from where it is now
    let mut nodes: Vec<Node> = points.iter().map(Node::new).collect();
    if let SolveEdit::Move(to) = edit {
        for &(p, lat, lon) in to {
            let node = nodes.get_mut(p)?;
            let to = [node.east(lon), node.north(lat)];
            let [x, y, up] = &mut node.u;
            for (u, to) in [x, y].into_iter().zip(to).filter(|(u, _)| !u.fixed) {
                (u.w, u.x0) = (W_TARGET, to);
                // Starting there: sent together, their locks hold already (a leg turned right
                // round would else be found the wrong way round, from where it is).
                u.x = to;
            }
            up.w = W_CHEAP;
        }
    }
    let edited = nodes.get_mut(point)?;
    match *edit {
        SolveEdit::Move(_) | SolveEdit::Leg { .. } => {}
        SolveEdit::Drag { lat, lon, .. } => {
            let to = [edited.east(lon), edited.north(lat)];
            let home = edited.q.fixed;
            let [x, y, up] = &mut edited.u;
            for (u, to) in [x, y].into_iter().zip(to) {
                if home {
                    // Held exactly where it was put, as typed values are.
                    (u.fixed, u.x) = (true, to);
                } else if u.fixed {
                    continue;
                } else if exact_drag {
                    (u.fixed, u.x) = (true, to);
                } else {
                    (u.w, u.x0) = (W_TARGET, to);
                }
            }
            // On the cursor (or pulled hard toward it), but its own locks stay; its altitude gives
            // way first (a locked climb angle on a leg that got longer).
            if !home {
                up.w = W_CHEAP;
            }
        }
        // Typed values: held exactly where they were put.
        SolveEdit::Set { lat, lon, alt, .. } => {
            let to = [lon.map(|lon| edited.east(lon)), lat.map(|lat| edited.north(lat)), alt.map(|z| z - edited.q.alt)];
            for (u, to) in edited.u.iter_mut().zip(to) {
                if let Some(to) = to {
                    (u.fixed, u.x) = (true, to);
                }
            }
        }
    }

    // ---- constraints: every leg lock, kept at its value now; the typed leg value
    let mut cons: Vec<Constraint> = Vec::new();
    let leg = |b: usize, attr, value| {
        let a = b.checked_sub(1)?;
        let (a, to) = (points.get(a)?, points.get(b)?);
        Some(Constraint {
            b,
            hold: Hold::new(a, to, attr, value, home_alt)?,
            path: to.path,
        })
    };
    let mut typed = None;
    if let SolveEdit::Leg { attr, value, .. } = *edit {
        typed = Some(attr);
        cons.push(leg(point, attr, Some(value))?);
        // A new bearing turns the leg: its length stays (the nearest point on the new bearing
        // would otherwise be near its start, shrinking the leg).
        if attr == LegAttr::Bearing && !has(point, LockAttr::Dist) {
            cons.extend(leg(point, LegAttr::Dist, None));
        }
        // What the edit should move: the far end of the leg.
        let [x, y, up] = &mut nodes.get_mut(point)?.u;
        if attr == LegAttr::Aoc {
            up.w = W_CHEAP;
        } else {
            (x.w, y.w) = (W_CHEAP, W_CHEAP);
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
    let on_line = nodes.iter().enumerate().filter(|(_, node)| !node.q.fixed);
    for (p, node, l) in on_line.filter_map(|(p, node)| Some((p, node, node.q.line?))) {
        cons.push(Constraint {
            b: p,
            hold: Hold::Line(l),
            path: node.q.path,
        });
        // The path of the end it is nearer to where the edit puts it, for the whole solve: it never
        // jumps over the runway to the other one looking for an altitude.
        let to = match *edit {
            SolveEdit::Drag { point, lat, lon } if p == point && !has(p, LockAttr::Pos) => (lat, lon),
            _ => (node.at().0, node.at().1),
        };
        let [out, back] = l.glide;
        let (path, dir) = if l.along(to) < l.split { (out, 1.0) } else { (back, -1.0) };
        if let Some(path) = path {
            cons.push(Constraint {
                b: p,
                hold: Hold::Glide { line: l, path, dir },
                path: node.q.path,
            });
        }
    }
    let held = hold.iter().filter(|b| !has(**b, LockAttr::Dist) && !is_typed(**b, LegAttr::Dist));
    cons.extend(held.filter_map(|b| leg(*b, LegAttr::Dist, None)));

    // ---- only what the edit can reach: from its points along constraints, not through a point
    // that can't move at all. A lock between points not both reached has nothing to change here.
    for c in cons.iter().filter(|c| !c.own()) {
        nodes.get_mut(c.b)?.linked = true;
    }
    let mut queue = starts;
    if typed.is_some() {
        queue.push(point.checked_sub(1)?);
    }
    let begun = queue.len();
    let mut next = 0;
    while let Some(&p) = queue.get(next) {
        let node = nodes.get_mut(p)?;
        let passes = next < begun || !node.u.iter().all(|u| u.fixed);
        next += 1;
        if std::mem::replace(&mut node.reached, true) || !passes {
            continue;
        }
        if node.linked {
            queue.push(p.checked_sub(1)?);
        }
        if nodes.get(p + 1).is_some_and(|after| after.linked) {
            queue.push(p + 1);
        }
    }
    cons.retain(|c| c.nodes(&nodes).is_some_and(|(a, b)| b.reached && (c.own() || a.reached)));
    cons.sort_by_key(|c| c.b);

    // ---- Newton steps on the KKT system (with the Lagrangian's Hessian):
    //   [H  Jᵀ ] [dx]   [−W r]      H = W + Σ λₖ ∇²cₖ,  r = x − x₀
    //   [J  −ε ] [λ ] = [−c  ]
    // The constraints' curvature (Σ λ ∇²c) matters: without it, pulling a point far beyond a
    // locked distance makes the steps swing ever wider around the circle instead of settling.
    // Rows go along the route, each constraint after its leg's end, which keeps the matrix banded.
    let mut con_row = Vec::with_capacity(cons.len());
    let mut is_var = Vec::new();
    for (p, node) in nodes.iter_mut().enumerate().filter(|(_, node)| node.reached) {
        for u in node.u.iter_mut().filter(|u| !u.fixed) {
            u.row = Some(is_var.len());
            is_var.push(true);
        }
        while cons.get(con_row.len()).is_some_and(|c| c.b == p) {
            con_row.push(is_var.len());
            is_var.push(false);
        }
    }
    if con_row.len() != cons.len() {
        return None;
    }
    let keep = |(c, row): (Constraint, usize)| {
        let (a, b) = c.nodes(&nodes)?;
        let free = |u: Unknown| u.row.map(|r| (r, u.w));
        let [e1, n1, u1] = if c.own() { [None; 3] } else { a.u.map(free) };
        let [e2, n2, u2] = b.u.map(free);
        Some(Kept {
            row,
            vars: [e1, n1, u1, e2, n2, u2],
            cos: (a.cos, b.cos),
            lambda: 0.0,
            stiff: false,
            c,
        })
    };
    let mut cons: Vec<Kept> = cons.into_iter().zip(con_row).map(keep).collect::<Option<_>>()?;
    let mut first: Vec<usize> = (0..is_var.len()).collect();
    for k in &cons {
        let rows = k.vars.iter().flatten().map(|v| v.0);
        let Some(start) = rows.clone().next() else { continue };
        for r in rows.chain([k.row]) {
            let first = first.get_mut(r)?;
            *first = (*first).min(start);
        }
    }
    let mut kkt = Banded::new(is_var, first);

    let mut sol = Vec::with_capacity(kkt.d.len());
    let mut last_damp = 0.0;
    // Exactly on the cursor when the locks can't allow it: the miss stops shrinking. Give up once
    // it hasn't halved in a while (the pull toward the cursor, which always has an answer, goes on).
    let (mut best, mut best_at, mut still) = (f64::INFINITY, 0, 0);
    for iter in 0..MAX_ITERS {
        kkt.clear();
        for u in nodes.iter().flat_map(|node| &node.u) {
            let Some(r) = u.row else { continue };
            kkt.add(r, r, u.w)?;
            *kkt.rhs.get_mut(r)? = -u.w * (u.x - u.x0);
        }
        let mut worst: f64 = 0.0;
        for k in &mut cons {
            let (a, b) = k.c.ends(&nodes)?;
            let jet = k.c.hold.jet(k.c.path, a, b, k.cos, k.lambda != 0.0);
            *kkt.rhs.get_mut(k.row)? = if jet.v.is_finite() { -jet.v - EPS * k.lambda } else { 0.0 };
            worst = worse(worst, jet.v);
            kkt.add(k.row, k.row, -EPS)?;
            let mut reach = 0.0; // Σ g²/w: how much the free unknowns can change this constraint
            for (var, g) in k.vars.iter().zip(jet.g) {
                let Some((r, w)) = *var else { continue };
                kkt.add(k.row, r, g)?;
                reach += g * g / w;
            }
            // A lock its free unknowns can't change (a distance whose only free unknown is a
            // latitude on an east-west leg): its multiplier is noise, so its curvature is left out.
            k.stiff = reach < 1e-12;
            if k.lambda == 0.0 || k.stiff {
                continue;
            }
            for (n, (a, row)) in k.vars.iter().zip(jet.h).enumerate() {
                let Some((ra, _)) = *a else { continue };
                for (b, h) in k.vars.iter().zip(row).take(n + 1) {
                    let Some((rb, _)) = *b else { continue };
                    kkt.add(ra, rb, k.lambda * h)?;
                }
            }
        }
        // Where the curvature makes H indefinite (far from the solution), damp it until it isn't:
        // a shorter step downhill. From a tenth of what the last step needed, not from none each
        // time: the curvature changes little between steps.
        let mut damp = if last_damp >= 1e-2 { last_damp / 10.0 } else { 0.0 };
        while kkt.solve(damp, &mut sol).is_none() {
            damp = if damp > 0.0 { damp * 10.0 } else { 1e-3 };
            if damp > 1e12 {
                return None;
            }
        }
        last_damp = damp;
        let step_of = |u: &Unknown| u.row.map_or(Some(0.0), |r| sol.get(r).copied());
        for u in nodes.iter().flat_map(|node| &node.u) {
            if !step_of(u)?.is_finite() {
                return None;
            }
        }
        // No step changes a locked leg by more than half its length: far from the solution a full
        // step can overshoot onto the wrong side of a circle. Moving a whole chain is not limited
        // (one short leg in it would make a long drag crawl).
        let mut scale: f64 = 1.0;
        for k in cons.iter().filter(|k| !k.c.own()) {
            let (a, b) = k.c.nodes(&nodes)?;
            let ([ae, an, _], [be, bn, _]) = (&a.u, &b.u);
            let rel = (step_of(be)? - step_of(ae)?).hypot(step_of(bn)? - step_of(an)?);
            if rel > 0.0 {
                scale = scale.min(0.5 * length(b.q.path, a.at(), b.at()).max(1.0) / rel);
            }
        }
        let mut step: f64 = 0.0;
        for u in nodes.iter_mut().flat_map(|node| &mut node.u).filter(|u| u.row.is_some()) {
            let d = step_of(u)?;
            step = step.max(d.abs());
            u.x += scale * d;
        }
        for k in &mut cons {
            k.lambda = if k.stiff { 0.0 } else { *sol.get(k.row)? };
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
    for (p, node) in nodes.iter_mut().enumerate() {
        if node.u.iter().all(|u| u.x.abs() < 1e-3) {
            node.u.iter_mut().for_each(|u| u.x = 0.0);
        } else {
            moved.push(p);
        }
    }
    let mut residual = 0.0;
    let mut collapsed = Vec::new();
    for c in cons.iter().map(|k| &k.c) {
        let (a, b) = c.ends(&nodes)?;
        residual = worse(residual, c.hold.miss(c.path, a, b));
        if c.hold.reach(c.path, a, b).is_some_and(|m| m < MIN_LEG_M) {
            collapsed.push(c.b);
        }
    }
    let ok = residual <= TOLERANCE_M && collapsed.is_empty();
    Some((
        Solved {
            points: nodes.iter().map(Node::at).collect(),
            ok,
            residual,
            moved,
        },
        collapsed,
    ))
}

/// The larger miss; one that can't be told is the worst.
fn worse(worst: f64, miss: f64) -> f64 {
    if miss.is_nan() { f64::INFINITY } else { worst.max(miss.abs()) }
}

/// A symmetric system solved by LDLᵀ without pivoting: positive definite on the unknowns' rows and
/// negative on the constraints', which makes that stable in any order. Lower triangle only, in a
/// flat band; each row starts at its `first` column (the factor has nothing before it either). The
/// last of a row's band + 1 cells is its diagonal. Its functions give None for a cell it doesn't have.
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

    fn add(&mut self, i: usize, j: usize, v: f64) -> Option<()> {
        if v.is_finite() {
            // Row i's column j, i − band ≤ j ≤ i.
            let (i, j) = (i.max(j), i.min(j));
            *self.a.get_mut(i * self.band + self.band + j)? += v;
        }
        Some(())
    }

    /// Row `i` of the factor, from column `first` up to its diagonal.
    fn factor(&self, i: usize, first: usize) -> Option<&[f64]> {
        let row = self.l.get(i * (self.band + 1)..)?;
        row.get((self.band + first).checked_sub(i)?..self.band)
    }

    /// Solves into `out` with `damp` added to every unknown's diagonal (the same for all: they are
    /// all meters). None when a pivot has the wrong sign: not positive definite, damp it more.
    fn solve(&mut self, damp: f64, out: &mut Vec<f64>) -> Option<()> {
        let band = self.band;
        for (i, (&first, &is_var)) in self.first.iter().zip(&self.is_var).enumerate() {
            let row = i * (band + 1);
            let (above, own) = self.l.split_at_mut_checked(row)?;
            let (a, own) = (self.a.get(row..row + band + 1)?, own.get_mut(..band + 1)?);
            for j in first..i {
                let at = (band + j).checked_sub(i)?;
                let shared = j.checked_sub(first.max(*self.first.get(j)?))?;
                let other = above.get(j * (band + 1)..)?.get(band.checked_sub(shared)?..band)?;
                let (done, rest) = own.split_at_mut_checked(at)?;
                let done = done.get(at.checked_sub(shared)?..)?;
                let dot: f64 = done.iter().zip(other).map(|(a, b)| a * b).sum();
                *rest.first_mut()? = *a.get(at)? - dot;
            }
            let mut d = *a.last()? + if is_var { damp } else { 0.0 };
            let own = own.get_mut((band + first).checked_sub(i)?..band)?;
            for (v, dj) in own.iter_mut().zip(self.d.get(first..i)?) {
                let l = *v / dj;
                d -= *v * l;
                *v = l;
            }
            if d == 0.0 || d.is_nan() || (d > 0.0) != is_var {
                return None;
            }
            *self.d.get_mut(i)? = d;
        }
        out.clone_from(&self.rhs);
        for (i, &first) in self.first.iter().enumerate() {
            let (done, rest) = out.split_at_mut_checked(i)?;
            let v = rest.first_mut()?;
            for (l, o) in self.factor(i, first)?.iter().zip(done.get(first..)?) {
                *v -= l * o;
            }
        }
        for (v, d) in out.iter_mut().zip(&self.d) {
            *v /= d;
        }
        for (i, &first) in self.first.iter().enumerate().rev() {
            let (before, rest) = out.split_at_mut_checked(i)?;
            let v = *rest.first()?;
            for (l, o) in self.factor(i, first)?.iter().zip(before.get_mut(first..)?) {
                *o -= l * v;
            }
        }
        Some(())
    }
}

#[cfg(test)]
mod tests {
    use super::LockAttr::*;
    use super::*;
    use crate::leg_path::Origin;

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
        mcs_geo::distance_m((a.lat, a.lon), (b.lat, b.lon))
    }

    fn brg(a: &SolvePoint, b: &SolvePoint) -> f64 {
        mcs_geo::bearing_deg((a.lat, a.lon), (b.lat, b.lon))
    }

    #[track_caller]
    fn near(a: f64, b: f64, tol: f64) {
        assert!((a - b).abs() < tol, "{a} is not within {tol} of {b}");
    }

    #[track_caller]
    fn at_cursor(p: &SolvePoint, lat: f64, lon: f64) {
        near(mcs_geo::distance_m((p.lat, p.lon), (lat, lon)), 0.0, 0.01);
    }

    /// Locks on a plane's long leg hold what the table shows of it: along its own line.
    #[test]
    fn a_planes_locks_are_along_its_line() {
        let to = |lat, lon, locks: &[LockAttr]| SolvePoint {
            path: LegPath::ArduPlane,
            ..pt(lat, lon, 100.0, locks)
        };
        let of = |p: &[SolvePoint]| {
            let (a, b) = ((p[0].lat, p[0].lon), (p[1].lat, p[1].lon));
            (LegPath::ArduPlane.length(a, b), LegPath::ArduPlane.bearing(a, b))
        };
        let pts = [to(48.0, 2.0, &[]), to(48.5, 9.0, &[Dist, Bearing])];
        let moved = applied(&pts, &drag(&pts, 0, 48.4, 2.3));
        near(of(&moved).0, of(&pts).0, 0.05);
        near(of(&moved).1, of(&pts).1, 1e-5);
        assert!(moved[1].lon > 9.1, "it came along: {moved:?}");
        // Typed: due east is along the parallel.
        let pts = [to(48.0, 2.0, &[]), to(48.5, 9.0, &[])];
        let r = type_leg(&pts, 1, LegAttr::Bearing, 90.0);
        let turned = applied(&pts, &r);
        assert!(r.ok);
        near(turned[1].lat, 48.0, 1e-6);
        near(of(&turned).0, of(&pts).0, 0.05);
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
        near(mcs_geo::distance_m((q[1].lat, q[1].lon), (40.002, -86.99)), 0.0, 0.05);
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
        use LegPath::{ArduPlane, GreatCircle};
        let fns: [fn([f64; 4]) -> Jet4; 7] = [
            // 7° west: the leg may cross the longitude opposite of it.
            |v| length_jet(LegPath::FromOrigin(Origin::new((40.0, -7.0))), v, true),
            |v| length_jet(GreatCircle, v, true),
            |v| bearing_jet(GreatCircle, v, true),
            |v| cross_track_jet(GreatCircle, v, 0.7, true),
            |v| length_jet(ArduPlane, v, true),
            |v| bearing_jet(ArduPlane, v, true),
            |v| cross_track_jet(ArduPlane, v, 0.7, true),
        ];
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
                        // Slopes are in meters per radian: their last digit is seen in so small a step.
                        let rounding = 2.0 * jet.g[j].abs() * f64::EPSILON / e;
                        near((p.g[j] - m.g[j]) / (2.0 * e), jet.h[i][j], 1e-5 * (jet.h[i][j].abs() + 1.0) + rounding);
                    }
                }
            }
        }
    }
}
