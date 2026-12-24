// The mission's legs over the ground (SRTM): the slope flown on a leg with a Terrain end, and how
// close a straight leg comes to the ground.
//
// Terrain legs assume the vehicle has terrain data on board (ArduPilot's pre-arm waits for it:
// "waiting for terrain data"; it checks each waypoint and points ~1 km round it, not the whole
// leg). The autopilot then follows the ground on such a leg; it doesn't fly a straight line
// between the two ends. ArduPlane (ArduPlane/altitude.cpp) keeps a Terrain target as a height above the ground and
// compares it with the terrain under the aircraft on every update, blending the height above
// ground from the start of the leg to the waypoint's (set_offset_altitude_location,
// set_target_altitude_proportion*). Copter (AC_WPNav advance_wp_target_along_track) re-reads the
// ground every control tick. A leg *to* an Absolute or Relative waypoint is flown straight, from
// where the aircraft is (a Terrain start: its height above the ground there) to the waypoint.
// The model ignores ALT_SLOPE_MIN / CLIMB_SLOPE_HGT and the terrain lookahead: it is for showing
// the slope and warning about a steep one, not a flight simulation.
//
// Pure, except `useTerrainLegs` at the end, which looks the ground up (SRTM, as the Ground readout).
import { useEffect, useMemo, useRef, useState } from "react";
import { api } from "../core/api";
import { mapsOnlineAgainStore, mayLookUp } from "../core/mapOnline";
import { useStore } from "../core/store";
import { setSetting, useSetting } from "../core/settings";
import { distanceM } from "../core/fields";
import type { MissionItem } from "../core/types";
import { COPTER, type Family, PLANE, getField, isPositional } from "./catalog";
import { FRAME_ABS, FRAME_REL, FRAME_TERRAIN, bearingDeg } from "./geo";
import { greatCirclePoint } from "./greatCircle";
import { type JumpLine, missionJumps } from "./jumps";
import { type RadiusCircle, destination } from "./radii";
import { type Pt, SPLINE_WAYPOINT, type SplineEnd, flownThrough, splineCurve } from "./spline";
import { nextWaypoint, tangentExit } from "./tangents";
import { terrainStore } from "../core/terrainSource";

/** One end of a leg, as the mission stores it. */
export interface LegEnd {
  lat: number;
  lon: number;
  alt: number;
  frame: number;
  /** As the end of a leg: the vehicle keeps the altitude it starts the leg at (the approach to a
   *  LOITER_TO_ALT, which climbs or descends in its circle). That altitude is the start's, worked
   *  out over the ground at the start, whatever this end's own altitude and frame. */
  hold?: boolean;
}

/** Ground samples along a leg: SRTM1 is ~30 m; long legs get at most MAX_SAMPLES. */
const SAMPLE_M = 30;
const MAX_SAMPLES = 200;
/** The steepest climb / descent is taken over this length (or the whole leg if shorter), so one
 *  steep SRTM cell (a cliff, a building) doesn't stand for the leg. ~10 s at a plane's cruise. */
export const SLOPE_WINDOW_M = 200;
/** Sample positions are rounded to this (degrees, ~11 m) so a small move reuses the ground already
 *  looked up. */
const GRID_DEG = 1e-4;
const snap = (v: number) => Math.round(v / GRID_DEG) * GRID_DEG;

export interface Sample {
  lat: number;
  lon: number;
  /** Meters from the start of the leg. */
  s: number;
}

/** Points along the leg from a to b (both ends included), on the great circle the map draws
 *  (greatCircle.ts), so the ground is looked up under the line shown. */
export function legSamples(a: { lat: number; lon: number }, b: { lat: number; lon: number }): Sample[] {
  const d = distanceM(a.lat, a.lon, b.lat, b.lon);
  const n = Math.max(1, Math.min(MAX_SAMPLES, Math.ceil(d / SAMPLE_M)));
  const out: Sample[] = [];
  for (let k = 0; k <= n; k++) {
    const t = k / n;
    const [pLon, pLat] = greatCirclePoint([a.lon, a.lat], [b.lon, b.lat], t);
    let lon = snap(pLon);
    if (lon > 180) lon -= 360;
    else if (lon < -180) lon += 360;
    out.push({ lat: snap(pLat), lon, s: d * t });
  }
  return out;
}

/** The altitude (m AMSL) the autopilot aims for at each sample, given the ground there (m AMSL,
 *  one per sample), or null when an end can't be placed (Relative without home). */
export function flownProfile(a: LegEnd, b: LegEnd, samples: readonly Sample[], ground: readonly number[], homeAlt: number | null): number[] | null {
  const n = samples.length - 1;
  const d = samples[n].s;
  const amsl = (p: LegEnd, g: number) =>
    p.frame === FRAME_ABS ? p.alt : p.frame === FRAME_REL ? (homeAlt === null ? null : p.alt + homeAlt) : p.frame === FRAME_TERRAIN ? p.alt + g : null;
  const za = amsl(a, ground[0]);
  if (za === null) return null;
  if (b.hold) return samples.map(() => za);
  const t = (k: number) => (d > 0 ? samples[k].s / d : 1);
  if (b.frame === FRAME_TERRAIN) {
    // Following the ground: the height above it blends from the start's to the waypoint's.
    const aglA = za - ground[0];
    return samples.map((_, k) => ground[k] + aglA + (b.alt - aglA) * t(k));
  }
  const zb = amsl(b, ground[n]);
  if (zb === null) return null;
  return samples.map((_, k) => za + (zb - za) * t(k));
}

export interface TerrainLeg {
  /** From the start of the leg to the waypoint (degrees, + climbing), as the Angle column shows. */
  aoc: number;
  /** The steepest climb and descent along the leg over SLOPE_WINDOW_M (degrees, both ≥ 0). */
  climb: number;
  descent: number;
}

const DEG = 180 / Math.PI;

/** The leg's slopes from its flown profile (`flownProfile`). */
export function legSlopes(samples: readonly Sample[], z: readonly number[]): TerrainLeg {
  const n = samples.length - 1;
  const d = samples[n].s;
  const aoc = Math.atan2(z[n] - z[0], d) * DEG;
  if (d <= SLOPE_WINDOW_M) return { aoc, climb: Math.max(0, aoc), descent: Math.max(0, -aoc) };
  let climb = 0;
  let descent = 0;
  let j = 0;
  for (let i = 0; i < n; i++) {
    while (j < n && samples[j].s - samples[i].s < SLOPE_WINDOW_M) j++;
    if (samples[j].s - samples[i].s < SLOPE_WINDOW_M) break; // the rest is shorter than the window
    const g = Math.atan2(z[j] - z[i], samples[j].s - samples[i].s) * DEG;
    climb = Math.max(climb, g);
    descent = Math.max(descent, -g);
  }
  return { aoc, climb, descent };
}

// ---------------------------------------------------------------- clearance over the ground

/** Closer to the ground than this is marked (yellow; below it, red) by default. ArduPilot has no
 *  parameter for it: ~100 ft. The user's own: SYSTEM > Settings > Mission planning (`useClearance`). */
export const CLEARANCE_M = 30;
/** The caution distance (m above the terrain surface), setting key. */
export const CLEARANCE_KEY = "plan.clearance";
/** The largest caution distance taken (m): more would mark every leg of a normal mission. */
export const CLEARANCE_MAX_M = 1000;

/** A saved caution distance as used: a number from 0 to CLEARANCE_MAX_M, else the default. */
export const clearanceOf = (v: unknown): number => (typeof v === "number" && Number.isFinite(v) && v >= 0 ? Math.min(v, CLEARANCE_MAX_M) : CLEARANCE_M);

/** The caution distance in use (m): the mission table's yellow marks and the Mission Graph's
 *  clearance line. Changes everywhere at once when set (setClearance). */
export function useClearance(): number {
  const [v] = useSetting<unknown>(CLEARANCE_KEY, CLEARANCE_M);
  return clearanceOf(v);
}

/** Set the caution distance (m; null: back to the default). */
export function setClearance(m: number | null) {
  setSetting(CLEARANCE_KEY, m === null || !Number.isFinite(m) ? CLEARANCE_M : Math.min(Math.max(m, 0), CLEARANCE_MAX_M));
}

/** The lowest height above the ground along a leg (m; negative = into it) and where (m from the
 *  start of the leg). */
export interface Clearance {
  m: number;
  at: number;
  /** Where (the sample's position): the maps mark it. */
  lat: number;
  lon: number;
  /** Below the ground (`m` < 0): where each stretch under it starts, the first point of impact
   *  first (the marks go there; `m` is the deepest). */
  impacts?: Impact[];
}

/** Where a stretch below the ground starts: along the leg (m) and the sample's position; on a
 *  loiter circle, also its bearing from the center (degrees, CircleClearance). */
export interface Impact {
  at: number;
  lat: number;
  lon: number;
  bearing?: number;
}

/** The lowest point of profile `z` over `ground`, with where each stretch below it starts. */
export function lowestClearance(samples: readonly Sample[], z: readonly number[], ground: readonly number[], closed = false): Clearance {
  let k = 0;
  const impacts: Impact[] = [];
  const n = z.length;
  const below = (j: number) => z[j] < ground[j];
  // `closed` (a circle): the last sample is next to the first, so a stretch can run on across them.
  const before = (j: number) => (j > 0 ? j - 1 : closed && n > 1 ? n - 1 : -1);
  const allBelow = closed && z.every((_, j) => below(j));
  for (let j = 0; j < n; j++) {
    if (z[j] - ground[j] < z[k] - ground[k]) k = j;
    // A sample under the ground after one above it (or the first): a stretch starts.
    const p = before(j);
    if (below(j) && (p < 0 || !below(p) || (allBelow && j === 0))) impacts.push({ at: samples[j].s, lat: samples[j].lat, lon: samples[j].lon });
  }
  return { m: z[k] - ground[k], at: samples[k].s, lat: samples[k].lat, lon: samples[k].lon, ...(impacts.length ? { impacts } : {}) };
}

/** ArduPlane's ALT_SLOPE_MIN default (m): a smaller altitude change isn't sloped. */
export const ALT_SLOPE_MIN_DEFAULT = 15;

/** The clearance of a leg the autopilot flies as a straight line: one *to* an Absolute or Relative
 *  waypoint (whatever the vehicle's terrain data). Null without home for a Relative end.
 *  `slopeMin`: a plane's ALT_SLOPE_MIN (null: not a plane). ArduPlane's set_offset_altitude_location
 *  drops the slope when the change is under ALT_SLOPE_MIN (or it is ≤ 0) and goes to the new
 *  altitude straight away, so a small descent is checked at the lower altitude the whole leg. */
export function straightClearance(
  a: LegEnd,
  b: LegEnd,
  samples: readonly Sample[],
  ground: readonly (number | null)[],
  homeAlt: number | null,
  slopeMin: number | null,
): Clearance | null {
  // The altitudes need the ground only at a Terrain start (and all along to a Terrain waypoint).
  if (a.frame === FRAME_TERRAIN && ground[0] === null) return null;
  if (!b.hold && b.frame === FRAME_TERRAIN && ground.some((h) => h === null)) return null;
  let z = flownProfile(
    a,
    b,
    samples,
    ground.map((h) => h ?? 0),
    homeAlt,
  );
  if (!z) return null;
  const drop = z[0] - z[z.length - 1];
  if (slopeMin !== null && drop > 0 && (slopeMin <= 0 || drop < slopeMin)) z = z.map(() => z![z!.length - 1]);
  return knownLowest(samples, z, ground);
}

/** The lowest point over the samples whose ground is known (null: not yet, or no data), or null
 *  when none is: what is known of a leg is checked while the rest loads. */
export function knownLowest(samples: readonly Sample[], z: readonly number[], ground: readonly (number | null)[]): Clearance | null {
  const k = ground.flatMap((h, i) => (h === null ? [] : [i]));
  if (!k.length) return null;
  if (k.length === samples.length) return lowestClearance(samples, z, ground as number[]);
  return lowestClearance(
    k.map((i) => samples[i]),
    k.map((i) => z[i]),
    k.map((i) => ground[i]!),
  );
}

// ---------------------------------------------------------------- loiter circles

/** Points along an arc of a circle (radius m) from bearing `from` (radians clockwise from north)
 *  through `sweep` radians (negative: counter-clockwise), both ends included, about every SAMPLE_M
 *  (a full circle: at most MAX_SAMPLES), on the sample grid; `s` along the arc. */
export function arcSamples(lat: number, lon: number, radius: number, from: number, sweep: number): Sample[] {
  const len = Math.abs(sweep) * radius;
  const turns = Math.max(1, Math.abs(sweep) / (2 * Math.PI));
  const n = Math.max(8, Math.min(Math.ceil(MAX_SAMPLES * turns), Math.ceil(len / SAMPLE_M)));
  const out: Sample[] = [];
  for (let k = 0; k <= n; k++) {
    const [lo, la] = destination(lat, lon, radius, from + (sweep * k) / n);
    let x = snap(lo);
    if (x > 180) x -= 360;
    else if (x < -180) x += 360;
    out.push({ lat: snap(la), lon: x, s: (len * k) / n });
  }
  return out;
}

/** Points round a loiter circle (radius m), about every SAMPLE_M (at most MAX_SAMPLES), on the
 *  sample grid; `s` along the circle, from north clockwise (north once: the last point of the arc
 *  is the first). */
export const circleSamples = (lat: number, lon: number, radius: number): Sample[] => arcSamples(lat, lon, radius, 0, 2 * Math.PI).slice(0, -1);

/** A loiter circle flown round (missionRadii's, with a direction) and where it is left
 *  (tangents.ts). */
export interface LoiterPath {
  circle: RadiusCircle;
  exit?: { lat: number; lon: number };
  /** A plane's LOITER_TURNS of less than one turn, left on its way to a next waypoint: its turns
   *  (lapSweep flies them, then on to the exit, not once round). */
  turns?: number;
  /** Where it is left toward `next` (as `exit`, which is toward the next waypoint along a DO_JUMP
   *  with repeats): once those are spent, the vehicle goes on to another one (flownVisits). */
  toward?: (next: MissionItem) => LoiterPath["exit"];
}

/** LOITER_TURNS. */
const LOITER_TURNS = 18;
/** A loiter's turns ending this far past its exit (radians) still leave there (lapSweep). */
const EXIT_SLACK = (10 * Math.PI) / 180;

/** The angle (radians; negative: counter-clockwise) a loiter is flown round from where it is
 *  joined (`entry`: bearing from its center, radians) to where it is left: its turns, then on until
 *  the exit ("continue to loiter until heading points to next nav waypoint", ardupilot.org Plane
 *  mission commands) for a plane's LOITER_TURNS of less than a turn ("Fractional turns between 0
 *  and 1 are supported"); any other loiter once round, then on to the exit. */
export function lapSweep(loiter: LoiterPath, entry: number): number {
  const c = loiter.circle;
  const dir = c.direction === "ccw" ? -1 : 1;
  const full = 2 * Math.PI;
  const turns = loiter.exit && loiter.turns !== undefined ? loiter.turns * full : full;
  let extra = 0;
  if (loiter.exit) {
    const to = (dir * (bearingDeg(c.lat, c.lon, loiter.exit.lat, loiter.exit.lon) * (Math.PI / 180) - entry) - turns) % full;
    extra = to < 0 ? to + full : to;
    // Its turns ending a little past the exit (turns rounded to 0.01) still leave there, not a lap
    // later: the plane leaves once heading within about 10° of the next waypoint (as
    // map3d/expectedPath.ts flies it). Ended at the exit itself, where the leg on starts.
    if (extra > full - EXIT_SLACK) extra = Math.max(extra - full, -turns);
  }
  return dir * (turns + extra);
}

/** The angle a loiter is flown round on one visit to it (lapSweep, to where that visit leaves it). */
export const visitSweep = (loiter: LoiterPath, v: Visit): number => lapSweep({ ...loiter, exit: v.exit }, v.bearing ?? 0);

/** The loiter circles flown round, by the loiter's index, with their exit points.
 *
 *  ArduPlane (ardupilot.org Plane mission commands, LOITER_TURNS / LOITER_TIME / LOITER_TO_ALT):
 *  once done, "continue to loiter until heading points to next nav waypoint", then its "Exit
 *  tangent" (XTrack Tangent, param4) says the line it tracks: 1, "the line tangent to the circle
 *  to the next waypoint" (left at the tangent point, tangents.ts); 0, "the line from the center of
 *  the circle to the next waypoint" (left where that line crosses the circle, as flight logs show).
 *  It joins the circle the same way: where the line in toward the center reaches it (loiterEntry;
 *  the docs don't say). A copter (Copter's circle) leaves on the tangent when set, else where it
 *  joined. */
export function loiterPaths(items: readonly MissionItem[], family: Family, circles: readonly RadiusCircle[]): Map<number, LoiterPath> {
  const out = new Map<number, LoiterPath>();
  for (const c of circles) {
    if (c.kind !== "loiter" || !c.direction) continue;
    const it = items[c.index];
    const onTangent = !!getField(it, "exitTangent", family);
    const toward = (next: MissionItem): LoiterPath["exit"] => {
      let at = onTangent ? tangentExit(c, next) : null;
      // Toward the next waypoint along the line from the center (none inside the circle).
      if (!at && family === PLANE && distanceM(c.lat, c.lon, next.x, next.y) > c.radius)
        at = destination(c.lat, c.lon, c.radius, (bearingDeg(c.lat, c.lon, next.x, next.y) * Math.PI) / 180);
      return at ? { lat: at[1], lon: at[0] } : undefined;
    };
    const next = nextWaypoint(items, c.index, family);
    const exit = next ? toward(next) : undefined;
    const turns = family === PLANE && it.command === LOITER_TURNS ? getField(it, "turns", family) : undefined;
    const path: LoiterPath = exit ? { circle: c, exit, toward } : { circle: c, toward };
    if (turns !== undefined && turns >= 0 && turns < 1) path.turns = turns;
    out.set(c.index, path);
  }
  return out;
}

/** The part of a loiter's circle flown, [lon, lat] in its direction, when that is less than the
 *  whole circle (a plane's LOITER_TURNS of less than a turn: lapSweep), else null (the circle).
 *  `visits`: the mission as flown (flownVisits): the longest of the arcs it is flown on, each time
 *  from where it is joined to where it is left, as routeLegs flies it. */
export function loiterArc(loiter: LoiterPath, visits: readonly Visit[]): [number, number][] | null {
  if (loiter.turns === undefined) return null;
  const c = loiter.circle;
  let [entry, sweep] = [0, 0];
  for (const v of visits) {
    if (v.to !== c.index || v.bearing === undefined) continue;
    const sw = visitSweep(loiter, v);
    if (Math.abs(sw) > Math.abs(sweep)) [entry, sweep] = [v.bearing, sw];
  }
  if (!sweep || Math.abs(sweep) >= 2 * Math.PI) return null;
  const n = Math.max(8, Math.ceil((72 * Math.abs(sweep)) / (2 * Math.PI)));
  return Array.from({ length: n + 1 }, (_, k) => destination(c.lat, c.lon, c.radius, entry + (sweep * k) / n));
}

/** Where a leg from `from` reaches a loiter's circle: on the line from the center toward `from`
 *  (north of it when `from` is the center); `bearing` from the center, radians. The ground check
 *  (legsOf) and the Mission Graph (profile.ts routeLegs) both end the leg in here, and without an
 *  exit tangent start the leg out here too (once round), so they check and draw the same legs. */
export function loiterEntry(c: RadiusCircle, from: { lat: number; lon: number }): { lat: number; lon: number; bearing: number } {
  const bearing = distanceM(c.lat, c.lon, from.lat, from.lon) > 1 ? (bearingDeg(c.lat, c.lon, from.lat, from.lon) * Math.PI) / 180 : 0;
  const [lon, lat] = destination(c.lat, c.lon, c.radius, bearing);
  return { lat, lon, bearing };
}

/** LOITER_TO_ALT: climbs or descends in its circle, from the altitude it arrives at. */
const LOITER_TO_ALT = 31;

/** Takeoff and land items: their legs leave or reach the ground on purpose (NAV_LAND,
 *  NAV_TAKEOFF, NAV_VTOL_TAKEOFF, NAV_VTOL_LAND). */
export const GROUND_ENDS = new Set([21, 22, 84, 85]);
/** NAV_TAKEOFF, NAV_VTOL_TAKEOFF: the leg after one is flown in the air from its altitude. */
const TAKEOFFS = new Set([22, 84]);
/** NAV_VTOL_LAND: ArduPlane flies to it at the altitude it is at, then descends straight down. */
const VTOL_LAND = 85;

/** NAV_RETURN_TO_LAUNCH: the mission ends with the leg home. */
const RTL = 20;

/** The vehicle the walk is for (flownVisits): its family and parameters, for how it flies home
 *  after a RETURN_TO_LAUNCH and whether it flies spline waypoints as curves (Copter). */
export interface VehicleModel {
  family: Family;
  param: (name: string) => number | undefined;
  /** Its rally points (NAV_RALLY_POINT items): where a RETURN_TO_LAUNCH may go instead of home. */
  rally?: readonly MissionItem[];
}

/** Defaults until read: ArduPlane's ALT_HOLD_RTL (cm above home); ArduCopter's RTL_ALT_M (m above
 *  home; RTL_ALT in cm before 4.7), RTL_CLIMB_MIN_M (m) and RTL_CONE_SLOPE; RALLY_INCL_HOME and
 *  RALLY_LIMIT_KM, which differ by vehicle. */
export const RTL_DEFAULTS = {
  ALT_HOLD_RTL_CM: 10000,
  RTL_ALT_M: 15,
  RTL_CLIMB_MIN_M: 0,
  RTL_CONE_SLOPE: 3,
  RALLY: { [PLANE]: { inclHome: 0, limitKm: 5 }, [COPTER]: { inclHome: 1, limitKm: 0.3 } } as Record<number, { inclHome: number; limitKm: number }>,
} as const;
/** ArduCopter: the lowest RTL altitude (m), and the least cone slope it uses. */
const RTL_ALT_MIN_M = 0.3;
const RTL_MIN_CONE_SLOPE = 0.5;

/** Where a RETURN_TO_LAUNCH from `from` goes (AP_Rally): the nearest rally point, unless there is
 *  none, all are farther than RALLY_LIMIT_KM (0: no limit), or home counts (RALLY_INCL_HOME) and is
 *  nearer; then home. `rally`: the rally point's index in `model.rally`. */
export function rtlTarget(from: Pt, home: LegEnd, model: VehicleModel): { end: LegEnd; rally?: number } {
  const dist = (p: Pt) => distanceM(from.lat, from.lon, p.lat, p.lon);
  const defaults = RTL_DEFAULTS.RALLY[model.family] ?? { inclHome: 0, limitKm: 1 };
  const rally = model.rally ?? [];
  let best = -1;
  let bestD = Infinity;
  for (let k = 0; k < rally.length; k++) {
    if (rally[k].x === 0 && rally[k].y === 0) continue;
    const d = dist({ lat: rally[k].x, lon: rally[k].y });
    if (d < bestD) [best, bestD] = [k, d];
  }
  const limitKm = model.param("RALLY_LIMIT_KM") ?? defaults.limitKm;
  const inclHome = (model.param("RALLY_INCL_HOME") ?? defaults.inclHome) !== 0;
  if (best < 0 || (limitKm > 0 && bestD > limitKm * 1000) || (inclHome && bestD >= dist(home))) return { end: home };
  const it = rally[best];
  return { end: { lat: it.x, lon: it.y, alt: it.z, frame: it.frame }, rally: best };
}

/** The leg back after a RETURN_TO_LAUNCH, from `from`, to home or a rally point (rtlTarget).
 *  ArduPlane flies to a rally point at its altitude; home, going to ALT_HOLD_RTL (cm above home)
 *  on the way, or keeping its altitude when that is -1. ArduCopter first climbs to the highest of
 *  the rally point's altitude, RTL_ALT_M and its own plus RTL_CLIMB_MIN_M, capped near the target
 *  by RTL_CONE_SLOPE (but never below its own), then flies there level; with RTL_ALT_TYPE 1 it
 *  follows the ground instead. A Copter's Terrain altitude can't be compared with those here:
 *  kept. Null for other vehicles. */
export function rtlLeg(from: LegEnd, home: LegEnd, model: VehicleModel): { a: LegEnd; b: LegEnd; rally?: number } | null {
  if (model.family !== PLANE && model.family !== COPTER) return null;
  const { end, rally } = rtlTarget(from, home, model);
  const tag = rally === undefined ? {} : { rally };
  const at = { lat: end.lat, lon: end.lon };
  const keep = { a: from, b: { ...at, alt: from.alt, frame: from.frame, hold: true }, ...tag };
  const aboveHome = (e: LegEnd) => (e.frame === FRAME_ABS ? e.alt - home.alt : e.frame === FRAME_REL ? e.alt : null);
  if (model.family === PLANE) {
    if (rally !== undefined) return { a: from, b: end, ...tag };
    const cm = model.param("ALT_HOLD_RTL") ?? RTL_DEFAULTS.ALT_HOLD_RTL_CM;
    return cm < 0 ? keep : { a: from, b: { ...at, alt: cm / 100, frame: FRAME_REL } };
  }
  const cm = (n: string) => (model.param(n) === undefined ? undefined : model.param(n)! / 100);
  const rtlAlt = model.param("RTL_ALT_M") ?? cm("RTL_ALT") ?? RTL_DEFAULTS.RTL_ALT_M;
  const climbMin = model.param("RTL_CLIMB_MIN_M") ?? cm("RTL_CLIMB_MIN") ?? RTL_DEFAULTS.RTL_CLIMB_MIN_M;
  const slope = model.param("RTL_CONE_SLOPE") ?? RTL_DEFAULTS.RTL_CONE_SLOPE;
  const dist = distanceM(from.lat, from.lon, end.lat, end.lon);
  // RTL_ALT_TYPE 1: the return follows the ground at RTL_ALT_M above it (the copter's terrain data,
  // as its Terrain waypoints assume). Its own height above the ground isn't known here, so at
  // RTL_ALT_M (or lower, under the cone): the least it flies.
  if (model.param("RTL_ALT_TYPE") === 1) {
    const alt = slope >= RTL_MIN_CONE_SLOPE ? Math.min(rtlAlt, Math.max(dist * slope, RTL_ALT_MIN_M)) : Math.max(rtlAlt, RTL_ALT_MIN_M);
    return { a: { lat: from.lat, lon: from.lon, alt, frame: FRAME_TERRAIN }, b: { ...at, alt, frame: FRAME_TERRAIN }, ...tag };
  }
  const cur = aboveHome(from);
  if (cur === null) return keep;
  const least = Math.max(RTL_ALT_MIN_M, cur + Math.max(0, climbMin));
  let alt = Math.max(Math.max(rally === undefined ? 0 : (aboveHome(end) ?? 0), 0), rtlAlt, least);
  if (slope >= RTL_MIN_CONE_SLOPE) alt = Math.min(alt, Math.max(dist * slope, least));
  alt = Math.max(alt, cur);
  return { a: { lat: from.lat, lon: from.lon, alt, frame: FRAME_REL }, b: { ...at, alt, frame: FRAME_REL }, ...tag };
}

/** Samples about every SAMPLE_M along a curve (spline.ts's splineCurve), its ends exactly the
 *  curve's. */
export function curveSamples(curve: readonly Pt[]): Sample[] {
  const len = [0];
  for (let k = 1; k < curve.length; k++) len.push(len[k - 1] + distanceM(curve[k - 1].lat, curve[k - 1].lon, curve[k].lat, curve[k].lon));
  const fine = curve.length - 1;
  const total = len[fine];
  const n = Math.max(1, Math.min(MAX_SAMPLES, Math.ceil(total / SAMPLE_M)));
  const out: Sample[] = [];
  for (let k = 0, j = 0; k <= n; k++) {
    const s = (total * k) / n;
    while (j < fine - 1 && len[j + 1] < s) j++;
    const f = len[j + 1] > len[j] ? (s - len[j]) / (len[j + 1] - len[j]) : 0;
    const p = curve[j];
    const q = curve[j + 1];
    const dLon = ((q.lon - p.lon + 540) % 360) - 180;
    let lon = snap(p.lon + dLon * f);
    if (lon > 180) lon -= 360;
    else if (lon < -180) lon += 360;
    out.push({ lat: snap(p.lat + (q.lat - p.lat) * f), lon, s });
  }
  Object.assign(out[0], { lat: curve[0].lat, lon: curve[0].lon });
  Object.assign(out[n], { lat: curve[fine].lat, lon: curve[fine].lon });
  return out;
}

/** Which curve these samples are (Visit.curve): a hash of all of them, so two curves that meet
 *  somewhere (their middles, say) are still told apart. The ground check and the Mission Graph
 *  sample the same walk, so the same curve has the same id. */
export function curveId(samples: readonly { lat: number; lon: number }[]): string {
  let h = 0x811c9dc5; // FNV-1a
  for (const q of samples)
    for (const c of `${q.lat.toFixed(7)},${q.lon.toFixed(7)};`) {
      h ^= c.charCodeAt(0);
      h = Math.imul(h, 0x01000193);
    }
  return `${samples.length}:${(h >>> 0).toString(36)}`;
}

/** A leg's samples: along its spline (Visit.curve), else straight. */
export const visitSamples = (v: Visit): Sample[] => v.curve ?? legSamples(v.a, v.b);

/** A leg of the mission as flown (flownVisits). */
export interface Visit {
  /** Index of the item it starts at (-1: home) and goes to. */
  from: number;
  to: number;
  /** A DO_JUMP's leg (to its target): the DO_JUMP's index. */
  jump?: number;
  /** The leg home after a RETURN_TO_LAUNCH (`to`: its index): the mission ends there. */
  rtl?: boolean;
  /** The RETURN_TO_LAUNCH goes to this rally point (its index in VehicleModel.rally), not home. */
  rally?: number;
  /** It meets or leaves a loiter circle whose radius is assumed (RadiusCircle.assumed). */
  assumed?: boolean;
  a: LegEnd;
  /** Where it ends: on a loiter's circle (loiterEntry), if it has one; to a LOITER_TO_ALT or a
   *  VTOL_LAND, at the altitude it starts at (`hold`). */
  b: LegEnd;
  /** A loiter reached: where on its circle (radians clockwise from north, from the center). */
  bearing?: number;
  /** A loiter's exit point this time (toward the waypoint flown to next), if it has one. */
  exit?: { lat: number; lon: number };
  /** Where the leg after it starts: a loiter's exit point, or where its circle was reached (once
   *  round); else the item. Its altitude and frame are the item's. */
  leave: LegEnd;
  /** A copter's spline waypoint: the leg's samples along the curve it flies (spline.ts). */
  curve?: Sample[];
}

/** The mission's legs in the order they are flown, home first: each DO_JUMP in `jumps` that jumps
 *  (repeat not 0) is taken once (its target flown to from where the vehicle is, the items from
 *  there flown again), then passed, so a loop is flown twice and nested loops end. Each leg starts
 *  where the one before it left off, so a loiter a jump comes back to is left from the side it is
 *  reached from, and so is everything after it. The ground check (legsOf, loitersOf) and the
 *  Mission Graph (profile.ts routeLegs) both walk this list, so they check and draw the same
 *  legs. Without home the first item has no leg in (and a loiter there no entry point). */
export function flownVisits(
  home: MissionItem | null,
  items: readonly MissionItem[],
  jumps: readonly JumpLine[] = [],
  loiters: ReadonlyMap<number, LoiterPath> = new Map(),
  vehicle?: VehicleModel,
): Visit[] {
  const out: Visit[] = [];
  const homeEnd: LegEnd | null = home && (home.x !== 0 || home.y !== 0) ? { lat: home.x, lon: home.y, alt: home.z, frame: FRAME_ABS } : null;
  let prev: { i: number; end: LegEnd; assumed?: boolean } | null = homeEnd ? { i: -1, end: homeEnd } : null;
  const jumpAt = new Map(jumps.filter((j) => j.repeat !== 0).map((j) => [j.index, j]));
  const taken = new Set<number>();
  /** The waypoint flown to after item `i`, each DO_JUMP not yet taken still ahead. */
  const nextFlown = (i: number): MissionItem | null => {
    const ahead = new Set(taken);
    for (let k = i + 1; k < items.length;) {
      const j = jumpAt.get(k);
      if (j && !ahead.has(k)) {
        ahead.add(k);
        k = j.targetIndex;
      } else if (isPositional(items[k])) return items[k];
      else k++;
    }
    return null;
  };
  const flyTo = (i: number, jump?: number) => {
    const it = items[i];
    if (!it) return;
    const end: LegEnd = { lat: it.x, lon: it.y, alt: it.z, frame: it.frame };
    const l = loiters.get(i);
    let b: LegEnd = it.command === LOITER_TO_ALT || it.command === VTOL_LAND ? { ...end, hold: true } : end;
    let bearing: number | undefined;
    if (l && prev) {
      const e = loiterEntry(l.circle, prev.end);
      bearing = e.bearing;
      b = { ...b, lat: e.lat, lon: e.lon };
    }
    const next = l?.toward ? nextFlown(i) : null;
    const exit = next ? l?.toward?.(next) : l?.toward ? undefined : l?.exit;
    const at = exit ?? (bearing !== undefined ? b : null);
    const leave: LegEnd = at ? { ...end, lat: at.lat, lon: at.lon } : end;
    const assumed = !!l?.circle.assumed;
    if (prev) {
      out.push({
        from: prev.i,
        to: i,
        a: prev.end,
        b,
        leave,
        ...(jump === undefined ? {} : { jump }),
        ...(bearing === undefined ? {} : { bearing }),
        ...(exit ? { exit } : {}),
        ...(assumed || prev.assumed ? { assumed: true } : {}),
      });
    }
    prev = { i, end: leave, ...(assumed ? { assumed: true } : {}) };
  };
  /** A DO_JUMP just taken: the next leg flown is its leg. */
  let jumped: number | undefined;
  // Each jump is taken at most once, so this ends within (jumps + 1) × items steps.
  for (let i = 0; i < items.length;) {
    const j = jumpAt.get(i);
    if (j && !taken.has(i)) {
      taken.add(i);
      // On from the target item itself (a RETURN_TO_LAUNCH there returns).
      jumped = i;
      i = j.targetIndex;
      continue;
    }
    // RETURN_TO_LAUNCH: home (as `vehicle` flies it), and the mission ends.
    if (items[i].command === RTL) {
      const leg = vehicle && prev && prev.i >= 0 && homeEnd ? rtlLeg(prev.end, homeEnd, vehicle) : null;
      if (leg && prev)
        out.push({
          from: prev.i,
          to: i,
          rtl: true,
          a: leg.a,
          b: leg.b,
          leave: leg.b,
          ...(leg.rally === undefined ? {} : { rally: leg.rally }),
          ...(prev.assumed ? { assumed: true } : {}),
        });
      break;
    }
    if (isPositional(items[i])) {
      // Back to the waypoint it is at: nothing to fly.
      if (!(jumped !== undefined && i === prev?.i)) flyTo(i, jumped);
      jumped = undefined;
    }
    i++;
  }
  // A copter's spline waypoints: the leg to each is a curve, aimed on toward the leg after it.
  if (vehicle?.family === COPTER) {
    // The legs flown one after another (each from where the one before is left). Not into the
    // RETURN_TO_LAUNCH leg: it has no location, so a spline waypoint before it stops there
    // (ModeAuto::get_spline_from_cmd aims only at a command with a location).
    const joined = (k: number) => k > 0 && k < out.length && !out[k].rtl && out[k].a.lat === out[k - 1].leave.lat && out[k].a.lon === out[k - 1].leave.lon;
    const isSpline = (v: Visit) => items[v.to]?.command === SPLINE_WAYPOINT && !v.rtl;
    out.forEach((v, k) => {
      if (!isSpline(v)) return;
      const ends: SplineEnd[] = [];
      const end = (e: LegEnd, spline: boolean, through: boolean): SplineEnd => ({
        lat: e.lat,
        lon: e.lon,
        spline,
        through,
        terrain: e.frame === FRAME_TERRAIN,
      });
      if (joined(k)) ends.push(end(out[k - 1].a, false, false));
      ends.push(end(v.a, joined(k) && isSpline(out[k - 1]), flownThrough(items[v.from])));
      ends.push(end(v.b, true, flownThrough(items[v.to])));
      if (joined(k + 1)) ends.push(end(out[k + 1].b, isSpline(out[k + 1]), false));
      const curve = splineCurve(ends, joined(k) ? 2 : 1);
      if (curve) v.curve = curveSamples(curve);
    });
  }
  return out;
}

/** The items the vehicle reaches as flown (`visits`: flownVisits'); without home, also the first
 *  positional item (reached with no leg in), unless a RETURN_TO_LAUNCH ends the mission first. */
export function reachedItems(home: MissionItem | null, items: readonly MissionItem[], visits: readonly Visit[]): Set<number> {
  const out = new Set(visits.map((v) => v.to));
  if (!(home && (home.x !== 0 || home.y !== 0))) {
    const first = items.findIndex((it) => isPositional(it));
    const rtl = items.findIndex((it) => it.command === RTL);
    if (first >= 0 && (rtl < 0 || first < rtl)) out.add(first);
  }
  return out;
}

/** Loiter paths (once round, no exit tangents) for `circles`: loitersOf's when it isn't given
 *  loiterPaths'. */
const pathsOf = (circles: readonly RadiusCircle[]) =>
  new Map<number, LoiterPath>(circles.filter((c) => c.kind === "loiter" && c.direction).map((c) => [c.index, { circle: c }]));

/** A loiter circle to check against the ground. */
export interface LoiterWant {
  /** Index of the loiter item. */
  index: number;
  /** The loiter's own altitude. */
  at: LegEnd;
  /** LOITER_TO_ALT: the altitudes it can arrive at (the waypoint before it, or home, and the
   *  waypoint each DO_JUMP to it jumps from); its circle is flown between that and its own, so the
   *  lowest is checked. Empty for other loiters. */
  from: LegEnd[];
  /** Where each of `from` starts (flownVisits: a loiter before it, from its circle), on the sample
   *  grid: a Terrain arrival's altitude is worked out over the ground there (where the vehicle
   *  was), not over the circle. */
  sources: Sample[];
  samples: Sample[];
  /** Absolute or Relative (or arriving from one): checked as flown. A Terrain loiter follows the
   *  ground with terrain data on board; it is checked only as flown above home (`aboveHome`). */
  checked: boolean;
  terrain: boolean;
  /** Its radius is assumed (RadiusCircle.assumed). */
  assumed?: boolean;
}

/** The loiter circles a plane or copter flies (`circles`: missionRadii's, those with a direction),
 *  each to check against the ground. `jumps` (missionJumps): a LOITER_TO_ALT a DO_JUMP jumps to
 *  can also arrive from the waypoint the jump leaves. `paths` (loiterPaths): where a loiter before
 *  one is left (default: once round, no exit tangents). */
export function loitersOf(
  home: MissionItem | null,
  items: readonly MissionItem[],
  circles: readonly RadiusCircle[],
  jumps: readonly JumpLine[] = [],
  paths: ReadonlyMap<number, LoiterPath> = pathsOf(circles),
): LoiterWant[] {
  const visits = flownVisits(home, items, jumps, paths);
  const reached = reachedItems(home, items, visits);
  // Every leg in to each item, in the order flown.
  const arrivals = new Map<number, LegEnd[]>();
  for (const v of visits) arrivals.set(v.to, [...(arrivals.get(v.to) ?? []), v.a]);
  const out: LoiterWant[] = [];
  for (const c of circles) {
    // A loiter a forward DO_JUMP always skips isn't flown: nothing to check.
    if (c.kind !== "loiter" || !c.direction || !reached.has(c.index)) continue;
    const it = items[c.index];
    if (!it) continue;
    const at: LegEnd = { lat: it.x, lon: it.y, alt: it.z, frame: it.frame };
    // A LOITER_TO_ALT: every leg in as flown (in order, by a DO_JUMP, again after one).
    const from: LegEnd[] = it.command === LOITER_TO_ALT ? (arrivals.get(c.index) ?? []) : [];
    const ends = [at, ...from];
    out.push({
      index: c.index,
      at,
      from,
      sources: from.map((e) => legSamples(e, e)[0]),
      samples: circleSamples(c.lat, c.lon, c.radius),
      checked: ends.some((e) => e.frame === FRAME_ABS || e.frame === FRAME_REL),
      terrain: ends.some((e) => e.frame === FRAME_TERRAIN),
      ...(c.assumed ? { assumed: true } : {}),
    });
  }
  return out;
}

/** The lowest point of a loiter circle over the ground, or null when an end can't be placed
 *  (Relative without home, an unknown frame). `aboveHome`: Terrain altitudes taken above home (a
 *  plane with TERRAIN_ENABLE 0, as aboveHomeLeg); else the loiter's own Terrain altitude follows
 *  the ground round the circle, and a Terrain arrival is taken over `sourceGround` (the ground at
 *  each of `w.sources`; by default the circle's, for tests of other frames). */
export function loiterClearance(
  w: LoiterWant,
  ground: readonly number[],
  homeAlt: number | null,
  aboveHome = false,
  sourceGround: readonly number[] = [],
  /** All of the circle is known: its first and last samples are next to each other. */
  closed = true,
): Clearance | null {
  const amsl = (p: LegEnd, g: number) => {
    const frame = aboveHome && p.frame === FRAME_TERRAIN ? FRAME_REL : p.frame;
    return frame === FRAME_ABS ? p.alt : frame === FRAME_REL ? (homeAlt === null ? null : p.alt + homeAlt) : frame === FRAME_TERRAIN ? p.alt + g : null;
  };
  const z: number[] = [];
  // The arrivals' altitudes, each over the ground where it was (the same all round the circle).
  const arrivals: number[] = [];
  for (let i = 0; i < w.from.length; i++) {
    const h = amsl(w.from[i], sourceGround[i] ?? ground[0]);
    if (h === null) return null;
    arrivals.push(h);
  }
  const lowArrival = arrivals.length ? Math.min(...arrivals) : Infinity;
  for (let k = 0; k < w.samples.length; k++) {
    const h = amsl(w.at, ground[k]);
    if (h === null) return null;
    z.push(Math.min(h, lowArrival));
  }
  return lowestClearance(w.samples, z, ground, closed);
}

/** A circle's lowest point, with where on the circle it is (degrees clockwise from north, seen
 *  from the center). */
export type CircleClearance = Clearance & { bearing: number };

export interface LoiterState {
  status: "ok" | "loading" | "missing";
  /** As flown (terrain data on board), over the ground known so far (see `status`); null unless
   *  `checked` and some of it is known. */
  clearance: CircleClearance | null;
  /** As a plane with TERRAIN_ENABLE 0 flies it (Terrain above home); null unless `terrain`. */
  aboveHome: CircleClearance | null;
  checked: boolean;
  terrain: boolean;
  /** Its radius is the firmware's default, assumed until the vehicle's parameter is read. */
  assumed?: boolean;
}

/** Where on its circle (`circleSamples`) a clearance is: the bearing from the center (degrees
 *  clockwise from north). */
export function circleBearing(w: LoiterWant, c: { at: number }): number {
  const n = w.samples.length;
  const circumference = n > 1 ? w.samples[1].s * n : 0;
  return circumference > 0 ? ((360 * c.at) / circumference) % 360 : 0;
}

/** Every loiter circle's lowest point over the ground, by the loiter's index; looks the ground up
 *  as useTerrainLegs does (one cache). `enabled` false: none. `jumps` and `paths` as loitersOf.
 *  While some of the ground isn't known (status loading or missing), the lowest point is the one
 *  over what is, so a known danger shows: a Terrain arrival not known yet is left out (the circle
 *  is checked at its own altitude, which the lower of the two can only make worse). */
export function useLoiterClearances(
  home: MissionItem | null,
  items: MissionItem[],
  circles: readonly RadiusCircle[],
  enabled: boolean,
  jumps: readonly JumpLine[] = [],
  paths?: ReadonlyMap<number, LoiterPath>,
): Map<number, LoiterState> {
  const wants = useMemo(() => (enabled ? loitersOf(home, items, circles, jumps, paths) : []), [home, items, circles, enabled, jumps, paths]);
  const homeAlt = home && (home.x !== 0 || home.y !== 0) ? home.z : null;
  // An arrival's ground matters only in the Terrain frame (loiterClearance).
  const needsSource = (w: LoiterWant, i: number) => w.from[i].frame === FRAME_TERRAIN;
  const points = useMemo(() => wants.flatMap((w) => [...w.samples, ...w.sources.filter((_, i) => needsSource(w, i))]), [wants]);
  const version = useGroundLookup(points);
  return useMemo(() => {
    const out = new Map<number, LoiterState>();
    const now = Date.now();
    for (const w of wants) {
      let status: LoiterState["status"] = "ok";
      const worse = (h: "loading" | "missing") => {
        if (STATUS_RANK[h] > STATUS_RANK[status]) status = h;
      };
      // The circle's samples whose ground is known, with it.
      const samples: Sample[] = [];
      const g: number[] = [];
      for (const p of w.samples) {
        const h = groundAt(p.lat, p.lon, now);
        if (typeof h === "number") {
          samples.push(p);
          g.push(h);
        } else worse(h);
      }
      // The arrivals that can be placed (`sg` in step with them; not needed: a placeholder).
      const from: LegEnd[] = [];
      const sources: Sample[] = [];
      const sg: number[] = [];
      w.from.forEach((e, i) => {
        const h = needsSource(w, i) ? groundAt(w.sources[i].lat, w.sources[i].lon, now) : 0;
        if (typeof h !== "number") return worse(h);
        from.push(e);
        sources.push(w.sources[i]);
        sg.push(h);
      });
      const known: LoiterWant = { ...w, samples, from, sources };
      // Above home, a Terrain arrival is Relative: its ground isn't needed, so every arrival counts.
      const allArrivals: LoiterWant = { ...w, samples };
      // Where on the circle: from the whole circle's samples.
      const onCircle = (c: Clearance | null): CircleClearance | null =>
        c ? { ...c, bearing: circleBearing(w, c), ...(c.impacts ? { impacts: c.impacts.map((i) => ({ ...i, bearing: circleBearing(w, i) })) } : {}) } : null;
      const clear = (want: LoiterWant, aboveHome: boolean, sourceGround: readonly number[]) =>
        samples.length ? onCircle(loiterClearance(want, g, homeAlt, aboveHome, sourceGround, samples.length === w.samples.length)) : null;
      out.set(w.index, {
        checked: w.checked,
        terrain: w.terrain,
        status,
        ...(w.assumed ? { assumed: true } : {}),
        clearance: w.checked ? clear(known, false, sg) : null,
        aboveHome: w.terrain
          ? clear(
              allArrivals,
              true,
              w.from.map(() => 0),
            )
          : null,
      });
    }
    return out;
    // `version` (an answer arrived) changes what `ground` holds.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [wants, homeAlt, version]);
}

// ---------------------------------------------------------------- TERRAIN_ENABLE = 0

/** A plane with TERRAIN_ENABLE = 0 (or no terrain data on board) flies a Terrain altitude as one
 *  above home, in a straight line: ArduPlane's set_target_altitude_location adds home.alt (a
 *  Terrain Location is also relative_alt, AP_Common/Location.cpp) before it checks for terrain,
 *  and follows the ground only when height_above_terrain() answers. MCS assumes the data is on
 *  board (pre-arm waits for it), so this is shown only when TERRAIN_ENABLE is read as 0.
 *  (Copter calls its terrain failsafe instead: mission/terrainOff.ts.) */
const aboveHome = (p: LegEnd): LegEnd => (p.frame === FRAME_TERRAIN ? { ...p, frame: FRAME_REL } : p);

export interface AboveHomeLeg {
  /** The straight leg's climb angle (degrees, + climbing). */
  aoc: number;
  /** Its lowest point over the ground; null while the ground isn't known. */
  clearance: Clearance | null;
}

/** The leg as a plane flies it with Terrain altitudes taken above home, or null without home.
 *  `ground` as flownProfile, or null when not known (no clearance then). */
export function aboveHomeLeg(
  a: LegEnd,
  b: LegEnd,
  samples: readonly Sample[],
  ground: readonly (number | null)[] | null,
  homeAlt: number | null,
): AboveHomeLeg | null {
  // Above home no altitude needs the ground: only the clearance, over what is known of it.
  const z = flownProfile(
    aboveHome(a),
    aboveHome(b),
    samples,
    samples.map(() => 0),
    homeAlt,
  );
  if (!z) return null;
  const n = samples.length - 1;
  const aoc = samples[n].s > 0 ? Math.atan2(z[n] - z[0], samples[n].s) * DEG : 0;
  return { aoc, clearance: ground ? knownLowest(samples, z, ground) : null };
}

// ---------------------------------------------------------------- the ground, looked up

/** What the table shows for a leg: one with a Terrain end (its slope over the ground), one checked
 *  against the ground (a straight leg), or both. */
export interface TerrainLegState {
  /** "loading": asking (a terrain cell may be downloading); "missing": no ground known somewhere
   *  along the leg (offline, or no SRTM data), so it can't be checked. */
  status: "ok" | "loading" | "missing";
  /** An end is in the Terrain frame (the angle is worked out here, read-only). */
  terrain: boolean;
  /** The waypoint is in the Terrain frame: the leg follows the ground. Else, from a Terrain start,
   *  it is flown straight from the height above the ground there. */
  follows: boolean;
  /** Terrain legs, following the ground: null until it is known (while loading: the last answer,
   *  as the leg moves). */
  follow: TerrainLeg | null;
  /** Terrain legs, as a plane with TERRAIN_ENABLE 0 flies them (above home); null without home.
   *  Its clearance needs the ground. */
  aboveHome: AboveHomeLeg | null;
  /** Legs flown straight (to an Absolute or Relative waypoint, not from home, not to a takeoff or
   *  land item): the lowest point over the ground, once known; null otherwise. */
  clearance: Clearance | null;
  /** Whether this leg gets the straight-line clearance check at all. */
  checked: boolean;
  /** A row flown to more than one way (Want.extra): each leg's own lowest points, as flown and
   *  above home, so each is marked where it is; `clearance` and `aboveHome` hold the worst. */
  passes?: LegPass[];
  /** The row's own leg's status, for its slope (Angle cell): `status` also covers its other legs
   *  (`passes`), which may still be loading or missing. */
  slopeStatus?: "ok" | "loading" | "missing";
  /** Not flown (Want.skipped): its slope only, no marks. */
  skipped?: boolean;
  /** Want.redOnly. */
  redOnly?: boolean;
  /** Want.rally. */
  rally?: number;
  /** Want.curveId. */
  curveId?: string;
  /** Want.assumed. */
  assumed?: boolean;
  /** Where its leg starts (LegPass.start). */
  start?: { lat: number; lon: number };
}

/** One leg's lowest points, of a row with several (TerrainLegState.passes). */
export interface LegPass {
  clearance: Clearance | null;
  aboveHome: Clearance | null;
  /** Where the leg starts: which leg it is (a row's legs end at the same waypoint). */
  start?: { lat: number; lon: number };
  /** Want.curveId: which curve, of a spline flown again another way. */
  curveId?: string;
  /** Want.assumed. */
  assumed?: boolean;
}

const keyOf = (lat: number, lon: number) => `${lat.toFixed(4)},${lon.toFixed(4)}`;
/** Level of the Terrain Tiles a point lookup reads (terrain_tiles.rs LOOKUP_LEVEL, web/terrain.ts). */
const TILE_LEVEL = 12;
/** The cell a point's lookup is answered from as a whole, by either dataset: its 1° SRTM square
 *  and its Terrain Tile (one may download, another be missing, in the same square). One point's
 *  "downloading" or "no data" holds for the cell, never for more. */
export function cellOf(lat: number, lon: number): string {
  const n = 2 ** TILE_LEVEL;
  const r = (Math.max(-85.0511, Math.min(85.0511, lat)) * Math.PI) / 180;
  const tx = Math.min(n - 1, Math.floor((((((lon + 180) % 360) + 360) % 360) / 360) * n));
  const ty = Math.max(0, Math.min(n - 1, Math.floor(((1 - Math.log(Math.tan(r) + 1 / Math.cos(r)) / Math.PI) / 2) * n)));
  return `${Math.floor(lat)},${Math.floor(lon)},${tx},${ty}`;
}
/** Ground heights looked up, for the whole session (a few bytes a point). */
const ground = new Map<string, number>();
/** Cells (cellOf) with no data (offline, none on the server): until this time, then asked again. */
const noData = new Map<string, number>();
const NO_DATA_MS = 30_000;
// Back online: what was missing may download now (subscribed before any hook, so it is
// forgotten before they look again).
mapsOnlineAgainStore.subscribe(() => noData.clear());
/** Bumped when the terrain source changes: answers to lookups asked before it are dropped. */
let terrainEpoch = 0;
// Another terrain source (SYSTEM > Settings > Map and terrain data): every height looked up came
// from the old one. Forgotten, and every view looks again.
terrainStore.subscribe(() => {
  terrainEpoch++;
  ground.clear();
  noData.clear();
  for (const l of cacheListeners) l();
});
/** While a cell downloads, ask again this often (as the Ground readout). */
const RETRY_MS = 1500;
/** Every mounted useGroundLookup: told when an answer lands in the cache, so a view whose own
 *  lookup ended with no data sees ground another view found since. */
const cacheListeners = new Set<() => void>();

/** The ground (m AMSL) at a point on the sample grid (`legSamples`) as looked up so far:
 *  "missing" when its cell (cellOf) has no data for now (offline, none on the server), "loading"
 *  when not known yet. */
export function groundAt(lat: number, lon: number, now = Date.now()): number | "loading" | "missing" {
  const h = ground.get(keyOf(lat, lon));
  if (h !== undefined) return h;
  return (noData.get(cellOf(lat, lon)) ?? 0) > now ? "missing" : "loading";
}

/** How far round a point `groundNear` looks (grid cells, ~11 m each): within an SRTM1 cell. */
const NEAR_CELLS = 2;

/** The ground already looked up nearest a point on the sample grid, within NEAR_CELLS (null:
 *  none). For drawing while a moved leg's ground is asked for (a drag moves every sample onto
 *  new grid points), not for checks. */
export function groundNear(lat: number, lon: number): number | null {
  const exact = ground.get(keyOf(lat, lon));
  if (exact !== undefined) return exact;
  let best: number | null = null;
  let bestD = Infinity;
  for (let i = -NEAR_CELLS; i <= NEAR_CELLS; i++) {
    for (let j = -NEAR_CELLS; j <= NEAR_CELLS; j++) {
      const d = i * i + j * j;
      if (d === 0 || d >= bestD) continue;
      const h = ground.get(keyOf(lat + i * GRID_DEG, lon + j * GRID_DEG));
      if (h !== undefined) {
        best = h;
        bestD = d;
      }
    }
  }
  return best;
}

/** Looks the ground up under `points` (on the sample grid: `legSamples`) in the terrain chosen for
 *  mission checks (core/terrainSource.ts), downloading what is missing when the maps are online; one request at a time, asking again while a cell downloads. Read
 *  the answers with `groundAt`; the number returned changes whenever one arrives. Shared by every
 *  user (the mission table, the Mission Graph): one cache for the session. */
export function useGroundLookup(points: readonly { lat: number; lon: number }[]): number {
  /** Bumped when an answer arrives, to work the legs out again. */
  const [version, setVersion] = useState(0);
  /** Bumped when the maps go back online: look again at what was missing. */
  const onlineAgain = useStore(mapsOnlineAgainStore);
  const busy = useRef(false);
  const mounted = useRef(true);
  /** Asks again in RETRY_MS (a cell is downloading); cancelled when the user closes. */
  const retryLater = useRef<() => void>(() => {});
  useEffect(() => {
    mounted.current = true;
    const changed = () => setVersion((v) => v + 1);
    cacheListeners.add(changed);
    let timer: ReturnType<typeof setTimeout> | undefined;
    retryLater.current = () => {
      if (timer) clearTimeout(timer);
      timer = setTimeout(() => mounted.current && setVersion((v) => v + 1), RETRY_MS);
    };
    return () => {
      mounted.current = false;
      cacheListeners.delete(changed);
      if (timer) clearTimeout(timer);
    };
  }, []);

  // One request at a time: when it ends, the points (as they are then) are looked at again.
  useEffect(() => {
    if (busy.current || !points.length) return;
    const now = Date.now();
    const missing = new Map<string, [number, number]>();
    for (const p of points) {
      const k = keyOf(p.lat, p.lon);
      if (!ground.has(k) && !((noData.get(cellOf(p.lat, p.lon)) ?? 0) > now)) missing.set(k, [p.lat, p.lon]);
    }
    if (!missing.size) return;
    busy.current = true;
    const asked = [...missing.values()];
    // An answer asked for before the maps went back online may say "offline": not kept as no
    // data (it would hide the cell again after the clear), and the points are looked at again.
    const askedOnline = mapsOnlineAgainStore.get();
    const epoch = terrainEpoch;
    const markNoData = (cell: string) => epoch === terrainEpoch && mapsOnlineAgainStore.get() === askedOnline && noData.set(cell, Date.now() + NO_DATA_MS);
    const keep = (lat: number, lon: number, h: number) => epoch === terrainEpoch && ground.set(keyOf(lat, lon), h);
    (async () => {
      let retry = false;
      const before = ground.size;
      try {
        // Not before the saved online setting is in force (the web planner's Terrain box; the
        // desktop's old Online box, handed to Rust once): nothing downloads while it is off. If it
        // couldn't be sent while off: nothing asked (treated as no data for a while).
        if (!(await mayLookUp())) throw new Error("the saved online setting isn't in force");
        const heights = await api.terrainElevations(asked, "mission");
        const unknown = new Map<string, [number, number]>();
        asked.forEach(([lat, lon], k) => {
          const h = heights[k];
          if (h !== null && h !== undefined) keep(lat, lon, h);
          else unknown.set(cellOf(lat, lon), [lat, lon]);
        });
        // Why a cell has no answer: still downloading (ask again soon) or no data at all.
        for (const [cell, [lat, lon]] of unknown) {
          const t = await api.terrainAt(lat, lon, true, "mission");
          if (t.status === "downloading") retry = true;
          else if (t.elevation === null) markNoData(cell);
          else keep(lat, lon, t.elevation);
        }
      } catch {
        // Not running in the app (tests) or the lookup failed: treat as no data for a while.
        for (const [lat, lon] of asked) markNoData(cellOf(lat, lon));
      }
      busy.current = false;
      // New ground: every view looks again (this one too, if still open).
      if (ground.size > before) for (const l of cacheListeners) l();
      if (!mounted.current) return;
      // The terrain source changed meanwhile (the answers were dropped): ask the new one now.
      // Still downloading: ask again soon, unless the maps went back online meanwhile (then now).
      // Ground arrived: the listeners above already looked again.
      if (epoch !== terrainEpoch) setVersion((v) => v + 1);
      else if (retry && mapsOnlineAgainStore.get() === askedOnline) retryLater.current();
      else if (ground.size === before) setVersion((v) => v + 1);
    })();
  }, [points, version, onlineAgain]);
  return version + onlineAgain;
}

export interface Want {
  /** Index of the item the leg goes to (a jump's leg: the DO_JUMP's). */
  to: number;
  a: LegEnd;
  b: LegEnd;
  samples: Sample[];
  terrain: boolean;
  follows: boolean;
  checked: boolean;
  /** A later leg to `to`'s row that differs from its first (flownVisits: after a DO_JUMP, a loiter
   *  is left from another side, and what follows it): its clearance counts for the row too, the
   *  worse shown. */
  extra?: boolean;
  /** A leg in list order the flown route never flies (a forward DO_JUMP skips it): looked at only
   *  for the table's Angle cell, never checked or marked. */
  skipped?: boolean;
  /** Only into the ground is marked (the leg after a takeoff), not the caution distance. */
  redOnly?: boolean;
  /** Visit.rally: the RETURN_TO_LAUNCH's rally point. */
  rally?: number;
  /** A spline's: its curve (curveId), which of a row's curves it is (with its start). */
  curveId?: string;
  /** Visit.assumed: it meets or leaves a loiter circle of an assumed radius. */
  assumed?: boolean;
}

/** The legs to look at, as flown (flownVisits), by the index of the item each goes to (a DO_JUMP's:
 *  by the DO_JUMP's): those with a Terrain end, and with `check` the ones flown straight (not from
 *  home: the vehicle takes off first; not to or from a takeoff or land). A row's later legs that
 *  differ from its first (a loiter a jump comes back to is left from another side, and what
 *  follows it) are `extra`; the same leg flown again is looked at once. `loiters`
 *  (loiterPaths): a leg to a loiter ends on its circle, the leg after starts where it is left. */
export function legsOf(
  home: MissionItem | null,
  items: MissionItem[],
  check: boolean,
  jumps: readonly JumpLine[] = [],
  loiters: ReadonlyMap<number, LoiterPath> = new Map(),
  rtl?: VehicleModel,
): Want[] {
  const out: Want[] = [];
  const seen = new Set<string>();
  const rows = new Set<number>();
  const where = (e: LegEnd) => `${e.lat},${e.lon},${e.alt},${e.frame},${e.hold ? 1 : 0}`;
  for (const v of flownVisits(home, items, jumps, loiters, rtl)) {
    const row = v.jump ?? v.to;
    // A spline flown again can curve another way (its neighbors differ): a different leg.
    const id = v.curve ? curveId(v.curve) : null;
    const key = `${row}|${where(v.a)}|${where(v.b)}${id ? `|${id}` : ""}`;
    if (seen.has(key)) continue;
    seen.add(key);
    const extra = rows.has(row);
    rows.add(row);
    const f = v.from < 0 ? null : items[v.from];
    const t = items[v.to];
    // A leg flown level at a held altitude doesn't follow the ground, whatever its frame.
    const follows = !v.b.hold && v.b.frame === FRAME_TERRAIN;
    const terrain = v.a.frame === FRAME_TERRAIN || v.b.frame === FRAME_TERRAIN;
    // Not to or from the ground on purpose (a LAND), but after a takeoff (in the air, from its
    // altitude) and to a VTOL_LAND (flown at the altitude before it).
    const fromAir = !!f && (!GROUND_ENDS.has(f.command) || TAKEOFFS.has(f.command));
    const toAir = !GROUND_ENDS.has(t.command) || t.command === VTOL_LAND;
    const checked = check && fromAir && toAir && !follows && (!!v.b.hold || v.b.frame === FRAME_ABS || v.b.frame === FRAME_REL);
    // After a takeoff only into the ground counts: a low first leg is often meant.
    const redOnly = !!f && TAKEOFFS.has(f.command);
    if (terrain || checked) {
      out.push({
        to: row,
        a: v.a,
        b: v.b,
        samples: visitSamples(v),
        terrain,
        follows,
        checked,
        ...(redOnly ? { redOnly: true } : {}),
        ...(extra ? { extra: true } : {}),
        ...(v.rally === undefined ? {} : { rally: v.rally }),
        ...(id ? { curveId: id } : {}),
        ...(v.assumed ? { assumed: true } : {}),
      });
    }
  }
  return out;
}

const STATUS_RANK = { ok: 0, loading: 1, missing: 2 } as const;
const lower = (x: Clearance | null, y: Clearance | null) => (!x ? y : !y ? x : y.m < x.m ? y : x);

/** A row's leg and a second departure toward it (Want.extra): the row's slope stays its own leg's;
 *  its clearance is the worse of the known ones (one still loading or missing has none, so a
 *  known danger stays), its status the less known; each leg's own are kept in `passes`. */
const passOf = (st: TerrainLegState): LegPass => ({
  clearance: st.clearance,
  aboveHome: st.aboveHome?.clearance ?? null,
  ...(st.start ? { start: st.start } : {}),
  ...(st.curveId ? { curveId: st.curveId } : {}),
  ...(st.assumed ? { assumed: true } : {}),
});

function mergeDeparture(had: TerrainLegState, extra: TerrainLegState): TerrainLegState {
  return {
    ...had,
    status: STATUS_RANK[extra.status] > STATUS_RANK[had.status] ? extra.status : had.status,
    slopeStatus: had.slopeStatus ?? had.status,
    terrain: had.terrain || extra.terrain,
    checked: had.checked || extra.checked,
    clearance: lower(had.clearance, extra.clearance),
    passes: [...(had.passes ?? [passOf(had)]), passOf(extra)],
    aboveHome:
      had.aboveHome && extra.aboveHome
        ? { ...had.aboveHome, clearance: lower(had.aboveHome.clearance, extra.aboveHome.clearance) }
        : (had.aboveHome ?? extra.aboveHome),
  };
}

/** Every leg's slope over the ground (a Terrain end) and clearance (flown straight), by the index
 *  of the item it goes to. Looks the ground up as needed (downloading SRTM squares when the maps
 *  are online); one request at a time. `enabled` false: none (not the mission list). `check`: run
 *  the clearance check (aircraft only); `slopeMin` as straightClearance. `jump`: the vehicle family
 *  and first sequence number to read DO_JUMPs with (missionJumps); their legs are keyed by the
 *  DO_JUMP's index. `circles`: missionRadii's, for the legs that leave a loiter on its exit tangent
 *  (with `jump`'s family). */
export function useTerrainLegs(
  home: MissionItem | null,
  items: MissionItem[],
  enabled: boolean,
  check = false,
  slopeMin: number | null = null,
  jump: { family: Family; firstSeq: number } | null = null,
  circles: readonly RadiusCircle[] = [],
  rtl?: VehicleModel,
): Map<number, TerrainLegState> {
  const family = jump?.family;
  const seq0 = jump?.firstSeq;
  const wants = useMemo(() => {
    if (!enabled) return [];
    if (family === undefined || seq0 === undefined) return legsOf(home, items, check);
    const paths = loiterPaths(items, family, circles);
    const flown = legsOf(home, items, check, missionJumps(home, items, family, seq0), paths, rtl);
    // Legs the route skips (a forward DO_JUMP): in list order, for their Angle cells only.
    const rows = new Set(flown.map((w) => w.to));
    const skipped = legsOf(home, items, false, [], paths)
      .filter((w) => !rows.has(w.to))
      .map((w) => ({ ...w, skipped: true }));
    return [...flown, ...skipped];
  }, [home, items, enabled, check, family, seq0, circles, rtl]);
  const homeAlt = home && (home.x !== 0 || home.y !== 0) ? home.z : null;
  const points = useMemo(() => wants.flatMap((w) => w.samples), [wants]);
  const version = useGroundLookup(points);
  const last = useRef(new Map<number, TerrainLeg>());

  return useMemo(() => {
    const out = new Map<number, TerrainLegState>();
    const now = Date.now();
    for (const w of wants) {
      // The ground under each sample, null where it isn't known (yet).
      const gk: (number | null)[] = [];
      let noGround = false;
      for (const p of w.samples) {
        const h = groundAt(p.lat, p.lon, now);
        if (h === "missing") noGround = true;
        gk.push(typeof h === "number" ? h : null);
      }
      const known = gk.every((h) => h !== null);
      const g = gk as number[];
      const base = {
        terrain: w.terrain,
        follows: w.follows,
        checked: w.checked,
        start: { lat: w.a.lat, lon: w.a.lon },
        ...(w.skipped ? { skipped: true } : {}),
        ...(w.redOnly ? { redOnly: true } : {}),
        ...(w.rally === undefined ? {} : { rally: w.rally }),
        ...(w.curveId ? { curveId: w.curveId } : {}),
        ...(w.assumed ? { assumed: true } : {}),
      };
      // The clearance over what is known of the ground: a known danger shows while the rest loads.
      const above = w.terrain ? aboveHomeLeg(w.a, w.b, w.samples, gk, homeAlt) : null;
      const clearance = w.checked ? straightClearance(w.a, w.b, w.samples, gk, homeAlt, slopeMin) : null;
      const z = known && w.terrain ? flownProfile(w.a, w.b, w.samples, g, homeAlt) : null;
      let st: TerrainLegState;
      if (known) {
        // Relative without home: follow null.
        const leg = z ? legSlopes(w.samples, z) : null;
        if (leg && !w.extra) last.current.set(w.to, leg);
        st = { ...base, status: "ok", follow: leg, aboveHome: above, clearance };
      } else if (noGround) st = { ...base, status: "missing", follow: null, aboveHome: above, clearance };
      else st = { ...base, status: "loading", follow: w.terrain && !w.extra ? (last.current.get(w.to) ?? null) : null, aboveHome: above, clearance };
      const had = w.extra ? out.get(w.to) : undefined;
      out.set(w.to, had ? mergeDeparture(had, st) : st);
    }
    return out;
    // `version` (an answer arrived) changes what `ground` holds.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [wants, homeAlt, slopeMin, version]);
}
