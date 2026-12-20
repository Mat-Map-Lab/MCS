// One map, several jobs. The Map panel (MapView.tsx) is one MapLibre map that works in a mode:
// Flight (the vehicles, nothing editable), Plan (the plan's editor) or Start position (the
// simulator's start). The classic panels (Flight Map, Planner Map, Start Position) are the same
// map locked to one mode, kept so saved layouts open as before; "Unlock: switch to Map" turns
// one into a Map panel in place, with its view, map type and layers. The classic panels are to be
// phased out.
// Which maps are in Plan mode (for the planning shortcuts) is in shell/planShortcuts.ts, loaded at
// startup; this file loads with the maps.
import { getSetting, isSettingSaved } from "../../core/settings";
import { instanceKey } from "../instances";

export type MapMode = "flight" | "plan" | "sim";

export const MAP_MODES: { id: MapMode; label: string; title: string }[] = [
  { id: "flight", label: "Flight", title: "Flight: the vehicles, their track, mission and traffic; nothing on the map can be edited" },
  { id: "plan", label: "Plan", title: "Plan: edit the plan (mission, geofence, rally points, surveys) on the map" },
  { id: "sim", label: "Start position", title: "Start position: where the simulated vehicle starts (SIMULATION)" },
];

export const modeLabel = (m: MapMode) => MAP_MODES.find((x) => x.id === m)!.label;

/** The Map panel's module id (registry.ts). */
export const MAP_MODULE = "omniMap";

/** The Map panel's settings (per panel copy: panels/instances). `mode` is the mode it opens in;
 *  Plan entered from Flight with "Edit plan" is not saved (a restart opens in Flight). */
export const MAP_KEYS = {
  view: "omniMap.view",
  type: "omniMap.type",
  mode: "omniMap.mode",
  follow: "omniMap.follow",
  flightHidden: "omniMap.flightHidden",
  planHidden: "omniMap.planHidden",
} as const;

/** A classic map panel: the mode it is locked to and the settings keys it has always used. */
export interface ClassicMap {
  mode: MapMode;
  /** Where its view is saved. */
  view: string;
  /** Its map type setting ("map.type": shared by the maps that have no own). */
  type: string;
  /** Per panel copy (instanceKey) or one for every panel. */
  perCopy: boolean;
  follow?: string;
  hidden?: string;
}

export const CLASSIC_MAPS: Record<string, ClassicMap> = {
  map: { mode: "flight", view: "map.view", type: "map.type", perCopy: true, follow: "map.follow", hidden: "map.hidden" },
  planMap: { mode: "plan", view: "plan.view", type: "map.type", perCopy: false, hidden: "plan.hidden" },
  simMap: { mode: "sim", view: "sim.view", type: "map.type", perCopy: false },
};

/**
 * What a classic map panel hands to the Map panel that replaces it ("Unlock: switch to Map"):
 * base settings keys of the Map panel → values, only those the classic panel has saved (the
 * others start from their defaults).
 */
export function unlockSettings(classicModule: string, instanceId: string): Record<string, unknown> {
  const c = CLASSIC_MAPS[classicModule];
  if (!c) return {};
  const key = (base: string) => (c.perCopy ? instanceKey(base, instanceId) : base);
  const out: Record<string, unknown> = { [MAP_KEYS.mode]: c.mode };
  const carry = (from: string | undefined, to: string) => {
    if (!from) return;
    const k = key(from);
    // A copy that never saved its own still has the first copy's (where it started from).
    const src = isSettingSaved(k) ? k : isSettingSaved(from) ? from : null;
    if (src !== null) out[to] = getSetting<unknown>(src, null);
  };
  carry(c.view, MAP_KEYS.view);
  carry(c.type, MAP_KEYS.type);
  carry(c.follow, MAP_KEYS.follow);
  carry(c.hidden, c.mode === "plan" ? MAP_KEYS.planHidden : MAP_KEYS.flightHidden);
  return out;
}
