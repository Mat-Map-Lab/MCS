// The mission lists as two groups of layers on every map (layerGroups.ts): On vehicle (the
// selected vehicle's mission, geofence and rally points as read from it; never editable) and Plan
// (MCS's own lists; editable in Plan mode only). Each list of each group has its switch in the
// Layers panel. Flight mode shows On vehicle and starts with Plan off; Plan mode the reverse.
//
// When a list is shown in both groups:
//  - the same in both (just read or written): drawn once (Flight: the vehicle's, Plan: the plan's,
//    which is being edited), and the map says "Plan matches vehicle";
//  - different: both drawn, the vehicle's louder (what the aircraft will fly: solid, thicker) and
//    the plan's quiet (dashed, thinner); only the plan's waypoints keep their numbers (they match
//    the Mission table), the vehicle's are dots (styles.css, .lists-both-*).
//
// Drawing them: listGroups.ts. This file decides, free of MapLibre.
import { t } from "@lingui/core/macro";
import type { MissionItem, MissionKind } from "../../core/types";
import { isPositional } from "../../mission/catalog";
import { type VehicleModel, rtlTarget } from "../../mission/terrainLegs";
import type { DataLayer } from "./dataLayers";
import type { Emphasis, LayerGroup } from "./layerGroups";
import type { MapMode } from "./mapModes";

export const LIST_KINDS: readonly MissionKind[] = ["mission", "fence", "rally"];

/** The layer ids of each group's lists. */
export const LIST_LAYER_IDS: Record<LayerGroup, Record<MissionKind, string>> = {
  vehicle: { mission: "vmission", fence: "vfence", rally: "vrally" },
  plan: { mission: "pmission", fence: "pfence", rally: "prally" },
};

/** The ids the Flight Map and Planner Map saved before the groups (each meant its own group). */
export const FLIGHT_RENAME: Record<string, string> = { mission: "vmission", fence: "vfence", rally: "vrally" };
export const PLAN_RENAME: Record<string, string> = { mission: "pmission", fence: "pfence", rally: "prally" };

/** Each group's mission color (CSS): the plan's yellow, the vehicle's own (theme variable). */
export const MISSION_COLORS: Record<LayerGroup, string> = { vehicle: "var(--mission-vehicle)", plan: "var(--mission-plan)" };

/** A group's list layers. `prefixes`: the style layer prefixes of its mission and fence overlays;
 *  `off`: hidden until switched on. */
export function listLayers(group: LayerGroup, prefixes: { mission: string[]; fence: string[] }, off: boolean): DataLayer[] {
  const ids = LIST_LAYER_IDS[group];
  const vehicle = group === "vehicle";
  // Getters: the lists are made at module level (FlightMode), the text is read where shown.
  return [
    {
      id: ids.mission,
      get label() {
        return t`Mission`;
      },
      swatch: MISSION_COLORS[group],
      layers: prefixes.mission,
      get title() {
        return vehicle ? t`The selected vehicle's mission, as read from it` : t`The plan's mission (MISSION, the Mission panel)`;
      },
      off,
    },
    {
      id: ids.fence,
      get label() {
        return t`Geofence`;
      },
      layers: prefixes.fence,
      get title() {
        return vehicle ? t`The selected vehicle's geofence, as read from it` : t`The plan's geofence (MISSION, the Mission panel)`;
      },
      off,
    },
    {
      id: ids.rally,
      get label() {
        return t`Rally points`;
      },
      get title() {
        return vehicle ? t`The selected vehicle's rally points, as read from it` : t`The plan's rally points (MISSION, the Mission panel)`;
      },
      off,
    },
  ];
}

// ---- the same list?

/** Within float32's precision (a list read back from the vehicle went through MAVLink floats:
 *  about 1.2e-7 of the value), or `abs`. */
const near = (a: number, b: number, abs: number) => Math.abs(a - b) <= Math.max(abs, Math.abs(a) * 1.2e-7);

/** Two items the vehicle would fly the same (MCS's own fields, like the plan's row ids, aside). */
export function sameItem(a: MissionItem, b: MissionItem): boolean {
  return (
    a.command === b.command &&
    a.frame === b.frame &&
    a.autocontinue === b.autocontinue &&
    // MISSION_ITEM_INT: latitude and longitude in 1e-7 degrees.
    near(a.x, b.x, 1.5e-7) &&
    near(a.y, b.y, 1.5e-7) &&
    near(a.z, b.z, 0.01) &&
    near(a.param1, b.param1, 1e-4) &&
    near(a.param2, b.param2, 1e-4) &&
    near(a.param3, b.param3, 1e-4) &&
    near(a.param4, b.param4, 1e-4)
  );
}

/** Two lists the vehicle would fly the same. The mission's home is not compared: the vehicle sets
 *  its own (when it arms, for one). */
export function sameList(a: readonly MissionItem[], b: readonly MissionItem[]): boolean {
  return a.length === b.length && a.every((it, i) => sameItem(it, b[i]));
}

/** MAV_CMD_NAV_RETURN_TO_LAUNCH. */
const RETURN_TO_LAUNCH = 20;

/** Whether two missions that are the same (sameList) also come back the same: a RETURN_TO_LAUNCH's
 *  leg back goes to the rally point the vehicle picks from its own group's list
 *  (terrainLegs.rtlTarget: the nearest, within RALLY_LIMIT_KM, unless home is nearer), so each one
 *  must go to the same rally point, or home, with both lists (`vehicleRally` null: not read, none).
 *  `home`: each group's (null: none); home isn't compared, as sameList doesn't. */
export function sameReturns(
  mission: readonly MissionItem[],
  vehicleRally: readonly MissionItem[] | null,
  planRally: readonly MissionItem[],
  model: Omit<VehicleModel, "rally">,
  home: { vehicle: MissionItem | null; plan: MissionItem | null } = { vehicle: null, plan: null },
): boolean {
  if (!mission.some((it) => it.command === RETURN_TO_LAUNCH) || sameList(vehicleRally ?? [], planRally)) return true;
  const where = (it: MissionItem) => ({ lat: it.x, lon: it.y, alt: it.z, frame: it.frame });
  // Where the vehicle is when it starts back: the last place before it (else home).
  let from: MissionItem | null = null;
  for (const it of mission) {
    if (it.command === RETURN_TO_LAUNCH) {
      const start = from ?? home.plan ?? home.vehicle;
      if (!start) continue;
      const target = (rally: readonly MissionItem[], h: MissionItem | null) => {
        const rt = rtlTarget(where(start), where(h ?? start), { ...model, rally });
        return rt.rally === undefined ? "home" : JSON.stringify(where(rally[rt.rally]));
      };
      if (target(vehicleRally ?? [], home.vehicle) !== target(planRally, home.plan)) return false;
    } else if (isPositional(it)) from = it;
  }
  return true;
}

// ---- what to draw

export interface ListDraw {
  vehicle: boolean;
  plan: boolean;
  /** Both drawn (they differ): the vehicle's loud, the plan's quiet. */
  both: boolean;
  /** Shown in both groups and the same: drawn once. */
  same: boolean;
}

/**
 * Which group draws a list. `vehicle`: the vehicle's list, null while not read (or no vehicle);
 * `shown`: the layer switches. A list shown in both groups and the same is drawn once: by the
 * plan in Plan mode (it is being edited), else by the vehicle. `drawnSame`: false when the same
 * items are drawn differently (a mission's leg back to rally points that differ: sameReturns).
 */
export function listDraw(
  mode: MapMode,
  shown: { vehicle: boolean; plan: boolean },
  vehicle: readonly MissionItem[] | null,
  plan: readonly MissionItem[],
  drawnSame = true,
): ListDraw {
  const known = vehicle !== null;
  const same = known && shown.vehicle && shown.plan && drawnSame && sameList(vehicle, plan);
  const drawVehicle = known && shown.vehicle && !(same && mode === "plan");
  const drawPlan = shown.plan && !(same && mode !== "plan");
  return { vehicle: drawVehicle, plan: drawPlan, both: drawVehicle && drawPlan, same };
}

export const emphasisOf = (d: ListDraw, group: LayerGroup): Emphasis => (!d.both ? "normal" : group === "vehicle" ? "loud" : "quiet");

/** The note on the map: "Plan matches vehicle" when every list shown in both groups (with
 *  something in it) is the same; which is which when they differ; else none. */
export function listsNote(draws: Readonly<Record<MissionKind, ListDraw>>, nonEmpty: Readonly<Record<MissionKind, boolean>>): string | null {
  const compared = LIST_KINDS.filter((k) => (draws[k].same || draws[k].both) && nonEmpty[k]);
  if (!compared.length) return null;
  return compared.every((k) => draws[k].same) ? t`Plan matches vehicle` : t`Plan differs from vehicle`;
}
