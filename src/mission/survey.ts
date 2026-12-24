// Survey (area coverage) patterns for PLAN: the path that covers a polygon, as lawnmower lines,
// a crosshatch (lines, then lines at 90°), a zigzag (diagonal legs from side to side), concentric
// rings, a spiral, a sector or an expanding square search, or along a line, and the mission items that fly it.
// Pure geometry, no store: surveyStore.ts keeps the surveys and their waypoints in the mission.
//
// Worked in a flat local frame (meters east / north of the area's center): fine for the size of an
// area a vehicle surveys. Lines cut a concave area where it is crossed and are flown end to end
// across any gap, like Mission Planner's Survey (Grid), which "does not do island detection"
// (ardupilot.org/planner/docs/common-planning-a-mission-with-waypoints-and-events.html).
import { t } from "@lingui/core/macro";
import type { MissionItem, RingOrder, RingTurn, Survey, SurveyCircle, SurveyLine, SurveyPattern, SurveySettings } from "../core/types";
import { type Family, PLANE, setField } from "./catalog";
import { loiterRadiusFlown } from "./fallbacks";
import { unwrapLon, wrapLon } from "./greatCircle";
import { entryWaypoint, tangentPoint } from "./tangentEntry";

/** [lat, lon] in degrees, as KML shapes keep them. */
export type LatLonPair = [number, number];

// A survey and its settings are kept in .mission files: their types come from Rust
// (crates/mcs-mission/src/missionfile.rs).
export type { RingOrder, RingTurn, Survey, SurveyCircle, SurveyLine, SurveyPattern, SurveySettings };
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
    speed: 0,
    driftSpeed: 0,
    driftDir: 0,
    alt,
    frame,
    camDist: 0,
    laps: 1,
    tangentEntry: false,
    loiterTurns: false,
    turnRadius: 0,
  };
}

/** Patterns flown on a grid of lines (angle, overshoot, start corner). */
export const isGrid = (p: SurveyPattern) => p === "lines" || p === "crosshatch" || p === "zigzag";
/** Patterns made of rings inside the boundary (direction, in or out). */
export const isRings = (p: SurveyPattern) => p === "concentric" || p === "spiral";
/** Searches from a center, which can drift while they are flown. */
export const isSearch = (p: SurveyPattern) => p === "sector" || p === "square";
/** Whether a survey can fly a pattern: loops go along a line; crosshatch and rings cover an area. */
export const fliesPattern = (v: Pick<Survey, "line">, p: SurveyPattern) => (v.line ? p !== "crosshatch" && !isRings(p) : !onLineOnly(p));
/** Patterns flown only along a line. */
export const onLineOnly = (p: SurveyPattern) => p === "loops" || isLoiterTrack(p);
/** A racetrack or figure 8: a loiter at each end of the line, lapped (racetrackItems). */
export const isLoiterTrack = (p: SurveyPattern) => p === "racetrack" || p === "figure8";
/** Line patterns started from either end only (not a side): loops, a racetrack, a figure 8. */
export const endsOnly = onLineOnly;
/** Most lines skipped between passes. */
export const MAX_SKIP = 20;
/** Most laps of a racetrack the editor takes (-1 = forever). */
export const MAX_LAPS = 1000;
/** Largest `turnRadius` the editor takes (m): ArduPlane's largest loiter. */
export const MAX_TURN_RADIUS = 2550;
/** Smallest: ArduPlane flies its WP_LOITER_RAD for a radius of 1 m or less. */
export const MIN_TURN_RADIUS = 2;
/** A circle `r` m in radius a LOITER_TURNS can fly, as ArduPlane keeps its radius, no tighter than
 *  `tightest` m. */
export const loiterFlies = (r: number, tightest = MIN_TURN_RADIUS) => r < MAX_TURN_RADIUS + 10 && loiterRadiusFlown(Math.floor(r + 1e-6)) >= tightest;
/** Laps flown until the pilot takes over: -1, as a DO_JUMP's repeat. */
export const lapsForever = (laps: number) => laps < 0;
/** Laps that need a DO_JUMP: more than one, or forever. 0 skips it, as a DO_JUMP's repeat 0 does:
 *  once round, as 1. */
export const lapsJump = (laps: number) => laps > 1 || lapsForever(laps);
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

/** Width of a new survey line's strip, and the widths accepted (m). */
export const DEFAULT_WIDTH = 100;
export const MIN_WIDTH = 1;
export const MAX_WIDTH = 100_000;

/** The points a survey's area is dragged by on the maps: its corners, a line's points, or a
 *  circle's center and the point east of it on its edge (`moveCorner` in surveyStore.ts takes the same numbers). */
export function surveyHandles(v: Pick<Survey, "area" | "circle" | "line">): LatLonPair[] {
  if (v.line) return v.line.points;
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

// ---------------------------------------------------------------- lines to follow
/** The line without points on top of each other. */
const cleanLine = (line: XY[]) => line.filter((p, i) => !i || dist(p, line[i - 1]) > 0.01);

/** The line moved sideways by `d` (positive: to its left). A stretch too short to turn inside a
 *  bend is left out, and a very sharp bend is flown round with two corners on its outside. */
function offsetLine(line: XY[], d: number): XY[] {
  let edges = line.slice(1).map((q, i) => {
    const e = sub(q, line[i]);
    const u = mul(e, 1 / Math.hypot(e[0], e[1]));
    const side = mul([-u[1], u[0]], d);
    return { a: add(line[i], side), b: add(q, side), u };
  });
  for (;;) {
    const ends = edges.map((e) => ({ from: e.a, to: e.b }));
    for (let i = 1; i < edges.length; i++) {
      const [p, q] = [edges[i - 1], edges[i]];
      const den = cross(p.u, q.u);
      const outside = den * d < 0 || Math.abs(den) < 1e-9;
      if (dot(p.u, q.u) < -0.5 && outside) {
        ends[i - 1].to = add(p.b, mul(p.u, Math.abs(d)));
        ends[i].from = sub(q.a, mul(q.u, Math.abs(d)));
      } else {
        const x = Math.abs(den) < 1e-9 ? q.a : add(p.a, mul(p.u, cross(sub(q.a, p.a), q.u) / den));
        ends[i - 1].to = x;
        ends[i].from = x;
      }
    }
    const turned = edges.length > 1 ? edges.findIndex((e, i) => dot(sub(ends[i].to, ends[i].from), e.u) <= 0) : -1;
    if (turned < 0) return cleanLine(ends.flatMap((e) => [e.from, e.to]));
    edges = edges.filter((_, i) => i !== turned);
  }
}

/** The point `m` meters along the line and the direction there; before its start or past its end,
 *  straight on. */
function alongLine(line: XY[], m: number): { p: XY; u: XY } {
  let left = m;
  for (let i = 1; ; i++) {
    const e = sub(line[i], line[i - 1]);
    const len = Math.hypot(e[0], e[1]);
    const u = mul(e, 1 / len);
    if (left <= len || i === line.length - 1) return { p: add(line[i - 1], mul(u, left)), u };
    left -= len;
  }
}
const left90 = (u: XY): XY => [-u[1], u[0]];
const lengthOf = (line: XY[]) => line.reduce((sum, p, i) => (i ? sum + dist(line[i - 1], p) : 0), 0);

/** The outline of the strip along a line (its points themselves until it has two apart). */
export function lineArea(l: SurveyLine): LatLonPair[] {
  if (l.points.length < 2) return l.points;
  const f = frameAt(l.points);
  const line = cleanLine(l.points.map(f.toXY));
  if (line.length < 2) return l.points.slice(0, 1);
  return [...offsetLine(line, l.width / 2), ...offsetLine(line, -l.width / 2).reverse()].map(f.toLatLon);
}

/** One end of a racetrack or figure 8, or one loop: the loiter's center and the waypoint on its circle it is
 *  entered at. */
interface LoiterStop {
  center: XY;
  entry: XY;
  /** Where its loiter is left, on its circle: the next leg's start. */
  exit: XY;
  /** Its loiter's turns, from the entry round to the exit (a racetrack's half turn). */
  turns: number;
  /** Its loiter's way round: 1 clockwise, -1 counter-clockwise. */
  hand: 1 | -1;
  /** The waypoints after its turn, on the bends of the leg to the other end. */
  via: XY[];
}

/** Points round `c` (radius `r`) from `from` to `to`, `hand`'s way (clockwise: angles going
 *  down), past `from`, `to` included. */
function arcXY(c: XY, r: number, from: XY, to: XY, hand: 1 | -1): XY[] {
  const a0 = Math.atan2(from[1] - c[1], from[0] - c[0]);
  const a1 = Math.atan2(to[1] - c[1], to[0] - c[0]);
  const sweep = (((hand === 1 ? a0 - a1 : a1 - a0) % (2 * Math.PI)) + 2 * Math.PI) % (2 * Math.PI) || 2 * Math.PI;
  const n = Math.max(2, Math.ceil((pointsRound(r, r) * sweep) / (2 * Math.PI)));
  return Array.from({ length: n }, (_, k) => {
    const th = a0 - (hand * sweep * (k + 1)) / n;
    return add(c, [r * Math.cos(th), r * Math.sin(th)]);
  });
}

/** Turns round a loiter from `entry` to `exit`, `hand`'s way: a little less than the arc (rounded
 *  down to 0.01), so the turns end just before the exit and the plane leaves there ("continue to
 *  loiter until heading points to next nav waypoint"). */
function turnsBetween(c: XY, entry: XY, exit: XY, hand: 1 | -1): number {
  const a0 = Math.atan2(entry[1] - c[1], entry[0] - c[0]);
  const a1 = Math.atan2(exit[1] - c[1], exit[0] - c[0]);
  const arc = ((((hand === 1 ? a0 - a1 : a1 - a0) % (2 * Math.PI)) + 2 * Math.PI) % (2 * Math.PI)) / (2 * Math.PI);
  return Math.max(0.01, Math.floor(arc * 100 + 1e-6) / 100);
}

/**
 * A racetrack along the line, between its two ends (in the order flown): a half turn round each
 * end, `r` across, joined by legs that follow the line `r` to either side of it, with a waypoint
 * at each bend (a straight line has none). Going from end A to B the leg runs on the side the turn
 * keeps away from the center (left of the way flown, clockwise), back on the other, so each leg
 * meets its end along the line's last stretch there: the end is entered on its circle going round
 * the loiter's way, at the entry waypoint, and left half a turn later along the next leg's first
 * stretch. `pts`: what is drawn, from A's entry.
 */
function racetrackXY(way: XY[], radius: number, turn: RingTurn): { pts: XY[]; loiters: LoiterStop[] } {
  const r = loiterRadiusFlown(radius);
  const [a, b] = [way[0], way[way.length - 1]];
  if (way.length < 2 || lengthOf(way) < 0.01 || !(r > 0)) return { pts: [], loiters: [] };
  const hand = turn === "ccw" ? -1 : 1;
  // Each leg moved to the left of its way (clockwise; right counter-clockwise).
  const out = offsetLine(way, hand * r);
  const back = offsetLine([...way].reverse(), hand * r);
  // Each leg must start and end on its loiters' circles, where it touches them: a bend too sharp
  // or too near an end for the radius takes away the leg's own first or last stretch (offsetLine).
  const beside = (p: XY, a: XY, b: XY) => dist(p, add(a, mul(left90(mul(sub(b, a), 1 / dist(a, b))), hand * r))) < 0.01;
  const touches = (leg: XY[], along: XY[]) => {
    const [p, q, y, z] = [along[0], along[1], along[along.length - 2], along[along.length - 1]];
    return leg.length >= 2 && beside(leg[0], p, q) && beside(leg[leg.length - 1], z, add(z, sub(z, y)));
  };
  if (!touches(out, way) || !touches(back, [...way].reverse())) return { pts: [], loiters: [] };
  // Half a turn round `c` from `from`, the turn's way (clockwise: angles going down).
  const n = Math.ceil(pointsRound(r, r) / 2);
  const half = (c: XY, from: XY): XY[] => {
    const a0 = Math.atan2(from[1] - c[1], from[0] - c[0]);
    return Array.from({ length: n }, (_, k) => {
      const th = a0 - (hand * Math.PI * (k + 1)) / n;
      return add(c, [r * Math.cos(th), r * Math.sin(th)]);
    });
  };
  const loiters: LoiterStop[] = [
    { center: a, entry: back[back.length - 1], exit: out[0], turns: 0.5, hand, via: out.slice(1, -1) },
    { center: b, entry: out[out.length - 1], exit: back[0], turns: 0.5, hand, via: back.slice(1, -1) },
  ];
  const [la, lb] = loiters;
  const pts = [la.entry, ...half(a, la.entry), ...la.via, lb.entry, ...half(b, lb.entry), ...lb.via, la.entry];
  return { pts, loiters };
}

/**
 * A figure 8 between the line's two ends (in the order flown): a loiter round each, the first the
 * turn's way, the second the other way, joined by the two lines that touch both circles and cross
 * between them (inner tangents: none unless the ends are more than 2r apart). Each loiter is entered
 * where the leg in touches it and left, round its far side, where the leg out does. `pts`: what is
 * drawn, from A's entry.
 */
function figure8XY(way: XY[], radius: number, turn: RingTurn): { pts: XY[]; loiters: LoiterStop[] } {
  const r = loiterRadiusFlown(radius);
  const [a, b] = [way[0], way[way.length - 1]];
  const d = sub(b, a);
  const len = Math.hypot(d[0], d[1]);
  if (!(r > 0) || !(len > 2 * r + 0.01)) return { pts: [], loiters: [] };
  const ha: 1 | -1 = turn === "ccw" ? -1 : 1;
  const hb = -ha as 1 | -1;
  const left = (th: number): XY => [-Math.sin(th), Math.cos(th)];
  // The leg from one circle to the other (tangentEntry.tangentPoint's working): its way at the angle
  // of the centers' line less asin(k / distance), k = hand_from r - hand_to r; each tangent point
  // hand r to the left of it from its center.
  const leg = (from: XY, hf: 1 | -1, to: XY, ht: 1 | -1): [XY, XY] => {
    const dd = sub(to, from);
    const th = Math.atan2(dd[1], dd[0]) - Math.asin(((hf - ht) * r) / len);
    return [add(from, mul(left(th), hf * r)), add(to, mul(left(th), ht * r))];
  };
  const [exitA, entryB] = leg(a, ha, b, hb);
  const [exitB, entryA] = leg(b, hb, a, ha);
  const loiters: LoiterStop[] = [
    { center: a, entry: entryA, exit: exitA, turns: turnsBetween(a, entryA, exitA, ha), hand: ha, via: [] },
    { center: b, entry: entryB, exit: exitB, turns: turnsBetween(b, entryB, exitB, hb), hand: hb, via: [] },
  ];
  const pts = [entryA, ...arcXY(a, r, entryA, exitA, ha), entryB, ...arcXY(b, r, entryB, exitB, hb), entryA];
  return { pts, loiters };
}

/** Lines, a zigzag, loops, a racetrack or a figure 8 along a line, `wide` across. `start` as in `SurveySettings`.
 *  `lead`: the bends flown before the first of `loiters` (loops). */
function flyLine(
  line: XY[],
  s: SurveySettings,
  wide: number,
  start: number,
): { pts: XY[]; passes: number; loiters?: LoiterStop[]; lead?: XY[]; lines?: XY[][] } {
  const way = start & 2 ? [...line].reverse() : line;
  // Side 0 is the line's own left, whichever end it is flown from.
  const side = (start & 1 ? -1 : 1) * (start & 2 ? -1 : 1);
  const left = (u: XY, d: number): XY => mul([-u[1], u[0]], d);
  const length = lengthOf(line);
  if (s.pattern === "zigzag") {
    const n = Math.max(1, Math.round((2 * length) / s.spacing));
    if (n > MAX_POINTS) return { pts: [], passes: Infinity };
    const pts = Array.from({ length: n + 1 }, (_, k) => {
      const { p, u } = alongLine(way, (k * length) / n);
      return add(p, left(u, ((k % 2 ? -side : side) * wide) / 2));
    });
    return { pts, passes: n };
  }
  if (isLoiterTrack(s.pattern)) {
    const rt = (s.pattern === "figure8" ? figure8XY : racetrackXY)(way, wide / 2, s.turn);
    return { pts: rt.pts, passes: s.laps, loiters: rt.loiters };
  }
  if (s.pattern === "loops") {
    // Flown along one edge of the strip; every `spacing` a full circle across to the other edge.
    // `pts` flies them by waypoints; a plane's are loiters (loopItems).
    const r = wide / 2;
    const hand = s.turn === "ccw" ? -1 : 1;
    const n = Math.floor(length / s.spacing + 1e-9) + 1;
    const round = pointsRound(r, r);
    if (n * round > MAX_POINTS) return { pts: [], passes: Infinity };
    const first = (length - (n - 1) * s.spacing) / 2;
    const at = Array.from({ length: n }, (_, k) => first + k * s.spacing);
    const steps: { m: number; pts: XY[]; center?: XY }[] = at.map((m) => {
      const { p, u } = alongLine(way, m);
      const out = left(u, hand * r);
      return {
        m,
        center: p,
        pts: Array.from({ length: round + 1 }, (_, k) => {
          const a = (-hand * 2 * Math.PI * (k % round)) / round;
          return add(p, [out[0] * Math.cos(a) - out[1] * Math.sin(a), out[0] * Math.sin(a) + out[1] * Math.cos(a)]);
        }),
      };
    });
    // The line's bends, on the same edge, except one that a loop is too close to.
    let m = 0;
    for (let i = 1; i < way.length - 1; i++) {
      m += dist(way[i - 1], way[i]);
      const [a, b] = [sub(way[i], way[i - 1]), sub(way[i + 1], way[i])];
      const [ua, ub] = [mul(a, 1 / Math.hypot(...a)), mul(b, 1 / Math.hypot(...b))];
      const mid = add(ua, ub);
      const len = Math.hypot(...mid);
      if (len < 0.2) continue; // turning back on itself: the loops themselves lead round
      const reach = (r * Math.abs(cross(ua, ub))) / (1 + dot(ua, ub));
      if (at.some((x) => Math.abs(x - m) <= reach + 0.01)) continue;
      steps.push({ m, pts: [add(way[i], left(mul(mid, 1 / len), hand * Math.min(2 * r, (2 * r) / len)))] });
    }
    steps.sort((a, b) => a.m - b.m);
    const lead: XY[] = [];
    const loiters: LoiterStop[] = [];
    for (const { center, pts } of steps) {
      if (center) loiters.push({ center, entry: pts[0], exit: pts[0], turns: 1, hand, via: [] });
      else (loiters[loiters.length - 1]?.via ?? lead).push(...pts);
    }
    return { pts: steps.flatMap((x) => x.pts), passes: n, loiters, lead };
  }
  const n = Math.floor(wide / s.spacing + 1e-9) + 1;
  if (n > MAX_POINTS) return { pts: [], passes: Infinity };
  const over = Math.max(0, s.overshoot);
  const lines = lineOrder(n, Math.min(Math.max(0, s.skip), MAX_SKIP)).map((k, i) => {
    const pass = offsetLine(way, side * ((n - 1) / 2 - k) * s.spacing);
    const [a, b] = [pass[0], pass[pass.length - 1]];
    pass[0] = sub(a, mul(alongLine(pass, 0).u, over));
    pass[pass.length - 1] = add(b, mul(alongLine(pass, Infinity).u, over));
    return i % 2 ? pass.reverse() : pass;
  });
  return { pts: lines.flat(), passes: n, lines };
}

// ---------------------------------------------------------------- drift
/** A search's waypoints moved with its drifting center: each to where its place in the pattern is
 *  by the time the vehicle gets there, flying straight at `speed`. The center is where it was
 *  drawn when the search starts (at the first waypoint). `moved`: how far it has gone after it
 *  drifted `m` meters. `drift` is slower than `speed`. `far`: the search is flown again and again
 *  until the center has drifted that far; it stays there while the last one is finished. */
function driftWith(pattern: XY[], speed: number, drift: number, moved: (m: number) => XY, far?: number): { pts: XY[]; runs: number } {
  let t = 0;
  let at = pattern[0];
  const pts = [at];
  // A pattern that ends on its center goes straight on into the next.
  const closed = dist(pattern[0], pattern[pattern.length - 1]) < 1e-6;
  const place = (m: number) => moved(far === undefined ? m : Math.min(m, far));
  for (let run = 1; ; run++) {
    for (let i = run === 1 || closed ? 1 : 0; i < pattern.length; i++) {
      const then = (dt: number) => add(pattern[i], place(drift * (t + dt)));
      // The center can't outrun the vehicle, so there is one time at which both are there.
      let lo = 0;
      let hi = dist(then(0), at) / (speed - drift);
      for (let k = 0; k < 50; k++) {
        const mid = (lo + hi) / 2;
        if (speed * mid < dist(then(mid), at)) lo = mid;
        else hi = mid;
      }
      at = then(hi);
      t += hi;
      pts.push(at);
    }
    if (far === undefined || drift * t >= far - 1e-6 || pts.length > MAX_POINTS) return { pts, runs: run };
  }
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

// ---------------------------------------------------------------- searches from the center
/** The centroid of the area (not of its corners: extra corners along one side don't move it). */
function centroid(poly: XY[]): XY {
  let c: XY = [0, 0];
  poly.forEach((p, i) => {
    const q = poly[(i + 1) % poly.length];
    c = add(c, mul(add(p, q), cross(p, q)));
  });
  return mul(c, 1 / (3 * signedArea2(poly)));
}

/** An expanding square search from the area's center: legs of 1, 1, 2, 2, 3, 3… spacings, the
 *  first along `angle`, each turn 90° (to the right when clockwise, the standard: USCG Auxiliary
 *  "Expanding Square Search"). It ends where a leg would leave the area (or come within `margin`
 *  of its edge), after the part of that leg that fits. Null: the center is outside the area. */
function flySquare(poly: XY[], s: SurveySettings, margin: number, circle: { center: XY; radius: number } | null): { pts: XY[]; legs: number } | null {
  const c = circle?.center ?? centroid(poly);
  if (!insideBy(poly, [c], 0)) return null;
  /** The leg stays inside, `margin` from the edge (`a` does already). */
  const fits = (a: XY, b: XY): boolean => {
    if (circle) return dist(b, c) <= circle.radius - margin + 1e-3;
    if (!insideBy(poly, [b], margin)) return false;
    const ab = sub(b, a);
    return poly.every((p, i) => {
      const e = sub(poly[(i + 1) % poly.length], p);
      // An edge crossing the leg, or a corner that reaches in too close to it.
      if (cross(ab, sub(p, a)) * cross(ab, sub(add(p, e), a)) < 0 && cross(e, sub(a, p)) * cross(e, sub(b, p)) < 0) return false;
      const k = Math.max(0, Math.min(1, dot(sub(p, a), ab) / dot(ab, ab)));
      return dist(p, add(a, mul(ab, k))) >= margin - 1e-3;
    });
  };
  const pts: XY[] = [c];
  if (circle ? circle.radius < margin : !insideBy(poly, [c], margin)) return { pts: [], legs: 0 };
  for (let k = 0; pts.length <= MAX_POINTS; k++) {
    const r = ((s.angle + (s.turn === "ccw" ? -90 : 90) * (k % 4)) * Math.PI) / 180;
    const u: XY = [Math.sin(r), Math.cos(r)];
    const a = pts[pts.length - 1];
    const full = s.spacing * (Math.floor(k / 2) + 1);
    if (fits(a, add(a, mul(u, full)))) {
      pts.push(add(a, mul(u, full)));
      continue;
    }
    let lo = 0;
    let hi = full;
    for (let i = 0; i < 24; i++) {
      const mid = (lo + hi) / 2;
      if (fits(a, add(a, mul(u, mid)))) lo = mid;
      else hi = mid;
    }
    // A stub shorter than half a spacing shows nothing the leg before it didn't.
    if (lo >= s.spacing / 2) pts.push(add(a, mul(u, lo)));
    break;
  }
  return { pts, legs: pts.length - 1 };
}

/** A sector search from the area's center: out, along the edge to the next spoke, back through the
 *  center and out the other side, and so on, ending at the center. With 3 passes over a round area
 *  it is the standard pattern: nine legs, every turn 120° and to the right when clockwise, the
 *  first along `angle`; a second search is flown turned 30° (OpenCPN's SAR manual,
 *  opencpn-manuals.github.io/main/sar; USCG Auxiliary "Sector Search"). Spokes reach the edge of
 *  whatever area is drawn, less the margin. Null: the center is outside the area (concave). */
function flySector(poly: XY[], s: SurveySettings, margin: number, circle: { center: XY; radius: number } | null): { pts: XY[]; passes: number } | null {
  const passes = SECTOR_PASSES.reduce((b, n) => (Math.abs(n - s.sectors) < Math.abs(b - s.sectors) ? n : b));
  const c = circle?.center ?? centroid(poly);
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
  /** Lines, zigzag or square search legs, rings or passes through the center flown. */
  passes: number;
  /** Why there is no path (too few corners, too many waypoints), or null. */
  problem: string | null;
  /** A racetrack's or figure 8's two ends, or the loops, in the order flown: each loiter's center, its entry and
   *  exit on its circle, its turns and way round, and the waypoints on the leg after it. */
  loiters?: { center: LatLonPair; entry: LatLonPair; exit: LatLonPair; turns: number; hand: 1 | -1; via: LatLonPair[] }[];
  /** Lines and crosshatch: `points` line by line. */
  lines?: LatLonPair[][];
  /** Loops: the bends flown before the first one. */
  lead?: LatLonPair[];
}

/** The path that covers the survey's area. `from`: the point flown from just before it (the
 *  waypoint before it in the mission, or home), for "start nearest". `circle`: the area is this
 *  circle, and rings, spirals and searches follow it rather than its outline. `line`: the survey
 *  goes along this line; a search is flown at its first point, as wide as the
 *  strip, and one that drifts again and again until its center is at the line's end. */
export function surveyPath(area: LatLonPair[], s: SurveySettings, from: LatLonPair | null = null, circle?: SurveyCircle, line?: SurveyLine): SurveyPath {
  const none = (problem: string): SurveyPath => ({ points: [], passes: 0, problem });
  const corners = line ? line.points : cleanArea(area);
  if (corners.length < (line ? 2 : 3)) return none(line ? t`Draw at least 2 points` : t`Draw at least 3 corners`);
  if (s.pattern !== "sector" && !isLoiterTrack(s.pattern) && !(s.spacing >= MIN_SPACING)) return none(t`Spacing must be at least ${MIN_SPACING} m`);
  const f = frameAt(corners);
  const along = line ? cleanLine(corners.map(f.toXY)) : null;
  if (along && along.length < 2) return none(t`Draw at least 2 points`);
  const fromXY = from ? f.toXY(from) : null;
  const margin = Math.max(0, s.margin);
  const overshoot = Math.max(0, s.overshoot);
  const search = isSearch(s.pattern);
  if (search && s.driftSpeed > 0) {
    if (!(s.speed > 0)) return none(t`Set the search speed: where the center has drifted to depends on it`);
    if (s.driftSpeed >= s.speed) return none(t`The drift must be slower than the search speed`);
  }
  if (along && line && !search) {
    // A racetrack's loiters are the strip's width across: no margin.
    const wide = isLoiterTrack(s.pattern) ? line.width : line.width - 2 * margin;
    if (s.pattern === "figure8") {
      const ends = Math.hypot(...sub(along[along.length - 1], along[0]));
      if (!(ends > 2 * loiterRadiusFlown(wide / 2) + 0.01)) return none(t`For a figure 8 the line's ends must be more than the turn diameter apart`);
    }
    if (wide < 0 || (wide === 0 && s.pattern !== "lines")) return none(t`Nothing fits inside the area: lower the edge margin`);
    const starts = s.start !== "auto" ? [s.start] : endsOnly(s.pattern) ? [0, 2] : [0, 1, 2, 3];
    let best = flyLine(along, s, wide, starts[0]);
    if (fromXY)
      for (const k of starts.slice(1)) {
        const r = flyLine(along, s, wide, k);
        if (r.pts.length && dist(r.pts[0], fromXY) < dist(best.pts[0], fromXY) - 1e-6) best = r;
      }
    if (!best.pts.length && s.pattern === "racetrack") return none(t`The line bends too sharply for a racetrack with this turn radius`);
    if (!best.pts.length || best.pts.length > MAX_POINTS) return tooMany();
    const loiters = best.loiters?.map((l) => ({
      center: f.toLatLon(l.center),
      entry: f.toLatLon(l.entry),
      exit: f.toLatLon(l.exit),
      turns: l.turns,
      hand: l.hand,
      via: l.via.map(f.toLatLon),
    }));
    return {
      points: best.pts.map(f.toLatLon),
      passes: best.passes,
      problem: null,
      ...(loiters ? { loiters } : {}),
      ...(best.lead ? { lead: best.lead.map(f.toLatLon) } : {}),
      ...(best.lines ? { lines: best.lines.map((l) => l.map(f.toLatLon)) } : {}),
    };
  }
  const disc: SurveyCircle | undefined = line ? { lat: line.points[0][0], lon: line.points[0][1], radius: line.width / 2 } : circle;
  const poly = (line && disc ? circleArea(disc) : corners).map(f.toXY);
  if (Math.abs(signedArea2(poly)) < 1e-6) return none(t`The area has no size`);
  const round = disc ? { center: f.toXY([disc.lat, disc.lon]), radius: disc.radius } : null;
  let pts: XY[];
  let passes: number;
  if (isRings(s.pattern)) {
    const own = { ...s, margin };
    const r = round ? flyRound(round.center, round.radius, own, fromXY) : (s.pattern === "spiral" ? flySpiral : flyRings)(poly, own, fromXY);
    pts = r.pts;
    passes = r.rings;
  } else if (s.pattern === "square") {
    const r = flySquare(poly, s, margin, round);
    if (!r) return { points: [], passes: 0, problem: t`The area's center is outside it: draw an area that surrounds its center` };
    if (r.legs < 2) return { points: [], passes: 0, problem: t`The first two legs don't fit inside the area: lower the spacing or the edge margin` };
    pts = r.pts;
    passes = r.legs;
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
  if (search && s.driftSpeed > 0) {
    const a = (s.driftDir * Math.PI) / 180;
    const moved = (m: number): XY => (along ? sub(alongLine(along, m).p, along[0]) : [m * Math.sin(a), m * Math.cos(a)]);
    const r = driftWith(pts, s.speed, s.driftSpeed, moved, along ? lengthOf(along) : undefined);
    if (r.pts.length > MAX_POINTS) return none(t`Over ${MAX_POINTS} waypoints to the end of the line: raise the drift speed or the width`);
    pts = r.pts;
    passes *= r.runs;
  }
  const points = pts.map(f.toLatLon);
  // Over an area each line is its two ends.
  const byLine = s.pattern === "lines" || s.pattern === "crosshatch";
  const lines = byLine ? points.flatMap((p, i) => (i % 2 ? [] : [[p, points[i + 1]]])) : null;
  return { points, passes, problem: null, ...(lines ? { lines } : {}) };
}

/** The path survey `v` makes, flown from `from` (`surveyPath`). */
export const pathFor = (v: Pick<Survey, "area" | "settings" | "circle" | "line">, from: LatLonPair | null = null): SurveyPath =>
  surveyPath(v.area, v.settings, from, v.circle, v.line);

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
export const CAM_TRIGG_DIST = 206;
const NAV_WAYPOINT = 16;
const CHANGE_SPEED = 178;
const LOITER_TURNS = 18;
const DO_JUMP = 177;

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
  const command = (id: number): MissionItem => ({
    command: id,
    frame: s.frame,
    param1: 0,
    param2: 0,
    param3: 0,
    param4: 0,
    x: 0,
    y: 0,
    z: 0,
    autocontinue: true,
  });
  if (isSearch(s.pattern) && s.speed > 0 && items.length) {
    // After the first waypoint: a DO command runs once the waypoint before it is reached. A plane's
    // airspeed, the others' ground speed; its throttle unchanged.
    const typed = setField(setField(command(CHANGE_SPEED), "speedType", family === PLANE ? 0 : 1, family), "throttle", -1, family);
    items.splice(1, 0, setField(typed, "speed", s.speed, family));
  }
  if (s.camDist > 0 && items.length) {
    const cam = (d: number): MissionItem => setField(command(CAM_TRIGG_DIST), "distance", d, family);
    items.splice(1, 0, cam(s.camDist));
    items.push(cam(0));
  }
  return items;
}

/** An item of a survey with no parameters set. */
const bareItem = (s: SurveySettings, command: number, lat = 0, lon = 0, z = 0): MissionItem => ({
  command,
  frame: s.frame,
  param1: 0,
  param2: 0,
  param3: 0,
  param4: 0,
  x: lat,
  y: lon,
  z,
  autocontinue: true,
});

/** A survey's LOITER_TURNS, left on its tangent. `r` negative: counter-clockwise. */
const loiterItem = (s: SurveySettings, [lat, lon]: LatLonPair, turns: number, r: number, family: Family): MissionItem =>
  setField(setField(setField(bareItem(s, LOITER_TURNS, lat, lon, s.alt), "turns", turns, family), "radius", r, family), "exitTangent", 1, family);

/** `items` with the camera on after the first waypoint and off at the end, when it is used. */
function withCamera(items: MissionItem[], s: SurveySettings, family: Family): MissionItem[] {
  if (!(s.camDist > 0) || !items.length) return items;
  const cam = (d: number): MissionItem => setField(bareItem(s, CAM_TRIGG_DIST), "distance", d, family);
  return [items[0], cam(s.camDist), ...items.slice(1), cam(0)];
}

/** The part of a circle round `c` (0 to under 1) flown from `a` to `b`, the way of `hand`. */
function arcBetween(c: LatLonPair, a: LatLonPair, b: LatLonPair, hand: 1 | -1): number {
  const kx = Math.cos((c[0] * Math.PI) / 180);
  const angle = ([lat, lon]: LatLonPair) => Math.atan2(lat - c[0], (unwrapLon(c[1], lon) - c[1]) * kx);
  // Clockwise: angles going down.
  const part = (hand * (angle(a) - angle(b))) / (2 * Math.PI);
  return part - Math.floor(part);
}

/**
 * Where a racetrack is first entered, and the first loiter's turns. Without a tangent entry (or with
 * nothing to enter from on one: the point before inside the circle), at the loop's own entry, half a
 * turn. With one, where the leg from `from` touches the circle going its way round, and as many
 * turns as from there round to where it is left (at most half, so a lap entering at the loop's
 * entry leaves there too): ArduPlane leaves a LOITER_TURNS once its turns are done and, with XTrack
 * Tangent 1, its heading points at the next waypoint, which on the circle is only that one point.
 */
/** A tangent entry this little of a turn (45°) from the first loiter's exit, before or past it,
 *  skips that loiter on the first lap (racetrackStart). */
export const SHORT_ENTRY = 1 / 8;

function racetrackStart(
  end: { center: LatLonPair; entry: LatLonPair; exit: LatLonPair; turns: number; hand: 1 | -1 },
  r: number,
  from: LatLonPair | null,
): { entry: LatLonPair; turns: number; straight?: LatLonPair } {
  const [c, e, hand] = [end.center, end.entry, end.hand];
  const t = from && tangentPoint({ lat: from[0], lon: from[1], radius: 0, hand: 1 }, { lat: c[0], lon: c[1], radius: r, hand });
  if (!t) return { entry: e, turns: end.turns };
  const kx = Math.cos((c[0] * Math.PI) / 180);
  const angle = (lat: number, lon: number) => Math.atan2(lat - c[0], (unwrapLon(c[1], lon) - c[1]) * kx);
  const [out, inAt] = [angle(end.exit[0], end.exit[1]), angle(t.lat, t.lon)];
  const arc = arcBetween(c, [t.lat, t.lon], end.exit, hand);
  // Joined within an eighth of a turn (45°) of its exit, before it (the plane can miss that heading)
  // or just past it (round again to reach it): no loiter on the first lap (flown from the second).
  // In along the line in (tangent to the circle at the tangent point) to where it meets the first
  // leg's line (tangent at the exit): a turn of less than 45° onto the leg there, cutting neither
  // the circle nor back across the leg. Two tangents meet r / cos(half the angle between) from the
  // center, on the bisector.
  // Past the exit, that place is back along the line in: `from` must be farther out than it, else
  // the plane would turn back to it (then round the loiter, to its exit).
  const back = Math.hypot((unwrapLon(t.lon, from[1]) - t.lon) * kx, from[0] - t.lat) * M_PER_DEG;
  if (arc < SHORT_ENTRY || (arc > 1 - SHORT_ENTRY && back > r * Math.tan((1 - arc) * Math.PI))) {
    const [nx, ny] = [Math.cos(inAt) + Math.cos(out), Math.sin(inAt) + Math.sin(out)];
    const k = r / M_PER_DEG / (1 + Math.cos(inAt - out));
    return { entry: [t.lat, t.lon], turns: end.turns, straight: [c[0] + ny * k, wrapLon(c[1] + (nx * k) / kx)] };
  }
  return { entry: [t.lat, t.lon], turns: Math.max(0.01, Math.min(end.turns, Math.round(arc * 100) / 100)) };
}

/**
 * A racetrack as mission items: for each end in the order flown, its entry waypoint and a
 * LOITER_TURNS of half a turn there, the strip's half width across, the turn's way round, left on
 * its tangent toward the next waypoint, then a waypoint at each bend of the leg on; then a waypoint
 * back on the first loiter's entry (the lap is whole), and for more than one lap a DO_JUMP back to
 * the first loiter (its target set where the block is: surveyRows.surveyJumps), "-1 will cause the
 * command to repeat indefinitely" (laps -1, as a DO_JUMP's own repeat), else laps - 1 repeats (none for 0 or 1). A tangent entry changes only how
 * the first lap comes in (racetrackStart): joined within 45° of its exit, the first lap comes in
 * along its tangent to the first leg's line instead, and the first loiter is flown at the
 * end of each lap but the last (before the DO_JUMP, which then goes back to the first leg). LOITER_TURNS: "Fractional turns
 * between 0 and 1 are supported"; radius "Positive values specify clockwise, negative values specify
 * counter-clockwise"; XTrack Tangent "If 1, track the line tangent to the circle to the next
 * waypoint" (ardupilot.org/plane/docs/common-mavlink-mission-command-messages-mav_cmd.html). A
 * camera distance as for other surveys: on after the first waypoint, off at the end. The waypoints
 * are reached half a radius early, as a tangent entry's (tangentEntry.entryWaypoint).
 */
export function racetrackItems(
  path: Pick<SurveyPath, "loiters">,
  v: Pick<Survey, "line" | "settings">,
  family: Family,
  waypoint: (lat: number, lon: number) => MissionItem,
  from: LatLonPair | null = null,
): MissionItem[] {
  const s = v.settings;
  if (!path.loiters?.length || !v.line) return [];
  // Unsigned: each loiter's radius takes its own way round (a figure 8's second turns the other way).
  const r = loiterRadiusFlown(v.line.width / 2);
  const at = ([lat, lon]: LatLonPair): MissionItem => ({ ...waypoint(lat, lon), command: NAV_WAYPOINT, frame: s.frame, z: s.alt });
  const first = racetrackStart(path.loiters[0], r, s.tangentEntry ? from : null);
  const [a, b] = path.loiters;
  const loiterAt = (end: typeof a, turns = end.turns) => loiterItem(s, end.center, turns, end.hand * r, family);
  let items: MissionItem[];
  if (first.straight) {
    // In along the line in to the first leg's line, then along it; the first loiter flown after each lap but the last (the DO_JUMP
    // goes back to the leg after it: surveyRows.surveyJumps).
    items = [entryWaypoint(at(first.straight), r, family), ...a.via.map(at), entryWaypoint(at(b.entry), r, family), loiterAt(b), ...b.via.map(at)];
    items.push(entryWaypoint(at(a.entry), r, family));
    if (lapsJump(s.laps)) items.push(loiterAt(a));
  } else {
    items = [
      entryWaypoint(at(first.entry), r, family),
      loiterAt(a, first.turns),
      ...a.via.map(at),
      entryWaypoint(at(b.entry), r, family),
      loiterAt(b),
      ...b.via.map(at),
    ];
    // The leg back along the other side, to where the first loiter is entered every lap: a whole lap.
    items.push(entryWaypoint(at(a.entry), r, family));
  }
  if (lapsJump(s.laps)) items.push(setField(setField(bareItem(s, DO_JUMP), "jumpTo", 1, family), "repeat", lapsForever(s.laps) ? -1 : s.laps - 1, family));
  return withCamera(items, s, family);
}

/** A loop's turns are done this much of a circle before it is where it leaves, so the heading alone
 *  ends it: ArduPlane counts turns from where it is established on the circle, and one that is done
 *  past the exit goes round again until its heading points at the next waypoint. */
const LOOP_MARGIN = 0.05;
/** Least of a circle a loop flies where the line's bend has it leave before a whole one. */
const LEAST_LOOP = 0.75;

/**
 * Loops as a plane's mission items: for each, a waypoint where the leg touches its circle and a
 * LOITER_TURNS round it left on its tangent (as a racetrack's: racetrackItems), then a waypoint at
 * each of the line's bends before the next. A loop goes round once, on to where its circle points
 * at the next waypoint: a little over or under a whole turn at a bend. "Fractional turns between 0
 * and 1 are supported, while turns greater than 1 must be integers", and after them the plane
 * loiters on until its heading points at the next waypoint
 * (ardupilot.org/plane/docs/common-mavlink-mission-command-messages-mav_cmd.html).
 * The last waypoint is a radius straight on from the last loop, for it to leave toward: on
 * the circle itself, no heading on it would point there. With a tangent entry the first loop is
 * entered along the leg from `from`.
 */
export function loopItems(
  path: Pick<SurveyPath, "loiters" | "lead">,
  v: Pick<Survey, "line" | "settings">,
  family: Family,
  waypoint: (lat: number, lon: number) => MissionItem,
  from: LatLonPair | null = null,
): MissionItem[] {
  const s = v.settings;
  const stops = path.loiters;
  if (!stops?.length || !v.line) return [];
  const wide = v.line.width / 2 - Math.max(0, s.margin);
  const radius = loiterRadiusFlown(wide);
  const hand = s.turn === "ccw" ? -1 : 1;
  const r = hand * radius;
  const lead = path.lead ?? [];
  const at = ([lat, lon]: LatLonPair): MissionItem => ({ ...waypoint(lat, lon), command: NAV_WAYPOINT, frame: s.frame, z: s.alt });
  const point = ([lat, lon]: LatLonPair) => ({ lat, lon, radius: 0, hand: 1 as const });
  const circle = ([lat, lon]: LatLonPair, way: 1 | -1 = hand) => ({ lat, lon, radius, hand: way });
  const pair = (p: { lat: number; lon: number } | null): LatLonPair | null => p && [p.lat, p.lon];
  // Beside the line, on the circle flown (its radius may be rounded down).
  const beside = stops.map(({ center: c, entry: e }): LatLonPair => {
    const k = radius / wide;
    return [c[0] + (e[0] - c[0]) * k, wrapLon(c[1] + (unwrapLon(c[1], e[1]) - c[1]) * k)];
  });
  const entries = stops.map(({ center }, k): LatLonPair => {
    const bends = k ? stops[k - 1].via : lead;
    const before = bends.length ? point(bends[bends.length - 1]) : k ? circle(stops[k - 1].center) : s.tangentEntry && from ? point(from) : null;
    return pair(before && tangentPoint(before, circle(center))) ?? beside[k];
  });
  // Straight on from the last loop, its heading beside the line.
  const last = stops.length - 1;
  const f = frameAt([stops[last].center]);
  const [ex, ey] = f.toXY(beside[last]);
  const end = f.toLatLon([ex + hand * ey, ey - hand * ex]);
  const items = stops.flatMap(({ center, via }, k) => {
    // Left where the leg on touches the circle: seen from its far end, a circle flown the other way.
    const next = via[0] ?? (k === last ? end : null);
    const exit = pair(
      next
        ? tangentPoint(point(next), circle(center, hand === 1 ? -1 : 1))
        : tangentPoint(circle(stops[k + 1].center, hand === 1 ? -1 : 1), circle(center, hand === 1 ? -1 : 1)),
    );
    const arc = arcBetween(center, entries[k], exit ?? beside[k], hand);
    const flown = arc < LEAST_LOOP ? 1 + arc : arc;
    const turns = Math.min(1, Math.round((flown - LOOP_MARGIN) * 100) / 100);
    return [entryWaypoint(at(entries[k]), r, family), loiterItem(s, center, turns, r, family), ...via.map(at)];
  });
  if (!stops[last].via.length) items.push(at(end));
  return withCamera([...lead.map(at), ...items], s, family);
}

/** How near a waypoint between two rings counts as reached (m): room to turn onto the leg across,
 *  or onto the next ring, without cutting inside it. */
const RING_ACCEPT = 40;
/** Turns of a whole ring and of a spiral's half turn: short of where each is left, however late the
 *  plane is established on it; past them the heading alone ends it, at the exit. */
const RING_TURNS = 0.8;
const HALF_TURNS = 0.35;
/** Farthest the waypoint a ring is left toward is past its exit (m): an accept radius, 255 m at most,
 *  must reach a quarter past it. */
const MOST_AHEAD = 200;

/** A stretch of rings or a spiral, in m from the area's center: a loiter, left at bearing `out`
 *  from its own center, or (too tight for one) waypoints. */
type RoundLeg = RoundLoiter | { points: XY[] };
interface RoundLoiter {
  center: XY;
  radius: number;
  out: number;
  turns: number;
  /** The waypoint on its circle it is entered at, where the leg across to it touches it. */
  enter?: XY;
  /** How far past its exit the waypoint it leaves toward is (m); 0: the next one's `enter` is it. */
  ahead: number;
}

const onBearing = (r: number, b: number): XY => [r * Math.sin(b), r * Math.cos(b)];

/**
 * Concentric rings from bearing `b0`, each a whole circle round the center; `tightest`: see
 * ringItems. From one to the next is a straight leg touching the smaller of the two: inward, turned
 * onto just past the exit and flown until it runs along the next ring; outward, straight on along
 * the exit's tangent to where it crosses the next. So the plane turns one way only, and each ring
 * is flown from where it is met right round to there again.
 */
function ringLegs(top: number, s: SurveySettings, b0: number, hand: 1 | -1, tightest: number): RoundLeg[] {
  const radii: number[] = [];
  for (let r = top; r > s.spacing / 4 || !radii.length; r -= s.spacing) {
    const flown = loiterFlies(r, tightest) ? loiterRadiusFlown(Math.floor(r + 1e-6)) : r;
    if (flown !== radii[radii.length - 1]) radii.push(flown);
  }
  const outward = s.rings === "outward";
  if (outward) radii.reverse();
  // Where the ring before is left: its bearing, then its waypoint ahead's (how far out, which bearing).
  let b = b0;
  let from = { r: 0, b: b0 };
  return radii.map((radius, k) => {
    if (k) b = from.b + hand * Math.acos(Math.min(radius, from.r) / Math.max(radius, from.r));
    if (!loiterFlies(radius, tightest)) {
      from = { r: radius, b };
      const n = pointsRound(radius, s.spacing);
      return { points: Array.from({ length: n + 1 }, (_, j) => onBearing(radius, b + (hand * 2 * Math.PI * (j % n)) / n)) };
    }
    const last = k === radii.length - 1;
    const ahead = outward && !last ? 0 : Math.min(MOST_AHEAD, radius / 3);
    from = { r: Math.hypot(radius, ahead), b: b + hand * Math.atan2(ahead, radius) };
    return { center: [0, 0], radius, out: b, turns: RING_TURNS, ahead, ...(k ? { enter: onBearing(radius, b) } : {}) };
  });
}

/**
 * A spiral from bearing `b0` as half circles joined end to end, their centers on one line through
 * the area's center, each `spacing` / 2 less in radius than the one before (more, outward). Two
 * meet with both centers on the same radius, so in the same direction. A loiter's radius is a whole
 * number of meters (of 10 m over 255 m): each half circle makes up for the rounding of the one
 * before it. `tightest`: see ringItems.
 */
function spiralLegs(top: number, s: SurveySettings, b0: number, hand: 1 | -1, tightest: number): RoundLeg[] {
  const step = s.spacing / 2;
  const halves = Math.max(1, Math.round((top - Math.min(top, s.spacing / 4)) / step));
  // How far out half circle k begins (and the one before it ends).
  const want = (k: number) => Math.max(0, top - (s.rings === "outward" ? halves - k : k) * step);
  const legs: RoundLeg[] = [];
  let at = want(0);
  for (let k = 0; k < halves; k++) {
    const b = b0 + hand * Math.PI * k;
    const exact = (at + want(k + 1)) / 2;
    const grain = exact > 255 ? 10 : 1;
    let radius = grain * Math.round(exact / grain);
    // Not out over the edge.
    if (2 * radius - at > top + 1e-6) radius = grain * Math.floor(exact / grain);
    if (radius < tightest || radius > MAX_TURN_RADIUS) {
      const n = Math.ceil(pointsRound(exact, s.spacing) / 2);
      const [r0, r1] = [at, want(k + 1)];
      const points = Array.from({ length: n + 1 }, (_, j) => onBearing(r0 + ((r1 - r0) * j) / n, b + (hand * Math.PI * j) / n));
      // The last half circle ended where this one begins.
      legs.push({ points: k ? points.slice(1) : points });
      at = r1;
      continue;
    }
    legs.push({ center: onBearing(at - radius, b), radius, out: b + hand * Math.PI, turns: HALF_TURNS, ahead: Math.min(MOST_AHEAD, radius / 3) });
    at = 2 * radius - at;
  }
  return legs;
}

/**
 * Concentric rings or a spiral over a circular area as a plane's mission items: LOITER_TURNS (see
 * ringLegs, spiralLegs), the first with an entry waypoint on its circle, each left on its
 * tangent toward a waypoint ahead of where it is left (outward rings: the next one's own entry,
 * out on that ring). The one ahead is reached at once
 * (its accept radius is longer than the way to it): it is there for the heading to point at, which
 * is what ends a loiter once its turns are done (loopItems). The next loiter's own center is inside
 * the circle, where no heading on it points.
 *
 * Circles under `tightest` m (WP_LOITER_RAD, the radius the plane is set up to fly), or wider than
 * ArduPlane's widest loiter, are waypoints,
 * as for other vehicles: ArduPlane counts a loiter's turns only once it is on the circle, and one
 * tighter than it can turn may keep it circling for good (seen in SITL: 15 m at 22 m/s).
 * `from`: as for `surveyPath`; with a tangent entry a first loiter is entered along the leg from it.
 */
export function ringItems(
  v: Pick<Survey, "circle" | "settings">,
  family: Family,
  waypoint: (lat: number, lon: number) => MissionItem,
  from: LatLonPair | null,
  tightest: number,
): MissionItem[] {
  const { circle, settings: s } = v;
  const top = circle ? circle.radius - Math.max(0, s.margin) : 0;
  if (!circle || top <= 0) return [];
  const f = frameAt([[circle.lat, circle.lon]]);
  const hand = s.turn === "ccw" ? -1 : 1;
  const legsFrom = (b0: number) => (s.pattern === "spiral" ? spiralLegs : ringLegs)(top, s, b0, hand, tightest);
  const bearing = (p: LatLonPair) => Math.atan2(...f.toXY(p));
  // Where a first loiter begins: how far out from the area's center.
  const first = legsFrom(0)[0];
  const start = "points" in first ? null : first.center[1] + first.radius;
  const touch =
    s.tangentEntry && from && start !== null
      ? tangentPoint({ lat: from[0], lon: from[1], radius: 0, hand: 1 }, { lat: circle.lat, lon: circle.lon, radius: start, hand })
      : null;
  const b0 = touch ? bearing([touch.lat, touch.lon]) : from ? bearing(from) : 0;
  const at = (p: XY): MissionItem => {
    const [lat, lon] = f.toLatLon(p);
    return { ...waypoint(lat, lon), command: NAV_WAYPOINT, frame: s.frame, z: s.alt };
  };
  const items = "points" in first || start === null ? [] : [entryWaypoint(at(onBearing(start, b0)), first.radius, family)];
  for (const leg of legsFrom(b0)) {
    if ("points" in leg) {
      items.push(...leg.points.map(at));
      continue;
    }
    const { center, radius, out, turns, enter, ahead } = leg;
    if (enter) items.push(entryWaypoint(at(enter), Math.min(radius, 2 * RING_ACCEPT), family));
    items.push(loiterItem(s, f.toLatLon(center), turns, hand * radius, family));
    if (!ahead) continue;
    const leave = add(add(center, onBearing(radius, out)), onBearing(ahead, out + (hand * Math.PI) / 2));
    // Accepted at half the radius given: a quarter more than the way there.
    items.push(entryWaypoint(at(leave), 2.5 * ahead, family));
  }
  return withCamera(items, s, family);
}

/** How near the end of a line, or the start of the next, counts as reached (m), and how far past the
 *  area's edge a line is flown at least before its turn, so the turn begins outside it. */
const LINE_LEAD = 30;
/** Turns of a loiter from one line to the next, half a circle or more: see RING_TURNS. */
const LINE_TURNS = 0.35;
/** Most a plane turns away before the loop round onto a line closer than its turn is wide (rad).
 *  In SITL 45° went 50 m further out for lines no straighter, 75° came onto some of them late. */
const TURN_AWAY = Math.PI / 3;

/** The way round from the end of one line to the start of the next, coming back alongside it. */
interface LineTurn {
  /** Where the line flown is left, on past its end. */
  leave: XY;
  /** Where the loiter is met, when that isn't where the line is left. */
  enter?: XY;
  center: XY;
  /** Signed: negative counter-clockwise. */
  radius: number;
}

/**
 * How a plane turns from line `a` onto line `b`: half a circle as wide as the gap when it can turn
 * that tight (`tightest`, WP_LOITER_RAD), else out to the side away from `b` and round a circle
 * that tight that touches `b` (a teardrop). Either comes back onto `b`'s line before its start, so all of
 * it is flown straight. Null where corners do as well: lines not side by side (a crosshatch's
 * second set), or so far apart that each corner is a turn of its own.
 */
function lineTurn(a: XY[], b: XY[], tightest: number): LineTurn | null {
  if (a.length < 2 || b.length < 2 || lengthOf(a) < 1 || lengthOf(b) < 1) return null;
  const end = a[a.length - 1];
  const u = alongLine(a, Infinity).u;
  if (dot(u, alongLine(b, 0).u) > -0.96) return null;
  const to = sub(b[0], end);
  const right: XY = [u[1], -u[0]];
  const hand = dot(to, right) < 0 ? -1 : 1;
  const side = mul(right, hand);
  const gap = dot(to, side);
  const past = dot(to, u);
  if (gap < 0.5 || gap > 4 * tightest) return null;
  // `x` toward the next line, `y` on past the end of this one.
  const place = (x: number, y: number): XY => add(end, add(mul(side, x), mul(u, y)));
  const half = loiterRadiusFlown(Math.round(gap / 2));
  if (half >= tightest) {
    const radius = half;
    // Wider than ArduPlane's steps of 10 m let it meet both lines.
    if (Math.abs(2 * radius - gap) > 1.01) return null;
    const y = Math.max(LINE_LEAD, past + radius / 2);
    return { leave: place(0, y), center: place(gap / 2, y), radius: hand * radius };
  }
  // Rounded up to one ArduPlane keeps.
  const radius = tightest > 255 ? 10 * Math.ceil(tightest / 10) : Math.ceil(tightest);
  if (radius > MAX_TURN_RADIUS) return null;
  const away = TURN_AWAY * Math.min(1, Math.max(0.25, Math.sqrt((2 * radius - gap) / radius)));
  const [sin, cos] = [Math.sin(away), Math.cos(away)];
  // How far on the center is for the leg out, `away` off the line, to touch the circle.
  const on = (radius - (gap - radius) * cos) / sin;
  const y = Math.max(LINE_LEAD, past + radius / 2 - on);
  const center = place(gap - radius, y + on);
  const enter = add(center, add(mul(side, -radius * cos), mul(u, -radius * sin)));
  return { leave: place(0, y), enter, center, radius: hand * radius };
}

/**
 * Lines (a crosshatch's too) as a plane's mission items: each flown between waypoints as for other
 * vehicles, and from one to the next a LOITER_TURNS (lineTurn) left on its tangent toward the next
 * line's first waypoint, half a radius or more on, so its heading there is along the line (what
 * ends a loiter once its turns are done: loopItems).
 */
export function lineItems(
  path: Pick<SurveyPath, "lines">,
  s: SurveySettings,
  family: Family,
  waypoint: (lat: number, lon: number) => MissionItem,
  tightest: number,
): MissionItem[] {
  if (!path.lines?.length) return [];
  const f = frameAt(path.lines.flat());
  const lines = path.lines.map((l) => l.map(f.toXY));
  const at = (p: XY): MissionItem => {
    const [lat, lon] = f.toLatLon(p);
    return { ...waypoint(lat, lon), command: NAV_WAYPOINT, frame: s.frame, z: s.alt };
  };
  const near = (p: XY) => entryWaypoint(at(p), 2 * LINE_LEAD, family);
  const items: MissionItem[] = [];
  let turned = false;
  lines.forEach((line, k) => {
    const turn = k < lines.length - 1 ? lineTurn(line, lines[k + 1], tightest) : null;
    items.push(turned ? near(line[0]) : at(line[0]), ...line.slice(1, -1).map(at));
    if (turn) {
      items.push(near(turn.leave));
      if (turn.enter) items.push(near(turn.enter));
      items.push(loiterItem(s, f.toLatLon(turn.center), LINE_TURNS, turn.radius, family));
    } else if (line.length > 1) items.push(at(line[line.length - 1]));
    turned = turn !== null;
  });
  return withCamera(items, s, family);
}
