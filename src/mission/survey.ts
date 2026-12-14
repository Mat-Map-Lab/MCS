// Survey (area coverage) patterns for PLAN: the path that covers a polygon, as lawnmower lines,
// a crosshatch (lines, then lines at 90°) or concentric rings, and the mission items that fly it.
// Pure geometry, no store: surveyStore.ts keeps the surveys and their waypoints in the mission.
//
// Worked in a flat local frame (meters east / north of the area's center): fine for the size of an
// area a vehicle surveys. Lines cut a concave area where it is crossed and are flown end to end
// across any gap, like Mission Planner's Survey (Grid), which "does not do island detection"
// (ardupilot.org/planner/docs/common-planning-a-mission-with-waypoints-and-events.html).
import type { MissionItem } from "../core/types";
import { type Family, setField } from "./catalog";
import { unwrapLon, wrapLon } from "./greatCircle";

/** [lat, lon] in degrees, as KML shapes keep them. */
export type LatLonPair = [number, number];

export type SurveyPattern = "lines" | "crosshatch" | "concentric";
/** Concentric rings: flown from the boundary in, or from the middle out. */
export type RingOrder = "inward" | "outward";
/** Direction around each ring, as seen on the map. */
export type RingTurn = "cw" | "ccw";
/** Where lines start: next to the waypoint before the survey, or one of the four corners of the
 *  grid (0-3, see `lineCorners`). */
export type SurveyStart = "auto" | 0 | 1 | 2 | 3;

export interface SurveySettings {
  pattern: SurveyPattern;
  /** Distance between lines / rings (m). */
  spacing: number;
  /** Direction of the lines, degrees true (0 = flown north / south). Crosshatch adds angle + 90. */
  angle: number;
  /** Lines go on past the area's edge by this much at each end (m), to turn outside it. */
  overshoot: number;
  /** The first line / ring is this far inside the boundary (m); 0 = on it. */
  margin: number;
  start: SurveyStart;
  rings: RingOrder;
  turn: RingTurn;
  /** Waypoint altitude (m) in `frame` (MAV_FRAME: 3 relative, 0 absolute, 10 terrain). */
  alt: number;
  frame: number;
  /** DO_SET_CAM_TRIGG_DIST distance (m) for the survey; 0 = no camera commands. */
  camDist: number;
}

export interface Survey {
  id: number;
  name: string;
  /** The area's corners, in order (not closed: the last joins the first). */
  area: LatLonPair[];
  settings: SurveySettings;
}

/** Settings of a new survey (altitude and frame come from the plan's defaults). */
export function defaultSettings(alt: number, frame: number): SurveySettings {
  return { pattern: "lines", spacing: 30, angle: 0, overshoot: 0, margin: 0, start: "auto", rings: "inward", turn: "cw", alt, frame, camDist: 0 };
}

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

function flyGrid(g: Grid, fromHigh: boolean, reverse: boolean): XY[] {
  const lines = fromHigh ? [...g.lines].reverse() : g.lines;
  const pts: XY[] = [];
  lines.forEach((l, k) => {
    const flip = (k % 2 === 1) !== reverse;
    const a = at(g, l.u0, l.v);
    const b = at(g, l.u1, l.v);
    pts.push(...(flip ? [b, a] : [a, b]));
  });
  return pts;
}

/** Fly `g` starting at the corner nearest `from` (or corner `start`). */
function flyFrom(g: Grid, start: SurveyStart, from: XY | null): XY[] {
  const corners = lineCorners(g);
  if (!corners.length) return [];
  let c = corners[0];
  if (start !== "auto") c = corners[start] ?? c;
  else if (from) c = corners.reduce((best, x) => (dist(x.start, from) < dist(best.start, from) ? x : best));
  return flyGrid(g, c.fromHigh, c.reverse);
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
    Math.min(p[0], q[0]) - 1e-3 <= r[0] && r[0] <= Math.max(p[0], q[0]) + 1e-3 &&
    Math.min(p[1], q[1]) - 1e-3 <= r[1] && r[1] <= Math.max(p[1], q[1]) + 1e-3;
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

function flyRings(poly: XY[], s: SurveySettings, from: XY | null): { pts: XY[]; rings: number } {
  const ccw = signedArea2(poly) > 0 ? poly : [...poly].reverse();
  const rings: XY[][] = [];
  for (let k = 0; ; k++) {
    const r = insetPolygon(ccw, s.margin + k * s.spacing);
    if (!r) break;
    rings.push(s.turn === "ccw" ? r : [...r].reverse());
    if (rings.reduce((a, x) => a + x.length + 1, 0) > MAX_POINTS) break;
  }
  if (s.rings === "outward") rings.reverse();
  const pts: XY[] = [];
  let prev = from;
  for (const ring of rings) {
    // Join each ring where it is nearest the point before, and close it.
    let i0 = 0;
    if (prev) ring.forEach((p, i) => { if (dist(p, prev!) < dist(ring[i0], prev!)) i0 = i; });
    const loop = [...ring.slice(i0), ...ring.slice(0, i0)];
    pts.push(...loop, loop[0]);
    prev = loop[0];
  }
  return { pts, rings: rings.length };
}

// ---------------------------------------------------------------- the path
export interface SurveyPath {
  /** Waypoints in the order flown. */
  points: LatLonPair[];
  /** Lines or rings flown. */
  passes: number;
  /** Why there is no path (too few corners, too many waypoints), or null. */
  problem: string | null;
}

/** The path that covers the survey's area. `from`: the point flown from just before it (the
 *  waypoint before it in the mission, or home), for "start nearest". */
export function surveyPath(area: LatLonPair[], s: SurveySettings, from: LatLonPair | null = null): SurveyPath {
  const corners = cleanArea(area);
  if (corners.length < 3) return { points: [], passes: 0, problem: "Draw at least 3 corners" };
  if (!(s.spacing >= MIN_SPACING)) return { points: [], passes: 0, problem: `Spacing must be at least ${MIN_SPACING} m` };
  const f = frameAt(corners);
  const poly = corners.map(f.toXY);
  if (Math.abs(signedArea2(poly)) < 1e-6) return { points: [], passes: 0, problem: "The area has no size" };
  const fromXY = from ? f.toXY(from) : null;
  const margin = Math.max(0, s.margin);
  const overshoot = Math.max(0, s.overshoot);
  let pts: XY[];
  let passes: number;
  if (s.pattern === "concentric") {
    const r = flyRings(poly, { ...s, margin }, fromXY);
    pts = r.pts;
    passes = r.rings;
  } else {
    const g = lineGrid(poly, s.angle, s.spacing, margin, overshoot);
    if (!g) return tooMany();
    pts = flyFrom(g, s.start, fromXY);
    passes = g.lines.length;
    if (s.pattern === "crosshatch") {
      const g2 = lineGrid(poly, s.angle + 90, s.spacing, margin, overshoot);
      if (!g2) return tooMany();
      pts = [...pts, ...flyFrom(g2, "auto", pts[pts.length - 1] ?? fromXY)];
      passes += g2.lines.length;
    }
  }
  if (pts.length > MAX_POINTS) return tooMany();
  if (!pts.length) return { points: [], passes: 0, problem: "Nothing fits inside the area: lower the edge margin" };
  return { points: pts.map(f.toLatLon), passes, problem: null };
}

const tooMany = (): SurveyPath => ({ points: [], passes: 0, problem: `Over ${MAX_POINTS} waypoints: widen the spacing` });

/** The grid's four start corners as compass points of the area ("NW", "SE"…), in `SurveyStart`
 *  order, for naming them in the editor; empty when there are no lines. */
export function startCornerNames(area: LatLonPair[], s: SurveySettings): string[] {
  const corners = cleanArea(area);
  if (corners.length < 3 || !(s.spacing >= MIN_SPACING)) return [];
  const f = frameAt(corners);
  const g = lineGrid(corners.map(f.toXY), s.angle, s.spacing, Math.max(0, s.margin), Math.max(0, s.overshoot));
  if (!g) return [];
  const names = ["N", "NE", "E", "SE", "S", "SW", "W", "NW"];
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
      angle = (((Math.atan2(q[0] - p[0], q[1] - p[1]) * 180) / Math.PI) + 360) % 180;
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
export function surveyItems(
  points: LatLonPair[],
  s: SurveySettings,
  family: Family,
  waypoint: (lat: number, lon: number) => MissionItem,
): MissionItem[] {
  const items: MissionItem[] = points.map(([lat, lon]) => ({ ...waypoint(lat, lon), command: NAV_WAYPOINT, frame: s.frame, z: s.alt }));
  if (s.camDist > 0 && items.length) {
    const cam = (d: number): MissionItem =>
      setField({ command: CAM_TRIGG_DIST, frame: s.frame, param1: 0, param2: 0, param3: 0, param4: 0, x: 0, y: 0, z: 0, autocontinue: true }, "distance", d, family);
    items.splice(1, 0, cam(s.camDist));
    items.push(cam(0));
  }
  return items;
}
