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

/** `circles` are missionRadii's (loiter radius with the parameter fallback and direction). */
export function missionTangents(items: readonly MissionItem[], family: Family, circles: readonly RadiusCircle[]): TangentLine[] {
  const out: TangentLine[] = [];
  for (const c of circles) {
    if (c.kind !== "loiter" || !c.direction) continue;
    const exit = getField(items[c.index], "exitTangent", family);
    if (!exit) continue;
    const next = items.slice(c.index + 1).find(isPositional);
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
