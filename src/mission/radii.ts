// Radius circles for mission items, for the maps: loiter radius (LOITER_UNLIM / TURNS / TIME /
// TO_ALT…) and waypoint acceptance radius. Values come ONLY through the fixed-column mapping
// (`getField`), so a circle always shows the same parameter the table's column shows.
// A radius of 0 means "use the autopilot's parameter"; when the vehicle's parameters are loaded
// (CONFIG) that value is drawn instead, marked `fromParam` (drawn fainter).
import type { MissionItem } from "../core/types";
import { type Family, PLANE, getField, isPositional } from "./catalogue";

export type RadiusKind = "loiter" | "accept";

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
      let radius = Math.abs(value);
      let fromParam = false;
      if (radius === 0) {
        const name = PARAM_FALLBACK[kind][family];
        const p = name ? param(name) : undefined;
        if (p === undefined) continue;
        radius = Math.abs(p);
        fromParam = true;
      }
      if (radius > 0 && Number.isFinite(radius)) out.push({ index, lat: it.x, lon: it.y, radius, kind, fromParam });
    }
  });
  return out;
}

const R_EARTH = 6371008.8;

/** A closed ring of [lon, lat] points `radius` metres from the centre (great-circle distance). */
export function circleRing(lat: number, lon: number, radius: number, segments = 72): [number, number][] {
  const φ1 = (lat * Math.PI) / 180;
  const λ1 = (lon * Math.PI) / 180;
  const δ = radius / R_EARTH;
  const ring: [number, number][] = [];
  for (let i = 0; i <= segments; i++) {
    const θ = (i / segments) * 2 * Math.PI;
    const φ2 = Math.asin(Math.sin(φ1) * Math.cos(δ) + Math.cos(φ1) * Math.sin(δ) * Math.cos(θ));
    const λ2 = λ1 + Math.atan2(Math.sin(θ) * Math.sin(δ) * Math.cos(φ1), Math.cos(δ) - Math.sin(φ1) * Math.sin(φ2));
    // Keep longitudes continuous with the centre so a circle on the antimeridian isn't torn.
    ring.push([lon + (((λ2 - λ1) * 180) / Math.PI), (φ2 * 180) / Math.PI]);
  }
  return ring;
}
