// Waypoint constraints: a waypoint's latitude, longitude or altitude, or a leg's distance, bearing
// or climb angle (AoC), can be locked, and a waypoint held on a runway's approach. Every edit (a marker dragged on the map, a value typed in the
// table) is then solved so the locks still hold while everything else moves as little as possible
// ("minimal perturbation": the weighted sum of squared movements, in meters, is the smallest).
//
// Method: each point has three unknowns, east / north / up offsets in meters from where it is now.
// Locked latitudes, longitudes and altitudes are unknowns held fixed; the leg locks are equations
// on them (great-circle distance and bearing, the same functions the table shows). The problem
//   min ½ Σ w·(x − x₀)²   subject to   c(x) = 0
// is solved by Gauss-Newton on linearised constraints: each step is the exact minimum of the
// objective on the constraints' tangent plane, λ = (J W⁻¹ Jᵀ)⁻¹ (c − J r), dx = −r − W⁻¹ Jᵀ λ.
// Only the points an edit can reach through locks are solved, so an edit far from any lock is a
// plain move. Pure (no stores): planStore turns the plan into points and applies the result.
import { distanceM } from "../core/fields";
import { bearingDeg, FRAME_ABS, FRAME_REL, FRAME_TERRAIN } from "./geo";

/** What can be locked. `pos` (the position: latitude and longitude together, however it is shown)
 *  and `alt` belong to the waypoint; `dist`, `bearing` and `aoc` to the leg *to* this waypoint
 *  from the previous one (the table shows them between the two rows, as a nav log does). */
import type { LockAttr } from "../core/types";
export type { LockAttr };
export type LegAttr = "dist" | "bearing" | "aoc";
export const LOCK_ATTRS: readonly LockAttr[] = ["pos", "alt", "dist", "bearing", "aoc"];

/** A glide path: at `alt` (in the point's frame) `at` meters along the line, climbing by `tan` per
 *  meter back from there; level past it. */
export interface GlidePath {
  alt: number;
  tan: number;
  at: number;
}
/** The glide paths of a runway's two approaches: one for points less than `split` meters along the
 *  line, flown along it, and one for those farther on, flown back. Undefined: altitudes are free. */
export interface Glide {
  split: number;
  near?: GlidePath;
  far?: GlidePath;
}

export interface SolvePoint {
  lat: number;
  lon: number;
  /** In the point's own frame (`frame`). */
  alt: number;
  frame: number;
  locks?: readonly LockAttr[];
  /** Held on the great circle through this point at this bearing (°): a runway's extended
   *  centerline (its approaches). `glide`: and on the glide path to the runway's nearer end. */
  line?: { lat: number; lon: number; bearing: number; glide?: Glide };
  /** Never moved unless an edit sets it (home: it is where the vehicle is, not planned). */
  fixed?: boolean;
}

export type SolveEdit =
  /** A marker dragged to lat/lon: goes there as nearly as its locks allow (a locked distance
   *  keeps it on its circle; a locked position doesn't move). */
  | { kind: "drag"; point: number; lat: number; lon: number }
  /** Values typed in: set exactly, even over the point's own lock (you typed it). */
  | { kind: "set"; point: number; lat?: number; lon?: number; alt?: number }
  /** A leg value typed in, on the row of `point` (see LockAttr for which leg). */
  | { kind: "leg"; point: number; attr: LegAttr; value: number }
  /** Points sent somewhere at once, each as near its target as the locks allow: those held on a
   *  runway's approach when the runway moves, or when they are put on it. */
  | { kind: "move"; targets: { point: number; lat: number; lon: number }[] };

export interface SolveResult {
  points: { lat: number; lon: number; alt: number }[];
  /** Every lock (and the edit) holds. When false, nothing should be applied. */
  ok: boolean;
  /** Worst miss of a constraint, meters (a bearing as meters sideways at the leg's end). */
  residual: number;
  /** Indexes of the points that moved. */
  moved: number[];
}

const R = 6371000; // as distanceM
const RAD = Math.PI / 180;
const M_PER_DEG = R * RAD;
/** Movement weights: what an edit prefers to move costs little, a drag target a lot. */
const W_NORMAL = 1;
const W_CHEAP = 1e-6;
const W_TARGET = 1e4;
/** A constraint missed by more than this (m) means the locks conflict. */
const TOLERANCE_M = 0.01;
/** Locks held this closely count as solved. */
const CONVERGED_M = TOLERANCE_M / 100;
/** Legs shorter than this have no meaningful bearing or climb angle. */
const MIN_LEG_M = 0.1;
/** A locked bearing is held as if its leg were at least this long (m): to within TOLERANCE_M
 *  sideways there, 0.006°. */
const BEARING_ARM_M = 100;
/** Regularisation of the constraint rows: keeps redundant locks solvable. Each step solves
 *  J·dx − EPS·(λ − λ_before) = −c, so at the solution the locks hold exactly (not to EPS·λ, which
 *  grew with how hard a drag pulls: far enough past a lock's limit, the drag was refused). */
const EPS = 1e-12;
/** Iterations without the worst miss halving after which a solve gives up (the locks conflict). */
const STALL_ITERS = 20;
/** Steps of nothing in a row after which a solve stops trying. */
const STILL_ITERS = 5;

/** The two points of the leg a leg value on row `point` means (from the previous point), or
 *  null for the first point. */
export function legOf(point: number, count: number): [number, number] | null {
  return point > 0 && point < count ? [point - 1, point] : null;
}

/** Offsets that make two points' altitudes comparable (same frame: none; Rel vs Abs: home's
 *  altitude), or null when a climb angle can't be held between them: Rel vs Abs without home, or
 *  a Terrain end, Terrain to Terrain too (the autopilot follows the ground along that leg, so the
 *  angle between the ends isn't the slope flown). As nextLegs in geo.ts. */
export function altOffsets(a: Pick<SolvePoint, "frame">, b: Pick<SolvePoint, "frame">, homeAlt: number | null): [number, number] | null {
  if (a.frame === FRAME_TERRAIN || b.frame === FRAME_TERRAIN) return null;
  if (a.frame === b.frame) return [0, 0];
  const off = (p: Pick<SolvePoint, "frame">) => (p.frame === FRAME_ABS ? 0 : p.frame === FRAME_REL && homeAlt !== null ? homeAlt : null);
  const oa = off(a);
  const ob = off(b);
  return oa === null || ob === null ? null : [oa, ob];
}

const wrap180 = (d: number) => ((((d + 180) % 360) + 360) % 360) - 180;

type Pos = (p: number) => [number, number, number];

interface Constraint {
  a: number;
  b: number;
  f: (pos: Pos) => number;
  /** f and its exact derivatives in the leg's unknowns (east, north, up of a, then of b): the
   *  gradient into g (6), and, when h is given, the Hessian into h (6 × 6). */
  jet: (pos: Pos, g: Float64Array, h: Float64Array | null) => number;
  /** A bearing or climb angle: how far (m) the leg reaches in its direction, which must stay
   *  more than MIN_LEG_M for it to have one. */
  reach?: (pos: Pos) => number;
}

/** Great-circle distance (m, as distanceM) between (φ1, λ1) and (φ2, λ2), in radians, with its
 *  gradient (g: 4) and Hessian (h: 4 × 4) in the order φ1, λ1, φ2, λ2. */
export function distanceJet(p1: number, l1: number, p2: number, l2: number, g: Float64Array, h: Float64Array | null): number {
  const s = p2 - p1;
  const l = l2 - l1;
  const c1 = Math.cos(p1),
    S1 = Math.sin(p1),
    c2 = Math.cos(p2),
    S2 = Math.sin(p2);
  const sinS = Math.sin(s),
    cosS = Math.cos(s),
    sinL = Math.sin(l),
    cosL = Math.cos(l);
  const hl = Math.sin(l / 2) ** 2;
  const a = Math.sin(s / 2) ** 2 + c1 * c2 * hl;
  const d = 2 * R * Math.asin(Math.min(1, Math.sqrt(a)));
  g.fill(0);
  h?.fill(0);
  // d = 2R·asin(√a): undefined slope where the points meet (or are antipodal).
  const aa = a * (1 - a);
  if (!(aa > 1e-24)) return d;
  const d1 = R / Math.sqrt(aa);
  const d2 = (-0.5 * R * (1 - 2 * a)) / (aa * Math.sqrt(aa));
  const ga = [-0.5 * sinS - S1 * c2 * hl, -0.5 * c1 * c2 * sinL, 0.5 * sinS - c1 * S2 * hl, 0.5 * c1 * c2 * sinL];
  for (let i = 0; i < 4; i++) g[i] = d1 * ga[i];
  if (!h) return d;
  const pp = 0.5 * cosS - c1 * c2 * hl;
  const ll = 0.5 * c1 * c2 * cosL;
  const ha = [
    pp,
    0.5 * S1 * c2 * sinL,
    -0.5 * cosS + S1 * S2 * hl,
    -0.5 * S1 * c2 * sinL,
    0,
    ll,
    0.5 * c1 * S2 * sinL,
    -ll,
    0,
    0,
    pp,
    -0.5 * c1 * S2 * sinL,
    0,
    0,
    0,
    ll,
  ];
  for (let i = 0; i < 4; i++) for (let j = i; j < 4; j++) h[i * 4 + j] = h[j * 4 + i] = d2 * ga[i] * ga[j] + d1 * ha[i * 4 + j];
  return d;
}

/** Initial great-circle bearing (radians, −π..π) from (φ1, λ1) to (φ2, λ2), as bearingDeg, with
 *  its gradient and Hessian as distanceJet. */
export function bearingJet(p1: number, l1: number, p2: number, l2: number, g: Float64Array, h: Float64Array | null): number {
  const l = l2 - l1;
  const c1 = Math.cos(p1),
    S1 = Math.sin(p1),
    c2 = Math.cos(p2),
    S2 = Math.sin(p2);
  const sinL = Math.sin(l),
    cosL = Math.cos(l);
  const y = sinL * c2;
  const x = c1 * S2 - S1 * c2 * cosL;
  const t = Math.atan2(y, x);
  g.fill(0);
  h?.fill(0);
  const q = x * x + y * y;
  if (!(q > 1e-30)) return t;
  const gy = [0, -cosL * c2, -sinL * S2, cosL * c2];
  const gx = [-S1 * S2 - c1 * c2 * cosL, -S1 * c2 * sinL, c1 * c2 + S1 * S2 * cosL, S1 * c2 * sinL];
  for (let i = 0; i < 4; i++) g[i] = (x * gy[i] - y * gx[i]) / q;
  if (!h) return t;
  const hy = [0, 0, 0, 0, 0, -c2 * sinL, cosL * S2, c2 * sinL, 0, 0, -sinL * c2, -cosL * S2, 0, 0, 0, -sinL * c2];
  const hx = [
    -c1 * S2 + S1 * c2 * cosL,
    -c1 * c2 * sinL,
    -S1 * c2 + c1 * S2 * cosL,
    c1 * c2 * sinL,
    0,
    S1 * c2 * cosL,
    S1 * S2 * sinL,
    -S1 * c2 * cosL,
    0,
    0,
    -c1 * S2 + S1 * c2 * cosL,
    -S1 * S2 * sinL,
    0,
    0,
    0,
    S1 * c2 * cosL,
  ];
  const at = (m: number[], i: number, j: number) => (i <= j ? m[i * 4 + j] : m[j * 4 + i]);
  // ∂²atan2(y, x) = (x ∂²y − y ∂²x + ∂x_j ∂y_i − ∂x_i ∂y_j)/q − θ_i · 2(x ∂x_j + y ∂y_j)/q;
  // the antisymmetric parts cancel in the average of (i, j) and (j, i).
  const one = (i: number, j: number) => (x * at(hy, i, j) - y * at(hx, i, j) + gx[j] * gy[i] - gx[i] * gy[j]) / q - (g[i] * 2 * (x * gx[j] + y * gy[j])) / q;
  for (let i = 0; i < 4; i++) for (let j = i; j < 4; j++) h[i * 4 + j] = h[j * 4 + i] = 0.5 * (one(i, j) + one(j, i));
  return t;
}

/** How far (m) (φ2, λ2) is to the side of the great circle leaving (φ1, λ1) at bearing T (radians;
 *  positive to the right), as R·sin δ·sin(θ − T) for the angle δ between the points and the
 *  bearing θ between them; with its gradient and Hessian as distanceJet. Zero on the bearing, and
 *  smooth everywhere, even where the points meet (the bearing itself turns ever faster there).
 *  `ahead` gets how far ahead along the bearing it is (negative behind). */
export function crossTrackJet(
  p1: number,
  l1: number,
  p2: number,
  l2: number,
  T: number,
  g: Float64Array,
  h: Float64Array | null,
  ahead?: { m: number },
): number {
  const l = l2 - l1;
  const c1 = Math.cos(p1),
    S1 = Math.sin(p1),
    c2 = Math.cos(p2),
    S2 = Math.sin(p2);
  const sinL = Math.sin(l),
    cosL = Math.cos(l);
  // As bearingDeg: y = sin δ·sin θ, x = sin δ·cos θ.
  const y = sinL * c2;
  const x = c1 * S2 - S1 * c2 * cosL;
  const cT = Math.cos(T),
    sT = Math.sin(T);
  if (ahead) ahead.m = R * (x * cT + y * sT);
  const gy = [0, -cosL * c2, -sinL * S2, cosL * c2];
  const gx = [-S1 * S2 - c1 * c2 * cosL, -S1 * c2 * sinL, c1 * c2 + S1 * S2 * cosL, S1 * c2 * sinL];
  for (let i = 0; i < 4; i++) g[i] = R * (gy[i] * cT - gx[i] * sT);
  if (h) {
    const hy = [0, 0, 0, 0, 0, -c2 * sinL, cosL * S2, c2 * sinL, 0, 0, -sinL * c2, -cosL * S2, 0, 0, 0, -sinL * c2];
    const hx = [
      -c1 * S2 + S1 * c2 * cosL,
      -c1 * c2 * sinL,
      -S1 * c2 + c1 * S2 * cosL,
      c1 * c2 * sinL,
      0,
      S1 * c2 * cosL,
      S1 * S2 * sinL,
      -S1 * c2 * cosL,
      0,
      0,
      -c1 * S2 + S1 * c2 * cosL,
      -S1 * S2 * sinL,
      0,
      0,
      0,
      S1 * c2 * cosL,
    ];
    for (let i = 0; i < 4; i++) for (let j = i; j < 4; j++) h[i * 4 + j] = h[j * 4 + i] = R * (hy[i * 4 + j] * cT - hx[i * 4 + j] * sT);
  }
  return R * (y * cT - x * sT);
}

/** The angle (φ1 λ1 φ2 λ2) each of a leg's six unknowns moves, or −1 for an altitude. */
const LEG_ANGLE = [1, 0, -1, 3, 2, -1];
const G4 = new Float64Array(4);
const H4 = new Float64Array(16);

export function solve(points: SolvePoint[], homeAlt: number | null, edit: SolveEdit): SolveResult {
  // A leg with a locked bearing or climb angle can't be pulled down to nothing (it would have
  // none): one that would be keeps its length, and the edit is solved again, so a drag slides
  // along that limit instead of stopping at it.
  const hold = new Set<number>();
  for (let round = 0; ; round++) {
    const { collapsed, ...r } = solveOnce(points, homeAlt, edit, hold);
    if (!collapsed.length || round === 3) return r;
    for (const b of collapsed) hold.add(b);
  }
}

function solveOnce(points: SolvePoint[], homeAlt: number | null, edit: SolveEdit, hold: ReadonlySet<number>): Solved {
  if (edit.kind !== "drag") return solveWith(points, homeAlt, edit, false, hold);
  // A drag puts the point exactly on the cursor when the locks allow it; otherwise it is pulled
  // as near as they allow (and stops there).
  const exact = solveWith(points, homeAlt, edit, true, hold);
  return exact.ok ? exact : solveWith(points, homeAlt, edit, false, hold);
}

/** A result, and the legs (by the point they go to) it would pull down to nothing. */
type Solved = SolveResult & { collapsed: number[] };

function solveWith(points: SolvePoint[], homeAlt: number | null, edit: SolveEdit, exactDrag: boolean, hold: ReadonlySet<number>): Solved {
  const n = points.length;
  const unchanged = (ok: boolean, residual = 0): Solved => ({
    points: points.map((p) => ({ lat: p.lat, lon: p.lon, alt: p.alt })),
    ok,
    residual,
    moved: [],
    collapsed: [],
  });
  const editPoints = edit.kind === "move" ? edit.targets.map((g) => g.point) : [edit.point];
  if (!editPoints.length || editPoints.some((p) => p < 0 || p >= n)) return unchanged(false, Infinity);
  const has = (p: number, l: LockAttr) => points[p].locks?.includes(l) ?? false;

  // ---- unknowns: x[3p] east, x[3p+1] north, x[3p+2] up (m, from where the point is now)
  const cosLat = points.map((p) => Math.max(1e-6, Math.cos(p.lat * RAD)));
  const x = new Float64Array(3 * n);
  const pos: Pos = (p) => [points[p].lat + x[3 * p + 1] / M_PER_DEG, points[p].lon + x[3 * p] / (M_PER_DEG * cosLat[p]), points[p].alt + x[3 * p + 2]];
  const fixed = new Uint8Array(3 * n);
  const w = new Float64Array(3 * n).fill(W_NORMAL);
  const x0 = new Float64Array(3 * n);
  for (let p = 0; p < n; p++) {
    const all = points[p].fixed;
    if (all || has(p, "pos")) fixed[3 * p] = fixed[3 * p + 1] = 1;
    if (all || has(p, "alt")) fixed[3 * p + 2] = 1;
  }
  const ep = editPoints[0];
  const P = points[ep];
  const east = (lon: number, p = ep) => wrap180(lon - points[p].lon) * M_PER_DEG * cosLat[p];
  const north = (lat: number, p = ep) => (lat - points[p].lat) * M_PER_DEG;
  const e3 = 3 * ep;
  if (edit.kind === "move") {
    // Pulled hard to their targets, their altitudes giving way first, as a dragged point's.
    for (const g of edit.targets) {
      const v = 3 * g.point;
      if (!fixed[v]) {
        w[v] = w[v + 1] = W_TARGET;
        x0[v] = east(g.lon, g.point);
        x0[v + 1] = north(g.lat, g.point);
        // Starting there: sent together, their locks hold already (a leg turned right round
        // would else be found the wrong way round, from where it is).
        x[v] = x0[v];
        x[v + 1] = x0[v + 1];
      }
      w[v + 2] = W_CHEAP;
    }
  } else if (edit.kind === "set" || (edit.kind === "drag" && P.fixed)) {
    // Typed values (and moving home): held exactly where they were put.
    const set: [number, number | undefined][] = [
      [e3, edit.lon === undefined ? undefined : east(edit.lon)],
      [e3 + 1, edit.lat === undefined ? undefined : north(edit.lat)],
      [e3 + 2, edit.kind === "set" && edit.alt !== undefined ? edit.alt - P.alt : undefined],
    ];
    for (const [v, val] of set)
      if (val !== undefined) {
        fixed[v] = 1;
        x[v] = val;
      }
  } else if (edit.kind === "drag") {
    // On the cursor (or pulled hard towards it), but its own locks stay; its altitude gives way
    // first (a locked climb angle on a leg that got longer).
    const targets: [number, number][] = [
      [e3, east(edit.lon)],
      [e3 + 1, north(edit.lat)],
    ];
    for (const [v, val] of targets)
      if (!fixed[v]) {
        if (exactDrag) {
          fixed[v] = 1;
          x[v] = val;
        } else {
          w[v] = W_TARGET;
          x0[v] = val;
        }
      }
    w[e3 + 2] = W_CHEAP;
  }

  // ---- constraints: every leg lock, kept at its value now; the typed leg value
  const constraints: Constraint[] = [];
  type AngleJet = (p1: number, l1: number, p2: number, l2: number, g: Float64Array, h: Float64Array | null) => number;
  /** The jet of a leg constraint k·(a function of the two positions, `ang`) + dz·(up of b − up of
   *  a) + a constant: its value from f, its derivatives in the leg's six unknowns. */
  const legJet = (a: number, b: number, ang: AngleJet, k: number, dz: number, f: (pos: Pos) => number) => (q: Pos, g: Float64Array, h: Float64Array | null) => {
    const [la, lo] = q(a);
    const [lb, lob] = q(b);
    ang(la * RAD, lo * RAD, lb * RAD, lob * RAD, G4, h && H4);
    const sc = [1 / (R * cosLat[a]), 1 / R, 1, 1 / (R * cosLat[b]), 1 / R, 1];
    for (let i = 0; i < 6; i++) g[i] = LEG_ANGLE[i] < 0 ? (i < 3 ? -dz : dz) : k * G4[LEG_ANGLE[i]] * sc[i];
    if (h) {
      for (let i = 0; i < 6; i++)
        for (let j = 0; j < 6; j++) {
          h[i * 6 + j] = LEG_ANGLE[i] < 0 || LEG_ANGLE[j] < 0 ? 0 : k * H4[LEG_ANGLE[i] * 4 + LEG_ANGLE[j]] * sc[i] * sc[j];
        }
    }
    return f(q);
  };
  const addLeg = (a: number, b: number, attr: LegAttr, value: number | null) => {
    const A = points[a];
    const B = points[b];
    const d0 = distanceM(A.lat, A.lon, B.lat, B.lon);
    const length = (q: Pos) => {
      const [la, lo] = q(a);
      const [lb, lob] = q(b);
      return distanceM(la, lo, lb, lob);
    };
    if (attr === "dist") {
      const D = value ?? d0;
      const f = (q: Pos) => length(q) - D;
      constraints.push({ a, b, f, jet: legJet(a, b, distanceJet, 1, 0, f) });
    } else if (attr === "bearing") {
      if (d0 < MIN_LEG_M) return false;
      const T = value ?? bearingDeg(A.lat, A.lon, B.lat, B.lon);
      // A lock is solved as "b on the great circle leaving a at T": its sideways miss in meters,
      // which weighs like the distances and stays smooth on a short leg (the bearing doesn't).
      // A typed bearing as the bearing, in the same meters: it starts far from its answer, and
      // the circle also passes behind a (where the bearing is the opposite one).
      const typed = value !== null;
      const side: AngleJet = typed
        ? (p1, l1, p2, l2, g, h) => {
            const t = bearingJet(p1, l1, p2, l2, g, h);
            for (let i = 0; i < 4; i++) g[i] *= d0;
            if (h) for (let i = 0; i < 16; i++) h[i] *= d0;
            return t;
          }
        : (p1, l1, p2, l2, g, h) => crossTrackJet(p1, l1, p2, l2, T * RAD, g, h);
      const sideways = (q: Pos) => {
        const [la, lo] = q(a);
        const [lb, lob] = q(b);
        return typed ? wrap180(bearingDeg(la, lo, lb, lob) - T) * RAD * d0 : crossTrackJet(la * RAD, lo * RAD, lb * RAD, lob * RAD, T * RAD, G4, null);
      };
      const ahead = { m: 0 };
      const reach = (q: Pos) => {
        const [la, lo] = q(a);
        const [lb, lob] = q(b);
        crossTrackJet(la * RAD, lo * RAD, lb * RAD, lob * RAD, T * RAD, G4, null, ahead);
        return ahead.m;
      };
      // Checked as the bearing (on that circle but behind a is the opposite bearing): the miss as
      // meters sideways on a leg of at least BEARING_ARM_M, so even a short leg holds it closely.
      const arm = Math.max(d0, BEARING_ARM_M);
      const f = (q: Pos) => {
        const [la, lo] = q(a);
        const [lb, lob] = q(b);
        return wrap180(bearingDeg(la, lo, lb, lob) - T) * RAD * arm;
      };
      constraints.push({ a, b, f, jet: legJet(a, b, side, 1, 0, sideways), reach });
    } else {
      const off = altOffsets(A, B, homeAlt);
      if (!off || d0 < MIN_LEG_M) return false;
      const tan = value === null ? (B.alt + off[1] - A.alt - off[0]) / d0 : Math.tan(value * RAD);
      const f = (q: Pos) => {
        const [, , za] = q(a);
        const [, , zb] = q(b);
        return zb + off[1] - (za + off[0]) - length(q) * tan;
      };
      constraints.push({ a, b, f, jet: legJet(a, b, distanceJet, -tan, 1, f), reach: length });
    }
    return true;
  };
  const edited = edit.kind === "leg" ? legOf(edit.point, n) : null;
  if (edit.kind === "leg") {
    if (!edited) return unchanged(false, Infinity);
    if (!addLeg(edited[0], edited[1], edit.attr, edit.value)) return unchanged(false, Infinity);
    // A new bearing turns the leg: its length stays (the nearest point on the new bearing would
    // otherwise be near its start, shrinking the leg).
    if (edit.attr === "bearing" && !has(edited[1], "dist")) addLeg(edited[0], edited[1], "dist", null);
    // What the edit should move: the far end of the leg (the waypoint on whose row it is).
    const far = 3 * edited[1];
    if (edit.attr === "aoc") w[far + 2] = W_CHEAP;
    else w[far] = w[far + 1] = W_CHEAP;
  }
  for (let p = 0; p < n; p++) {
    for (const attr of ["dist", "bearing", "aoc"] as LegAttr[]) {
      if (!has(p, attr)) continue;
      const leg = legOf(p, n);
      if (!leg) continue;
      if (edit.kind === "leg" && edit.attr === attr && edited && leg[0] === edited[0] && leg[1] === edited[1]) continue;
      addLeg(leg[0], leg[1], attr, null);
    }
  }
  // Points held on a line: sideways of it by nothing (their own constraint: a = b).
  for (let p = 0; p < n; p++) {
    const L = points[p].line;
    if (!L) continue;
    const side = (q: Pos, g: Float64Array, h: Float64Array | null) => {
      const [la, lo] = q(p);
      return crossTrackJet(L.lat * RAD, L.lon * RAD, la * RAD, lo * RAD, L.bearing * RAD, g, h);
    };
    const jet = (q: Pos, g: Float64Array, h: Float64Array | null) => {
      const miss = side(q, G4, h && H4);
      const sc = [1 / (R * cosLat[p]), 1 / R];
      // East and north are the angles 3 (λ2) and 2 (φ2); only the leg's second end has any.
      g.fill(0);
      h?.fill(0);
      for (let i = 0; i < 2; i++) {
        g[3 + i] = G4[3 - i] * sc[i];
        if (h) for (let j = 0; j < 2; j++) h[(3 + i) * 6 + 3 + j] = H4[(3 - i) * 4 + 3 - j] * sc[i] * sc[j];
      }
      return miss;
    };
    constraints.push({ a: p, b: p, f: (q) => side(q, G4, null), jet });
    if (!L.glide) continue;
    // How far ahead along the line it is: how far to the right of the one turned 90° left.
    const aheadJet = (la: number, lo: number, g: Float64Array, h: Float64Array | null) =>
      crossTrackJet(L.lat * RAD, L.lon * RAD, la * RAD, lo * RAD, L.bearing * RAD - Math.PI / 2, g, h);
    // The path of the end it is nearer to where the edit puts it, for the whole solve: it never
    // jumps over the runway to the other one looking for an altitude.
    const [la0, lo0] = edit.kind === "drag" && p === ep && !P.fixed && !has(p, "pos") ? [edit.lat, edit.lon] : pos(p);
    const near = aheadJet(la0, lo0, G4, null) < L.glide.split;
    const G = near ? L.glide.near : L.glide.far;
    if (!G) continue;
    const dir = near ? 1 : -1;
    const above = (q: Pos, g: Float64Array, h: Float64Array | null) => {
      const [la, lo, alt] = q(p);
      const before = dir * (G.at - aheadJet(la, lo, g, h));
      return { before, miss: alt - G.alt - G.tan * Math.max(0, before) };
    };
    const glideJet = (q: Pos, g: Float64Array, h: Float64Array | null) => {
      const { before, miss } = above(q, G4, h && H4);
      const k = before > 0 ? dir * G.tan : 0;
      const sc = [1 / (R * cosLat[p]), 1 / R];
      g.fill(0);
      h?.fill(0);
      for (let i = 0; i < 2; i++) {
        g[3 + i] = k * G4[3 - i] * sc[i];
        if (h) for (let j = 0; j < 2; j++) h[(3 + i) * 6 + 3 + j] = k * H4[(3 - i) * 4 + 3 - j] * sc[i] * sc[j];
      }
      g[5] = 1;
      return miss;
    };
    constraints.push({ a: p, b: p, f: (q) => above(q, G4, null).miss, jet: glideJet });
  }
  for (const b of hold) {
    const leg = legOf(b, n);
    if (leg && !has(b, "dist") && !(edit.kind === "leg" && edit.attr === "dist" && edited?.[1] === b)) addLeg(leg[0], leg[1], "dist", null);
  }

  // ---- only what the edit can reach: from the edited points along constraints, not through a
  // point that can't move at all.
  const start = edited ?? editPoints;
  const reached = new Uint8Array(n);
  const stuck = (p: number) => fixed[3 * p] && fixed[3 * p + 1] && fixed[3 * p + 2];
  const queue = [...start];
  for (const p of start) reached[p] = 1;
  const byPoint: number[][] = points.map(() => []);
  constraints.forEach((c, k) => {
    byPoint[c.a].push(k);
    if (c.b !== c.a) byPoint[c.b].push(k);
  });
  while (queue.length) {
    const p = queue.pop()!;
    if (stuck(p) && !start.includes(p)) continue;
    for (const k of byPoint[p])
      for (const q of [constraints[k].a, constraints[k].b])
        if (!reached[q]) {
          reached[q] = 1;
          queue.push(q);
        }
  }
  // Both ends reached: a lock between a point that can't move and one the edit doesn't reach has
  // nothing to change here.
  const active = constraints.filter((c) => reached[c.a] && reached[c.b]);
  const free: number[] = [];
  for (let p = 0; p < n; p++) if (reached[p]) for (let k = 0; k < 3; k++) if (!fixed[3 * p + k]) free.push(3 * p + k);

  // ---- Newton steps on the KKT system (SQP with the Lagrangian's Hessian):
  //   [H  Jᵀ ] [dx]   [−W r]      H = W + Σ λₖ ∇²cₖ,  r = x − x₀
  //   [J  −ε ] [λ ] = [−c  ]
  // The constraints' curvature (Σ λ ∇²c) matters: without it, pulling a point far beyond a
  // locked distance makes the steps swing ever wider around the circle instead of settling.
  const m = active.length;
  const order: { v?: number; k?: number }[] = [];
  {
    const last = (c: Constraint) => Math.max(c.a, c.b);
    for (let p = 0; p < n; p++) {
      if (!reached[p]) continue;
      for (let j = 0; j < 3; j++) if (!fixed[3 * p + j]) order.push({ v: 3 * p + j });
      active.forEach((c, k) => {
        if (last(c) === p) order.push({ k });
      });
    }
  }
  const N = order.length;
  const rowOfVar = new Map<number, number>();
  const rowOfCon = new Int32Array(m);
  order.forEach((o, i) => (o.v !== undefined ? rowOfVar.set(o.v, i) : (rowOfCon[o.k!] = i)));
  /** Free unknowns of each constraint: their rows, and their places in the leg's six. */
  const conVars = active.map((c) => {
    const rows: number[] = [];
    const local: number[] = [];
    const ws: number[] = [];
    [c.a, c.b].forEach((p, side) => {
      if (side === 0 && c.a === c.b) return; // a point's own constraint
      for (let j = 0; j < 3; j++)
        if (!fixed[3 * p + j]) {
          rows.push(rowOfVar.get(3 * p + j)!);
          local.push(3 * side + j);
          ws.push(w[3 * p + j]);
        }
    });
    return { rows, local, ws };
  });
  // No step changes a locked leg by more than half its length (its ends moving apart, together
  // or round each other): far from the solution a full Newton step can overshoot onto the wrong
  // side of a circle. Moving a whole chain is not limited (one short leg in it would make a long
  // drag crawl).
  const legScale = (sol: Float64Array) => {
    let scale = 1;
    const d = (v: number) => (fixed[v] ? 0 : sol[rowOfVar.get(v)!]);
    for (const c of active) {
      const rel = Math.hypot(d(3 * c.b) - d(3 * c.a), d(3 * c.b + 1) - d(3 * c.a + 1));
      if (rel === 0) continue;
      const [la, lo] = pos(c.a);
      const [lb, lob] = pos(c.b);
      scale = Math.min(scale, (0.5 * Math.max(1, distanceM(la, lo, lb, lob))) / rel);
    }
    return scale;
  };
  const lambda = new Float64Array(m);
  /** Constraints the free unknowns can't change (see below). */
  const stiff = new Uint8Array(m);
  const isVar = (i: number) => order[i].v !== undefined;
  /** What damping adds to each row's diagonal, per unit: the same for every unknown (all are
   *  meters). Not their weights: those span 10 orders (a drag's target, an altitude that gives
   *  way), and damping enough for the cheapest would freeze the dragged point. */
  const dampW = new Float64Array(N);
  for (const v of free) dampW[rowOfVar.get(v)!] = 1;
  let lastDamp = 0;
  const g6 = new Float64Array(6);
  const h36 = new Float64Array(36);
  // Exactly on the cursor when the locks can't allow it: the miss stops shrinking. Give up once
  // it hasn't halved in a while (the pull towards the cursor, which always has an answer, goes on).
  let best = Infinity;
  let bestAt = 0;
  let stillFor = 0;
  for (let iter = 0; iter < 150; iter++) {
    const A = new Map<number, number>(); // lower triangle, key i * N + j (i ≥ j)
    const add = (i: number, j: number, val: number) => {
      if (val === 0 || !Number.isFinite(val)) return;
      const key = i >= j ? i * N + j : j * N + i;
      A.set(key, (A.get(key) ?? 0) + val);
    };
    const rhs = new Float64Array(N);
    for (const v of free) {
      const i = rowOfVar.get(v)!;
      add(i, i, w[v]);
      rhs[i] = -w[v] * (x[v] - x0[v]);
    }
    let worst = 0;
    active.forEach((con, k) => {
      const ck = con.jet(pos, g6, lambda[k] === 0 ? null : h36);
      const row = rowOfCon[k];
      rhs[row] = Number.isFinite(ck) ? -ck - EPS * lambda[k] : 0;
      worst = Math.max(worst, Math.abs(ck));
      add(row, row, -EPS);
      const { rows, local, ws } = conVars[k];
      let reach = 0; // Σ g²/w: how much the free unknowns can change this constraint
      for (let i = 0; i < rows.length; i++) {
        const g = g6[local[i]];
        add(row, rows[i], g);
        reach += (g * g) / ws[i];
      }
      // A lock its free unknowns can't change (a distance whose only free unknown is a latitude
      // on an east-west leg): its multiplier is just noise over EPS, so its curvature is left out.
      stiff[k] = reach < 1e-12 ? 1 : 0;
      if (lambda[k] === 0 || stiff[k]) return;
      for (let a = 0; a < rows.length; a++) for (let b = 0; b <= a; b++) add(rows[a], rows[b], lambda[k] * h36[local[a] * 6 + local[b]]);
    });
    // Where the curvature makes H indefinite (far from the solution), damp it until it isn't:
    // a shorter step in a downhill direction. From a tenth of what the last step needed (as
    // Levenberg-Marquardt), not from none each time: the curvature changes little between steps.
    let sol: Float64Array | null = null;
    const first = lastDamp >= 1e-2 ? lastDamp / 10 : 0;
    for (let damp = first; damp <= 1e12; damp = damp ? damp * 10 : 1e-3) {
      sol = solveQuasiDefinite(N, A, rhs, isVar, damp, dampW);
      if (sol) {
        lastDamp = damp;
        break;
      }
    }
    if (!sol) return unchanged(false, Infinity);
    let step = 0;
    for (const v of free) step = Math.max(step, Math.abs(sol[rowOfVar.get(v)!]));
    const scale = legScale(sol);
    for (const v of free) x[v] += scale * sol[rowOfVar.get(v)!];
    for (let k = 0; k < m; k++) lambda[k] = stiff[k] ? 0 : sol[rowOfCon[k]];
    if (!Number.isFinite(step)) return unchanged(false, Infinity);
    // Converged: the steps are nothing, and the locks hold.
    // Steps of nothing that leave it missing (a hard pull against rigid locks): it won't get
    // closer, and whether it is close enough is decided below.
    stillFor = step * scale < 1e-7 ? stillFor + 1 : 0;
    if (stillFor && (worst < CONVERGED_M || exactDrag || stillFor >= STILL_ITERS)) break;
    if (worst < 0.5 * best) {
      best = worst;
      bestAt = iter;
    } else if (exactDrag && worst > TOLERANCE_M && iter - bestAt >= STALL_ITERS) break;
  }

  // Sub-millimetre moves are left out: an edit changes only what it has to.
  for (let p = 0; p < n; p++) {
    if (Math.abs(x[3 * p]) < 1e-3 && Math.abs(x[3 * p + 1]) < 1e-3 && Math.abs(x[3 * p + 2]) < 1e-3) x[3 * p] = x[3 * p + 1] = x[3 * p + 2] = 0;
  }
  const residual = active.reduce((worst, c) => Math.max(worst, Math.abs(c.f(pos))), 0);
  // A locked bearing or climb angle is undefined on a leg pulled down to nothing (the next edit
  // would drop it): not a solution (solve holds the leg's length and tries again).
  const collapsed: number[] = [];
  for (const c of active) {
    if (c.reach && c.reach(pos) < MIN_LEG_M && !collapsed.includes(c.b)) collapsed.push(c.b);
  }
  const out = points.map((_, p) => {
    const [lat, lon, alt] = pos(p);
    return { lat, lon, alt };
  });
  const moved: number[] = [];
  for (let p = 0; p < n; p++) if (x[3 * p] !== 0 || x[3 * p + 1] !== 0 || x[3 * p + 2] !== 0) moved.push(p);
  return { points: out, ok: residual <= TOLERANCE_M && !collapsed.length, residual, moved, collapsed };
}

/**
 * Solve the symmetric system A·x = b by LDLᵀ without pivoting. A is quasi-definite (positive
 * definite on the unknowns' rows, `isVar`, negative on the constraints' rows), which makes that
 * stable in any order; the rows are ordered along the route, so A is banded and this is
 * O(N·band²). Returns null when a pivot has the wrong sign (H is not positive definite: damp it).
 * `A`: lower triangle, key i·N + j; `damp`·`dampW` is added to its diagonal.
 */
function solveQuasiDefinite(
  N: number,
  A: Map<number, number>,
  b: Float64Array,
  isVar: (i: number) => boolean,
  damp: number,
  dampW: Float64Array,
): Float64Array | null {
  let band = 0;
  for (const key of A.keys()) band = Math.max(band, Math.floor(key / N) - (key % N));
  const W = band + 1;
  const L = new Float64Array(N * W); // L[i][j] at i·W + (i − j)
  const D = new Float64Array(N);
  for (let i = 0; i < N; i++) {
    for (let j = Math.max(0, i - band); j <= i; j++) {
      let s = (A.get(i * N + j) ?? 0) + (j === i ? damp * dampW[i] : 0);
      for (let k = Math.max(0, i - band); k < j; k++) s -= L[i * W + (i - k)] * L[j * W + (j - k)] * D[k];
      if (j < i) L[i * W + (i - j)] = s / D[j];
      else D[i] = s;
    }
    if (isVar(i) ? !(D[i] > 0) : !(D[i] < 0)) return null;
  }
  const y = Float64Array.from(b);
  for (let i = 0; i < N; i++) for (let k = Math.max(0, i - band); k < i; k++) y[i] -= L[i * W + (i - k)] * y[k];
  for (let i = 0; i < N; i++) y[i] /= D[i];
  for (let i = N - 1; i >= 0; i--) for (let k = i + 1; k <= Math.min(N - 1, i + band); k++) y[i] -= L[k * W + (k - i)] * y[k];
  return y;
}
