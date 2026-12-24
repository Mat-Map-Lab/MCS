// The mission's line on the 3D maps as the vehicle flies it (the route the Mission Graph draws:
// mission/profile.ts routeLegs + routeProfile), so its loiter circles show at their altitude and
// Antenna LOS checks the path flown, not straight lines between the items:
//
// - each leg drawn once: a DO_JUMP loop flown again (routeLegs takes each jump once) repeats legs
//   already drawn, and a loiter a jump comes back to is drawn again only when joined elsewhere
//   (a racetrack's first loiter: its tangent entry, then the loop's own on every lap after);
// - a LOITER_TO_ALT climbs or descends in its circle as many turns as that takes: at the plane's
//   most climb (TECS_CLMB_MAX) or sink (TECS_SINK_MAX) rate at its cruise airspeed (AIRSPEED_CRUISE,
//   TRIM_ARSPD_CM before it), each turn's length its circle's; until those are read, a turn per
//   500 ft. A rough model (TECS may climb slower), not a flight simulation.
//
// The route's samples sit on the ground lookup grid (terrainLegs.ts: ~11 m, so a small move
// reuses the ground looked up): good for heights, but drawn as they are, a line seen from above
// zigzags. Each point is drawn where it really is on its leg or circle (its distance along it).
import type { MissionItem } from "../../core/types";
import { type LoiterPath, curveId } from "../../mission/terrainLegs";
import type { ProfilePoint, RouteLeg, RouteProfile } from "../../mission/profile";
import { distanceM } from "../../core/fields";
import { FRAME_TERRAIN, bearingDeg } from "../../mission/geo";
import { greatCirclePoint } from "../../mission/greatCircle";
import { destination } from "../../mission/radii";
import type { Point3 } from "./scene3d";

/** LOITER_TO_ALT. */
const LOITER_TO_ALT = 31;
/** Farther than this from its grid sample, a point worked out isn't on that leg (a copter's
 *  spline curve): the sample is drawn. The grid moves a point at most ~8 m. */
const OFF_GRID_M = 12;
/** Height a LOITER_TO_ALT turn climbs or descends while the plane's rates aren't known: 500 ft. */
export const TURN_HEIGHT_DEFAULT_M = 152.4;

/** Height (m) one turn of a `radius` m circle climbs (`up`) or descends: rate × the time a turn
 *  takes at cruise airspeed; TURN_HEIGHT_DEFAULT_M while a value is missing. */
export function turnHeight(radius: number, up: boolean, param: (name: string) => number | undefined): number {
  const rate = param(up ? "TECS_CLMB_MAX" : "TECS_SINK_MAX");
  let speed = param("AIRSPEED_CRUISE");
  if (!(speed !== undefined && speed > 0)) {
    const cm = param("TRIM_ARSPD_CM");
    speed = cm === undefined ? undefined : cm / 100;
  }
  if (!(rate !== undefined && rate > 0 && speed !== undefined && speed > 0)) return TURN_HEIGHT_DEFAULT_M;
  return (rate * 2 * Math.PI * radius) / speed;
}

/** The route's line (lon, lat, m AMSL), polylines broken where an altitude isn't known or a leg
 *  was already drawn. `loiters`: routeLegs' (the circles, by the loiter's index). */
export function flownPath(
  profile: RouteProfile,
  items: readonly MissionItem[],
  loiters: ReadonlyMap<number, LoiterPath>,
  param: (name: string) => number | undefined,
): Point3[][] {
  const out: Point3[][] = [];
  let line: Point3[] = [];
  const end = () => {
    if (line.length > 1) out.push(line);
    line = [];
  };
  const drawn = new Set<string>();
  const { legs, points } = profile;
  let n = 0; // into points
  legs.forEach((leg, li) => {
    const first = n;
    while (n < points.length && points[n].leg === li) n++;
    const own = points.slice(first, n).map((p) => exact(p, legs, loiters));
    // curveId: a spline flown again between the same waypoints from another one before it curves
    // another way.
    const key =
      leg.loiter !== undefined
        ? `loiter ${leg.loiter} ${leg.a.lat},${leg.a.lon}`
        : `${leg.from}>${leg.to} ${leg.a.lat},${leg.a.lon} ${leg.b.lat},${leg.b.lon} ${curveId(leg.samples)}`;
    if (drawn.has(key)) {
      end();
      return;
    }
    drawn.add(key);
    // routeProfile leaves out a leg's first sample where it is the last one's end: after a leg
    // not drawn, start from that end again.
    const before = first > 0 ? exact(points[first - 1], legs, loiters) : null;
    let pts: { lat: number; lon: number; alt: number | null }[] = !line.length && before && own.length ? [before, ...own] : own;
    if (leg.loiter !== undefined && items[leg.loiter]?.command === LOITER_TO_ALT) {
      // A Terrain-frame loiter holds its height over the ground below the circle.
      const terrain =
        items[leg.loiter].frame === FRAME_TERRAIN
          ? [...(first > 0 ? [{ s: 0, ground: points[first - 1].ground }] : []), ...points.slice(first, n).map((p) => ({ s: p.s - leg.s0, ground: p.ground }))]
          : null;
      pts = spiral(pts, leg, before, loiters.get(leg.loiter), param, terrain);
    }
    for (const p of pts) {
      if (p.alt === null) end();
      else line.push([p.lon, p.lat, p.alt]);
    }
  });
  end();
  return out;
}

/** The route's legs between two waypoints as drawn, for picking one on screen: `end`: the item it
 *  goes to (its locks are on that row). Not the loiters' laps, DO_JUMPs' legs or the return after a
 *  RETURN_TO_LAUNCH, nor what isn't drawn (an altitude not known). */
export function flownLegs(profile: RouteProfile, loiters: ReadonlyMap<number, LoiterPath>): { end: number; line: Point3[] }[] {
  const { legs, points } = profile;
  const out: { end: number; line: Point3[] }[] = [];
  let n = 0; // into points
  legs.forEach((leg, li) => {
    const first = n;
    while (n < points.length && points[n].leg === li) n++;
    if (leg.loiter !== undefined || leg.jump !== undefined || leg.rtl) return;
    // From the end of the leg before (routeProfile leaves out a first sample that is there).
    const line = points.slice(Math.max(0, first - 1), n).flatMap((p): Point3[] => {
      const q = exact(p, legs, loiters);
      return q.alt === null ? [] : [[q.lon, q.lat, q.alt]];
    });
    if (line.length > 1) out.push({ end: leg.to, line });
  });
  return out;
}

/** The leg drawn within `px` of screen point x, y (the nearest), and the point of it there. */
export function legNear(
  legs: readonly { end: number; line: Point3[] }[],
  toScreen: (p: Point3) => [number, number] | null,
  x: number,
  y: number,
  px: number,
): { end: number; at: Point3 } | null {
  let best: { end: number; at: Point3 } | null = null;
  let bestD = px;
  for (const { end, line } of legs) {
    let prev: { p: Point3; xy: [number, number] } | null = null;
    for (const p of line) {
      const xy = toScreen(p);
      if (xy && prev) {
        const [ax, ay] = prev.xy;
        const [dx, dy] = [xy[0] - ax, xy[1] - ay];
        const len2 = dx * dx + dy * dy;
        const f = len2 ? Math.min(1, Math.max(0, ((x - ax) * dx + (y - ay) * dy) / len2)) : 0;
        const d = Math.hypot(ax + f * dx - x, ay + f * dy - y);
        if (d <= bestD) {
          bestD = d;
          const q = prev.p;
          best = { end, at: [q[0] + (p[0] - q[0]) * f, q[1] + (p[1] - q[1]) * f, q[2] + (p[2] - q[2]) * f] };
        }
      }
      prev = xy ? { p, xy } : null;
    }
  }
  return best;
}

type P = { lat: number; lon: number; alt: number | null };

/** Where a route point really is: along its leg's great circle, or round its loiter circle, by
 *  its distance from the leg's start; its grid sample where that isn't near (a spline). */
function exact(p: ProfilePoint, legs: readonly RouteLeg[], loiters: ReadonlyMap<number, LoiterPath>): P {
  const leg = legs[p.leg];
  if (!leg) return p;
  const s = p.s - leg.s0;
  let at: [number, number] | null = null; // lon, lat
  if (leg.loiter !== undefined) {
    const c = loiters.get(leg.loiter)?.circle;
    if (c && c.radius > 0) {
      const from = (bearingDeg(c.lat, c.lon, leg.a.lat, leg.a.lon) * Math.PI) / 180;
      at = destination(c.lat, c.lon, c.radius, from + ((c.direction === "ccw" ? -1 : 1) * s) / c.radius);
    }
  } else {
    const len = leg.samples[leg.samples.length - 1]?.s ?? 0;
    at = len > 0 ? greatCirclePoint([leg.a.lon, leg.a.lat], [leg.b.lon, leg.b.lat], Math.min(1, Math.max(0, s / len))) : [leg.a.lon, leg.a.lat];
  }
  if (!at || distanceM(at[1], at[0], p.lat, p.lon) > OFF_GRID_M) return p;
  return { lat: at[1], lon: at[0], alt: p.alt };
}

/** Points round a LOITER_TO_ALT's turns, about every this many meters (at least 32 a turn). */
const SPIRAL_STEP_M = 30;

/** The ground (m AMSL) at the sample nearest `along` (m along the lap; sorted by s). */
function groundNear(samples: { s: number; ground: number | null }[], along: number): number | null {
  let lo = 0;
  let hi = samples.length - 1;
  if (hi < 0) return null;
  while (hi - lo > 1) {
    const m = (lo + hi) >> 1;
    if (samples[m].s < along) lo = m;
    else hi = m;
  }
  return Math.abs(samples[lo].s - along) <= Math.abs(samples[hi].s - along) ? samples[lo].ground : samples[hi].ground;
}

/** A LOITER_TO_ALT's lap (once round from where it is joined, then on to its exit point) as the
 *  turns it climbs or descends: round as often as the altitude change takes, then on to the exit
 *  at its altitude. Worked out on the circle itself (its center, radius and the angle flown), so
 *  each turn ends exactly where the next starts. `terrain`: a Terrain-frame loiter's ground along
 *  the lap (m along it, m AMSL): the height over the ground changes steadily instead, each turn
 *  following the ground below it. */
function spiral(
  lap: P[],
  leg: RouteLeg,
  before: P | null,
  loiter: LoiterPath | undefined,
  param: (name: string) => number | undefined,
  terrain: { s: number; ground: number | null }[] | null = null,
): P[] {
  // Where the leg in ended (the lap's own first sample may slope already).
  const start = before?.alt ?? lap[0]?.alt ?? null;
  const target = lap[lap.length - 1]?.alt ?? null;
  const c = loiter?.circle;
  if (!c || !(c.radius > 0) || start === null || target === null) return lap;
  const r = c.radius;
  const dir = c.direction === "ccw" ? -1 : 1;
  // What the turns climb (each ends over the ground it started over): in the Terrain frame the
  // change of height over the ground, not of altitude (the ground at the exit may be higher).
  const lapLen = leg.samples[leg.samples.length - 1]?.s ?? 0;
  const g0 = terrain ? groundNear(terrain, 0) : 0;
  const gEnd = terrain ? groundNear(terrain, lapLen) : 0;
  if (g0 === null || gEnd === null) return lap;
  const rise = target - gEnd - (start - g0);
  const turns = Math.max(1, Math.ceil(Math.abs(rise) / turnHeight(r, rise > 0, param) - 1e-9));
  const from = (bearingDeg(c.lat, c.lon, leg.a.lat, leg.a.lon) * Math.PI) / 180;
  // The lap's angle past once round: on to the exit point.
  const extra = Math.max(0, lapLen / r - 2 * Math.PI);
  const climb = turns * 2 * Math.PI;
  const total = climb + extra;
  const n = Math.max(32 * turns, Math.ceil((total * r) / SPIRAL_STEP_M));
  // Terrain frame: the ground under each point (every turn goes round the lap's first turn).
  const groundAt = (angle: number) => (terrain ? groundNear(terrain, angle < climb ? (angle % (2 * Math.PI)) * r : (2 * Math.PI + angle - climb) * r) : 0);
  const out: P[] = [];
  for (let k = 0; k <= n; k++) {
    const angle = (total * k) / n;
    const [lon, lat] = destination(c.lat, c.lon, r, from + dir * angle);
    const f = angle < climb ? angle / climb : 1;
    const g = groundAt(angle);
    out.push({ lat, lon, alt: g === null ? null : g + (start - g0) + rise * f });
  }
  return out;
}
