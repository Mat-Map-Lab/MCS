// Waypoint constraints: a waypoint's latitude, longitude or altitude, or a leg's distance, bearing
// or climb angle (AoC), can be locked. Every edit (a marker dragged on the map, a value typed in the
// table) is then solved so the locks still hold while everything else moves as little as possible
// ("minimal perturbation": the weighted sum of squared movements, in metres, is the smallest).
//
// Method: each point has three unknowns, east / north / up offsets in metres from where it is now.
// Locked latitudes, longitudes and altitudes are unknowns held fixed; the leg locks are equations
// on them (great-circle distance and bearing, the same functions the table shows). The problem
//   min ½ Σ w·(x − x₀)²   subject to   c(x) = 0
// is solved by Gauss-Newton on linearised constraints: each step is the exact minimum of the
// objective on the constraints' tangent plane, λ = (J W⁻¹ Jᵀ)⁻¹ (c − J r), dx = −r − W⁻¹ Jᵀ λ.
// Only the points an edit can reach through locks are solved, so an edit far from any lock is a
// plain move. Pure (no stores): planStore turns the plan into points and applies the result.
import { distanceM } from "../core/fields";
import { bearingDeg } from "./geo";

/** What can be locked. `pos` (the position: latitude and longitude together, however it is shown)
 *  and `alt` belong to the waypoint; the others to a leg, with the table's column meanings:
 *  `dist` is the leg *to* this waypoint (from the previous one), `bearing` and `aoc` the leg
 *  *from* it to the next one. */
export type LockAttr = "pos" | "alt" | "dist" | "bearing" | "aoc";
export type LegAttr = "dist" | "bearing" | "aoc";
export const LOCK_ATTRS: readonly LockAttr[] = ["pos", "alt", "dist", "bearing", "aoc"];

export interface SolvePoint {
  lat: number;
  lon: number;
  /** In the point's own frame (`frame`). */
  alt: number;
  frame: number;
  locks?: readonly LockAttr[];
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
  | { kind: "leg"; point: number; attr: LegAttr; value: number };

export interface SolveResult {
  points: { lat: number; lon: number; alt: number }[];
  /** Every lock (and the edit) holds. When false, nothing should be applied. */
  ok: boolean;
  /** Worst miss of a constraint, metres (a bearing as metres sideways at the leg's end). */
  residual: number;
  /** Indexes of the points that moved. */
  moved: number[];
}

const R = 6371000; // as distanceM
const RAD = Math.PI / 180;
const M_PER_DEG = R * RAD;
const FRAME_ABS = 0;
const FRAME_REL = 3;
/** Movement weights: what an edit prefers to move costs little, a drag target a lot. */
const W_NORMAL = 1;
const W_CHEAP = 1e-6;
const W_TARGET = 1e4;
/** A constraint missed by more than this (m) means the locks conflict. */
const TOLERANCE_M = 0.01;
/** Legs shorter than this have no meaningful bearing or climb angle. */
const MIN_LEG_M = 0.1;
/** Regularisation of the constraint rows (keeps redundant locks solvable; misses by EPS·λ). */
const EPS = 1e-12;

/** The two points of the leg that `attr` on row `point` means, or null (first / last point). */
export function legOf(point: number, attr: LegAttr, count: number): [number, number] | null {
  const [a, b] = attr === "dist" ? [point - 1, point] : [point, point + 1];
  return a >= 0 && b < count ? [a, b] : null;
}

/** Offsets that make two points' altitudes comparable (same frame: none; Rel vs Abs: home's
 *  altitude), or null when they can't be compared (terrain frames). As nextLegs in geo.ts. */
function altOffsets(a: SolvePoint, b: SolvePoint, homeAlt: number | null): [number, number] | null {
  if (a.frame === b.frame) return [0, 0];
  const off = (p: SolvePoint) => (p.frame === FRAME_ABS ? 0 : p.frame === FRAME_REL && homeAlt !== null ? homeAlt : null);
  const oa = off(a);
  const ob = off(b);
  return oa === null || ob === null ? null : [oa, ob];
}

const wrap180 = (d: number) => ((((d + 180) % 360) + 360) % 360) - 180;

interface Constraint {
  a: number;
  b: number;
  f: (pos: (p: number) => [number, number, number]) => number;
}

export function solve(points: SolvePoint[], homeAlt: number | null, edit: SolveEdit): SolveResult {
  if (edit.kind !== "drag") return solveWith(points, homeAlt, edit, false);
  // A drag puts the point exactly on the cursor when the locks allow it; otherwise it is pulled
  // as near as they allow (and stops there).
  const exact = solveWith(points, homeAlt, edit, true);
  return exact.ok ? exact : solveWith(points, homeAlt, edit, false);
}

function solveWith(points: SolvePoint[], homeAlt: number | null, edit: SolveEdit, exactDrag: boolean): SolveResult {
  const n = points.length;
  const unchanged = (ok: boolean, residual = 0): SolveResult => ({
    points: points.map((p) => ({ lat: p.lat, lon: p.lon, alt: p.alt })),
    ok,
    residual,
    moved: [],
  });
  if (edit.point < 0 || edit.point >= n) return unchanged(false, Infinity);
  const has = (p: number, l: LockAttr) => points[p].locks?.includes(l) ?? false;

  // ---- unknowns: x[3p] east, x[3p+1] north, x[3p+2] up (m, from where the point is now)
  const cosLat = points.map((p) => Math.max(1e-6, Math.cos(p.lat * RAD)));
  const x = new Float64Array(3 * n);
  const pos = (p: number): [number, number, number] => [
    points[p].lat + x[3 * p + 1] / M_PER_DEG,
    points[p].lon + x[3 * p] / (M_PER_DEG * cosLat[p]),
    points[p].alt + x[3 * p + 2],
  ];
  const fixed = new Uint8Array(3 * n);
  const w = new Float64Array(3 * n).fill(W_NORMAL);
  const x0 = new Float64Array(3 * n);
  for (let p = 0; p < n; p++) {
    const all = points[p].fixed;
    if (all || has(p, "pos")) fixed[3 * p] = fixed[3 * p + 1] = 1;
    if (all || has(p, "alt")) fixed[3 * p + 2] = 1;
  }
  const P = points[edit.point];
  const east = (lon: number) => wrap180(lon - P.lon) * M_PER_DEG * cosLat[edit.point];
  const north = (lat: number) => (lat - P.lat) * M_PER_DEG;
  const e3 = 3 * edit.point;
  if (edit.kind === "set" || (edit.kind === "drag" && P.fixed)) {
    // Typed values (and moving home): held exactly where they were put.
    const set: [number, number | undefined][] = [
      [e3, edit.lon === undefined ? undefined : east(edit.lon)],
      [e3 + 1, edit.lat === undefined ? undefined : north(edit.lat)],
      [e3 + 2, edit.kind === "set" && edit.alt !== undefined ? edit.alt - P.alt : undefined],
    ];
    for (const [v, val] of set) if (val !== undefined) {
      fixed[v] = 1;
      x[v] = val;
    }
  } else if (edit.kind === "drag") {
    // On the cursor (or pulled hard towards it), but its own locks stay; its altitude gives way
    // first (a locked climb angle on a leg that got longer).
    const targets: [number, number][] = [[e3, east(edit.lon)], [e3 + 1, north(edit.lat)]];
    for (const [v, val] of targets) if (!fixed[v]) {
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
  const addLeg = (a: number, b: number, attr: LegAttr, value: number | null) => {
    const A = points[a];
    const B = points[b];
    const d0 = distanceM(A.lat, A.lon, B.lat, B.lon);
    if (attr === "dist") {
      const D = value ?? d0;
      constraints.push({ a, b, f: (q) => { const [la, lo] = q(a); const [lb, lob] = q(b); return distanceM(la, lo, lb, lob) - D; } });
    } else if (attr === "bearing") {
      if (d0 < MIN_LEG_M) return false;
      const T = value ?? bearingDeg(A.lat, A.lon, B.lat, B.lon);
      // Sideways miss in metres at the leg's end, so it weighs like the distances.
      constraints.push({ a, b, f: (q) => { const [la, lo] = q(a); const [lb, lob] = q(b); return wrap180(bearingDeg(la, lo, lb, lob) - T) * RAD * d0; } });
    } else {
      const off = altOffsets(A, B, homeAlt);
      if (!off || d0 < MIN_LEG_M) return false;
      const tan = value === null ? (B.alt + off[1] - A.alt - off[0]) / d0 : Math.tan(value * RAD);
      constraints.push({
        a, b,
        f: (q) => {
          const [la, lo, za] = q(a);
          const [lb, lob, zb] = q(b);
          return zb + off[1] - (za + off[0]) - distanceM(la, lo, lb, lob) * tan;
        },
      });
    }
    return true;
  };
  const edited = edit.kind === "leg" ? legOf(edit.point, edit.attr, n) : null;
  if (edit.kind === "leg") {
    if (!edited) return unchanged(false, Infinity);
    if (!addLeg(edited[0], edited[1], edit.attr, edit.value)) return unchanged(false, Infinity);
    // A new bearing turns the leg: its length stays (the nearest point on the new bearing would
    // otherwise be near its start, shrinking the leg).
    if (edit.attr === "bearing" && !has(edited[1], "dist")) addLeg(edited[0], edited[1], "dist", null);
    // What the edit should move: the far end of the leg (the waypoint the dist is to; the next
    // waypoint for a bearing or climb angle).
    const far = 3 * edited[1];
    if (edit.attr === "aoc") w[far + 2] = W_CHEAP;
    else w[far] = w[far + 1] = W_CHEAP;
  }
  for (let p = 0; p < n; p++) {
    for (const attr of ["dist", "bearing", "aoc"] as LegAttr[]) {
      if (!has(p, attr)) continue;
      const leg = legOf(p, attr, n);
      if (!leg) continue;
      if (edit.kind === "leg" && edit.attr === attr && edited && leg[0] === edited[0] && leg[1] === edited[1]) continue;
      addLeg(leg[0], leg[1], attr, null);
    }
  }

  // ---- only what the edit can reach: from the edited points along constraints, not through a
  // point that can't move at all.
  const start = edited ?? [edit.point];
  const reached = new Uint8Array(n);
  const stuck = (p: number) => fixed[3 * p] && fixed[3 * p + 1] && fixed[3 * p + 2];
  const queue = [...start];
  for (const p of start) reached[p] = 1;
  const byPoint: number[][] = points.map(() => []);
  constraints.forEach((c, k) => { byPoint[c.a].push(k); byPoint[c.b].push(k); });
  while (queue.length) {
    const p = queue.pop()!;
    if (stuck(p) && !start.includes(p)) continue;
    for (const k of byPoint[p]) for (const q of [constraints[k].a, constraints[k].b]) if (!reached[q]) {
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
      active.forEach((c, k) => { if (last(c) === p) order.push({ k }); });
    }
  }
  const N = order.length;
  const rowOfVar = new Map<number, number>();
  const rowOfCon = new Int32Array(m);
  order.forEach((o, i) => (o.v !== undefined ? rowOfVar.set(o.v, i) : (rowOfCon[o.k!] = i)));
  /** Free unknowns of each constraint. */
  const conVars = active.map((c) => {
    const vs: number[] = [];
    for (const p of [c.a, c.b]) for (let j = 0; j < 3; j++) if (!fixed[3 * p + j]) vs.push(3 * p + j);
    return vs;
  });
  // Steps no longer than half the shortest leg involved: far from the solution a full Newton
  // step can overshoot onto the wrong side of a circle.
  let minLeg = Infinity;
  for (const c of active) minLeg = Math.min(minLeg, distanceM(points[c.a].lat, points[c.a].lon, points[c.b].lat, points[c.b].lon));
  const maxStep = Math.max(1, 0.5 * (Number.isFinite(minLeg) ? minLeg : Infinity));
  const lambda = new Float64Array(m);
  /** Constraints the free unknowns can't change (see below). */
  const stiff = new Uint8Array(m);
  const H1 = 0.05; // gradient step (m)
  const H2 = 0.5; // curvature step (m)
  const at = (v: number, d: number, fn: () => number) => {
    const keep = x[v];
    x[v] = keep + d;
    const out = fn();
    x[v] = keep;
    return out;
  };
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
      const ck = con.f(pos);
      const row = rowOfCon[k];
      rhs[row] = Number.isFinite(ck) ? -ck : 0;
      worst = Math.max(worst, Math.abs(ck));
      add(row, row, -EPS);
      const vs = conVars[k];
      let reach = 0; // Σ g²/w: how much the free unknowns can change this constraint
      for (const v of vs) {
        const g = (at(v, H1, () => con.f(pos)) - at(v, -H1, () => con.f(pos))) / (2 * H1);
        add(row, rowOfVar.get(v)!, g);
        reach += (g * g) / w[v];
      }
      // A lock its free unknowns can't change (a distance whose only free unknown is a latitude
      // on an east-west leg): its multiplier is just noise over EPS, so its curvature is left out.
      stiff[k] = reach < 1e-12 ? 1 : 0;
      if (lambda[k] === 0 || stiff[k]) return;
      // λₖ ∇²cₖ by central differences.
      for (let a = 0; a < vs.length; a++) for (let b = 0; b <= a; b++) {
        const va = vs[a];
        const vb = vs[b];
        const f2 = (da: number, db: number) => at(va, da, () => at(vb, db, () => con.f(pos)));
        const h = a === b
          ? (at(va, H2, () => con.f(pos)) - 2 * con.f(pos) + at(va, -H2, () => con.f(pos))) / (H2 * H2)
          : (f2(H2, H2) - f2(H2, -H2) - f2(-H2, H2) + f2(-H2, -H2)) / (4 * H2 * H2);
        add(rowOfVar.get(va)!, rowOfVar.get(vb)!, lambda[k] * h);
      }
    });
    // Where the curvature makes H indefinite (far from the solution), damp it until it isn't:
    // a shorter step in a downhill direction.
    let sol: Float64Array | null = null;
    for (let damp = 0; damp <= 1e12; damp = damp ? damp * 10 : 1e-3) {
      const B = damp ? new Map(A) : A;
      if (damp) for (const v of free) {
        const i = rowOfVar.get(v)!;
        B.set(i * N + i, (B.get(i * N + i) ?? 0) + damp * w[v]);
      }
      sol = solveQuasiDefinite(N, B, rhs, (i) => order[i].v !== undefined);
      if (sol) break;
    }
    if (!sol) return unchanged(false, Infinity);
    let step = 0;
    for (const v of free) step = Math.max(step, Math.abs(sol[rowOfVar.get(v)!]));
    const scale = step > maxStep ? maxStep / step : 1;
    for (const v of free) x[v] += scale * sol[rowOfVar.get(v)!];
    for (let k = 0; k < m; k++) lambda[k] = stiff[k] ? 0 : sol[rowOfCon[k]];
    if (!Number.isFinite(step)) return unchanged(false, Infinity);
    if (step * scale < 1e-7 && worst < 1e-6) break;
  }

  // Sub-millimetre moves are left out: an edit changes only what it has to.
  for (let p = 0; p < n; p++) {
    if (Math.abs(x[3 * p]) < 1e-3 && Math.abs(x[3 * p + 1]) < 1e-3 && Math.abs(x[3 * p + 2]) < 1e-3) x[3 * p] = x[3 * p + 1] = x[3 * p + 2] = 0;
  }
  const residual = active.reduce((worst, c) => Math.max(worst, Math.abs(c.f(pos))), 0);
  const out = points.map((_, p) => {
    const [lat, lon, alt] = pos(p);
    return { lat, lon, alt };
  });
  const moved: number[] = [];
  for (let p = 0; p < n; p++) if (x[3 * p] !== 0 || x[3 * p + 1] !== 0 || x[3 * p + 2] !== 0) moved.push(p);
  return { points: out, ok: residual <= TOLERANCE_M, residual, moved };
}

/**
 * Solve the symmetric system A·x = b by LDLᵀ without pivoting. A is quasi-definite (positive
 * definite on the unknowns' rows, `isVar`, negative on the constraints' rows), which makes that
 * stable in any order; the rows are ordered along the route, so A is banded and this is
 * O(N·band²). Returns null when a pivot has the wrong sign (H is not positive definite: damp it).
 * `A`: lower triangle, key i·N + j.
 */
function solveQuasiDefinite(N: number, A: Map<number, number>, b: Float64Array, isVar: (i: number) => boolean): Float64Array | null {
  let band = 0;
  for (const key of A.keys()) band = Math.max(band, Math.floor(key / N) - (key % N));
  const W = band + 1;
  const L = new Float64Array(N * W); // L[i][j] at i·W + (i − j)
  const D = new Float64Array(N);
  for (let i = 0; i < N; i++) {
    for (let j = Math.max(0, i - band); j <= i; j++) {
      let s = A.get(i * N + j) ?? 0;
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
