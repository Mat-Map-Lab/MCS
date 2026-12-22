// The two missions' colors on every map, 2D and 3D: what is on the vehicle yellow (the mission
// color MCS always had), the plan cyan, so a plan being changed never passes for what the vehicle
// flies. CSS variables --mission-vehicle and --mission-plan (styles.css); map data, the same in
// every theme.
import type { LayerGroup } from "./layerGroups";

const FALLBACK: Record<LayerGroup, string> = { vehicle: "#ffe14d", plan: "#36e2e2" };

/** The mission color of `group` (a CSS color). */
export function missionColor(group: LayerGroup): string {
  return getComputedStyle(document.documentElement).getPropertyValue(`--mission-${group}`).trim() || FALLBACK[group];
}

/** The same as RGBA (0..1), for the 3D view's lines; `alpha` its opacity. */
export function missionRgba(group: LayerGroup, alpha = 0.9): number[] {
  const hex = /^#([0-9a-f]{6})$/i.exec(missionColor(group))?.[1] ?? FALLBACK[group].slice(1);
  return [0, 2, 4].map((i) => parseInt(hex.slice(i, i + 2), 16) / 255).concat(alpha);
}

/** Every mission line's dark outline (casing), drawn under it: it keeps the line seen on light
 *  and dark imagery alike (a dashed line's outline is dashed with it). Map data, the same in every
 *  theme. */
export const CASING = "#000";
export const CASING_OPACITY = 0.85;
/** How much wider the outline is than its line, in pixels (half on each side). */
export const CASING_PX = 3;

/** A dashed path's pattern, in line widths: dashes and gaps in equal lengths, long enough not to
 *  flicker. */
export const DASHES = [3, 3];

/** The orange lines' pattern (DO_JUMPs, loiter exits, the return after a RETURN_TO_LAUNCH;
 *  mission/extraLines.ts), in line widths: a dash in their mission's color, one in orange, a gap;
 *  on a dark outline (CASING) under both dashes. 2D: missionOverlay.ts; 3D: scene3d.ts. */
export const JUMP_DASHES = [3, 3, 2] as const;
