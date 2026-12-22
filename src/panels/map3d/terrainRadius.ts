// How far around the vehicle the 3D views show terrain (SETTINGS > General > Map and terrain
// data, TerrainRadiusSetting): the 3D Flight Map's (every Map tab's 3D view) and Synthetic
// Vision's, each its own. Stored in m (SI); Rust keeps it within the same limits
// (terrain_heatmap::Radius3d) and draws the tiles, contour lines and color range to it. Beyond
// it the terrain is a flat plane; each larger radius reads and downloads more terrain.
// Kept free of map code: the Settings page imports it.
import { getSetting, setSetting, subscribeSetting, useSetting } from "../../core/settings";
import { type Units, getUnits } from "../../core/units";

export type TerrainView = "map3d" | "synthVision";

/** Written out in full (profile.test.ts finds the keys in the code). */
export const TERRAIN_RADIUS_KEY: Record<TerrainView, string> = {
  map3d: "map3d.terrainRadius",
  synthVision: "synthVision.terrainRadius",
};

/** Rust's MIN_RADIUS_3D_M, MAX_RADIUS_3D_M and RADIUS_3D_M (the default), m. */
export const TERRAIN_RADIUS = { min: 5_000, max: 100_000, default: 30_000 } as const;

/** Within the limits; anything not a number is the default. */
export function clampRadius(m: unknown): number {
  return typeof m === "number" && Number.isFinite(m) ? Math.min(TERRAIN_RADIUS.max, Math.max(TERRAIN_RADIUS.min, m)) : TERRAIN_RADIUS.default;
}

export const getTerrainRadius = (view: TerrainView): number => clampRadius(getSetting<number>(TERRAIN_RADIUS_KEY[view], TERRAIN_RADIUS.default));

export const setTerrainRadius = (view: TerrainView, m: number) => setSetting(TERRAIN_RADIUS_KEY[view], clampRadius(m));

export const subscribeTerrainRadius = (view: TerrainView, fn: () => void) => subscribeSetting(TERRAIN_RADIUS_KEY[view], fn);

export function useTerrainRadius(view: TerrainView): number {
  const [m] = useSetting<number>(TERRAIN_RADIUS_KEY[view], TERRAIN_RADIUS.default);
  return clampRadius(m);
}

/** The radius is tens of km: shown in the long unit beside the chosen distance unit (SETTINGS >
 *  General): km for meters, statute miles for feet and miles, nautical miles for nm. */
export function radiusUnit(units: Units = getUnits()): { label: string; m: number; decimals: number } {
  switch (units.dist) {
    case "ft":
    case "mi":
      return { label: "mi", m: 1609.344, decimals: 1 };
    case "nm":
      return { label: "nm", m: 1852, decimals: 1 };
    default:
      return { label: "km", m: 1000, decimals: 1 };
  }
}

/** "30 km", "18.6 mi". */
export function formatRadius(m: number, units: Units = getUnits()): string {
  const u = radiusUnit(units);
  return `${Number((m / u.m).toFixed(u.decimals))} ${u.label}`;
}
