// Exit-tangent lines for the maps: a loiter with "Exit tangent" set (Plane) leaves the circle
// where its heading points at the next waypoint, so the line runs from that tangent point to the
// next waypoint: roughly the path flown. Which tangent point depends on the way the circle is
// flown. Values come ONLY through the fixed-column mapping (`getField`).
import { distanceM } from "../core/fields";
import type { MissionItem } from "../core/types";
import { type Family, getField, isPositional } from "./catalog";
import { bearingDeg } from "./geo";
import { type RadiusCircle, destination } from "./radii";

export interface TangentLine {
  /** Index of the loiter item in the list. */
  index: number;
  /** [lon, lat] where the vehicle leaves the circle. */
  from: [number, number];
  /** [lon, lat] of the next waypoint. */
  to: [number, number];
}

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
    if (to >= 0 && to < items.length) i = to - 1;
  }
  return null;
}

/** `circles` are missionRadii's (loiter radius with the parameter fallback and direction). */
export function missionTangents(items: readonly MissionItem[], family: Family, circles: readonly RadiusCircle[]): TangentLine[] {
  const out: TangentLine[] = [];
  for (const c of circles) {
    if (c.kind !== "loiter" || !c.direction) continue;
    const exit = getField(items[c.index], "exitTangent", family);
    if (!exit) continue;
    const next = nextWaypoint(items, c.index, family);
    if (!next) continue;
    const d = distanceM(c.lat, c.lon, next.x, next.y);
    if (!(d > c.radius)) continue; // next waypoint inside the circle: no tangent
    // Angle at the center between the next waypoint and the tangent point; a clockwise circle
    // leaves on the side counter-clockwise of the line to the waypoint, and vice versa.
    const α = Math.acos(c.radius / d);
    const toNext = (bearingDeg(c.lat, c.lon, next.x, next.y) * Math.PI) / 180;
    const bearing = c.direction === "cw" ? toNext - α : toNext + α;
    out.push({ index: c.index, from: destination(c.lat, c.lon, c.radius, bearing), to: [next.y, next.x] });
  }
  return out;
}
