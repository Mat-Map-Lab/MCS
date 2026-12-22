// Climb and descent limits of a plane, for the mission table's leg Angle column: a leg steeper
// than the vehicle can fly is marked until it is fixed. From the autopilot's parameters only
// (they must have been read); none for other vehicles (a copter climbs vertically).
import { t } from "@lingui/core/macro";
import type { MissionItem } from "../core/types";
import { type Family, PLANE } from "./catalog";

/** The steepest angle one way (degrees from level; positive) and the parameter that sets it. */
export interface AngleLimit {
  deg: number;
  /** "PTCH_LIM_MAX_DEG", or how it was derived ("TECS_CLMB_MAX at AIRSPEED_CRUISE"). */
  source: string;
}

export interface ClimbLimits {
  climb: AngleLimit | null;
  descend: AngleLimit | null;
}

/** Commands whose leg isn't flown as a straight climb or descent: takeoffs climb on their own
 *  pitch, VTOL legs climb or descend vertically, LOITER_TO_ALT changes altitude in its circle. */
const NOT_A_SLOPE = new Set([22, 31, 84, 85]);

/** Whether the leg *to* this item is flown as a slope its Angle can be checked against. */
export const legIsSloped = (to: MissionItem) => !NOT_A_SLOPE.has(to.command);

const finite = (v: number | undefined): v is number => v !== undefined && Number.isFinite(v);

/** The first of `names` present (degrees), or the centidegree fallback converted. */
function pitch(param: (name: string) => number | undefined, deg: string, cdeg: string): AngleLimit | null {
  const d = param(deg);
  if (finite(d) && d !== 0) return { deg: Math.abs(d), source: deg };
  const c = param(cdeg);
  if (finite(c) && c !== 0) return { deg: Math.abs(c) / 100, source: cdeg };
  return null;
}

/** The angle a vertical rate gives at the cruise airspeed (the path in still air). */
function rateAngle(param: (name: string) => number | undefined, rateName: string): AngleLimit | null {
  const rate = param(rateName);
  let speed = param("AIRSPEED_CRUISE");
  let speedName = "AIRSPEED_CRUISE";
  if (!finite(speed) || speed <= 0) {
    const cm = param("TRIM_ARSPD_CM");
    speed = finite(cm) ? cm / 100 : undefined;
    speedName = "TRIM_ARSPD_CM";
  }
  if (!finite(rate) || rate <= 0 || !finite(speed) || speed <= 0) return null;
  return {
    deg: (Math.asin(Math.min(1, rate / speed)) * 180) / Math.PI,
    source: t({ message: `${rateName} at ${speedName}`, comment: "A vertical-rate parameter at an airspeed parameter, e.g. TECS_CLMB_MAX at AIRSPEED_CRUISE" }),
  };
}

const tightest = (...limits: (AngleLimit | null)[]): AngleLimit | null =>
  limits.reduce<AngleLimit | null>((a, b) => (b && (!a || b.deg < a.deg) ? b : a), null);

/** A plane's limits from its parameters (ArduPlane names; the older centidegree ones too). Null
 *  for other vehicles, or when none of the parameters are known. */
export function climbLimits(family: Family, param: (name: string) => number | undefined): ClimbLimits | null {
  if (family !== PLANE) return null;
  const climb = tightest(
    pitch(param, "PTCH_LIM_MAX_DEG", "LIM_PITCH_MAX"),
    pitch(param, "TECS_PITCH_MAX", "TECS_PITCH_MAX_CD"),
    rateAngle(param, "TECS_CLMB_MAX"),
  );
  const descend = tightest(
    pitch(param, "PTCH_LIM_MIN_DEG", "LIM_PITCH_MIN"),
    pitch(param, "TECS_PITCH_MIN", "TECS_PITCH_MIN_CD"),
    rateAngle(param, "TECS_SINK_MAX"),
  );
  return climb || descend ? { climb, descend } : null;
}

/** Why a leg of `aoc` degrees (negative = descending) is too steep, or null when it isn't. */
export function steepLeg(aoc: number | null, limits: ClimbLimits | null): string | null {
  if (aoc === null || !limits) return null;
  const lim = aoc >= 0 ? limits.climb : limits.descend;
  if (!lim || Math.abs(aoc) <= lim.deg + 1e-6) return null;
  const angle = Math.abs(aoc).toFixed(1);
  const limit = lim.deg.toFixed(1);
  const source = lim.source;
  return aoc >= 0
    ? t`Steeper than this vehicle can fly: a ${angle}° climb, limit ${limit}° (${source}). Move the waypoints apart or change the altitudes.`
    : t`Steeper than this vehicle can fly: a ${angle}° descent, limit ${limit}° (${source}). Move the waypoints apart or change the altitudes.`;
}

/** As steepLeg, for a leg that follows the ground (mission/terrainLegs.ts): why its steepest climb
 *  or descent (degrees, both ≥ 0, over `window`, a length as shown) is more than the vehicle can
 *  fly, or null. */
export function steepTerrainLeg(climb: number, descent: number, window: string, limits: ClimbLimits | null): string | null {
  if (!limits) return null;
  const over = (deg: number, lim: AngleLimit | null) => !!lim && deg > lim.deg + 1e-6;
  const what = over(climb, limits.climb) ? "climb" : over(descent, limits.descend) ? "descent" : null;
  if (!what) return null;
  const deg = what === "climb" ? climb : descent;
  const lim = (what === "climb" ? limits.climb : limits.descend)!;
  const angle = deg.toFixed(1);
  const limit = lim.deg.toFixed(1);
  const source = lim.source;
  return what === "climb"
    ? t`Steeper than this vehicle can fly where it follows the ground: a ${angle}° climb over ${window}, limit ${limit}° (${source}). Route the leg around the slope, or give the waypoint an Absolute altitude that clears it.`
    : t`Steeper than this vehicle can fly where it follows the ground: a ${angle}° descent over ${window}, limit ${limit}° (${source}). Route the leg around the slope, or give the waypoint an Absolute altitude that clears it.`;
}
