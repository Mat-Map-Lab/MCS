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
import { setSetting, useSetting } from "../core/settings";
import { distanceM } from "../core/fields";
import type { MissionItem } from "../core/types";
import { type Family, isPositional } from "./catalog";
import { FRAME_ABS, FRAME_REL, FRAME_TERRAIN, bearingDeg } from "./geo";
import { type JumpLine, missionJumps } from "./jumps";
import { type RadiusCircle, destination } from "./radii";
import { missionTangents } from "./tangents";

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

/** Points along the leg from a to b (both ends included), on the straight line in latitude /
 *  longitude (close to the great circle on any leg a mission flies over terrain). */
export function legSamples(a: { lat: number; lon: number }, b: { lat: number; lon: number }): Sample[] {
  const d = distanceM(a.lat, a.lon, b.lat, b.lon);
  const n = Math.max(1, Math.min(MAX_SAMPLES, Math.ceil(d / SAMPLE_M)));
  // Across the antimeridian: the short way round.
  const dLon = b.lon - a.lon + 360 * Math.round((a.lon - b.lon) / 360);
  const out: Sample[] = [];
  for (let k = 0; k <= n; k++) {
    const t = k / n;
    let lon = snap(a.lon + dLon * t);
    if (lon > 180) lon -= 360;
    else if (lon < -180) lon += 360;
    out.push({ lat: snap(a.lat + (b.lat - a.lat) * t), lon, s: d * t });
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
/** The caution distance (m above the SRTM surface), setting key. */
export const CLEARANCE_KEY = "plan.clearance";
/** The largest caution distance taken (m): more would mark every leg of a normal mission. */
export const CLEARANCE_MAX_M = 1000;

/** A saved caution distance as used: a number from 0 to CLEARANCE_MAX_M, else the default. */
export const clearanceOf = (v: unknown): number =>
  typeof v === "number" && Number.isFinite(v) && v >= 0 ? Math.min(v, CLEARANCE_MAX_M) : CLEARANCE_M;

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
}

/** The lowest point of profile `z` over `ground`. */
export function lowestClearance(samples: readonly Sample[], z: readonly number[], ground: readonly number[]): Clearance {
  let k = 0;
  for (let j = 1; j < z.length; j++) if (z[j] - ground[j] < z[k] - ground[k]) k = j;
  return { m: z[k] - ground[k], at: samples[k].s, lat: samples[k].lat, lon: samples[k].lon };
}

/** ArduPlane's ALT_SLOPE_MIN default (m): a smaller altitude change isn't sloped. */
export const ALT_SLOPE_MIN_DEFAULT = 15;

/** The clearance of a leg the autopilot flies as a straight line: one *to* an Absolute or Relative
 *  waypoint (whatever the vehicle's terrain data). Null without home for a Relative end.
 *  `slopeMin`: a plane's ALT_SLOPE_MIN (null: not a plane). ArduPlane's set_offset_altitude_location
 *  drops the slope when the change is under ALT_SLOPE_MIN (or it is ≤ 0) and goes to the new
 *  altitude straight away, so a small descent is checked at the lower altitude the whole leg. */
export function straightClearance(a: LegEnd, b: LegEnd, samples: readonly Sample[], ground: readonly number[], homeAlt: number | null, slopeMin: number | null): Clearance | null {
  let z = flownProfile(a, b, samples, ground, homeAlt);
  if (!z) return null;
  const drop = z[0] - z[z.length - 1];
  if (slopeMin !== null && drop > 0 && (slopeMin <= 0 || drop < slopeMin)) z = z.map(() => z![z!.length - 1]);
  return lowestClearance(samples, z, ground);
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

/** A loiter circle flown round (missionRadii's, with a direction) and, when it leaves on the exit
 *  tangent, where (tangents.ts). */
export interface LoiterPath {
  circle: RadiusCircle;
  exit?: { lat: number; lon: number };
}

/** The loiter circles flown round, by the loiter's index, with their exit points. */
export function loiterPaths(items: readonly MissionItem[], family: Family, circles: readonly RadiusCircle[]): Map<number, LoiterPath> {
  const exits = new Map(missionTangents(items, family, circles).map((t) => [t.index, { lat: t.from[1], lon: t.from[0] }]));
  const out = new Map<number, LoiterPath>();
  for (const c of circles) {
    if (c.kind !== "loiter" || !c.direction) continue;
    const exit = exits.get(c.index);
    out.set(c.index, exit ? { circle: c, exit } : { circle: c });
  }
  return out;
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

/** A leg of the mission as flown (flownVisits). */
export interface Visit {
  /** Index of the item it starts at (-1: home) and goes to. */
  from: number;
  to: number;
  /** A DO_JUMP's leg (to its target): the DO_JUMP's index. */
  jump?: number;
  a: LegEnd;
  /** Where it ends: on a loiter's circle (loiterEntry), if it has one; to a LOITER_TO_ALT, at the
   *  altitude it starts at (`hold`). */
  b: LegEnd;
  /** A loiter reached: where on its circle (radians clockwise from north, from the center). */
  bearing?: number;
  /** Where the leg after it starts: a loiter's exit point, or where its circle was reached (once
   *  round); else the item. Its altitude and frame are the item's. */
  leave: LegEnd;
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
): Visit[] {
  const out: Visit[] = [];
  let prev: { i: number; end: LegEnd } | null =
    home && (home.x !== 0 || home.y !== 0) ? { i: -1, end: { lat: home.x, lon: home.y, alt: home.z, frame: FRAME_ABS } } : null;
  const jumpAt = new Map(jumps.filter((j) => j.repeat !== 0).map((j) => [j.index, j]));
  const taken = new Set<number>();
  const flyTo = (i: number, jump?: number) => {
    const it = items[i];
    if (!it) return;
    const end: LegEnd = { lat: it.x, lon: it.y, alt: it.z, frame: it.frame };
    const l = loiters.get(i);
    let b: LegEnd = it.command === LOITER_TO_ALT ? { ...end, hold: true } : end;
    let bearing: number | undefined;
    if (l && prev) {
      const e = loiterEntry(l.circle, prev.end);
      bearing = e.bearing;
      b = { ...b, lat: e.lat, lon: e.lon };
    }
    const at = l?.exit ?? (bearing !== undefined ? b : null);
    const leave: LegEnd = at ? { ...end, lat: at.lat, lon: at.lon } : end;
    if (prev) {
      out.push({ from: prev.i, to: i, a: prev.end, b, leave, ...(jump === undefined ? {} : { jump }), ...(bearing === undefined ? {} : { bearing }) });
    }
    prev = { i, end: leave };
  };
  // Each jump is taken at most once, so this ends within (jumps + 1) × items steps.
  for (let i = 0; i < items.length; ) {
    const j = jumpAt.get(i);
    if (j && !taken.has(i)) {
      taken.add(i);
      // Back to the waypoint it is at: nothing to fly.
      if (j.toIndex !== prev?.i) flyTo(j.toIndex, i);
      i = j.toIndex + 1;
      continue;
    }
    if (isPositional(items[i])) flyTo(i);
    i++;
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
  const out: LoiterWant[] = [];
  for (const c of circles) {
    if (c.kind !== "loiter" || !c.direction) continue;
    const it = items[c.index];
    if (!it) continue;
    const at: LegEnd = { lat: it.x, lon: it.y, alt: it.z, frame: it.frame };
    // A LOITER_TO_ALT: every leg in as flown (in order, by a DO_JUMP, again after one).
    const from: LegEnd[] = it.command === LOITER_TO_ALT ? visits.filter((v) => v.to === c.index).map((v) => v.a) : [];
    const ends = [at, ...from];
    out.push({
      index: c.index, at, from, sources: from.map((e) => legSamples(e, e)[0]), samples: circleSamples(c.lat, c.lon, c.radius),
      checked: ends.some((e) => e.frame === FRAME_ABS || e.frame === FRAME_REL),
      terrain: ends.some((e) => e.frame === FRAME_TERRAIN),
    });
  }
  return out;
}

/** The lowest point of a loiter circle over the ground, or null when an end can't be placed
 *  (Relative without home, an unknown frame). `aboveHome`: Terrain altitudes taken above home (a
 *  plane with TERRAIN_ENABLE 0, as aboveHomeLeg); else the loiter's own Terrain altitude follows
 *  the ground round the circle, and a Terrain arrival is taken over `sourceGround` (the ground at
 *  each of `w.sources`; by default the circle's, for tests of other frames). */
export function loiterClearance(w: LoiterWant, ground: readonly number[], homeAlt: number | null, aboveHome = false, sourceGround: readonly number[] = []): Clearance | null {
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
  return lowestClearance(w.samples, z, ground);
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
}

/** Where on its circle (`circleSamples`) a clearance is: the bearing from the center (degrees
 *  clockwise from north). */
export function circleBearing(w: LoiterWant, c: Clearance): number {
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
      const onCircle = (c: Clearance | null): CircleClearance | null => (c ? { ...c, bearing: circleBearing(w, c) } : null);
      const clear = (want: LoiterWant, aboveHome: boolean, sourceGround: readonly number[]) =>
        (samples.length ? onCircle(loiterClearance(want, g, homeAlt, aboveHome, sourceGround)) : null);
      out.set(w.index, {
        checked: w.checked, terrain: w.terrain, status,
        clearance: w.checked ? clear(known, false, sg) : null,
        aboveHome: w.terrain ? clear(allArrivals, true, w.from.map(() => 0)) : null,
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
export function aboveHomeLeg(a: LegEnd, b: LegEnd, samples: readonly Sample[], ground: readonly number[] | null, homeAlt: number | null): AboveHomeLeg | null {
  const z = flownProfile(aboveHome(a), aboveHome(b), samples, ground ?? samples.map(() => 0), homeAlt);
  if (!z) return null;
  const n = samples.length - 1;
  const aoc = samples[n].s > 0 ? Math.atan2(z[n] - z[0], samples[n].s) * DEG : 0;
  return { aoc, clearance: ground ? lowestClearance(samples, z, ground) : null };
}

// ---------------------------------------------------------------- the ground, looked up

/** What the table shows for a leg: one with a Terrain end (its slope over the ground), one checked
 *  against the ground (a straight leg), or both. */
export interface TerrainLegState {
  /** "loading": asking (a 1° square may be downloading); "missing": no ground known somewhere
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
}

/** One leg's lowest points, of a row with several (TerrainLegState.passes). */
export interface LegPass {
  clearance: Clearance | null;
  aboveHome: Clearance | null;
}

const keyOf = (lat: number, lon: number) => `${lat.toFixed(4)},${lon.toFixed(4)}`;
const squareOf = (lat: number, lon: number) => `${Math.floor(lat)},${Math.floor(lon)}`;
/** Ground heights looked up, for the whole session (a few bytes a point). */
const ground = new Map<string, number>();
/** 1° squares with no data (offline, none on the server): until this time, then asked again. */
const noData = new Map<string, number>();
const NO_DATA_MS = 30_000;
/** While a square downloads, ask again this often (as the Ground readout). */
const RETRY_MS = 1500;

/** The ground (m AMSL) at a point on the sample grid (`legSamples`) as looked up so far:
 *  "missing" when its 1° square has no data for now (offline, none on the server), "loading"
 *  when not known yet. */
export function groundAt(lat: number, lon: number, now = Date.now()): number | "loading" | "missing" {
  const h = ground.get(keyOf(lat, lon));
  if (h !== undefined) return h;
  return (noData.get(squareOf(lat, lon)) ?? 0) > now ? "missing" : "loading";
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

/** Looks the ground up under `points` (on the sample grid: `legSamples`), downloading SRTM squares
 *  when the maps are online; one request at a time, asking again while a square downloads. Read
 *  the answers with `groundAt`; the number returned changes whenever one arrives. Shared by every
 *  user (the mission table, the Mission Graph): one cache for the session. */
export function useGroundLookup(points: readonly { lat: number; lon: number }[]): number {
  /** Bumped when an answer arrives, to work the legs out again. */
  const [version, setVersion] = useState(0);
  const busy = useRef(false);
  const mounted = useRef(true);
  /** Asks again in RETRY_MS (a square is downloading); cancelled when the user closes. */
  const retryLater = useRef<() => void>(() => {});
  useEffect(() => {
    mounted.current = true;
    let timer: ReturnType<typeof setTimeout> | undefined;
    retryLater.current = () => {
      if (timer) clearTimeout(timer);
      timer = setTimeout(() => mounted.current && setVersion((v) => v + 1), RETRY_MS);
    };
    return () => {
      mounted.current = false;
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
      if (!ground.has(k) && !((noData.get(squareOf(p.lat, p.lon)) ?? 0) > now)) missing.set(k, [p.lat, p.lon]);
    }
    if (!missing.size) return;
    busy.current = true;
    const asked = [...missing.values()];
    (async () => {
      let retry = false;
      try {
        const heights = await api.terrainElevations(asked);
        const unknown = new Map<string, [number, number]>();
        asked.forEach(([lat, lon], k) => {
          const h = heights[k];
          if (h !== null && h !== undefined) ground.set(keyOf(lat, lon), h);
          else unknown.set(squareOf(lat, lon), [lat, lon]);
        });
        // Why a square has no answer: still downloading (ask again soon) or no data at all.
        for (const [sq, [lat, lon]] of unknown) {
          const t = await api.terrainAt(lat, lon, true);
          if (t.status === "downloading") retry = true;
          else if (t.elevation === null) noData.set(sq, Date.now() + NO_DATA_MS);
          else ground.set(keyOf(lat, lon), t.elevation);
        }
      } catch {
        // Not running in the app (tests) or the lookup failed: treat as no data for a while.
        for (const [lat, lon] of asked) noData.set(squareOf(lat, lon), Date.now() + NO_DATA_MS);
      }
      busy.current = false;
      if (!mounted.current) return;
      if (retry) retryLater.current();
      else setVersion((v) => v + 1);
    })();
  }, [points, version]);
  return version;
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
): Want[] {
  const out: Want[] = [];
  const seen = new Set<string>();
  const rows = new Set<number>();
  const where = (e: LegEnd) => `${e.lat},${e.lon},${e.alt},${e.frame},${e.hold ? 1 : 0}`;
  for (const v of flownVisits(home, items, jumps, loiters)) {
    const row = v.jump ?? v.to;
    const key = `${row}|${where(v.a)}|${where(v.b)}`;
    if (seen.has(key)) continue;
    seen.add(key);
    const extra = rows.has(row);
    rows.add(row);
    const f = v.from < 0 ? null : items[v.from];
    const t = items[v.to];
    // A leg flown level at a held altitude doesn't follow the ground, whatever its frame.
    const follows = !v.b.hold && v.b.frame === FRAME_TERRAIN;
    const terrain = v.a.frame === FRAME_TERRAIN || v.b.frame === FRAME_TERRAIN;
    const checked = check && !!f && !GROUND_ENDS.has(f.command) && !GROUND_ENDS.has(t.command) && !follows &&
      (!!v.b.hold || v.b.frame === FRAME_ABS || v.b.frame === FRAME_REL);
    if (terrain || checked) {
      out.push({ to: row, a: v.a, b: v.b, samples: legSamples(v.a, v.b), terrain, follows, checked, ...(extra ? { extra: true } : {}) });
    }
  }
  return out;
}

const STATUS_RANK = { ok: 0, loading: 1, missing: 2 } as const;
const lower = (x: Clearance | null, y: Clearance | null) => (!x ? y : !y ? x : y.m < x.m ? y : x);

/** A row's leg and a second departure toward it (Want.extra): the row's slope stays its own leg's;
 *  its clearance is the worse of the known ones (one still loading or missing has none, so a
 *  known danger stays), its status the less known; each leg's own are kept in `passes`. */
const passOf = (st: TerrainLegState): LegPass => ({ clearance: st.clearance, aboveHome: st.aboveHome?.clearance ?? null });

function mergeDeparture(had: TerrainLegState, extra: TerrainLegState): TerrainLegState {
  return {
    ...had,
    status: STATUS_RANK[extra.status] > STATUS_RANK[had.status] ? extra.status : had.status,
    terrain: had.terrain || extra.terrain,
    checked: had.checked || extra.checked,
    clearance: lower(had.clearance, extra.clearance),
    passes: [...(had.passes ?? [passOf(had)]), passOf(extra)],
    aboveHome: had.aboveHome && extra.aboveHome
      ? { ...had.aboveHome, clearance: lower(had.aboveHome.clearance, extra.aboveHome.clearance) }
      : had.aboveHome ?? extra.aboveHome,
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
): Map<number, TerrainLegState> {
  const family = jump?.family;
  const seq0 = jump?.firstSeq;
  const wants = useMemo(() => {
    if (!enabled) return [];
    if (family === undefined || seq0 === undefined) return legsOf(home, items, check);
    return legsOf(home, items, check, missionJumps(home, items, family, seq0), loiterPaths(items, family, circles));
  }, [home, items, enabled, check, family, seq0, circles]);
  const homeAlt = home && (home.x !== 0 || home.y !== 0) ? home.z : null;
  const points = useMemo(() => wants.flatMap((w) => w.samples), [wants]);
  const version = useGroundLookup(points);
  const last = useRef(new Map<number, TerrainLeg>());

  return useMemo(() => {
    const out = new Map<number, TerrainLegState>();
    const now = Date.now();
    for (const w of wants) {
      const g: number[] = [];
      let noGround = false;
      for (const p of w.samples) {
        const h = groundAt(p.lat, p.lon, now);
        if (typeof h !== "number") {
          noGround = h === "missing";
          break;
        }
        g.push(h);
      }
      const known = g.length === w.samples.length;
      const base = { terrain: w.terrain, follows: w.follows, checked: w.checked };
      const above = w.terrain ? aboveHomeLeg(w.a, w.b, w.samples, known ? g : null, homeAlt) : null;
      const clearance = known && w.checked ? straightClearance(w.a, w.b, w.samples, g, homeAlt, slopeMin) : null;
      const z = known && w.terrain ? flownProfile(w.a, w.b, w.samples, g, homeAlt) : null;
      let st: TerrainLegState;
      if (known) {
        // Relative without home: follow null.
        const leg = z ? legSlopes(w.samples, z) : null;
        if (leg && !w.extra) last.current.set(w.to, leg);
        st = { ...base, status: "ok", follow: leg, aboveHome: above, clearance };
      } else if (noGround) st = { ...base, status: "missing", follow: null, aboveHome: above, clearance: null };
      else st = { ...base, status: "loading", follow: w.terrain && !w.extra ? last.current.get(w.to) ?? null : null, aboveHome: above, clearance: null };
      const had = w.extra ? out.get(w.to) : undefined;
      out.set(w.to, had ? mergeDeparture(had, st) : st);
    }
    return out;
    // `version` (an answer arrived) changes what `ground` holds.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [wants, homeAlt, slopeMin, version]);
}
