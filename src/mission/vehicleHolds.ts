// Does the vehicle hold what the plan would write to it? A Read that finds the same list keeps the
// plan, with what the vehicle never stores: surveys, locks, the selection. The maps draw such a list
// once, and say "Plan matches vehicle" (panels/map/listLayers.ts).
//
// ArduPilot doesn't send back every value it was sent: it keeps altitudes in whole centimeters, some
// parameters as whole numbers, and drops those a command doesn't use (AP_Mission.cpp
// `mavlink_int_to_mission_cmd` / `mission_cmd_to_mavlink_int`, `MissionItemProtocol_Rally.cpp`;
// ArduPilot master, December 2026). So each value must be the plan's, or exactly what ArduPilot
// makes of the plan's; anything else is a difference.
import type { Firmware, MissionItem } from "../core/types";
import { COPTER, PLANE, ROVER, SUB, commandDef, familyOf } from "./catalog";

type Params = [number, number, number, number];
const RALLY_POINT = 5100;

/** Equal as the 32-bit floats MAVLink carries. NaN ("not set") arrives from Rust as null. */
function near(a: number, b: number): boolean {
  const unset = (v: number | null) => v === null || Number.isNaN(v);
  if (unset(a) || unset(b)) return unset(a) && unset(b);
  return Math.abs(a - b) <= 1e-6 * Math.max(1, Math.abs(a), Math.abs(b));
}

const whole = Math.trunc;
const byte = (v: number) => Math.min(255, whole(v));
const flag = (v: number) => (v > 0 ? 1 : 0);
const sign = (v: number) => (v < 0 ? -1 : 1);
/** LOITER_TURNS: above 255 m the radius is kept in tens of meters. */
const turnsRadius = (r: number) => sign(r) * (Math.abs(r) <= 255 ? whole(Math.abs(r)) : byte(Math.abs(r) * 0.1) * 10);
const turns = (n: number) => (n > 0 && n < 1 ? whole(n * 256) / 256 : byte(n));

/** P1-P4 as ArduPilot sends them back, for the commands where that can differ from what it got. */
function storedParams(it: MissionItem, plane: boolean): Params | null {
  const { param1: p1, param2: p2, param3: p3, param4: p4 } = it;
  switch (it.command) {
    case 16: // WAYPOINT
      return plane ? [0, byte(p2), byte(p3), 0] : [whole(p1), 0, 0, 0];
    case 17: // LOITER_UNLIM
      return [0, 0, whole(p3), 0];
    case 18: // LOITER_TURNS
      return [turns(p1), 0, turnsRadius(p3), flag(p4)];
    case 19: // LOITER_TIME: only the direction of the radius
      return [whole(p1), 0, sign(p3), flag(p4)];
    case 21: // LAND
      return [whole(p1), 0, 0, sign(p4)];
    case 22: // TAKEOFF
    case 30: // CONTINUE_AND_CHANGE_ALT
    case 82: // SPLINE_WAYPOINT
    case 85: // VTOL_LAND
      return [whole(p1), 0, 0, 0];
    case 31: // LOITER_TO_ALT
      return [0, whole(p2), 0, flag(p4)];
    case 20: // RETURN_TO_LAUNCH
    case 84: // VTOL_TAKEOFF
    case 189: // DO_LAND_START
      return [0, 0, 0, 0];
    case 206: // DO_SET_CAM_TRIGG_DIST
      return [p1, 0, whole(p3), whole(p4)];
    default:
      return null;
  }
}

/** Altitude as ArduPilot sends it back: cut (not rounded) to centimeters, in 32-bit floats; a rally
 *  point's to meters. */
const storedAlt = (it: MissionItem) => (it.command === RALLY_POINT ? whole(it.z) : whole(Math.fround(Math.fround(it.z) * 100)) / 100);

const isArduPilot = (fw: Firmware) => fw !== "Px4" && [PLANE, COPTER, ROVER, SUB].some((f) => f === familyOf(fw));

function sameItem(plan: MissionItem, read: MissionItem, fw: Firmware): boolean {
  if (plan.command !== read.command) return false;
  const def = commandDef(plan.command);
  const ardupilot = isArduPilot(fw);
  // The frame says what the altitude is above: without one the vehicle sends any frame.
  if ((def?.hasAlt ?? true) && plan.frame !== read.frame) return false;
  // ArduPilot has no autocontinue: a mission item comes back with it on, a fence or rally point off.
  if (!ardupilot && plan.autocontinue !== read.autocontinue) return false;
  // Positions travel as whole 1e-7 degrees (1 cm): one apart is rounding.
  const samePlace = (a: number, b: number) => Math.abs(a - b) <= 1.5e-7;
  if (!samePlace(plan.x, read.x) || !samePlace(plan.y, read.y)) return false;
  // A fence point has a position and no altitude: the vehicle doesn't keep it.
  const noAlt = def?.hasLocation && !def.hasAlt;
  const cutAlt = ardupilot && (def?.hasAlt ?? false);
  if (!noAlt && !near(plan.z, read.z) && !(cutAlt && near(storedAlt(plan), read.z))) return false;
  const sent: Params = [plan.param1, plan.param2, plan.param3, plan.param4];
  const stored = ardupilot ? storedParams(plan, familyOf(fw) === PLANE) : null;
  return [read.param1, read.param2, read.param3, read.param4].every((v, i) => near(sent[i], v) || (stored !== null && near(stored[i], v)));
}

/** True when `read` (from a vehicle with firmware `fw`) is what writing `plan` leaves on it. Home
 *  isn't compared: ArduPilot replaces it with its own. */
export const vehicleHolds = (plan: readonly MissionItem[], read: readonly MissionItem[], fw: Firmware): boolean =>
  plan.length === read.length && plan.every((it, i) => sameItem(it, read[i], fw));
