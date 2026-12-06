// Radius circles for mission items, for the maps: loiter radius (LOITER_UNLIM / TURNS / TIME /
// TO_ALT…) and waypoint acceptance radius. Values come ONLY through the fixed-column mapping
// (`getField`), so a circle always shows the same parameter the table's column shows.
// A radius of 0 means "use the autopilot's parameter"; when the vehicle's parameters are loaded
// (CONFIG) that value is drawn instead, marked `fromParam` (drawn fainter).
import type { MissionItem } from "../core/types";
import { type Family, PLANE, ROVER, getField, isPositional } from "./catalogue";

export type RadiusKind = "loiter" | "accept";

/** Which way a loiter circle is flown (a negative radius = counter-clockwise). */
export type LoiterDirection = "cw" | "ccw";

export interface RadiusCircle {
  /** Item index in the mission list. */
  index: number;
  lat: number;
  lon: number;
  /** Metres (always positive; a negative loiter radius only means counter-clockwise). */
  radius: number;
  kind: RadiusKind;
  /** True when the item's radius is 0 and the vehicle parameter's value is shown. */
  fromParam: boolean;
  /** Loiter circles a plane or copter flies around: which way (the sign of the item's radius,
   *  or of the parameter's when it is 0). Absent for acceptance radii and rovers (which hold
   *  inside the circle rather than fly around it). */
  direction?: LoiterDirection;
}

/** Autopilot parameters used when an item's radius is 0 (ArduPlane). */
const PARAM_FALLBACK: Record<RadiusKind, Partial<Record<Family, string>>> = {
  loiter: { [PLANE]: "WP_LOITER_RAD" },
  accept: { [PLANE]: "WP_RADIUS" },
};

/** The vehicle's own loiter radius, in metres (Plane WP_LOITER_RAD, Rover LOIT_RADIUS; negative
 *  = anticlockwise): the Actions tab sets it, the DATA map draws it around a guided target. */
export const LOITER_RADIUS_PARAMS = ["WP_LOITER_RAD", "LOIT_RADIUS"];

const FIELD: Record<RadiusKind, string> = { loiter: "radius", accept: "acceptRadius" };

export function missionRadii(
  items: MissionItem[],
  family: Family,
  param: (name: string) => number | undefined,
): RadiusCircle[] {
  const out: RadiusCircle[] = [];
  items.forEach((it, index) => {
    if (!isPositional(it)) return;
    for (const kind of ["loiter", "accept"] as const) {
      const value = getField(it, FIELD[kind], family);
      if (value === undefined) continue; // this command has no such column for this vehicle
      let signed = value;
      let fromParam = false;
      if (signed === 0) {
        const name = PARAM_FALLBACK[kind][family];
        const p = name ? param(name) : undefined;
        if (p === undefined) continue;
        signed = p;
        fromParam = true;
      }
      const radius = Math.abs(signed);
      if (!(radius > 0 && Number.isFinite(radius))) continue;
      const c: RadiusCircle = { index, lat: it.x, lon: it.y, radius, kind, fromParam };
      if (kind === "loiter" && family !== ROVER) c.direction = signed < 0 ? "ccw" : "cw";
      out.push(c);
    }
  });
  return out;
}

const R_EARTH = 6371008.8;

/** The point `radius` metres from the centre on `bearing` (radians clockwise from north), as
 *  [lon, lat], its longitude kept continuous with the centre's (no tear at the antimeridian). */
export function destination(lat: number, lon: number, radius: number, bearing: number): [number, number] {
  const φ1 = (lat * Math.PI) / 180;
  const λ1 = (lon * Math.PI) / 180;
  const δ = radius / R_EARTH;
  const φ2 = Math.asin(Math.sin(φ1) * Math.cos(δ) + Math.cos(φ1) * Math.sin(δ) * Math.cos(bearing));
  const λ2 = λ1 + Math.atan2(Math.sin(bearing) * Math.sin(δ) * Math.cos(φ1), Math.cos(δ) - Math.sin(φ1) * Math.sin(φ2));
  return [lon + ((λ2 - λ1) * 180) / Math.PI, (φ2 * 180) / Math.PI];
}

/** A closed ring of [lon, lat] points `radius` metres from the centre (great-circle distance),
 *  running clockwise (north, east, south, west), or counter-clockwise when `direction` says so:
 *  the maps place direction chevrons along the line in the order of its points. */
export function circleRing(lat: number, lon: number, radius: number, direction: LoiterDirection = "cw", segments = 72): [number, number][] {
  const ring: [number, number][] = [];
  for (let i = 0; i <= segments; i++) ring.push(destination(lat, lon, radius, (i / segments) * 2 * Math.PI));
  return direction === "ccw" ? ring.reverse() : ring;
}
