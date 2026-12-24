// Radius circles for mission items, for the maps: loiter radius (LOITER_UNLIM / TURNS / TIME /
// TO_ALT…) and waypoint acceptance radius. Values come ONLY through the fixed-column mapping
// (`getField`), so a circle always shows the same parameter the table's column shows.
// Where the firmware flies its parameter instead of the item's radius (`fallbacks.ts`: a radius of
// 0, a Plane loiter radius of 1 m or less, every Plane LOITER_TIME), that parameter's value is
// drawn when known, marked `fromParam` (drawn fainter).
import type { MissionItem } from "../core/types";
import { type Family, PLANE, ROVER, getField, isPositional } from "./catalog";
import { ASSUMED_PARAMS, loiterRadiusFlown, paramRadius, radiusIgnored } from "./fallbacks";

export type RadiusKind = "loiter" | "accept";

/** Which way a loiter circle is flown (a negative radius = counter-clockwise). */
export type LoiterDirection = "cw" | "ccw";

export interface RadiusCircle {
  /** Item index in the mission list. */
  index: number;
  lat: number;
  lon: number;
  /** Meters (always positive; a negative loiter radius only means counter-clockwise). */
  radius: number;
  kind: RadiusKind;
  /** True when the item's radius is 0 and the vehicle parameter's value is shown. */
  fromParam: boolean;
  /** The parameter isn't read yet: its firmware default is shown (fallbacks ASSUMED_PARAMS). */
  assumed?: boolean;
  /** Loiter circles a plane or copter flies around: which way (the sign of the item's radius,
   *  or of the parameter's when it is 0). Absent for acceptance radii and rovers (which hold
   *  inside the circle rather than fly around it). */
  direction?: LoiterDirection;
}

/** The vehicle's own loiter radius, in meters (Plane WP_LOITER_RAD, Rover LOIT_RADIUS; negative
 *  = anticlockwise): the Actions tab sets it, the DATA map draws it around a guided target. */
export const LOITER_RADIUS_PARAMS = ["WP_LOITER_RAD", "LOIT_RADIUS"];

const LOITER_TURNS = 18;

const FIELD: Record<RadiusKind, string> = { loiter: "radius", accept: "acceptRadius" };

export function missionRadii(items: MissionItem[], family: Family, param: (name: string) => number | undefined): RadiusCircle[] {
  const out: RadiusCircle[] = [];
  items.forEach((it, index) => {
    if (!isPositional(it)) return;
    for (const kind of ["loiter", "accept"] as const) {
      const value = getField(it, FIELD[kind], family);
      if (value === undefined) continue; // this command has no such column for this vehicle
      // The vehicle's parameter where the firmware flies it instead (fallbacks.ts).
      let flown = paramRadius(it.command, FIELD[kind], family, value, param);
      // Not read yet: the firmware's default (drawn fainter, said to be assumed).
      const assumed = flown === undefined && (flown = paramRadius(it.command, FIELD[kind], family, value, (n) => ASSUMED_PARAMS[n])) !== undefined;
      const fromParam = flown !== undefined;
      if (!fromParam && (value === 0 || radiusIgnored(it.command, FIELD[kind], family))) continue; // parameter not known
      const signed = flown ?? value;
      // A plane's LOITER_TURNS keeps its own radius rounded down over 255 m.
      const kept = !fromParam && family === PLANE && it.command === LOITER_TURNS;
      const radius = kept ? loiterRadiusFlown(Math.abs(signed)) : Math.abs(signed);
      if (!(radius > 0 && Number.isFinite(radius))) continue;
      const c: RadiusCircle = { index, lat: it.x, lon: it.y, radius, kind, fromParam, ...(assumed ? { assumed: true } : {}) };
      if (kind === "loiter" && family !== ROVER) c.direction = signed < 0 ? "ccw" : "cw";
      out.push(c);
    }
  });
  return out;
}

const R_EARTH = 6371008.8;

/** The point `radius` meters from the center on `bearing` (radians clockwise from north), as
 *  [lon, lat], its longitude kept continuous with the center's (no tear at the antimeridian). */
export function destination(lat: number, lon: number, radius: number, bearing: number): [number, number] {
  const φ1 = (lat * Math.PI) / 180;
  const λ1 = (lon * Math.PI) / 180;
  const δ = radius / R_EARTH;
  const φ2 = Math.asin(Math.sin(φ1) * Math.cos(δ) + Math.cos(φ1) * Math.sin(δ) * Math.cos(bearing));
  const λ2 = λ1 + Math.atan2(Math.sin(bearing) * Math.sin(δ) * Math.cos(φ1), Math.cos(δ) - Math.sin(φ1) * Math.sin(φ2));
  return [lon + ((λ2 - λ1) * 180) / Math.PI, (φ2 * 180) / Math.PI];
}

/** A closed ring of [lon, lat] points `radius` meters from the center (great-circle distance),
 *  running clockwise (north, east, south, west), or counter-clockwise when `direction` says so:
 *  the maps place direction chevrons along the line in the order of its points. */
export function circleRing(lat: number, lon: number, radius: number, direction: LoiterDirection = "cw", segments = 72): [number, number][] {
  const ring: [number, number][] = [];
  for (let i = 0; i <= segments; i++) ring.push(destination(lat, lon, radius, (i / segments) * 2 * Math.PI));
  return direction === "ccw" ? ring.reverse() : ring;
}
