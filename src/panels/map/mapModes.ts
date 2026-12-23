// One map, several jobs. The Map panel (MapView.tsx) is one MapLibre map that works in a mode:
// Flight (the vehicles, nothing editable; SIMULATE's map too, showing the simulator's start), Plan (the
// plan's editor) or Review (the log open: logReview). The mode a tab opens in is its variant
// (registry.ts, PanelVariants): the add-panel menu offers a Flight Map, a Mission Map and a Log Map,
// each tab is titled by
// its mode, and the tab's settings (its right-click menu: MapTabSettings) change it.
// Which maps are in Plan mode (for the planning shortcuts) is in shell/planShortcuts.ts. This file
// loads at startup (the registry): keep it small.
import { t } from "@lingui/core/macro";
import { WEB } from "../../core/platform";
import { getSetting, savedKeys, savedValue, setSetting } from "../../core/settings";
import { instanceKey, newCopyId } from "../instances";
import type { ModuleHome, PanelVariants } from "../registry";

export type MapMode = "flight" | "plan" | "review";

/** `home`: the add-panel menu column (screen) the mode's row is under. The browser builds have no
 *  log files: no Review there. */
export const MAP_MODES: { id: MapMode; tab: string; home: ModuleHome; title: string }[] = (
  [
    {
      id: "flight",
      get tab() {
        return t`Flight Map`;
      },
      home: "data",
      get title() {
        return t`Flight Map: the vehicles, their track, mission and traffic; nothing on the map can be edited`;
      },
    },
    {
      id: "plan",
      get tab() {
        return t`Mission Map`;
      },
      home: "plan",
      get title() {
        return t`Mission Map: edit the plan (mission, geofence, rally points, surveys) on the map`;
      },
    },
    {
      id: "review",
      get tab() {
        return t`Log Map`;
      },
      home: "log",
      get title() {
        return t`Log Map: the open log's flight paths (GPS and EKF), its mission and messages, at the moment pointed at on the Log Graph`;
      },
    },
  ] satisfies { id: MapMode; tab: string; home: ModuleHome; title: string }[]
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
  /** The Log Map's hidden layers, in 2D and 3D (logReview/logLayers.tsx). */
  reviewHidden: "omniMap.reviewHidden",
  /** Flight shown in 3D (the 3D button; Map3dView). */
  threeD: "omniMap.3d",
} as const;

/** The Simulator start flag's layer (sim/simStart.tsx), and what a map's hidden layers setting
 *  holds while it is on (dataLayers.ts: a layer off until switched on). */
export const SIM_START_ID = "simstart";
const SIM_START_ON = `+${SIM_START_ID}`;

/** The Simulator Start maps of earlier versions, as Flight Maps showing the start flag. At startup,
 *  so also after a profile is applied (it reloads). */
export function migrateSimMaps() {
  for (const key of savedKeys()) {
    if ((key !== MAP_KEYS.mode && !key.startsWith(`${MAP_KEYS.mode}@`)) || savedValue(key) !== "sim") continue;
    setSetting(key, "flight");
    showSimStart(key.slice(MAP_KEYS.mode.length));
  }
}
/** Switches the start flag on in a Flight Map (`suffix`: its settings keys' "@<panel id>"). */
function showSimStart(suffix: string) {
  const key = MAP_KEYS.flightHidden + suffix;
  const list = getSetting<string[]>(key, getSetting<string[]>(MAP_KEYS.flightHidden, [])); // a copy starts as the first
  if (!list.includes(SIM_START_ON)) setSetting(key, [...list, SIM_START_ON]);
}
migrateSimMaps();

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

/** A new Flight Map tab that shows the simulator's start, in 2D whatever the first Map tab is in
 *  (SIMULATE's default map). */
export function newSimMapTab(): string {
  const id = newMapTab("flight");
  showSimStart(`@${id}`);
  setSetting(instanceKey(MAP_KEYS.threeD, id), false);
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
