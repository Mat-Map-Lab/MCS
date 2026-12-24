// Tangent entry: a plane's loiter flown into along its circle instead of across it. ArduPlane flies
// to a loiter's center and starts circling where it meets the circle; the docs don't say how it
// enters (ardupilot.org/plane/docs/common-mavlink-mission-command-messages-mav_cmd.html covers only
// the exit, "XTrack Tangent"). A waypoint on the circle, where the leg to it touches the circle
// going the loiter's way round, makes the plane arrive already on the circle and heading along it.
//
// A loiter row marked `tangentEntry` gets that waypoint (`entryPoint`) as the row before it, made
// and kept by `normalizeEntries` after every edit (planStore runs it with the surveys): moved when
// the loiter, its radius or direction, or what is flown before it changes; taken away with the
// loiter. Its table row is the loiter's (one row, numbered with both items), with no marker on the maps.
// The point flown from is the waypoint before (or home); a loiter before it that leaves on its
// tangent (param4 = 1) is left along the line tangent to both circles, else from its center
// ("If 0, track the line from the center of the circle to the next waypoint").
import type { MissionItem } from "../core/types";
import { type Family, PLANE, getField, isPositional, setField } from "./catalog";
import { unwrapLon, wrapLon } from "./greatCircle";
import type { PlanItem } from "./planStore";

const NAV_WAYPOINT = 16;
/** LOITER_UNLIM, LOITER_TURNS, LOITER_TIME, LOITER_TO_ALT: each has a radius (or direction) and
 *  starts circling where it meets its circle (one before a tangent entry is left from its circle). */
const LOITERS = new Set([17, 18, 19, 31]);
/** The loiters that take a tangent entry: not LOITER_TO_ALT, whose climb or descent toward it the
 *  aircraft's own parameters handle (an entry waypoint at its altitude would change how and where
 *  it climbs, against what the user expects of them). */
const ENTRY_LOITERS = new Set([17, 18, 19]);

/** Whether a row with `command` can be flown into on a tangent (ArduPlane's loiters but LOITER_TO_ALT). */
export const takesTangentEntry = (command: number, family: Family) => family === PLANE && ENTRY_LOITERS.has(command);

/** A row the editor makes and keeps (a survey's, a tangent entry's): no locks, no marker, never
 *  edited one by one. */
export const isMadeRow = (it: Pick<PlanItem, "survey" | "entryPoint">) => it.survey !== undefined || !!it.entryPoint;

/** What the entries are made with: the vehicle family, the loiter radius flown (signed: negative
 *  = counter-clockwise, as ArduPlane takes the item: fallbacks.ts paramRadius), a waypoint with the
 *  plan's creation defaults, and a new row for an item. */
export interface EntryMaker {
  family: Family;
  radius: (it: MissionItem) => number;
  waypoint: (lat: number, lon: number) => MissionItem;
  row: (it: MissionItem, uid?: number) => PlanItem;
}

const M_PER_DEG = 111319.49;
type XY = [number, number];

/** A circle flown one way round (`hand` 1 clockwise, -1 counter-clockwise, as seen on the map);
 *  radius 0: a point. */
export interface Round {
  lat: number;
  lon: number;
  radius: number;
  hand: 1 | -1;
}

/**
 * Where a straight leg from `from` (left on its circle going its way round) touches circle `to`
 * going its way round: the point to put the entry waypoint on. Null when there is no such leg (one
 * circle inside the other, the point inside the circle).
 *
 * Flat frame at `to`'s center (x east, y north). Going along unit direction u, the point of a circle
 * the leg touches is C + hand · r · left(u) (clockwise, the center is on the right of the way
 * flown). Both touch points on one line along u: cross(u, D) = k with
 * D = C_to - C_from and k = hand_from · r_from - hand_to · r_to, so u is at D's angle less asin(k / |D|).
 */
export function tangentPoint(from: Round, to: Round): { lat: number; lon: number } | null {
  const kx = M_PER_DEG * Math.cos((to.lat * Math.PI) / 180);
  const xy = (p: Round): XY => [(unwrapLon(to.lon, p.lon) - to.lon) * kx, (p.lat - to.lat) * M_PER_DEG];
  const [fx, fy] = xy(from);
  const D: XY = [-fx, -fy];
  const L = Math.hypot(D[0], D[1]);
  const k = from.hand * from.radius - to.hand * to.radius;
  // Touching or inside: no leg between them (a hair of slack for a point on the circle itself).
  if (L < 1e-6 || Math.abs(k) >= L - 1e-6) return null;
  const a = Math.atan2(D[1], D[0]) - Math.asin(k / L);
  const left: XY = [-Math.sin(a), Math.cos(a)];
  const s = to.hand * to.radius;
  return { lat: to.lat + (s * left[1]) / M_PER_DEG, lon: wrapLon(to.lon + (s * left[0]) / kx) };
}

/** The circle loiter row `it` flies, as `mk.radius` gives it. */
function roundOf(it: MissionItem, mk: Pick<EntryMaker, "radius">): Round {
  const r = mk.radius(it);
  return { lat: it.x, lon: it.y, radius: Math.abs(r), hand: r < 0 ? -1 : 1 };
}

/** Where the leg to the end of `out` starts from: the waypoint before it (a loiter's circle, when
 *  it leaves on its tangent), or home. */
function flownFrom(home: MissionItem | null, out: readonly PlanItem[], mk: EntryMaker): Round | null {
  for (let i = out.length - 1; i >= 0; i--) {
    const it = out[i];
    if (!isPositional(it)) continue;
    const tangent = LOITERS.has(it.command) && getField(it, "exitTangent", mk.family) === 1;
    return tangent ? roundOf(it, mk) : { lat: it.x, lon: it.y, radius: 0, hand: 1 };
  }
  return home && (home.x !== 0 || home.y !== 0) ? { lat: home.x, lon: home.y, radius: 0, hand: 1 } : null;
}

/**
 * The entry waypoint for a loiter `radius` m across (either sign): reached half the radius before
 * the circle, so the loiter starts its turn with the plane still nearly along it (about 27° off)
 * instead of past the point. MAV_CMD_NAV_WAYPOINT (Plane): the waypoint is reached "when Plane comes
 * within the acceptance distance of its target, or when it crosses the finish line through that
 * target, whichever happens first"; acceptance radius "in whole meters, 0 to 255", pass radius 0 so
 * it decides (ardupilot.org/plane/docs/common-mavlink-mission-command-messages-mav_cmd.html).
 */
export function entryWaypoint(base: MissionItem, radius: number, family: Family): MissionItem {
  const accept = Math.min(255, Math.max(1, Math.round(Math.abs(radius) / 2)));
  return setField(setField(base, "acceptRadius", accept, family), "passRadius", 0, family);
}

const sameItem = (a: MissionItem, b: MissionItem) =>
  a.command === b.command &&
  a.frame === b.frame &&
  a.x === b.x &&
  a.y === b.y &&
  a.z === b.z &&
  a.param1 === b.param1 &&
  a.param2 === b.param2 &&
  a.param3 === b.param3 &&
  a.param4 === b.param4 &&
  a.autocontinue === b.autocontinue;

/**
 * The mission's rows with each tangent-entry loiter's waypoint right before it, where it is now
 * (its uid kept while it stays before its loiter), and no other entry waypoint: one left behind
 * (its loiter moved, deleted, no longer a loiter) is taken away. A loiter with nothing to enter
 * from on a tangent (home or the waypoint before inside its circle) has none until there is. A row
 * that is no longer a loiter loses the mark; for a vehicle that flies none, it keeps the mark but
 * has no waypoint, so a plane's plan is whole again once a plane is back. Returns `items` itself when nothing changes.
 */
export function normalizeEntries(home: MissionItem | null, items: PlanItem[], mk: EntryMaker): PlanItem[] {
  if (!items.some((it) => it.tangentEntry || it.entryPoint)) return items;
  const out: PlanItem[] = [];
  items.forEach((row, i) => {
    if (row.entryPoint) return;
    let it = row;
    if (it.tangentEntry && !takesTangentEntry(it.command, PLANE)) {
      const { tangentEntry: _t, ...rest } = it;
      it = rest;
    }
    if (it.tangentEntry && takesTangentEntry(it.command, mk.family) && isPositional(it)) {
      const before = items[i - 1]?.entryPoint ? items[i - 1] : undefined;
      const from = flownFrom(home, out, mk);
      const round = roundOf(it, mk);
      const p = from && tangentPoint(from, round);
      if (p) {
        // At the loiter's altitude and frame, every loiter alike: how the plane climbs or descends
        // toward it on the leg in is left to its own parameters, as for any waypoint.
        const base: MissionItem = { ...mk.waypoint(p.lat, p.lon), command: NAV_WAYPOINT, x: p.lat, y: p.lon, z: it.z, frame: it.frame };
        const made = entryWaypoint(base, round.radius, mk.family);
        out.push(before && sameItem(before, made) ? before : { ...mk.row(made, before?.uid), entryPoint: true });
      }
    }
    out.push(it);
  });
  return out.length === items.length && out.every((it, i) => it === items[i]) ? items : out;
}

/** `uids` with each tangent-entry loiter's waypoint added to it, and the loiter to its waypoint
 *  (the Mission Graph can pick that alone): selected, moved and deleted as one row. */
export function withEntries(items: readonly PlanItem[], uids: readonly number[]): number[] {
  const pick = new Set(uids);
  let added = false;
  items.forEach((it, i) => {
    const loiter = it.entryPoint ? items[i + 1] : undefined;
    if (!loiter?.tangentEntry || pick.has(it.uid) === pick.has(loiter.uid)) return;
    pick.add(it.uid).add(loiter.uid);
    added = true;
  });
  return added ? items.filter((it) => pick.has(it.uid)).map((it) => it.uid) : [...uids];
}
