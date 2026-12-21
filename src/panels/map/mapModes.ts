// One map, several jobs. The Map panel (MapView.tsx) is one MapLibre map that works in a mode:
// Flight (the vehicles, nothing editable), Plan (the plan's editor), Start position (the
// simulator's start) or Review (the log open: logReview). The mode a tab opens in is its variant
// (registry.ts, PanelVariants): the add-panel menu offers a Flight Map, a Mission Map, a Start
// Position and a Log Map, each tab is titled by
// its mode, and the tab's settings (its right-click menu: MapTabSettings) change it.
// Which maps are in Plan mode (for the planning shortcuts) is in shell/planShortcuts.ts. This file
// loads at startup (the registry): keep it small.
import { WEB } from "../../core/platform";
import { getSetting, setSetting } from "../../core/settings";
import { instanceKey, newCopyId } from "../instances";
import type { ModuleHome, PanelVariants } from "../registry";

export type MapMode = "flight" | "plan" | "sim" | "review";

/** `home`: the add-panel menu column (screen) the mode's row is under. The browser builds have no
 *  log files: no Review there. */
export const MAP_MODES: { id: MapMode; label: string; tab: string; home: ModuleHome; title: string }[] = (
  [
    {
      id: "flight",
      label: "Flight",
      tab: "Flight Map",
      home: "data",
      title: "Flight: the vehicles, their track, mission and traffic; nothing on the map can be edited",
    },
    { id: "plan", label: "Plan", tab: "Mission Map", home: "plan", title: "Plan: edit the plan (mission, geofence, rally points, surveys) on the map" },
    { id: "sim", label: "Start position", tab: "Start Position", home: "sim", title: "Start position: where the simulated vehicle starts (SIMULATION)" },
    {
      id: "review",
      label: "Review",
      tab: "Log Map",
      home: "log",
      title: "Review: the open log's flight paths (GPS and EKF), its mission and messages, at the moment pointed at on the Log Graph",
    },
  ] satisfies { id: MapMode; label: string; tab: string; home: ModuleHome; title: string }[]
).filter((m) => !(WEB && m.id === "review"));

const isMode = (v: unknown): v is MapMode => MAP_MODES.some((m) => m.id === v);

/** The Map panel's module id (registry.ts). */
export const MAP_MODULE = "omniMap";

/** The Map panel's settings (per tab: every Map tab is a copy, panels/instances). `mode` is the
 *  mode it opens in; Plan entered from Flight with "Edit plan" is not saved (a restart opens in
 *  Flight). */
export const MAP_KEYS = {
  view: "omniMap.view",
  type: "omniMap.type",
  mode: "omniMap.mode",
  follow: "omniMap.follow",
  flightHidden: "omniMap.flightHidden",
  planHidden: "omniMap.planHidden",
  /** Flight shown in 3D (the 3D button; Map3dView). */
  threeD: "omniMap.3d",
} as const;

/** A stored mode as a mode (one not known, say from an imported profile: Flight). */
export const asMapMode = (v: unknown): MapMode => (isMode(v) ? v : "flight");

/** The mode the Map tab `panelId` opens in. */
export const mapModeOf = (panelId: string | null): MapMode => {
  const v = getSetting<string>(instanceKey(MAP_KEYS.mode, panelId), "flight");
  return asMapMode(v);
};

const listeners = new Set<() => void>();

/** Sets the mode a Map tab opens in (its tab settings); its title follows. */
export function setMapMode(panelId: string, mode: MapMode) {
  setSetting(instanceKey(MAP_KEYS.mode, panelId), mode);
  listeners.forEach((f) => f());
}

/** A new Map tab's id, opening in `mode` (default layouts: each screen's map is its own tab, with
 *  its own view, map type and layers). */
export function newMapTab(mode: MapMode): string {
  const id = newCopyId(MAP_MODULE);
  setSetting(instanceKey(MAP_KEYS.mode, id), mode);
  return id;
}

/** The Map module's variants: the mode a tab opens in. */
export const mapVariants: PanelVariants = {
  key: MAP_KEYS.mode,
  list: () => MAP_MODES.map((m) => ({ value: m.id, title: m.tab, home: m.home })),
  titleOf: (v) => MAP_MODES.find((m) => m.id === v)?.tab ?? null,
  subscribe(fn) {
    listeners.add(fn);
    return () => listeners.delete(fn);
  },
};
