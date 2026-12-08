// Mission geometry: the flight path and leg distances.
import { distanceM } from "../core/fields";
import type { MissionItem } from "../core/types";
import { isPositional } from "./catalog";

export interface PathPoint {
  /** Index in the items array (-1 = home). */
  index: number;
  lat: number;
  lon: number;
}

/** Points the vehicle flies through, in order: home, then positional items. */
export function missionPath(home: MissionItem | null, items: MissionItem[]): PathPoint[] {
  const pts: PathPoint[] = [];
  if (home && (home.x !== 0 || home.y !== 0)) pts.push({ index: -1, lat: home.x, lon: home.y });
  items.forEach((it, index) => {
    if (isPositional(it)) pts.push({ index, lat: it.x, lon: it.y });
  });
  return pts;
}

/** Distance (m) from the previous path point to each item; null for non-positional items. */
export function legDistances(home: MissionItem | null, items: MissionItem[]): (number | null)[] {
  const out: (number | null)[] = items.map(() => null);
  let prev = home && (home.x !== 0 || home.y !== 0) ? { lat: home.x, lon: home.y } : null;
  items.forEach((it, i) => {
    if (!isPositional(it)) return;
    if (prev) out[i] = distanceM(prev.lat, prev.lon, it.x, it.y);
    prev = { lat: it.x, lon: it.y };
  });
  return out;
}

export function totalDistance(home: MissionItem | null, items: MissionItem[]): number {
  return legDistances(home, items).reduce<number>((a, d) => a + (d ?? 0), 0);
}

/** Initial great-circle bearing (degrees, 0-360) from point 1 to point 2. */
export function bearingDeg(lat1: number, lon1: number, lat2: number, lon2: number): number {
  const r = Math.PI / 180;
  const φ1 = lat1 * r;
  const φ2 = lat2 * r;
  const Δλ = (lon2 - lon1) * r;
  const y = Math.sin(Δλ) * Math.cos(φ2);
  const x = Math.cos(φ1) * Math.sin(φ2) - Math.sin(φ1) * Math.cos(φ2) * Math.cos(Δλ);
  return ((Math.atan2(y, x) / r) + 360) % 360;
}

/** The leg from a waypoint to the next one. */
export interface NextLeg {
  /** Degrees true, 0-360. */
  bearing: number;
  /** Climb (+) / descent (-) angle in degrees; null when the two altitudes can't be compared
   *  (Rel vs Abs without home) or the leg follows the terrain (see `terrain`). */
  aoc: number | null;
  /** An end is in the Terrain frame: the autopilot follows the ground along the leg (ArduPlane
   *  re-reads the terrain under the aircraft every update; Copter every tick), so the angle
   *  between the ends isn't the slope flown and can't be locked; mission/terrainLegs.ts works out
   *  the flown profile from the ground. */
  terrain: boolean;
}

export const FRAME_ABS = 0;
export const FRAME_REL = 3;
export const FRAME_TERRAIN = 10;

/**
 * For home and each item: bearing and climb angle to the next waypoint (non-positional items
 * like DO_JUMP are skipped; they and the last waypoint get null). Altitudes in the same frame are
 * compared directly; Rel vs Abs uses the home altitude; a leg with a Terrain end has no angle here.
 */
export function nextLegs(home: MissionItem | null, items: MissionItem[]): { home: NextLeg | null; items: (NextLeg | null)[] } {
  const hasHome = !!home && (home.x !== 0 || home.y !== 0);
  type Pt = { index: number; lat: number; lon: number; alt: number; frame: number };
  const pts: Pt[] = [];
  if (hasHome) pts.push({ index: -1, lat: home!.x, lon: home!.y, alt: home!.z, frame: FRAME_ABS });
  items.forEach((it, index) => {
    if (isPositional(it)) pts.push({ index, lat: it.x, lon: it.y, alt: it.z, frame: it.frame });
  });
  const homeAlt = hasHome ? home!.z : null;
  const amsl = (p: Pt) => (p.frame === FRAME_ABS ? p.alt : p.frame === FRAME_REL && homeAlt !== null ? p.alt + homeAlt : null);

  const out = { home: null as NextLeg | null, items: items.map(() => null as NextLeg | null) };
  for (let k = 0; k + 1 < pts.length; k++) {
    const a = pts[k];
    const b = pts[k + 1];
    const dist = distanceM(a.lat, a.lon, b.lat, b.lon);
    const terrain = a.frame === FRAME_TERRAIN || b.frame === FRAME_TERRAIN;
    let dz: number | null = null;
    if (terrain) dz = null;
    else if (a.frame === b.frame) dz = b.alt - a.alt;
    else {
      const za = amsl(a);
      const zb = amsl(b);
      if (za !== null && zb !== null) dz = zb - za;
    }
    const leg: NextLeg = {
      bearing: bearingDeg(a.lat, a.lon, b.lat, b.lon),
      aoc: dz === null || dist < 0.1 ? null : (Math.atan2(dz, dist) * 180) / Math.PI,
      terrain,
    };
    if (a.index === -1) out.home = leg;
    else out.items[a.index] = leg;
  }
  return out;
}
