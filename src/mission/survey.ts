// Survey (area coverage) patterns for PLAN: the path that covers a polygon, as lawnmower lines,
// a crosshatch (lines, then lines at 90°), a zigzag (diagonal legs from side to side), concentric
// rings, a spiral or a sector search, and the mission items that fly it.
// Pure geometry, no store: surveyStore.ts keeps the surveys and their waypoints in the mission.
//
// Worked in a flat local frame (meters east / north of the area's center): fine for the size of an
// area a vehicle surveys. Lines cut a concave area where it is crossed and are flown end to end
// across any gap, like Mission Planner's Survey (Grid), which "does not do island detection"
// (ardupilot.org/planner/docs/common-planning-a-mission-with-waypoints-and-events.html).
import { t } from "@lingui/core/macro";
import type { MissionItem, RingOrder, RingTurn, Survey, SurveyCircle, SurveyPattern, SurveySettings } from "../core/types";
import { type Family, setField } from "./catalog";
import { unwrapLon, wrapLon } from "./greatCircle";

/** [lat, lon] in degrees, as KML shapes keep them. */
export type LatLonPair = [number, number];

// A survey and its settings are kept in .mission files: their types come from Rust
// (crates/mcs-mission/src/missionfile.rs).
export type { RingOrder, RingTurn, Survey, SurveyCircle, SurveyPattern, SurveySettings };
/** Where lines start: next to the waypoint before the survey, or one of the four corners of the
 *  grid (0-3, see `lineCorners`). */
export type SurveyStart = SurveySettings["start"];

/** Settings of a new survey (altitude and frame come from the plan's defaults). */
export function defaultSettings(alt: number, frame: number): SurveySettings {
  return {
    pattern: "lines",
    spacing: 30,
    angle: 0,
    overshoot: 0,
    margin: 0,
    start: "auto",
    skip: 0,
    sectors: 3,
    rings: "inward",
    turn: "cw",
    alt,
    frame,
    camDist: 0,
  };
}

/** Patterns flown on a grid of lines (angle, overshoot, start corner). */
export const isGrid = (p: SurveyPattern) => p === "lines" || p === "crosshatch" || p === "zigzag";
/** Patterns made of rings inside the boundary (direction, in or out). */
export const isRings = (p: SurveyPattern) => p === "concentric" || p === "spiral";
/** Most lines skipped between passes. */
export const MAX_SKIP = 20;
/** Passes a sector search can make through the center. Odd: only then does flying each pass and
 *  the edge to the next one end back at the center with every spoke flown. */
export const SECTOR_PASSES = [3, 5, 7, 9, 11, 13, 15];

/** Smallest spacing accepted (m): finer than this a survey would make thousands of waypoints. */
export const MIN_SPACING = 0.5;
/** Most waypoints one survey makes; past it nothing is generated (the editor says why). */
export const MAX_POINTS = 2000;

// ---------------------------------------------------------------- local frame
type XY = [number, number];
const M_PER_DEG = 111319.49;

interface Frame {
  toXY: (p: LatLonPair) => XY;
  toLatLon: (p: XY) => LatLonPair;
}
function frameAt(area: LatLonPair[]): Frame {
  // Longitudes continuous with the first corner's, so an area across the antimeridian (179.99
  // and -179.99) is centered on it, not on 0.
  const ref = area[0]?.[1] ?? 0;
  const unwrap = (lon: number) => unwrapLon(ref, lon);
  const lat0 = area.reduce((a, p) => a + p[0], 0) / area.length;
  const lon0 = area.reduce((a, p) => a + unwrap(p[1]), 0) / area.length;
  const kx = M_PER_DEG * Math.cos((lat0 * Math.PI) / 180);
  return {
    toXY: ([lat, lon]) => [(unwrap(lon) - lon0) * kx, (lat - lat0) * M_PER_DEG],
    toLatLon: ([x, y]) => [lat0 + y / M_PER_DEG, wrapLon(lon0 + x / kx)],
  };
}

/** Radius and spacing of a new circular area, and the radii accepted (m). */
export const DEFAULT_RADIUS = 250;
export const DEFAULT_CIRCLE_SPACING = 50;
export const MIN_RADIUS = 1;
export const MAX_RADIUS = 100_000;
/** Corners of a circular area's outline: what is drawn, and what lines are cut to (at most 0.4 %
 *  inside the circle). Rings, spirals and sector searches follow the circle itself. */
const CIRCLE_CORNERS = 36;

/** The outline of a circular area, clockwise from north. */
export function circleArea(c: SurveyCircle): LatLonPair[] {
  const f = frameAt([[c.lat, c.lon]]);
  return Array.from({ length: CIRCLE_CORNERS }, (_, k) => {
    const a = (2 * Math.PI * k) / CIRCLE_CORNERS;
    return f.toLatLon([c.radius * Math.sin(a), c.radius * Math.cos(a)]);
  });
}

/** The points a survey's area is dragged by on the maps: its corners, or a circle's center and
 *  the point east of it on its edge (`moveCorner` in surveyStore.ts takes the same numbers). */
export function surveyHandles(v: Pick<Survey, "area" | "circle">): LatLonPair[] {
  if (!v.circle) return v.area;
  const { lat, lon, radius } = v.circle;
  return [[lat, lon], frameAt([[lat, lon]]).toLatLon([radius, 0])];
}

/** The radius that puts a circle's edge at `p`, in whole meters. */
export function radiusTo(c: SurveyCircle, p: LatLonPair): number {
  const r = Math.hypot(...frameAt([[c.lat, c.lon]]).toXY(p));
  return Math.min(MAX_RADIUS, Math.max(MIN_RADIUS, Math.round(r)));
}

const sub = (a: XY, b: XY): XY => [a[0] - b[0], a[1] - b[1]];
const add = (a: XY, b: XY): XY => [a[0] + b[0], a[1] + b[1]];
const mul = (a: XY, k: number): XY => [a[0] * k, a[1] * k];
const dot = (a: XY, b: XY) => a[0] * b[0] + a[1] * b[1];
const cross = (a: XY, b: XY) => a[0] * b[1] - a[1] * b[0];
const dist = (a: XY, b: XY) => Math.hypot(a[0] - b[0], a[1] - b[1]);

/** Twice the signed area: > 0 counterclockwise (x east, y north). */
function signedArea2(poly: XY[]): number {
  let s = 0;
  for (let i = 0; i < poly.length; i++) s += cross(poly[i], poly[(i + 1) % poly.length]);
  return s;
}

/** The area's corners without repeats (a closed ring's last point, double clicks). */
function cleanArea(area: LatLonPair[]): LatLonPair[] {
  const out: LatLonPair[] = [];
  for (const p of area) {
    const last = out[out.length - 1];
    if (!last || Math.abs(last[0] - p[0]) > 1e-9 || Math.abs(last[1] - p[1]) > 1e-9) out.push(p);
  }
  while (out.length > 1 && Math.abs(out[0][0] - out[out.length - 1][0]) < 1e-9 && Math.abs(out[0][1] - out[out.length - 1][1]) < 1e-9) out.pop();
  return out;
}

/** Area in square meters (0 for fewer than 3 corners). */
export function areaM2(area: LatLonPair[]): number {
  const a = cleanArea(area);
  if (a.length < 3) return 0;
  const f = frameAt(a);
  return Math.abs(signedArea2(a.map(f.toXY))) / 2;
}

// ---------------------------------------------------------------- lines
interface Grid {
  /** Unit vectors: along the lines, and across them. */
  along: XY;
  across: XY;
  /** Each line's two ends, as positions along it, at its offset across, in order across. */
  lines: { v: number; u0: number; u1: number }[];
}

/** Lines across the polygon, `spacing` apart; null when there would be more than MAX_POINTS. */
function lineGrid(poly: XY[], angle: number, spacing: number, margin: number, overshoot: number): Grid | null {
  const r = (angle * Math.PI) / 180;
  const along: XY = [Math.sin(r), Math.cos(r)];
  const across: XY = [Math.cos(r), -Math.sin(r)];
  const vs = poly.map((p) => dot(p, across));
  const vmin = Math.min(...vs);
  const vmax = Math.max(...vs);
  const lo = vmin + margin;
  const hi = vmax - margin;
  const lines: Grid["lines"] = [];
  if (hi < lo) return { along, across, lines };
  // Whole spacings, the block centered between the first and last allowed offsets. A width a
  // hair (0.1 % of the spacing) short of a whole number of spacings still gets its last line: the
  // flat frame isn't exact to the millimeter.
  const n = Math.floor((hi - lo) / spacing + 1e-3) + 1;
  if (n > MAX_POINTS) return null;
  const first = lo + (hi - lo - (n - 1) * spacing) / 2;
  // A line on the very edge (margin 0) is cut a hair inside it, so it still crosses two edges.
  const eps = Math.min(1e-3, (vmax - vmin) / 4);
  for (let k = 0; k < n; k++) {
    const v = first + k * spacing;
    const vc = Math.min(Math.max(v, vmin + eps), vmax - eps);
    // Where this line crosses the boundary; flown from the first crossing to the last.
    const us: number[] = [];
    for (let i = 0; i < poly.length; i++) {
      const a = poly[i];
      const b = poly[(i + 1) % poly.length];
      const va = dot(a, across);
      const vb = dot(b, across);
      if ((va <= vc && vc < vb) || (vb <= vc && vc < va)) {
        const t = (vc - va) / (vb - va);
        us.push(dot(a, along) + t * (dot(b, along) - dot(a, along)));
      }
    }
    if (us.length < 2) continue;
    lines.push({ v, u0: Math.min(...us) - overshoot, u1: Math.max(...us) + overshoot });
  }
  return { along, across, lines };
}

const at = (g: Grid, u: number, v: number): XY => add(mul(g.along, u), mul(g.across, v));

/** The four ways to fly a grid: first line at the low or high side (across), first flown along
 *  or against `along`. Each gives the start point. */
function lineCorners(g: Grid): { fromHigh: boolean; reverse: boolean; start: XY }[] {
  const out: { fromHigh: boolean; reverse: boolean; start: XY }[] = [];
  if (!g.lines.length) return out;
  for (const fromHigh of [false, true]) {
    for (const reverse of [false, true]) {
      const l = fromHigh ? g.lines[g.lines.length - 1] : g.lines[0];
      out.push({ fromHigh, reverse, start: at(g, reverse ? l.u1 : l.u0, l.v) });
    }
  }
  return out;
}

/** The order `n` lines are flown in, skipping `skip` between one and the next: every turn is at
 *  least skip + 1 lines wide, or the widest possible from the first line when there are too few.
 *  Lines go in blocks of at least 2d + 1 (d = skip + 1), each flown by alternating between its two
 *  halves (0, 4, 1, 5, 2, 6, 3); a block starts in the half that keeps the turn into it wide. */
export function lineOrder(n: number, skip: number): number[] {
  const d = Math.min(Math.floor(skip) + 1, Math.floor((n - 1) / 2));
  if (!(d > 1)) return Array.from({ length: n }, (_, i) => i);
  const blocks = Math.floor(n / (2 * d + 1));
  const out: number[] = [];
  let lowFirst = true;
  for (let b = 0; b < blocks; b++) {
    const base = Math.floor((b * n) / blocks);
    const size = Math.floor(((b + 1) * n) / blocks) - base;
    // The half flown first has the odd line.
    const half = lowFirst ? Math.ceil(size / 2) : Math.floor(size / 2);
    const [first, second] = lowFirst ? [base, base + half] : [base + half, base];
    for (let i = 0; i < Math.ceil(size / 2); i++) {
      out.push(first + i);
      if (out.length < base + size) out.push(second + i);
    }
    // Ended on the block's last line: the next one starts in its upper half.
    lowFirst = out[out.length - 1] !== base + size - 1;
  }
  return out;
}

function flyGrid(g: Grid, fromHigh: boolean, reverse: boolean, skip = 0): XY[] {
  const across = fromHigh ? [...g.lines].reverse() : g.lines;
  const lines = lineOrder(across.length, skip).map((i) => across[i]);
  const pts: XY[] = [];
  lines.forEach((l, k) => {
    const flip = (k % 2 === 1) !== reverse;
    const a = at(g, l.u0, l.v);
    const b = at(g, l.u1, l.v);
    pts.push(...(flip ? [b, a] : [a, b]));
  });
  return pts;
}

/** A zigzag over a grid: one turn per line, at alternate ends, joined by diagonal legs. (Copter's
 *  ZigZag mode is not this: it flies parallel lines with a step sideways between them, as `flyGrid`
 *  does; ardupilot.org/copter/docs/zigzag-mode.html.) */
function flyZigzag(g: Grid, fromHigh: boolean, reverse: boolean): XY[] {
  // An area too narrow for a second turn: along its one line.
  if (g.lines.length < 2) return flyGrid(g, fromHigh, reverse);
  const lines = fromHigh ? [...g.lines].reverse() : g.lines;
  return lines.map((l, k) => at(g, (k % 2 === 1) !== reverse ? l.u1 : l.u0, l.v));
}

/** The grid the survey's lines are flown on, or its zigzag turns on. Zigzag turns are half a
 *  spacing apart across, so those on the same side are `spacing` apart and no gap between legs is
 *  wider than between lines. */
function surveyGrid(poly: XY[], s: SurveySettings): Grid | null {
  return lineGrid(poly, s.angle, s.pattern === "zigzag" ? s.spacing / 2 : s.spacing, Math.max(0, s.margin), Math.max(0, s.overshoot));
}

/** Fly `g` starting at the corner nearest `from` (or corner `start`). */
function flyFrom(g: Grid, start: SurveyStart, from: XY | null, fly: (g: Grid, fromHigh: boolean, reverse: boolean) => XY[]): XY[] {
  const corners = lineCorners(g);
  if (!corners.length) return [];
  let c = corners[0];
  if (start !== "auto") c = corners[start] ?? c;
  else if (from) c = corners.reduce((best, x) => (dist(x.start, from) < dist(best.start, from) ? x : best));
  return fly(g, c.fromHigh, c.reverse);
}

// ---------------------------------------------------------------- rings
/** The polygon moved inward by `d` (counterclockwise input), edges that shrink to nothing
 *  dropped; null once nothing is left or it would cross itself (a narrow waist splitting it). */
export function insetPolygon(poly: XY[], d: number): XY[] | null {
  if (d <= 0) return poly;
  // Each edge as a line moved inward (left of a counterclockwise edge).
  let lines = poly.map((p, i) => {
    const q = poly[(i + 1) % poly.length];
    const dir = sub(q, p);
    const len = Math.hypot(dir[0], dir[1]);
    const u: XY = [dir[0] / len, dir[1] / len];
    return { p: add(p, mul([-u[1], u[0]], d)), u };
  });
  const corner = (a: { p: XY; u: XY }, b: { p: XY; u: XY }): XY => {
    const den = cross(a.u, b.u);
    if (Math.abs(den) < 1e-9) return b.p; // parallel: carry on along the next edge
    const t = cross(sub(b.p, a.p), b.u) / den;
    return add(a.p, mul(a.u, t));
  };
  for (let guard = 0; guard < poly.length + 2; guard++) {
    if (lines.length < 3) return null;
    const verts = lines.map((l, i) => corner(lines[(i - 1 + lines.length) % lines.length], l));
    // An edge whose ends crossed over has shrunk past nothing: drop it and join its neighbors.
    const flipped = lines.findIndex((l, i) => dot(sub(verts[(i + 1) % verts.length], verts[i]), l.u) <= 1e-9);
    if (flipped < 0) {
      if (signedArea2(verts) <= 1e-6 || selfIntersects(verts) || !insideBy(poly, verts, d)) return null;
      return verts;
    }
    lines = lines.filter((_, i) => i !== flipped);
  }
  return null;
}

/** Segments ab and cd meet: cross, touch (an end on the other) or overlap along a line. Parallel
 *  segments apart don't. (Meters: anything within a millimeter counts as on the line.) */
function segmentsCross(a: XY, b: XY, c: XY, d: XY): boolean {
  const side = (p: XY, q: XY, r: XY) => {
    const v = cross(sub(q, p), sub(r, p));
    return Math.abs(v) <= 1e-3 * Math.max(1, dist(p, q)) ? 0 : Math.sign(v);
  };
  const within = (p: XY, q: XY, r: XY) =>
    Math.min(p[0], q[0]) - 1e-3 <= r[0] && r[0] <= Math.max(p[0], q[0]) + 1e-3 && Math.min(p[1], q[1]) - 1e-3 <= r[1] && r[1] <= Math.max(p[1], q[1]) + 1e-3;
  const o1 = side(a, b, c);
  const o2 = side(a, b, d);
  const o3 = side(c, d, a);
  const o4 = side(c, d, b);
  if (o1 !== o2 && o3 !== o4) return true;
  return (o1 === 0 && within(a, b, c)) || (o2 === 0 && within(a, b, d)) || (o3 === 0 && within(c, d, a)) || (o4 === 0 && within(c, d, b));
}

/** Every corner of `ring` is inside `poly` and at least `d` from each of its edges (to a
 *  millimeter): an inset whose dropped edges left it reaching outside the area fails. */
function insideBy(poly: XY[], ring: XY[], d: number): boolean {
  const toSegment = (p: XY, a: XY, b: XY) => {
    const ab = sub(b, a);
    const t = Math.max(0, Math.min(1, dot(sub(p, a), ab) / Math.max(1e-12, dot(ab, ab))));
    return dist(p, add(a, mul(ab, t)));
  };
  const inside = (p: XY) => {
    let inPoly = false;
    for (let i = 0, j = poly.length - 1; i < poly.length; j = i++) {
      const [a, b] = [poly[i], poly[j]];
      if (a[1] > p[1] !== b[1] > p[1] && p[0] < ((b[0] - a[0]) * (p[1] - a[1])) / (b[1] - a[1]) + a[0]) inPoly = !inPoly;
    }
    return inPoly;
  };
  return ring.every((p) => inside(p) && poly.every((a, i) => toSegment(p, a, poly[(i + 1) % poly.length]) >= d - 1e-3));
}

function selfIntersects(poly: XY[]): boolean {
  const n = poly.length;
  for (let i = 0; i < n; i++) {
    for (let j = i + 2; j < n; j++) {
      if (i === 0 && j === n - 1) continue; // neighbors through the closing edge
      if (segmentsCross(poly[i], poly[(i + 1) % n], poly[j], poly[(j + 1) % n])) return true;
    }
  }
  return false;
}

/** The rings inside the boundary, `spacing` apart, from the outside in, going round `turn`. */
function ringsOf(poly: XY[], s: SurveySettings, turn: RingTurn): XY[][] {
  const ccw = signedArea2(poly) > 0 ? poly : [...poly].reverse();
  const rings: XY[][] = [];
  for (let k = 0; ; k++) {
    const r = insetPolygon(ccw, s.margin + k * s.spacing);
    if (!r) break;
    rings.push(turn === "ccw" ? r : [...r].reverse());
    if (rings.reduce((a, x) => a + x.length + 1, 0) > MAX_POINTS) break;
  }
  return rings;
}

function flyRings(poly: XY[], s: SurveySettings, from: XY | null): { pts: XY[]; rings: number } {
  const rings = ringsOf(poly, s, s.turn);
  if (s.rings === "outward") rings.reverse();
  const pts: XY[] = [];
  let prev = from;
  for (const ring of rings) {
    // Join each ring where it is nearest the point before, and close it.
    let i0 = 0;
    if (prev)
      ring.forEach((p, i) => {
        if (dist(p, prev!) < dist(ring[i0], prev!)) i0 = i;
      });
    const loop = [...ring.slice(i0), ...ring.slice(0, i0)];
    pts.push(...loop, loop[0]);
    prev = loop[0];
  }
  return { pts, rings: rings.length };
}

/** How deep the polygon (counterclockwise) can be inset before nothing is left. */
function depthOf(ccw: XY[], step: number): number {
  let lo = 0;
  while (insetPolygon(ccw, lo + step)) lo += step;
  let hi = lo + step;
  for (let i = 0; i < 12; i++) {
    const mid = (lo + hi) / 2;
    if (insetPolygon(ccw, mid)) lo = mid;
    else hi = mid;
  }
  return lo;
}

/** One line winding into the polygon from its corner `start`. Each edge is flown parallel to its
 *  side, a little deeper than the edge before it: going once round adds exactly `spacing`, shared
 *  between the corners by how much each turns. So there is no jump from one turn to the next, and
 *  every pass is `spacing` inside the one before it. With many corners it is a round spiral. */
function windIn(poly: XY[], spacing: number, end: number, start: number): { pts: XY[]; depth: number } {
  const n = poly.length;
  const sign = signedArea2(poly) > 0 ? 1 : -1;
  const u = poly.map((p, i): XY => {
    const e = sub(poly[(i + 1) % n], p);
    return mul(e, 1 / Math.hypot(e[0], e[1]));
  });
  const on = (i: number, d: number): XY => add(poly[i], mul([-u[i][1] * sign, u[i][0] * sign], d));
  /** Where edge `i` at depth `di` meets edge `j` at `dj` (null: they run back along each other). */
  const meet = (i: number, di: number, j: number, dj: number): XY | null => {
    const den = cross(u[i], u[j]);
    if (Math.abs(den) < 1e-9) return dot(u[i], u[j]) > 0 ? on(j, dj) : null;
    return add(on(i, di), mul(u[i], cross(sub(on(j, dj), on(i, di)), u[j]) / den));
  };
  const next = poly.map((_, i) => (i + 1) % n);
  const prev = poly.map((_, i) => (i - 1 + n) % n);
  const turn = (i: number) => Math.max(0, sign * Math.atan2(cross(u[i], u[next[i]]), dot(u[i], u[next[i]])));
  let left = n;
  let all = poly.reduce((sum, _, i) => sum + turn(i), 0);
  const flown: { edge: number; depth: number; from: XY }[] = [];
  let at = { edge: start, depth: 0, from: poly[start] };
  while (flown.length <= MAX_POINTS) {
    const j = next[at.edge];
    const depth = at.depth + (spacing * turn(at.edge)) / all;
    const to = meet(at.edge, at.depth, j, depth);
    if (!to) break;
    if (dot(sub(to, at.from), u[at.edge]) <= 1e-6) {
      // This edge has shrunk to nothing this deep: the one before it runs on to the one after.
      const i = at.edge;
      if (--left < 3) break;
      next[prev[i]] = j;
      prev[j] = prev[i];
      all = 0;
      for (let k = j, m = 0; m < left; m++, k = next[k]) all += turn(k);
      at = flown.pop() ?? { edge: j, depth: at.depth, from: meet(prev[j], at.depth, j, at.depth) ?? on(j, at.depth) };
      continue;
    }
    flown.push(at);
    at = { edge: j, depth, from: to };
    if (depth > end) break;
  }
  return { pts: [...flown.map((f) => f.from), at.from], depth: at.depth };
}

/** A spiral over a polygon, ending where the middle is within reach. "Outward" is the same path
 *  flown backward. */
function flySpiral(poly: XY[], s: SurveySettings, from: XY | null): { pts: XY[]; rings: number } {
  const outward = s.rings === "outward";
  const ccw = insetPolygon(signedArea2(poly) > 0 ? poly : [...poly].reverse(), s.margin);
  if (!ccw) return { pts: [], rings: 0 };
  const outer = outward === (s.turn === "cw") ? ccw : [...ccw].reverse();
  const depth = depthOf(ccw, s.spacing);
  const end = Math.max(depth - s.spacing / 16, depth / 2);
  const wind = (start: number) => windIn(outer, s.spacing, end, start);
  const sign = Math.sign(signedArea2(outer));
  const convex = outer.flatMap((p, i) =>
    sign * cross(sub(p, outer[(i - 1 + outer.length) % outer.length]), sub(outer[(i + 1) % outer.length], p)) > 0 ? [i] : [],
  );
  const near = from ? convex.reduce((b, i) => (dist(outer[i], from) < dist(outer[b], from) ? i : b)) : convex[0];
  let best = wind(near);
  if (outward && from) {
    // It starts in the middle, wherever the corner it ends at puts that: at most 16 are tried (an
    // area traced from a KML can have hundreds of corners).
    const first = (w: { pts: XY[] }) => dist(w.pts[w.pts.length - 1], from);
    const step = Math.max(1, Math.ceil(convex.length / 16));
    for (let k = 0; k < convex.length; k += step) {
      const w = wind(convex[k]);
      if (first(w) < first(best)) best = w;
    }
  }
  return { pts: outward ? best.pts.reverse() : best.pts, rings: Math.max(1, Math.round(best.depth / s.spacing)) };
}

// ---------------------------------------------------------------- circles
/** Waypoints round a circle of radius `r`: enough that the straight legs stay within a tenth of
 *  the spacing of it, up to 24 (every ring is cut the same way then, so the gaps stay even). */
const pointsRound = (r: number, spacing: number) => Math.min(24, Math.max(8, Math.ceil(Math.PI / Math.acos(1 - Math.min(1, (0.1 * spacing) / r)))));

/** Rings or a spiral over a circular area, from the side nearest `from`. The spiral's radius
 *  shrinks evenly with the angle flown, by `spacing` each time round (an Archimedean spiral). */
function flyRound(center: XY, radius: number, s: SurveySettings, from: XY | null): { pts: XY[]; rings: number } {
  const outward = s.rings === "outward";
  const top = radius - s.margin;
  const inner = s.spacing / 4;
  if (top <= 0) return { pts: [], rings: 0 };
  const b0 = from ? Math.atan2(from[0] - center[0], from[1] - center[1]) : 0;
  const on = (r: number, a: number): XY => add(center, [r * Math.sin(b0 + a), r * Math.cos(b0 + a)]);
  const way = s.turn === "ccw" ? -1 : 1;
  const pts: XY[] = [];
  if (s.pattern === "spiral") {
    // Outward is flown backward, so it winds in the other way round.
    const dir = outward ? -way : way;
    const total = Math.max(0, ((top - inner) / s.spacing) * 2 * Math.PI);
    let a = 0;
    while (a < total && pts.length <= MAX_POINTS) {
      const r = top - (s.spacing * a) / (2 * Math.PI);
      pts.push(on(r, dir * a));
      a += (2 * Math.PI) / pointsRound(r, s.spacing);
    }
    pts.push(on(Math.min(top, inner), dir * total));
    return { pts: outward ? pts.reverse() : pts, rings: Math.max(1, Math.round(total / (2 * Math.PI))) };
  }
  const radii: number[] = [];
  for (let r = top; (r > inner || !radii.length) && radii.length <= MAX_POINTS; r -= s.spacing) radii.push(r);
  if (outward) radii.reverse();
  for (const r of radii) {
    const n = pointsRound(r, s.spacing);
    for (let k = 0; k <= n; k++) pts.push(on(r, (way * 2 * Math.PI * (k % n)) / n));
    if (pts.length > MAX_POINTS) break;
  }
  return { pts, rings: radii.length };
}

// ---------------------------------------------------------------- sector search
/** A sector search from the area's center: out, along the edge to the next spoke, back through the
 *  center and out the other side, and so on, ending at the center. With 3 passes over a round area
 *  it is the standard pattern: nine legs, every turn 120° and to the right when clockwise, the
 *  first along `angle`; a second search is flown turned 30° (OpenCPN's SAR manual,
 *  opencpn-manuals.github.io/main/sar; USCG Auxiliary "Sector Search"). Spokes reach the edge of
 *  whatever area is drawn, less the margin. Null: the center is outside the area (concave). */
function flySector(poly: XY[], s: SurveySettings, margin: number, circle: { center: XY; radius: number } | null): { pts: XY[]; passes: number } | null {
  const passes = SECTOR_PASSES.reduce((b, n) => (Math.abs(n - s.sectors) < Math.abs(b - s.sectors) ? n : b));
  // The centroid of the area (not of its corners: extra corners along one side don't move it).
  let c: XY = [0, 0];
  poly.forEach((p, i) => {
    const q = poly[(i + 1) % poly.length];
    c = add(c, mul(add(p, q), cross(p, q)));
  });
  c = circle?.center ?? mul(c, 1 / (3 * signedArea2(poly)));
  if (!insideBy(poly, [c], 0)) return null;
  const spoke = (k: number): XY | null => {
    const r = ((s.angle + ((s.turn === "ccw" ? -1 : 1) * k * 180) / passes) * Math.PI) / 180;
    const u: XY = [Math.sin(r), Math.cos(r)];
    // The farthest crossing: a concave area's spokes go on across a gap, as lines do.
    let far = circle?.radius ?? 0;
    if (!circle)
      poly.forEach((a, i) => {
        const e = sub(poly[(i + 1) % poly.length], a);
        const den = cross(u, e);
        if (Math.abs(den) < 1e-12) return;
        const along = cross(sub(a, c), e) / den;
        const on = cross(sub(a, c), u) / den;
        if (on >= -1e-9 && on <= 1 + 1e-9) far = Math.max(far, along);
      });
    return far > margin ? add(c, mul(u, far - margin)) : null;
  };
  const pts: XY[] = [c];
  for (let k = 0; k < passes; k++) {
    // Each pass comes out on the far side: every second pair of spokes is across the center.
    const first = k % 2 ? passes + k : k;
    const ends = [spoke(first), spoke(first + 1)];
    if (!ends[0] || !ends[1]) return { pts: [], passes: 0 };
    pts.push(ends[0], ends[1]);
  }
  pts.push(c);
  return { pts, passes };
}

// ---------------------------------------------------------------- the path
export interface SurveyPath {
  /** Waypoints in the order flown. */
  points: LatLonPair[];
  /** Lines, zigzag legs, rings or passes through the center flown. */
  passes: number;
  /** Why there is no path (too few corners, too many waypoints), or null. */
  problem: string | null;
}

/** The path that covers the survey's area. `from`: the point flown from just before it (the
 *  waypoint before it in the mission, or home), for "start nearest". `circle`: the area is this
 *  circle, and rings, spirals and sector searches follow it rather than its outline. */
export function surveyPath(area: LatLonPair[], s: SurveySettings, from: LatLonPair | null = null, circle?: SurveyCircle): SurveyPath {
  const corners = cleanArea(area);
  if (corners.length < 3) return { points: [], passes: 0, problem: t`Draw at least 3 corners` };
  if (s.pattern !== "sector" && !(s.spacing >= MIN_SPACING)) return { points: [], passes: 0, problem: t`Spacing must be at least ${MIN_SPACING} m` };
  const f = frameAt(corners);
  const poly = corners.map(f.toXY);
  if (Math.abs(signedArea2(poly)) < 1e-6) return { points: [], passes: 0, problem: t`The area has no size` };
  const fromXY = from ? f.toXY(from) : null;
  const margin = Math.max(0, s.margin);
  const overshoot = Math.max(0, s.overshoot);
  const round = circle ? { center: f.toXY([circle.lat, circle.lon]), radius: circle.radius } : null;
  let pts: XY[];
  let passes: number;
  if (isRings(s.pattern)) {
    const own = { ...s, margin };
    const r = round ? flyRound(round.center, round.radius, own, fromXY) : (s.pattern === "spiral" ? flySpiral : flyRings)(poly, own, fromXY);
    pts = r.pts;
    passes = r.rings;
  } else if (s.pattern === "sector") {
    const r = flySector(poly, s, margin, round);
    if (!r) return { points: [], passes: 0, problem: t`The area's center is outside it: draw an area that surrounds its center` };
    pts = r.pts;
    passes = r.passes;
  } else {
    const g = surveyGrid(poly, s);
    if (!g) return tooMany();
    const zigzag = s.pattern === "zigzag";
    const skipping = (grid: Grid, fromHigh: boolean, reverse: boolean) => flyGrid(grid, fromHigh, reverse, Math.min(Math.max(0, s.skip), MAX_SKIP));
    pts = flyFrom(g, s.start, fromXY, zigzag ? flyZigzag : skipping);
    passes = zigzag ? Math.max(0, pts.length - 1) : g.lines.length;
    if (s.pattern === "crosshatch") {
      const g2 = lineGrid(poly, s.angle + 90, s.spacing, margin, overshoot);
      if (!g2) return tooMany();
      pts = [...pts, ...flyFrom(g2, "auto", pts[pts.length - 1] ?? fromXY, skipping)];
      passes += g2.lines.length;
    }
  }
  if (pts.length > MAX_POINTS) return tooMany();
  if (!pts.length) return { points: [], passes: 0, problem: t`Nothing fits inside the area: lower the edge margin` };
  return { points: pts.map(f.toLatLon), passes, problem: null };
}

const tooMany = (): SurveyPath => ({ points: [], passes: 0, problem: t`Over ${MAX_POINTS} waypoints: widen the spacing` });

/** The grid's four start corners as compass points of the area ("NW", "SE"…), in `SurveyStart`
 *  order, for naming them in the editor; empty when there are no lines. */
export function startCornerNames(area: LatLonPair[], s: SurveySettings): string[] {
  const corners = cleanArea(area);
  if (corners.length < 3 || !isGrid(s.pattern) || !(s.spacing >= MIN_SPACING)) return [];
  const f = frameAt(corners);
  const g = surveyGrid(corners.map(f.toXY), s);
  if (!g) return [];
  const names = [
    t({ message: "N", context: "compass point" }),
    t({ message: "NE", context: "compass point" }),
    t({ message: "E", context: "compass point" }),
    t({ message: "SE", context: "compass point" }),
    t({ message: "S", context: "compass point" }),
    t({ message: "SW", context: "compass point" }),
    t({ message: "W", context: "compass point" }),
    t({ message: "NW", context: "compass point" }),
  ];
  // The frame's origin is the area's center.
  return lineCorners(g).map(({ start: [x, y] }) => names[Math.round((((Math.atan2(x, y) * 180) / Math.PI + 360) % 360) / 45) % 8]);
}

/** Degrees true of the area's longest edge (lines along it need the fewest turns). */
export function longestEdgeAngle(area: LatLonPair[]): number | null {
  const corners = cleanArea(area);
  if (corners.length < 2) return null;
  const f = frameAt(corners);
  const poly = corners.map(f.toXY);
  let best = -1;
  let angle = 0;
  poly.forEach((p, i) => {
    const q = poly[(i + 1) % poly.length];
    const d = dist(p, q);
    if (d > best) {
      best = d;
      angle = ((Math.atan2(q[0] - p[0], q[1] - p[1]) * 180) / Math.PI + 360) % 180;
    }
  });
  return Math.round(angle * 10) / 10;
}

// ---------------------------------------------------------------- mission items
const CAM_TRIGG_DIST = 206;
const NAV_WAYPOINT = 16;

/**
 * The survey as mission items: a waypoint per path point, and with a camera distance
 * DO_SET_CAM_TRIGG_DIST right after the first waypoint and DO_SET_CAM_TRIGG_DIST 0 after the last.
 * ArduPilot runs a DO command once the NAV command before it is done ("CONDITION and DO commands
 * are associated with the preceding NAV command"), so the camera starts as the first pass is
 * flown and stops once the last waypoint is reached; "Providing a distance of zero will stop the
 * camera shutter from being triggered", and Mission Planner's Survey (Grid) also ends with it at 0
 * (ardupilot.org/plane/docs/common-mavlink-mission-command-messages-mav_cmd.html,
 * ardupilot.org/planner/docs/common-camera-control-and-auto-missions-in-mission-planner.html).
 * `waypoint` makes a waypoint with the plan's creation defaults (WP radius).
 */
export function surveyItems(points: LatLonPair[], s: SurveySettings, family: Family, waypoint: (lat: number, lon: number) => MissionItem): MissionItem[] {
  const items: MissionItem[] = points.map(([lat, lon]) => ({ ...waypoint(lat, lon), command: NAV_WAYPOINT, frame: s.frame, z: s.alt }));
  if (s.camDist > 0 && items.length) {
    const cam = (d: number): MissionItem =>
      setField(
        { command: CAM_TRIGG_DIST, frame: s.frame, param1: 0, param2: 0, param3: 0, param4: 0, x: 0, y: 0, z: 0, autocontinue: true },
        "distance",
        d,
        family,
      );
    items.splice(1, 0, cam(s.camDist));
    items.push(cam(0));
  }
  return items;
}
