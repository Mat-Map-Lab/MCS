// The connected vehicle won't follow the ground on the mission's Terrain waypoints: its terrain
// system is off. MCS otherwise assumes it has terrain data on board (pre-arm waits for it), so this
// is the one case the plan is flown differently; the table marks every Terrain waypoint (and on a
// plane the legs that would hit the ground) and a caution toast says so once.
//
// Read by name on connect (mission/fallbacks.ts ALSO_READ), never the full list; a parameter the
// firmware doesn't have (PX4) leaves this off.
import { t } from "@lingui/core/macro";
import { autopilotParamValue, paramStore, singleParamStore } from "../vehicle/paramStore";
import { createStore } from "../core/store";
import { vehicleStore } from "../core/telemetry";
import type { MissionItem } from "../core/types";
import { toast } from "../shell/toast";
import { COPTER, PLANE, familyOf, isPositional } from "./catalog";
import { FRAME_TERRAIN } from "./geo";
import { planStore } from "./planStore";

export interface TerrainOff {
  /** Plane: flies Terrain altitudes above home. Copter: terrain failsafe (RTL or Land). */
  plane: boolean;
  /** Why, for the Frame cell's tooltip and the toast. */
  text: string;
}

/** ArduPlane: TERRAIN_ENABLE 0 makes set_target_altitude_location use the Terrain altitude above
 *  home (it never gets a terrain height). Pre-arm fails "terrain disabled" with Terrain items
 *  (AP_Arming::terrain_checks) unless the PARAMETERS arming check is off. */
const planeText = () =>
  t`Terrain following is off on this plane (TERRAIN_ENABLE = 0): it won't arm with Terrain waypoints ("terrain disabled") unless its PARAMETERS arming check is off, and then flies their altitudes above home in a straight line. Set TERRAIN_ENABLE to 1, or give these waypoints Absolute or Relative altitudes.`;
/** ArduCopter: with no terrain source (no terrain database, no rangefinder: AC_WPNav
 *  get_terrain_source) a Terrain waypoint can't be set, and mode_auto calls
 *  failsafe_terrain_on_event: "Failsafe: Terrain data missing", then RTL (or Land). */
const copterText = () =>
  t`Terrain following is off on this copter (TERRAIN_ENABLE = 0, WPNAV_RFND_USE = 0): at a Terrain waypoint it triggers its terrain failsafe ("Failsafe: Terrain data missing") and returns home (RTL) or lands. Turn on TERRAIN_ENABLE or a rangefinder, or give these waypoints Absolute or Relative altitudes.`;

/** Whether a vehicle family with these parameter values (undefined: not known) has no terrain
 *  source for Terrain waypoints. */
export function terrainOffFor(family: number | null, value: (name: string) => number | undefined): TerrainOff | null {
  if (family === PLANE)
    return value("TERRAIN_ENABLE") === 0
      ? {
          plane: true,
          get text() {
            return planeText();
          },
        }
      : null;
  if (family === COPTER)
    return value("TERRAIN_ENABLE") === 0 && value("WPNAV_RFND_USE") === 0
      ? {
          plane: false,
          get text() {
            return copterText();
          },
        }
      : null;
  return null;
}

export const hasTerrainWaypoint = (items: readonly MissionItem[]) => items.some((it) => isPositional(it) && it.frame === FRAME_TERRAIN);

/** Set while a connected vehicle has its terrain system off and the mission has a Terrain
 *  waypoint. */
export const terrainOffStore = createStore<TerrainOff | null>(null);

function update() {
  const v = vehicleStore.get();
  const off = v?.connected && hasTerrainWaypoint(planStore.get().items) ? terrainOffFor(familyOf(v.firmware), autopilotParamValue) : null;
  const was = terrainOffStore.get();
  if (off?.text === was?.text) return;
  terrainOffStore.set(off);
  if (off) toast(off.text, { severity: "warn" });
}

let started = false;
/** Watch the vehicle, its parameters and the mission (once, at startup). */
export function startTerrainOffWatch() {
  if (started) return;
  started = true;
  vehicleStore.subscribe(update);
  paramStore.subscribe(update);
  singleParamStore.subscribe(update);
  planStore.subscribe(update);
  update();
}
