// Mission geometry: the flight path and leg distances.
import { distanceM } from "../core/fields";
import type { MissionItem } from "../core/types";
import { isPositional } from "./catalogue";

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
