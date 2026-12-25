// Exit tangents, for the maps and the ground check: a loiter with "Exit tangent" set
// (Plane) leaves the circle where its heading points at the next waypoint, so the leg on runs from that tangent point to the
// next waypoint: roughly the path flown. Which tangent point depends on the way the circle is
// flown. Values come ONLY through the fixed-column mapping (`getField`).
import { distanceM } from "../core/fields";
import type { MissionItem } from "../core/types";
import { type Family, getField, isPositional } from "./catalog";
import { type PathPoint, bearingDeg } from "./geo";
import { type RadiusCircle, destination } from "./radii";

/** DO_JUMP. */
const DO_JUMP = 177;
/** The number a DO_JUMP gives the list's first item (planStore.firstSeq: home is item 0). */
const FIRST_SEQ = 1;

/** The next waypoint after item `index`, as the autopilot looks ahead for it: past items with no
 *  position, and along a DO_JUMP that still has repeats to its target (a racetrack's first loiter
 *  just before its DO_JUMP leaves toward the leg the jump goes back to). Null at the end. */
export function nextWaypoint(items: readonly MissionItem[], index: number, family: Family): MissionItem | null {
  const seen = new Set<number>();
  for (let i = index + 1; i < items.length && !seen.has(i); i++) {
    seen.add(i);
    const it = items[i];
    if (isPositional(it)) return it;
    if (it.command !== DO_JUMP || getField(it, "repeat", family) === 0) continue;
    const to = (getField(it, "jumpTo", family) ?? 0) - FIRST_SEQ;
    if (Number.isInteger(to) && to >= 0 && to < items.length) i = to - 1;
  }
  return null;
}

/** Where a loiter that exits on its tangent leaves its circle toward `next` ([lon, lat]), or null
 *  when that is inside the circle: no tangent. */
export function tangentExit(c: RadiusCircle, next: { x: number; y: number }): [number, number] | null {
  const d = distanceM(c.lat, c.lon, next.x, next.y);
  if (!(d > c.radius)) return null;
  // Angle at the center between the next waypoint and the tangent point; a clockwise circle
  // leaves on the side counter-clockwise of the line to the waypoint, and vice versa.
  const α = Math.acos(c.radius / d);
  const toNext = (bearingDeg(c.lat, c.lon, next.x, next.y) * Math.PI) / 180;
  return destination(c.lat, c.lon, c.radius, c.direction === "cw" ? toNext - α : toNext + α);
}

/** The mission's legs as the maps draw them, between the points of `path` (geo.missionPath): a
 *  loiter with "Exit tangent" set is left at its tangent point toward the leg's end, not from its
 *  center (which stays the start when the end is inside the circle: no tangent). `circles` are
 *  missionRadii's (loiter radius with the parameter fallback and direction). */
export function drawnLegs(
  path: readonly PathPoint[],
  items: readonly MissionItem[],
  family: Family,
  circles: readonly RadiusCircle[],
): { a: PathPoint; b: PathPoint }[] {
  const loiters = new Map(circles.filter((c) => c.kind === "loiter" && c.direction).map((c) => [c.index, c]));
  return path.slice(1).map((b, k) => {
    const a = path[k];
    const c = loiters.get(a.index);
    const at = c && getField(items[a.index], "exitTangent", family) ? tangentExit(c, { x: b.lat, y: b.lon }) : null;
    return { a: at ? { index: a.index, lat: at[1], lon: at[0] } : a, b };
  });
}
