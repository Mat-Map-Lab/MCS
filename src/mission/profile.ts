// The mission as a profile along its route, for the Mission Graph panel: every leg sampled over
// the ground (as terrainLegs.ts samples it), the altitude the autopilot aims for at each sample,
// and what the graphs are drawn from (height above the ground, climb angle, distance and
// elevation angle from home, turns at the waypoints). Pure: the ground comes in as a function.
//
// The route is the list as flown with each DO_JUMP taken once (the jump a leg of its own, the
// loop flown twice); each loiter circle flown once round (a leg of its own, from where the leg in
// reaches the circle; on to the exit point when it leaves on the exit tangent).
import { distanceM } from "../core/fields";
import type { MissionItem } from "../core/types";
import { isPositional } from "./catalog";
import { FRAME_ABS, FRAME_TERRAIN, bearingDeg } from "./geo";
import type { JumpLine } from "./jumps";
import { legIsSloped } from "./pitchLimits";
import { destination } from "./radii";
import { type LegEnd, type LoiterPath, type Sample, SLOPE_WINDOW_M, arcSamples, flownProfile, legSamples, loiterEntry } from "./terrainLegs";

/** Takeoff and land items (as terrainLegs: their legs leave or reach the ground on purpose). */
const GROUND_ENDS = new Set([21, 22, 84, 85]);
/** LOITER_TO_ALT: arrives at the altitude it was at and climbs or descends in its circle. */
const LOITER_TO_ALT = 31;
const RAD = Math.PI / 180;

export interface RouteLeg {
  /** Index of the item the leg starts at (-1: home) and goes to. */
  from: number;
  to: number;
  a: LegEnd;
  b: LegEnd;
  /** Along the leg; `s` from the start of the leg. */
  samples: Sample[];
  /** Meters along the route where the leg starts. */
  s0: number;
  /** Whether the leg is flown as a straight climb or descent (not a takeoff, VTOL or
   *  LOITER_TO_ALT leg: pitchLimits.legIsSloped). */
  sloped: boolean;
  /** A plane drops a small descent straight away (ALT_SLOPE_MIN, as terrainLegs.straightClearance). */
  slopeDrop: boolean;
  /** A DO_JUMP's leg (to its target): the DO_JUMP's index. */
  jump?: number;
  /** A lap of a loiter circle (from and to the loiter): the loiter's index. */
  loiter?: number;
  /** A LOITER_TO_ALT's lap: starts at the altitude the leg in ended at (worked out over the ground
   *  where that leg started), then climbs or descends to the loiter's. */
  fromArrival?: boolean;
}

/** The route's legs, home first, as flown: each DO_JUMP in `jumps` that jumps (repeat not 0) is
 *  taken once (its target flown to from the waypoint before it, the items from there flown again),
 *  then passed; so a loop shows twice and nested loops end. None without home or with fewer than
 *  two points.
 *
 *  `loiters` (terrainLegs.loiterPaths, by the loiter's index): the leg to a loiter ends where it
 *  reaches the circle (terrainLegs.loiterEntry, as the ground check), then the circle is flown once
 *  round in its direction as a leg of its own, on to its exit point if it leaves on the exit
 *  tangent; the next leg starts there. A LOITER_TO_ALT arrives at the altitude it comes from and
 *  climbs or descends over its lap. */
export function routeLegs(
  home: MissionItem | null,
  items: readonly MissionItem[],
  jumps: readonly JumpLine[] = [],
  loiters: ReadonlyMap<number, LoiterPath> = new Map(),
): RouteLeg[] {
  const out: RouteLeg[] = [];
  let prev: { i: number; end: LegEnd; ground: boolean } | null =
    home && (home.x !== 0 || home.y !== 0) ? { i: -1, end: { lat: home.x, lon: home.y, alt: home.z, frame: FRAME_ABS }, ground: true } : null;
  if (!prev) return out;
  let s0 = 0;
  const jumpAt = new Map(jumps.filter((j) => j.repeat !== 0).map((j) => [j.index, j]));
  const taken = new Set<number>();
  const flyTo = (i: number, jump?: number) => {
    const it = items[i];
    const end: LegEnd = { lat: it.x, lon: it.y, alt: it.z, frame: it.frame };
    const ground = GROUND_ENDS.has(it.command);
    const loiter = loiters.get(i);
    const c = loiter?.circle;
    const from = prev!.end;
    // A loiter: the leg in ends on its circle (a LOITER_TO_ALT's at the altitude it comes from).
    // A LOITER_TO_ALT's is flown at the altitude the leg starts at (terrainLegs `hold`), even
    // when its radius is unknown and the leg ends at the center.
    let entry: LegEnd = it.command === LOITER_TO_ALT ? { ...end, hold: true } : end;
    let bearing = 0;
    if (c) {
      const e = loiterEntry(c, from);
      bearing = e.bearing;
      entry = { ...entry, lat: e.lat, lon: e.lon };
    }
    const samples = legSamples(from, entry);
    out.push({
      from: prev!.i, to: i, a: from, b: entry, samples, s0, sloped: legIsSloped(it),
      slopeDrop: !ground && !prev!.ground && end.frame !== FRAME_TERRAIN,
      ...(jump === undefined ? {} : { jump }),
    });
    s0 += samples[samples.length - 1].s;
    prev = { i, end, ground };
    if (!c) return;
    // Once round, in the direction flown; on to the exit point.
    const dir = c.direction === "ccw" ? -1 : 1;
    const exit = loiter!.exit;
    let extra = 0;
    if (exit) {
      const delta = (dir * (bearingDeg(c.lat, c.lon, exit.lat, exit.lon) * RAD - bearing)) % (2 * Math.PI);
      extra = delta < 0 ? delta + 2 * Math.PI : delta;
    }
    const sweep = dir * (2 * Math.PI + extra);
    const [lon, lat] = destination(c.lat, c.lon, c.radius, bearing + sweep);
    const leave: LegEnd = { ...end, lat, lon };
    const lap = arcSamples(c.lat, c.lon, c.radius, bearing, sweep);
    out.push({
      from: i, to: i, a: entry, b: leave, samples: lap, s0, sloped: false, slopeDrop: false, loiter: i,
      ...(it.command === LOITER_TO_ALT ? { fromArrival: true } : {}),
    });
    s0 += lap[lap.length - 1].s;
    prev = { i, end: leave, ground };
  };
  // Each jump is taken at most once, so this ends within (jumps + 1) × items steps.
  for (let i = 0; i < items.length; ) {
    const j = jumpAt.get(i);
    if (j && !taken.has(i)) {
      taken.add(i);
      // Back to the waypoint it is at: nothing to fly.
      if (j.toIndex !== prev.i) flyTo(j.toIndex, i);
      i = j.toIndex + 1;
      continue;
    }
    if (isPositional(items[i])) flyTo(i);
    i++;
  }
  return out;
}

/** The points to look the ground up under (every sample of every leg). */
export const routePoints = (legs: readonly RouteLeg[]) => legs.flatMap((l) => l.samples);

export type GroundFn = (lat: number, lon: number) => number | "loading" | "missing";

export interface ProfilePoint {
  /** Meters along the route. */
  s: number;
  lat: number;
  lon: number;
  /** Ground (m AMSL); null while not known. */
  ground: number | null;
  /** The altitude the autopilot aims for (m AMSL); null when it can't be placed (a Terrain end
   *  over unknown ground, Relative without home). */
  alt: number | null;
  /** Index into `legs`. */
  leg: number;
}

export interface ProfileWaypoint {
  /** Item index (-1: home). */
  index: number;
  s: number;
  /** Change of heading at the waypoint (degrees, + right), between the leg in and the leg out;
   *  null at the ends. */
  turn: number | null;
}

export interface RouteProfile {
  legs: RouteLeg[];
  points: ProfilePoint[];
  waypoints: ProfileWaypoint[];
  /** Meters. */
  length: number;
  homeAlt: number | null;
  /** "loading": some ground not known yet; "missing": none to be had somewhere (offline, no data). */
  status: "ok" | "loading" | "missing";
}

/** The profile of `legs` over the ground `groundAt` knows. `slopeMin`: a plane's ALT_SLOPE_MIN
 *  (null: not a plane), as terrainLegs.straightClearance.
 *
 *  Ground still being looked up (a leg just moved: its samples sit on new grid points) is drawn
 *  meanwhile from `near` (the ground already known next to it), else interpolated between the
 *  known samples either side along the route, so a drag doesn't open gaps that close a moment
 *  later; `status` stays "loading" until it is all known. Ground with no data ("missing") stays
 *  a gap. */
export function routeProfile(
  legs: readonly RouteLeg[],
  homeAlt: number | null,
  groundAt: GroundFn,
  slopeMin: number | null,
  near: (lat: number, lon: number) => number | null = () => null,
): RouteProfile {
  let status: RouteProfile["status"] = "ok";
  // Every leg's ground, its samples in route order; `pending`: still being looked up.
  const g: (number | null)[][] = [];
  const flat: { li: number; k: number; pending: boolean }[] = [];
  legs.forEach((leg, li) => {
    g.push(leg.samples.map((q, k) => {
      const h = groundAt(q.lat, q.lon);
      if (typeof h === "number") return h;
      if (h === "missing") status = "missing";
      else if (status === "ok") status = "loading";
      if (h === "loading") flat.push({ li, k, pending: true });
      return h === "loading" ? near(q.lat, q.lon) : null;
    }));
  });
  // Pending samples nothing is known next to: between the known samples either side.
  const order = legs.flatMap((leg, li) => leg.samples.map((q, k) => ({ li, k, s: leg.s0 + q.s })));
  const pendingKeys = new Set(flat.map((f) => `${f.li},${f.k}`));
  const known = order.map((o) => g[o.li][o.k]);
  for (let n = 0; n < order.length; n++) {
    const o = order[n];
    if (known[n] !== null || !pendingKeys.has(`${o.li},${o.k}`)) continue;
    let i = n - 1;
    while (i >= 0 && known[i] === null) i--;
    let j = n + 1;
    while (j < order.length && known[j] === null) j++;
    const lo = i >= 0 ? known[i] : null;
    const hi = j < order.length ? known[j] : null;
    g[o.li][o.k] =
      lo !== null && hi !== null && order[j].s > order[i].s
        ? lo + ((hi - lo) * (o.s - order[i].s)) / (order[j].s - order[i].s)
        : lo ?? hi;
  }

  const points: ProfilePoint[] = [];
  legs.forEach((leg, li) => {
    const lg = g[li];
    const all = lg.every((h) => h !== null);
    const needsGround = leg.a.frame === FRAME_TERRAIN || leg.b.frame === FRAME_TERRAIN;
    // A LOITER_TO_ALT's lap starts where the leg in ended (null: that altitude is unknown).
    const arrived = leg.fromArrival ? (points.length ? points[points.length - 1].alt : null) : undefined;
    const a: LegEnd | null = arrived === undefined ? leg.a : arrived === null ? null : { lat: leg.a.lat, lon: leg.a.lon, alt: arrived, frame: FRAME_ABS };
    let z = a && (all || !needsGround) ? flownProfile(a, leg.b, leg.samples, lg.map((h) => h ?? 0), homeAlt) : null;
    if (z && slopeMin !== null && leg.slopeDrop) {
      const last = z[z.length - 1];
      const drop = z[0] - last;
      if (drop > 0 && (slopeMin <= 0 || drop < slopeMin)) z = z.map(() => last);
    }
    // Each leg's first sample is the last one's end: kept only for the first leg, or where the
    // altitude jumps there (a plane taking a small descent at once): a step, not a slope.
    const prev = points.length ? points[points.length - 1] : null;
    leg.samples.forEach((q, k) => {
      const alt = z ? z[k] : null;
      if (k === 0 && prev && (alt === null || prev.alt === null || Math.abs(alt - prev.alt) < 1e-6)) return;
      points.push({ s: leg.s0 + q.s, lat: q.lat, lon: q.lon, ground: lg[k], alt, leg: li });
    });
  });
  const waypoints: ProfileWaypoint[] = [];
  if (legs.length) waypoints.push({ index: legs[0].from, s: 0, turn: null });
  legs.forEach((leg, li) => {
    // A loiter's lap: the waypoint is where the leg in reaches it; its turn is from that leg to
    // the one leaving the circle.
    if (leg.loiter !== undefined) return;
    let ni = li + 1;
    while (legs[ni]?.loiter !== undefined) ni++;
    const next = legs[ni];
    let turn: number | null = null;
    if (next) {
      const inB = bearingDeg(leg.a.lat, leg.a.lon, leg.b.lat, leg.b.lon);
      const outB = bearingDeg(next.a.lat, next.a.lon, next.b.lat, next.b.lon);
      turn = ((outB - inB + 540) % 360) - 180;
    }
    waypoints.push({ index: leg.to, s: leg.s0 + leg.samples[leg.samples.length - 1].s, turn });
  });
  const length = points.length ? points[points.length - 1].s : 0;
  return { legs: [...legs], points, waypoints, length, homeAlt, status };
}

// ---------------------------------------------------------------- what the graphs show

/** Height above the ground (m) at each point; null where either is unknown. */
export const heightAboveGround = (p: RouteProfile) => p.points.map((q) => (q.alt === null || q.ground === null ? null : q.alt - q.ground));

/** The climb angle of the flown path (degrees, + climbing) at each point, over SLOPE_WINDOW_M
 *  centered on it (one steep SRTM cell doesn't stand for the leg), within its leg. Null on legs
 *  not flown as a slope (takeoff, VTOL, LOITER_TO_ALT) and where the altitude is unknown. */
export function climbAngles(p: RouteProfile): (number | null)[] {
  const pts = p.points;
  const half = SLOPE_WINDOW_M / 2;
  const out: (number | null)[] = pts.map(() => null);
  // Each leg's points: its start (its own first point where the altitude steps there, else the
  // leg before's last point, or the route's first) to its end.
  let start = 0;
  p.legs.forEach((leg, li) => {
    if (start + 1 < pts.length && pts[start].leg !== li && pts[start + 1].leg === li && pts[start + 1].s === pts[start].s) start++;
    let end = start;
    while (end + 1 < pts.length && pts[end + 1].leg === li) end++;
    if (leg.sloped) {
      for (let k = li === 0 || pts[start].leg === li ? start : start + 1; k <= end; k++) {
        if (pts[k].alt === null) continue;
        let i = k;
        let j = k;
        while (i > start && pts[i - 1].alt !== null && pts[k].s - pts[i - 1].s <= half) i--;
        while (j < end && pts[j + 1].alt !== null && pts[j + 1].s - pts[k].s <= half) j++;
        // Samples farther apart than the window (a long leg's): the neighbors either side.
        if (i === j) {
          if (i > start && pts[i - 1].alt !== null) i--;
          else if (j < end && pts[j + 1].alt !== null) j++;
        }
        const ds = pts[j].s - pts[i].s;
        if (ds > 0) out[k] = (Math.atan2(pts[j].alt! - pts[i].alt!, ds) * 180) / Math.PI;
      }
    }
    start = end;
  });
  return out;
}

/** Distance from home (m, along the ground) at each point. */
export function distanceFromHome(p: RouteProfile): (number | null)[] {
  if (!p.legs.length) return [];
  const h = p.legs[0].a;
  return p.points.map((q) => distanceM(h.lat, h.lon, q.lat, q.lon));
}

/** Elevation angle from home to the vehicle (degrees above the horizon, from home's ground plus
 *  `antennaM`): where a ground antenna points. Null within 1 m of home or with no altitude. */
export function elevationFromHome(p: RouteProfile, antennaM: number): (number | null)[] {
  if (!p.legs.length || p.homeAlt === null) return p.points.map(() => null);
  const h = p.legs[0].a;
  const base = p.homeAlt + antennaM;
  return p.points.map((q) => {
    const d = distanceM(h.lat, h.lon, q.lat, q.lon);
    if (q.alt === null || d < 1) return null;
    return (Math.atan2(q.alt - base, d) * 180) / Math.PI;
  });
}
