// Mission fields an item may leave to the autopilot: 0 there means "the firmware decides", and
// what it does is shown instead (faint in the table, drawn on the maps where it is a circle): the
// best guess at what the vehicle will fly. Each entry follows the firmware's own code
// (ArduPlane stable: commands_logic.cpp, navigation.cpp); add one only where it really does it.
// Copter and Rover have none: a 0 loiter radius there is a 0 radius (the circle shrinks to the point).
//
// Parameter values come from the vehicle's full parameter list when it was read, else from
// reading just these parameters by name when a vehicle connects (never the full list:
// .agents/skills/mcs-params/SKILL.md).
import { t } from "@lingui/core/macro";
import { useMemo } from "react";
import { autopilotParamValue, onThisLink, paramStore, readParamsByName, singleParamStore } from "../vehicle/paramStore";
import { useStore } from "../core/store";
import { vehicleStore } from "../core/telemetry";
import type { MissionItem } from "../core/types";
import { COPTER, type Family, PLANE, familyOf } from "./catalog";

const WAYPOINT = 16;
const LAND = 21;
const TAKEOFF = 22;
/** Commands whose radius column is a loiter circle (a fence circle's radius has no fallback). */
const LOITERS = [17, 18, 19, 31]; // LOITER_UNLIM, LOITER_TURNS, LOITER_TIME, LOITER_TO_ALT

/** What a field left at 0 becomes. `value` is in the field's own unit (SI) and sign (a negative
 *  loiter radius = counter-clockwise). */
export interface FallbackValue {
  value: number;
  /** For the cell's hover text: where the value comes from. */
  source: string;
}

type Lookup = (name: string) => number | undefined;

interface Fallback {
  commands: number[];
  field: string;
  family: Family;
  /** A vehicle parameter (its value as is). */
  param?: string;
  /** Worked out from the mission (with a firmware constant as the last resort). */
  compute?: (items: MissionItem[], index: number, home: MissionItem | null) => FallbackValue;
}

/** Height above home of a TAKEOFF item, as ArduPlane takes it (target altitude - home altitude). */
function aboveHome(it: MissionItem, home: MissionItem | null): number {
  return it.frame === 0 || it.frame === 5 ? it.z - (home?.z ?? 0) : it.z; // terrain frames: about the same
}

const FALLBACKS: Fallback[] = [
  // update_loiter: radius <= 1 flies WP_LOITER_RAD (its sign = direction unless the item says ccw).
  { commands: LOITERS, field: "radius", family: PLANE, param: "WP_LOITER_RAD" },
  // verify_nav_wp: acceptance 0 = WP_RADIUS (less for gentle turns: the turn distance).
  { commands: [WAYPOINT], field: "acceptRadius", family: PLANE, param: "WP_RADIUS" },
  // do_takeoff: pitch <= 0 flies 4°.
  { commands: [TAKEOFF], field: "takeoffPitch", family: PLANE, compute: () => ({ value: 4, source: t`ArduPlane's default takeoff pitch` }) },
  // do_land: abort altitude 0 = the last takeoff's altitude, else 30 m.
  {
    commands: [LAND],
    field: "abortAlt",
    family: PLANE,
    compute: (items, index, home) => {
      for (let i = index - 1; i >= 0; i--) {
        const row = i + 1;
        if (items[i].command === TAKEOFF)
          return { value: aboveHome(items[i], home), source: t`the altitude of the TAKEOFF before it (row ${row}), above home` };
      }
      return { value: 30, source: t`ArduPlane's default abort altitude (no takeoff in this mission; a takeoff earlier in the flight is used instead)` };
    },
  },
];

const find = (command: number, field: string, family: Family) =>
  FALLBACKS.find((f) => f.family === family && f.field === field && f.commands.includes(command));

/** The parameter `command`'s `field` falls back to when it is 0, for this vehicle family. */
export function fallbackParam(command: number, field: string, family: Family): string | undefined {
  return find(command, field, family)?.param;
}

/** ArduPlane's loiter circle when WP_LOITER_RAD is 1 m or less (config.h LOITER_RADIUS_DEFAULT). */
const PLANE_LOITER_DEFAULT = 60;

/** The firmware's defaults for the parameters a fallback reads, assumed until the vehicle's own
 *  are read (no vehicle yet): drawn faint and said to be assumed, never saved (the item keeps its
 *  0, so a vehicle flies its own value). ArduPlane's WP_LOITER_RAD default is 60 m. */
export const ASSUMED_PARAMS: Readonly<Record<string, number>> = { WP_LOITER_RAD: PLANE_LOITER_DEFAULT };
const assumed: Lookup = (name) => ASSUMED_PARAMS[name];

/** ArduPlane never reads a LOITER_TIME radius (no room for it in its mission storage): it always
 *  flies WP_LOITER_RAD, and only a negative value is used, as counter-clockwise. */
export function radiusIgnored(command: number, field: string, family: Family): boolean {
  return command === LOITER_TIME && field === "radius" && family === PLANE;
}
const LOITER_TIME = 19;

/** A plane's LOITER_TIME radius `value` (m) says something the vehicle won't fly (marked in the
 *  table): a radius over 1 m other than WP_LOITER_RAD's, or WP_LOITER_RAD's size made positive
 *  while WP_LOITER_RAD is negative (the plane still circles counter-clockwise: only a negative
 *  item radius changes the direction). With WP_LOITER_RAD unknown, any radius over 1 m. */
export function loiterTimeRadiusMisleads(value: number, wpLoiterRad: number | undefined): boolean {
  if (Math.abs(value) <= 1) return false; // 0, ±1: only the direction
  if (wpLoiterRad === undefined) return true;
  const flown = Math.abs(wpLoiterRad) <= 1 ? PLANE_LOITER_DEFAULT : Math.abs(wpLoiterRad);
  if (Math.abs(Math.abs(value) - flown) > 0.05) return true; // typed in feet: round trip
  return value > 0 && wpLoiterRad < 0;
}

/** The radius the vehicle flies, signed (negative = counter-clockwise), when it uses its parameter
 *  instead of the item's `value`; undefined when it flies the item's own value (or the parameter
 *  isn't known). ArduPlane's update_loiter: a loiter radius of 1 m or less (and every LOITER_TIME)
 *  flies |WP_LOITER_RAD| (60 m if that is 1 or less), counter-clockwise when the item's value is
 *  negative, else the way WP_LOITER_RAD's sign says. An acceptance radius of 0 is WP_RADIUS. */
export function paramRadius(command: number, field: string, family: Family, value: number, param: Lookup): number | undefined {
  const name = fallbackParam(command, field, family);
  if (!name) return undefined;
  const loiter = field === "radius";
  if (!(value === 0 || (loiter && (radiusIgnored(command, field, family) || Math.abs(value) <= 1)))) return undefined;
  const p = param(name);
  if (p === undefined || !Number.isFinite(p)) return undefined;
  if (!loiter) return p;
  const r = Math.abs(p) <= 1 ? PLANE_LOITER_DEFAULT : Math.abs(p);
  return value < 0 || p < 0 ? -r : r;
}

/** A loiter radius as ArduPlane keeps it: "Magnitudes over 255 are rounded down to a multiple of 10
 *  meters, and limited to 2550 meters" (MAV_CMD_NAV_LOITER_TURNS, param3:
 *  ardupilot.org/plane/docs/common-mavlink-mission-command-messages-mav_cmd.html). */
export function loiterRadiusFlown(r: number): number {
  return r > 255 ? Math.min(2550, Math.floor(r / 10) * 10) : r;
}

/** What item `index`'s `field` becomes when it is 0 (call only then), or undefined: no fallback,
 *  or its parameter isn't known. */
export function fieldFallback(
  items: MissionItem[],
  index: number,
  home: MissionItem | null,
  field: string,
  family: Family,
  param: Lookup,
): FallbackValue | undefined {
  const f = find(items[index].command, field, family);
  if (!f) return undefined;
  if (f.compute) return f.compute(items, index, home);
  const value = f.param ? paramRadius(items[index].command, field, family, 0, param) : undefined;
  const name = f.param ?? "";
  if (value !== undefined) {
    const current = String(param(name));
    return { value, source: t`the vehicle's ${name} (${current})` };
  }
  // Not read yet: the firmware's default, if there is one to assume.
  const guess = f.param ? paramRadius(items[index].command, field, family, 0, assumed) : undefined;
  const fallback = ASSUMED_PARAMS[name];
  return guess === undefined ? undefined : { value: guess, source: t`${name}'s default (${fallback}), assumed until the vehicle's is read` };
}

/** Other parameters the mission table reads the same way: TERRAIN_ENABLE (and Copter's rangefinder
 *  source) for Terrain waypoints (mission/terrainOff.ts), ALT_SLOPE_MIN for the clearance of a
 *  plane's small descents, ALT_HOLD_RTL / RTL_ALT for the leg home (mission/terrainLegs.ts). */
const ALSO_READ: { family: Family; param: string }[] = [
  { family: PLANE, param: "TERRAIN_ENABLE" },
  { family: PLANE, param: "ALT_SLOPE_MIN" },
  { family: COPTER, param: "TERRAIN_ENABLE" },
  { family: COPTER, param: "WPNAV_RFND_USE" },
  // The leg back after a RETURN_TO_LAUNCH, to home or a rally point (terrainLegs.rtlLeg). Copter
  // 4.7 renamed RTL_ALT and RTL_CLIMB_MIN (cm) to RTL_ALT_M and RTL_CLIMB_MIN_M (m): both asked.
  { family: PLANE, param: "ALT_HOLD_RTL" },
  { family: PLANE, param: "RALLY_INCL_HOME" },
  { family: PLANE, param: "RALLY_LIMIT_KM" },
  { family: COPTER, param: "RTL_ALT" },
  { family: COPTER, param: "RTL_ALT_M" },
  { family: COPTER, param: "RTL_CLIMB_MIN" },
  { family: COPTER, param: "RTL_CLIMB_MIN_M" },
  { family: COPTER, param: "RTL_CONE_SLOPE" },
  { family: COPTER, param: "RTL_ALT_TYPE" },
  { family: COPTER, param: "RALLY_INCL_HOME" },
  { family: COPTER, param: "RALLY_LIMIT_KM" },
  // How many turns a LOITER_TO_ALT takes on the 3D maps (panels/map3d/flownPath.ts turnHeight).
  { family: PLANE, param: "TECS_CLMB_MAX" },
  { family: PLANE, param: "TECS_SINK_MAX" },
  { family: PLANE, param: "AIRSPEED_CRUISE" },
  { family: PLANE, param: "TRIM_ARSPD_CM" },
];

/** The parameters a vehicle family's fallbacks (and ALSO_READ) use. */
export function fallbackParams(family: Family): string[] {
  return [...new Set([...FALLBACKS, ...ALSO_READ].filter((f) => f.family === family && f.param).map((f) => f.param!))];
}

/** The fallback parameters' known values, re-rendering when they arrive or change. */
export function useFallbackValues(family: Family): ReadonlyMap<string, number> {
  const params = useStore(paramStore);
  const singles = useStore(singleParamStore);
  return useMemo(() => {
    const out = new Map<string, number>();
    for (const name of fallbackParams(family)) {
      const v = autopilotParamValue(name);
      if (v !== undefined) out.set(name, v);
    }
    return out;
  }, [params, singles, family]);
}

let started = false;
/** Read the fallback parameters of each vehicle shown, once per connection, unless its full
 *  list already has them. */
export function startFallbackReads() {
  if (started) return;
  started = true;
  let readFor: number | null = null;
  vehicleStore.subscribe(() => {
    const v = vehicleStore.get();
    if (!v?.connected) {
      readFor = null;
      return;
    }
    if (readFor === v.sysid && singleParamStore.get().sysid === v.sysid) return;
    const family = familyOf(v.firmware);
    if (family === null) return; // not known yet (the first heartbeat)
    readFor = v.sysid;
    const list = paramStore.get();
    const have = list.sysid === v.sysid && list.component === null && onThisLink(list) ? list.byName : new Map();
    readParamsByName(
      v.sysid,
      fallbackParams(family).filter((n) => !have.has(n)),
    ).catch(() => {});
  });
}
