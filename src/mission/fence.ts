// Geofence items → shapes for drawing and summaries. Works for the PLAN fence (items carry a
// `poly` id) and for a fence as read from a vehicle (polygons are runs of vertices whose P1 is
// the vertex count, per the MAVLink spec).
import type { MissionItem } from "../core/types";
import { CMD, isCircle, isInclusion, isVertex } from "./planStore";

type FenceItem = MissionItem & { uid?: number; poly?: number };

export interface FencePoint {
  /** Index in the item list. */
  index: number;
  lat: number;
  lon: number;
}
export interface FencePolygon {
  /** Polygon key (the `poly` id, or a negative id for polygons recognised from counts). */
  key: number;
  inclusion: boolean;
  vertices: FencePoint[];
}
export interface FenceCircle extends FencePoint {
  inclusion: boolean;
  radius: number;
}
export interface FenceShapes {
  polygons: FencePolygon[];
  circles: FenceCircle[];
  returnPoint: FencePoint | null;
}

export function fenceShapes(items: FenceItem[]): FenceShapes {
  const polygons = new Map<number, FencePolygon>();
  const circles: FenceCircle[] = [];
  let returnPoint: FencePoint | null = null;
  // For lists without poly ids: the current run of vertices.
  let runKey = 0;
  let left = 0;
  let runCmd = -1;
  items.forEach((it, index) => {
    const p = { index, lat: it.x, lon: it.y };
    if (isVertex(it)) {
      let key: number;
      if (it.poly !== undefined) key = it.poly;
      else {
        if (left <= 0 || it.command !== runCmd) {
          runKey--;
          runCmd = it.command;
          left = Number.isInteger(it.param1) && it.param1 >= 3 ? it.param1 : Infinity;
        }
        left--;
        key = runKey;
      }
      let poly = polygons.get(key);
      if (!poly) polygons.set(key, (poly = { key, inclusion: isInclusion(it), vertices: [] }));
      poly.vertices.push(p);
      return;
    }
    left = 0;
    if (isCircle(it)) circles.push({ ...p, inclusion: isInclusion(it), radius: Math.abs(it.param1) });
    else if (it.command === CMD.RETURN) returnPoint = p;
  });
  return { polygons: [...polygons.values()], circles, returnPoint };
}

/** One-line description, e.g. "2 inclusion polygons, 1 exclusion circle, return point". */
export function fenceSummary(s: FenceShapes): string {
  const n = (count: number, what: string) => (count ? `${count} ${what}${count === 1 ? "" : "s"}` : "");
  const parts = [
    n(s.polygons.filter((p) => p.inclusion).length, "inclusion polygon"),
    n(s.polygons.filter((p) => !p.inclusion).length, "exclusion polygon"),
    n(s.circles.filter((c) => c.inclusion).length, "inclusion circle"),
    n(s.circles.filter((c) => !c.inclusion).length, "exclusion circle"),
    s.returnPoint ? "return point" : "",
  ].filter(Boolean);
  return parts.length ? parts.join(", ") : "empty";
}

/** Polygons with fewer than 3 corners: the vehicle rejects them. */
export const badPolygons = (s: FenceShapes) => s.polygons.filter((p) => p.vertices.length < 3);
