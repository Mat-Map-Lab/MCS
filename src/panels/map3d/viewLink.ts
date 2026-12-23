// A Map tab's 2D map and its 3D view look at the same place: switching between them never moves you
// (user requirement). 3D opens on the 2D map's center from the distance that shows as much of the
// ground; back in 2D the map is where 3D looked, at that scale, or untouched if nothing moved in 3D.
// Follow is one setting: on, both are at the vehicle.
import type { Map as MlMap } from "maplibre-gl";
import { getSetting, setSetting } from "../../core/settings";
import { firstFixFor } from "../map/firstFix";
import type { Pivot } from "./orbit";

/** The 2D map under a 3D view. */
export interface ViewLink {
  map: MlMap;
  /** False once the tab has closed: the 2D map is gone. */
  alive: () => boolean;
  /** The tab's Follow setting (Flight mode). */
  followKey: string;
}

/** Meters per pixel at the equator, zoom 0 (512 px tiles). */
const M_PER_PX = 40_075_016.686 / 512;
const D2R = Math.PI / 180;

/** How far (m) to look from to see as much of the ground as a 2D map at `zoom`, in a view
 *  `heightPx` tall and `fovDeg` high. */
export function distOfZoom(zoom: number, lat: number, heightPx: number, fovDeg: number): number {
  return ((M_PER_PX * Math.cos(lat * D2R)) / 2 ** zoom) * (heightPx / 2 / Math.tan((fovDeg * D2R) / 2));
}

/** The reverse of distOfZoom. */
export function zoomOfDist(dist: number, lat: number, heightPx: number, fovDeg: number): number {
  return Math.log2(distOfZoom(0, lat, heightPx, fovDeg) / dist);
}

const LOOK_STEPS = 400;
/** The ground seen at the middle of a view from `camera` toward `pivot` (lon, lat, height as drawn):
 *  the pivot is above or below it once the view was moved over hills. `groundAt`: its height as
 *  drawn there (null: not loaded). Null when the view meets no ground up to 5 times as far. */
export function seenGround(camera: Pivot, pivot: Pivot, groundAt: (lon: number, lat: number) => number | null): [number, number] | null {
  const at = (t: number): Pivot => [0, 1, 2].map((i) => camera[i] + (pivot[i] - camera[i]) * t) as Pivot;
  const under = (t: number) => {
    const [lon, lat, h] = at(t);
    const ground = groundAt(lon, lat);
    return ground !== null && h <= ground;
  };
  let before = 0;
  for (let i = 1; i <= LOOK_STEPS; i++) {
    let t = (5 * i) / LOOK_STEPS;
    if (!under(t)) {
      before = t;
      continue;
    }
    for (let k = 0; k < 20; k++) {
      const mid = (before + t) / 2;
      if (under(mid)) t = mid;
      else before = mid;
    }
    const [lon, lat] = at(t);
    return [lon, lat];
  }
  return null;
}

/** How each tab's 3D view was turned when it was last left: it opens so again. */
export const lastTurn = new WeakMap<MlMap, { bearing: number; pitch: number }>();

export const followOf = (link: ViewLink) => getSetting<boolean>(link.followKey, true);
export function setFollowOf(link: ViewLink, on: boolean) {
  if (followOf(link) !== on) setSetting(link.followKey, on);
}
export const firstFixOf = (link: ViewLink) => firstFixFor(link.map);
