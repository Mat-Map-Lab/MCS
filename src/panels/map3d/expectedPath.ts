// The maps' Expected path (2D: map/ExpectedPathLayer.tsx; 3D: Map3dPanel.tsx): an estimate of what
// an ArduPlane aircraft flies of its mission, from its parameters. The mission's line (flownPath.ts)
// joins the items; this flies a simple aircraft along them in still air, a fraction of a second at a
// time, so turns are cut or overshot, loiters are joined and left on curves, and climbs take the
// time they take.
//
// Behavior looked up in the parameter docs (ardupilot.org, ArduPlane) and ArduPlane 4.7.3's source
// (4.6 is the same where used here); none of its code is used:
//
// - Altitude along a leg: a straight slope from the previous waypoint's altitude to the next one's,
//   over the leg's length. At once instead when the change is under ALT_SLOPE_MIN (0: always), and
//   for climbs with FLIGHT_OPTIONS bit 14 ("climb to next waypoint altitude immediately instead of
//   linear climb"). Climbs below CLIMB_SLOPE_HGT above home are at once too. More than
//   ALT_SLOPE_MAXHGT above a climbing slope, the slope is laid again from where the aircraft is. A
//   Terrain waypoint blends the height over the ground along the leg, whatever those say.
// - LOITER_TO_ALT is no exception: its slope runs to the circle's center, and the rest of the
//   change is flown at once when the circle is reached. It is done within 5 m of its altitude.
// - TECS: the altitude asked for moves at most at TECS_CLMB_MAX / TECS_SINK_MAX, smoothed over
//   TECS_HDEM_TCONST, and no steeper than the pitch limits.
// - L1 navigation: NAVL1_PERIOD and NAVL1_DAMPING give the turns, up to ROLL_LIMIT_DEG of bank,
//   rolling in with RLL2SRV_TCONST / RLL2SRV_RMAX. A waypoint is reached at WP_RADIUS (less for a
//   gentle turn, at most the L1 distance) or where its finish line is crossed.
// - A loiter is left when the heading is within 10° of the next waypoint (10° more each lap).
//
// Not modeled: wind, airspeed lost in climbs and turns, the ground roll and flare, QuadPlane
// transitions (drawn straight up and down), terrain lookahead, WP_MAX_RADIUS, and the return home
// after a mission's last item. A LOITER_UNLIM is left after a lap, as the mission line draws it. A
// loiter too tight for the aircraft is left after a few turns; the autopilot may keep circling.
import { t } from "@lingui/core/macro";
import { useEffect, useMemo, useState } from "react";
import type { MissionItem } from "../../core/types";
import { useStore } from "../../core/store";
import { linkStore } from "../../core/telemetry";
import { type Family, PLANE, getField, isPositional } from "../../mission/catalog";
import { FRAME_ABS, FRAME_REL, FRAME_TERRAIN } from "../../mission/geo";
import type { JumpLine } from "../../mission/jumps";
import { type LoiterPath, groundAt, rtlLeg, useGroundLookup } from "../../mission/terrainLegs";
import { type ParamState, onThisLink, paramStore } from "../../vehicle/paramStore";
import type { Point3 } from "./scene3d";

type Lookup = (name: string) => number | undefined;
type Pos = { lat: number; lon: number };

const G = 9.80665;
const D2R = Math.PI / 180;
/** Meters per degree of latitude. */
const M_DEG = 111_195;

const WAYPOINT = 16;
const LOITER_UNLIM = 17;
const LOITER_TURNS = 18;
const LOITER_TIME = 19;
const RTL = 20;
const LAND = 21;
const TAKEOFF = 22;
const CONTINUE_AND_CHANGE_ALT = 30;
const LOITER_TO_ALT = 31;
const VTOL_TAKEOFF = 84;
const VTOL_LAND = 85;
const DO_CHANGE_SPEED = 178;
/** Commands that fly somewhere; the rest (DO_…, delays) don't move the aircraft. */
const FLOWN = new Set([WAYPOINT, LOITER_UNLIM, LOITER_TURNS, LOITER_TIME, RTL, LAND, TAKEOFF, CONTINUE_AND_CHANGE_ALT, LOITER_TO_ALT, VTOL_TAKEOFF, VTOL_LAND]);

/** FLIGHT_OPTIONS bit 14: in AUTO, climb to the next waypoint's altitude immediately. */
const IMMEDIATE_CLIMB = 1 << 14;
/** A loiter's altitude counts as reached this close to it (m). */
const ALT_REACHED_M = 5;

/** Seconds per step; per step while flying straight with nothing changing. */
const DT = 0.1;
const DT_STEADY = 1;
/** Most steps worked out for a mission (then the line ends): they run on the UI thread, and the map
 *  draws what is left of them every frame. 100 minutes of turning, far more flown straight. */
const MAX_STEPS = 60_000;
/** A circle too tight to fly: the aircraft turns round and round beside its center, and the laps
 *  (counted round the center) never add up. After this many turns without a lap, it goes on. */
const LOST_TURNS = 5;
/** The line is thinned to within this of the points worked out (m). */
const THIN_M = 0.5;
/** Ground is looked up every so many meters along a leg that follows it. */
const GROUND_STEP_M = 30;

/** What the estimate takes from the parameters (SI, radians). */
export interface Aircraft {
  /** Indicated airspeeds, m/s. */
  cruise: number;
  minSpeed: number;
  maxSpeed: number;
  climb: number;
  sink: number;
  sinkMin: number;
  landSink: number;
  heightLag: number;
  pitchMax: number;
  pitchMin: number;
  bank: number;
  rollTime: number;
  /** rad/s; Infinity: no limit. */
  rollRate: number;
  l1Period: number;
  l1Damping: number;
  loiterBank: number;
  wpRadius: number;
  slopeMin: number;
  slopeMaxHeight: number;
  climbSlopeHeight: number;
  immediateClimb: boolean;
  terrain: boolean;
  rtlRadius: number;
}

const positive = (v: number | undefined): number | undefined => (v !== undefined && Number.isFinite(v) && v > 0 ? v : undefined);

/** The aircraft's numbers, or null when its parameters lack a cruise airspeed or TECS rates.
 *  Names before a rename are read too (4.6 and older); a missing one is its firmware default. */
export function aircraftOf(param: Lookup): Aircraft | null {
  const first = (...names: string[]) => names.map(param).find((v) => v !== undefined && Number.isFinite(v));
  const centi = (name: string) => {
    const v = param(name);
    return v === undefined ? undefined : v / 100;
  };
  const cruise = positive(param("AIRSPEED_CRUISE")) ?? positive(centi("TRIM_ARSPD_CM"));
  const climb = positive(param("TECS_CLMB_MAX"));
  const sink = positive(param("TECS_SINK_MAX"));
  if (!cruise || !climb || !sink) return null;
  const up = positive(param("PTCH_LIM_MAX_DEG") ?? centi("LIM_PITCH_MAX")) ?? 20;
  const down = positive(Math.abs(param("PTCH_LIM_MIN_DEG") ?? centi("LIM_PITCH_MIN") ?? 25)) ?? 25;
  const tecsUp = positive(param("TECS_PITCH_MAX")) ?? up;
  const tecsDown = positive(Math.abs(param("TECS_PITCH_MIN") ?? 0)) ?? down;
  const loiter = Math.abs(param("WP_LOITER_RAD") ?? 60);
  const signed = param("RTL_RADIUS") || param("WP_LOITER_RAD") || 60;
  const rtl = Math.abs(signed) > 1 ? Math.abs(signed) : loiter > 1 ? loiter : 60;
  const rate = param("RLL2SRV_RMAX") ?? 0;
  return {
    cruise,
    minSpeed: first("AIRSPEED_MIN", "ARSPD_FBW_MIN") ?? 0,
    maxSpeed: first("AIRSPEED_MAX", "ARSPD_FBW_MAX") ?? Infinity,
    climb,
    sink,
    sinkMin: positive(param("TECS_SINK_MIN")) ?? 2,
    landSink: positive(param("TECS_APPR_SMAX")) ?? sink,
    heightLag: positive(param("TECS_HDEM_TCONST")) ?? 3,
    pitchMax: Math.min(up, tecsUp) * D2R,
    pitchMin: Math.min(down, tecsDown) * D2R,
    bank: Math.min(80, positive(param("ROLL_LIMIT_DEG") ?? centi("LIM_ROLL_CD")) ?? 45) * D2R,
    rollTime: positive(param("RLL2SRV_TCONST")) ?? 0.5,
    rollRate: rate > 0 ? rate * D2R : Infinity,
    l1Period: positive(param("NAVL1_PERIOD")) ?? 17,
    l1Damping: positive(param("NAVL1_DAMPING")) ?? 0.75,
    loiterBank: Math.min(89, Math.max(0, param("NAVL1_LIM_BANK") ?? 0)) * D2R,
    wpRadius: positive(param("WP_RADIUS")) ?? 90,
    slopeMin: first("ALT_SLOPE_MIN", "GLIDE_SLOPE_MIN") ?? 15,
    slopeMaxHeight: first("ALT_SLOPE_MAXHGT", "GLIDE_SLOPE_THR") ?? 5,
    climbSlopeHeight: param("CLIMB_SLOPE_HGT") ?? 0, // not before 4.7
    immediateClimb: ((param("FLIGHT_OPTIONS") ?? 0) & IMMEDIATE_CLIMB) !== 0,
    terrain: param("TERRAIN_ENABLE") !== 0,
    rtlRadius: signed < 0 ? -rtl : rtl,
  };
}

export interface ExpectedPath {
  /** lon, lat, m AMSL; broken where the altitude isn't known (no ground under a Terrain leg). */
  lines: Point3[][];
  /** Where the ground matters (Terrain altitudes), on the lookup grid. */
  ground: Pos[];
  tight: TightLoiter[];
}

/** A loiter circle tighter than the aircraft turns at its bank limit: it may never get round it. */
export interface TightLoiter {
  /** The item's index. */
  index: number;
  /** The circle's center, at the loiter's altitude. */
  at: Point3;
  /** m, as the item (or the parameter it falls back to) has it. */
  radius: number;
  /** The least radius (m) it can fly: speed² / (g · tan(bank)), in still air. As the item would
   *  have it: at altitude the autopilot widens the circle as much as the turn widens. */
  least: number;
  /** The airspeed (m/s) and bank limit (degrees) that give it. */
  speed: number;
  bank: number;
}

export interface ExpectedPathInput {
  home: MissionItem | null;
  items: readonly MissionItem[];
  jumps: readonly JumpLine[];
  /** The loiter circles as drawn (missionRadii's, with the parameter fallback), by item. */
  loiters: ReadonlyMap<number, LoiterPath>;
  rally?: readonly MissionItem[];
  param: Lookup;
  /** m AMSL; null while not known. Asked on the lookup grid. */
  ground: (lat: number, lon: number) => number | null;
}

/** An altitude to fly at: m AMSL, or above the ground. */
interface Alt {
  z: number;
  terrain: boolean;
}
type Target = Pos & Alt;
type Circle = Pos & { radius: number; dir: 1 | -1 };

const wrapPi = (a: number) => a - 2 * Math.PI * Math.round(a / (2 * Math.PI));
const clamp = (v: number, lo: number, hi: number) => Math.min(hi, Math.max(lo, v));
const onGrid = (v: number) => Math.round(v * 1e4) / 1e4;

/** Meters north and east from `a` to `b` (flat, as good as the legs of a mission need). */
function ne(a: Pos, b: Pos): [number, number] {
  const dLon = b.lon - a.lon;
  return [(b.lat - a.lat) * M_DEG, (dLon - 360 * Math.round(dLon / 360)) * M_DEG * Math.cos(((a.lat + b.lat) / 2) * D2R)];
}
const dist = (a: Pos, b: Pos) => Math.hypot(...ne(a, b));
const courseTo = (a: Pos, b: Pos) => {
  const [n, e] = ne(a, b);
  return Math.atan2(e, n);
};
const moved = (p: Pos, n: number, e: number): Pos => ({ lat: p.lat + n / M_DEG, lon: p.lon + e / (M_DEG * Math.cos(p.lat * D2R)) });

/** True over indicated airspeed in the standard atmosphere (troposphere). */
const trueOverIndicated = (alt: number) => Math.max(0.3, 1 - 2.25577e-5 * alt) ** -2.12794;

/** The items as flown, each DO_JUMP taken once (as flownVisits), the mission ending at a
 *  RETURN_TO_LAUNCH or LAND. */
function sequence(items: readonly MissionItem[], jumps: readonly JumpLine[]): number[] {
  const out: number[] = [];
  const at = new Map(jumps.filter((j) => j.repeat !== 0).map((j) => [j.index, j.targetIndex]));
  for (let i = 0; i < items.length;) {
    const target = at.get(i);
    if (target !== undefined) {
      at.delete(i);
      i = target;
      continue;
    }
    out.push(i);
    if (items[i].command === RTL || items[i].command === LAND) break;
    i++;
  }
  return out;
}

class Flight {
  pos: Pos;
  alt: number;
  /** The altitude asked of the aircraft, after the climb and sink limits. */
  private demand: number;
  course: number;
  private roll = 0;
  private lastEta = 0;
  speed: number;
  wantedSpeed: number;
  /** Seconds flown. */
  time = 0;
  private steps = 0;
  /** The altitude can't be placed: no ground known under a Terrain target. */
  private lost = false;
  private line: Point3[] = [];
  readonly lines: Point3[][] = [];
  readonly looked: Pos[] = [];
  private lastLooked: Pos | null = null;

  constructor(
    private readonly a: Aircraft,
    private readonly groundAt: ExpectedPathInput["ground"],
    readonly home: Target,
    course: number,
  ) {
    this.pos = { lat: home.lat, lon: home.lon };
    this.alt = this.demand = home.z;
    this.course = course;
    this.speed = this.wantedSpeed = a.cruise;
    this.record();
  }

  get spent() {
    return this.steps >= MAX_STEPS;
  }
  get ratio() {
    return trueOverIndicated(this.alt);
  }
  /** m/s over the ground (still air). */
  get v() {
    return Math.max(1, this.speed * this.ratio);
  }
  get l1() {
    return (this.a.l1Damping * this.a.l1Period * this.v) / Math.PI;
  }

  ground(p: Pos): number | null {
    if (!this.lastLooked || dist(this.lastLooked, p) >= GROUND_STEP_M) {
      this.lastLooked = p;
      this.looked.push({ lat: onGrid(p.lat), lon: onGrid(p.lon) });
    }
    // Between lookups: the ground where it was last asked.
    return this.groundAt(onGrid(this.lastLooked.lat), onGrid(this.lastLooked.lon));
  }

  private record() {
    if (this.lost) return this.cut();
    this.line.push([this.pos.lon, this.pos.lat, this.alt]);
  }
  cut() {
    if (this.line.length > 1) this.lines.push(thin(this.line));
    this.line = [];
  }

  /** Straight up or down to `z` (a QuadPlane's takeoff and landing). */
  vertical(z: number) {
    this.alt = this.demand = z;
    this.lost = false;
    this.record();
  }

  /** One step with sideways acceleration `acc` (m/s², + right) toward `target` (m AMSL; null: not
   *  known). `landing`: the sink limit of an approach, the altitude followed without the lag. */
  step(acc: number, target: number | null, dt: number, landing = false, lag = true) {
    this.steps++;
    this.time += dt;
    const { a } = this;
    const v = this.v;
    // Speed: what TECS leaves for it, half the climb and most of the sink it can do.
    const dv = this.wantedSpeed - this.speed;
    this.speed += clamp(dv, (-0.9 * a.sinkMin * G * dt) / v, (0.5 * a.climb * G * dt) / v);
    // Height.
    const was = this.alt;
    this.lost = target === null;
    if (target !== null) {
      const up = Math.min(a.climb, v * Math.sin(a.pitchMax));
      const down = Math.min(landing ? a.landSink : a.sink, v * Math.sin(a.pitchMin));
      this.demand += clamp(target - this.demand, -down * dt, up * dt);
      this.alt = lag ? this.alt + (this.demand - this.alt) * (1 - Math.exp(-dt / a.heightLag)) : this.demand;
    }
    // Bank, then turn.
    const bank = clamp(Math.atan(acc / G), -a.bank, a.bank);
    const roll = (bank - this.roll) * (1 - Math.exp(-dt / a.rollTime));
    this.roll += clamp(roll, -a.rollRate * dt, a.rollRate * dt);
    const turn = (G * Math.tan(this.roll) * dt) / v;
    const across = Math.sqrt(Math.max(0, (v * dt) ** 2 - (this.alt - was) ** 2));
    const mid = this.course + turn / 2;
    this.pos = moved(this.pos, across * Math.cos(mid), across * Math.sin(mid));
    this.course = wrapPi(this.course + turn);
    this.record();
  }

  /** The L1 law's acceleration to turn onto `bearing`. Nearly opposite, it keeps turning the way
   *  it was. */
  private toward(bearing: number): number {
    let eta = wrapPi(bearing - this.course);
    if (Math.abs(eta) > 0.9 * Math.PI && Math.abs(this.lastEta) > 0.5 * Math.PI && eta * this.lastEta < 0) eta = this.lastEta;
    this.lastEta = eta;
    return ((4 * this.a.l1Damping ** 2 * this.v ** 2) / this.l1) * Math.sin(clamp(eta, -Math.PI / 2, Math.PI / 2));
  }

  /** Along the line from `from` to `to`: the acceleration, how far along it (0..1) and whether it
   *  is being flown steadily. */
  along(from: Pos, to: Pos): { acc: number; f: number; left: number; steady: boolean } {
    const [n, e] = ne(from, to);
    const len = Math.hypot(n, e);
    if (len < 0.1) return { acc: this.toward(courseTo(this.pos, to)), f: 1, left: 0, steady: false };
    const [pn, pe] = ne(from, this.pos);
    const along = (pn * n + pe * e) / len;
    const right = (pe * n - pn * e) / len;
    const behind = Math.hypot(pn, pe);
    const track = Math.atan2(e, n);
    // Well behind the start: to the start first. Else onto the line, at most 45° to it.
    const bearing =
      behind > this.l1 && along < -Math.SQRT1_2 * behind ? Math.atan2(-pe, -pn) : track - Math.asin(clamp(right / this.l1, -Math.SQRT1_2, Math.SQRT1_2));
    const acc = this.toward(bearing);
    const steady = Math.abs(right) < 0.5 && Math.abs(this.roll) < 0.004 && Math.abs(wrapPi(track - this.course)) < 0.004;
    return { acc, f: along / len, left: len - along, steady };
  }

  /** The circle's radius as flown at this altitude (the air is thinner: it grows). */
  radius(r: number): number {
    const k = this.ratio ** 2;
    const side = Math.tan(this.a.loiterBank) * G;
    if (side <= 0) return r * k;
    const least = this.wantedSpeed ** 2 / side;
    return least > r ? r * k : Math.max(least * k, r);
  }

  /** To and round a circle: the acceleration, and whether it is on it (`was`: it already was). */
  around(c: Circle, was: boolean): { acc: number; on: boolean } {
    const r = this.radius(c.radius);
    const [n, e] = ne(c, this.pos);
    const d = Math.max(0.1, Math.hypot(n, e));
    const { v } = this;
    const off = this.course - Math.atan2(e, n);
    const outward = v * Math.cos(off);
    const round = v * Math.sin(off) * c.dir;
    const w = (2 * Math.PI) / this.a.l1Period;
    let hold = (d - r) * w * w + outward * 2 * this.a.l1Damping * w;
    if (outward > 0 && round < 0) hold = Math.max(0, hold);
    const inward = hold + round ** 2 / Math.max(r / 2, d);
    const capture = this.toward(Math.atan2(-e, -n)) * c.dir;
    // Outside, straight at the center until the turn onto the circle asks for less.
    if (d > r && capture < inward) return { acc: capture * c.dir, on: was };
    return { acc: inward * c.dir, on: true };
  }
}

/** Fly the mission: its expected path, or null without home or the parameters it takes. */
export function expectedPath({ home, items, jumps, loiters, rally, param, ground }: ExpectedPathInput): ExpectedPath | null {
  const a = aircraftOf(param);
  if (!a || !home || (home.x === 0 && home.y === 0)) return null;
  const start: Target = { lat: home.x, lon: home.y, z: home.z, terrain: false };
  const order = sequence(items, jumps).filter((i) => {
    const c = items[i].command;
    return (
      c === DO_CHANGE_SPEED || (FLOWN.has(c) && (c === RTL || c === TAKEOFF || c === VTOL_TAKEOFF || c === CONTINUE_AND_CHANGE_ALT || isPositional(items[i])))
    );
  });
  const flown = order.filter((i) => items[i].command !== DO_CHANGE_SPEED);
  if (!flown.length) return null;
  /** The altitude of an item; a Terrain one is above home while the plane has no terrain data. */
  const altOf = (it: { z: number; frame: number }): Alt => {
    const follows = it.frame === FRAME_TERRAIN || it.frame === 11;
    if (follows && a.terrain) return { z: it.z, terrain: true };
    return { z: it.frame === FRAME_ABS || it.frame === 5 ? it.z : it.z + home.z, terrain: false };
  };
  const place = (it: MissionItem): Target => ({ lat: it.x, lon: it.y, ...altOf(it) });
  const located = (i: number | undefined): Target | null =>
    i !== undefined && isPositional(items[i]) && items[i].command !== TAKEOFF && items[i].command !== VTOL_TAKEOFF ? place(items[i]) : null;

  // Off home toward the first place flown to (a takeoff holds the runway's heading, not known).
  const firstPlace = flown.map(located).find((p) => p !== null && dist(start, p) > 1);
  const f = new Flight(a, ground, start, firstPlace ? courseTo(start, firstPlace) : 0);

  /** Where the leg starts, as the autopilot has it: the item before, not where the aircraft is;
   *  null: where the aircraft is (after a takeoff). */
  let prev: Target | null = start;

  const amsl = (t: Target): number | null => {
    if (!t.terrain) return t.z;
    const g = f.ground(t);
    return g === null ? null : g + t.z;
  };
  /** The altitude now for a fixed target: a Terrain one over the ground under the aircraft (`t` can
   *  be a whole Target, with a place of its own: a circle's center). */
  const fixed =
    ({ z, terrain }: Alt) =>
    () =>
      amsl({ ...f.pos, z, terrain });

  /** The altitude asked for along a leg, by how far along it is (0..1). */
  const slope = (from: Target, to: Target, mode: "auto" | "land" | "rtl"): ((along: number) => number | null) => {
    const z0 = amsl(from);
    if (to.terrain) {
      const g = f.ground(from);
      const agl = z0 === null || g === null ? null : z0 - g;
      return (along) => {
        const here = f.ground(f.pos);
        return agl === null || here === null ? null : here + agl + (to.z - agl) * clamp(along, 0, 1);
      };
    }
    if (z0 === null) return () => to.z;
    const gated = (d: number) => (mode !== "land" && (a.slopeMin <= 0 || Math.abs(d) < a.slopeMin) ? 0 : d);
    const climbing = f.alt <= to.z;
    let change = climbing && (mode === "rtl" || (mode === "auto" && a.immediateClimb)) ? 0 : gated(to.z - z0);
    const [lo, hi] = [Math.min(z0, to.z), Math.max(z0, to.z)];
    return (along) => {
      if (change === 0 || along >= 1) return to.z;
      if (change > 0 && f.alt - home.z < a.climbSlopeHeight) return to.z;
      const left = 1 - Math.max(0, along);
      if (change > 0 && a.slopeMaxHeight > 0 && f.alt > to.z - change * left + a.slopeMaxHeight) change = gated(to.z - f.alt) / left;
      return clamp(to.z - change * left, lo, hi);
    };
  };

  /** Along the line to a waypoint until it is within `accept` or its finish line is crossed. */
  const flyLine = (from: Pos, to: Pos, accept: () => number, alt: (along: number) => number | null, landing = false) => {
    while (!f.spent) {
      const l = f.along(from, to);
      if (l.f >= 1 || dist(f.pos, to) <= accept()) return;
      const steady = l.steady && l.left > accept() + 3 * f.v;
      f.step(l.acc, alt(l.f), steady ? DT_STEADY : DT, landing, !landing);
    }
  };

  /** To a circle and round it until `done` (laps flown, altitude reached); then, with a next
   *  waypoint, on until the heading points at it. `far`: along the line to it first. */
  const flyCircle = (
    c: Circle,
    from: Pos,
    far: boolean,
    goal: Alt,
    alt: (along: number) => number | null,
    next: Pos | null,
    done: (s: CircleState) => boolean,
  ) => {
    const final = fixed(goal);
    const s: CircleState = { laps: 0, reachedAlt: false, seconds: 0, stuck: false };
    let on = false;
    let far1 = far;
    let angle = 0;
    let lining: number | null = null; // the angle flown when it began to line up
    let was = 0;
    let since = 0;
    let [checkAt, checkAlt] = [3, 0];
    let [turned, lapsThen] = [0, 0]; // since the last lap gained
    while (!f.spent) {
      const line = f.along(from, c);
      far1 &&= dist(f.pos, c) > 3 * f.radius(c.radius);
      const heading = f.course;
      const nav = far1 ? { acc: line.acc, on: false } : f.around(c, on);
      const target = on ? final() : alt(line.f);
      f.step(nav.acc, target, far1 && line.steady && line.left > 4 * f.radius(c.radius) ? DT_STEADY : DT);
      const bearing = courseTo(c, f.pos);
      turned += Math.abs(wrapPi(f.course - heading)) / (2 * Math.PI);
      if (turned > LOST_TURNS) return;
      if (!on) {
        if (nav.on) {
          on = true;
          since = f.time;
          checkAlt = f.alt;
        }
        was = bearing;
        continue;
      }
      angle += wrapPi(bearing - was) * c.dir;
      was = bearing;
      s.laps = angle / (2 * Math.PI);
      if (s.laps >= lapsThen + 1) [turned, lapsThen] = [0, s.laps];
      s.seconds = f.time - since;
      const z = final();
      if (z !== null && Math.abs(f.alt - z) < ALT_REACHED_M) s.reachedAlt = true;
      // It gives up on an altitude it gets no nearer to in three laps.
      if (s.laps >= checkAt) {
        s.stuck = Math.abs(f.alt - checkAlt) < ALT_REACHED_M;
        [checkAt, checkAlt] = [checkAt + 3, f.alt];
      }
      if (lining === null) {
        if (!done(s)) continue;
        if (!next) return;
        lining = angle;
      }
      if (linedUp(c, f.radius(c.radius), bearing, next!, (angle - lining) / (2 * Math.PI))) return;
    }
  };

  const tight = new Map<number, TightLoiter>(); // by item: a jump may fly one again
  const checkCircle = (index: number, c: Circle, goal: Target) => {
    const least = f.wantedSpeed ** 2 / (G * Math.tan(a.bank));
    if (c.radius >= least) return;
    tight.set(index, { index, at: [c.lon, c.lat, amsl(goal) ?? f.alt], radius: c.radius, least, speed: f.wantedSpeed, bank: a.bank / D2R });
  };

  let n = 0; // into flown
  for (const i of order) {
    if (f.spent) break;
    const it = items[i];
    if (it.command === DO_CHANGE_SPEED) {
      const speed = getField(it, "speed", PLANE) ?? 0;
      if ((getField(it, "speedType", PLANE) ?? 0) !== 0) continue; // ground speed: a least one, met in still air
      if (speed === -2) f.wantedSpeed = a.cruise;
      else if (speed > 0 && speed >= a.minSpeed && speed <= a.maxSpeed) f.wantedSpeed = speed;
      continue;
    }
    const next = located(flown[n + 1]);
    n++;
    const from: Target = prev ?? { ...f.pos, z: f.alt, terrain: false };

    if (it.command === TAKEOFF) {
      const up = fixed(altOf(it));
      const heading = f.course;
      const ahead = moved(f.pos, 1e5 * Math.cos(heading), 1e5 * Math.sin(heading));
      const begin = f.pos;
      while (!f.spent) {
        const z = up();
        if (z === null || f.alt >= z - 0.01) break;
        f.step(f.along(begin, ahead).acc, z, DT, false, false);
      }
      prev = null;
      continue;
    }
    if (it.command === VTOL_TAKEOFF) {
      const z = fixed(altOf(it))();
      if (z !== null) f.vertical(z);
      prev = null;
      continue;
    }
    if (it.command === CONTINUE_AND_CHANGE_ALT) {
      const z = fixed(altOf(it));
      const ahead = moved(f.pos, 1e5 * Math.cos(f.course), 1e5 * Math.sin(f.course));
      const begin = f.pos;
      while (!f.spent) {
        const want = z();
        if (want === null || Math.abs(f.alt - want) <= ALT_REACHED_M) break;
        f.step(f.along(begin, ahead).acc, want, DT);
      }
      prev = null;
      continue;
    }
    if (it.command === RTL) {
      const back = rtlLeg(
        { ...f.pos, alt: f.alt, frame: FRAME_ABS },
        { ...start, alt: home.z, frame: FRAME_ABS },
        // 4.6 renamed ALT_HOLD_RTL (cm) to RTL_ALTITUDE (m).
        {
          family: PLANE,
          param: (name) => (name === "ALT_HOLD_RTL" && param("RTL_ALTITUDE") !== undefined ? param("RTL_ALTITUDE")! * 100 : param(name)),
          rally,
        },
      );
      if (!back) break;
      const to: Target = {
        lat: back.b.lat,
        lon: back.b.lon,
        ...(back.b.hold ? { z: f.alt, terrain: false } : altOf({ z: back.b.alt, frame: back.b.frame ?? FRAME_REL })),
      };
      const here: Target = { ...f.pos, z: f.alt, terrain: false };
      const c: Circle = { lat: to.lat, lon: to.lon, radius: Math.abs(a.rtlRadius), dir: a.rtlRadius < 0 ? -1 : 1 };
      checkCircle(i, c, to);
      flyCircle(c, here, false, to, slope(here, to, "rtl"), null, (s) => s.laps >= 1 && (s.reachedAlt || s.stuck));
      break;
    }

    const to = place(it);
    // Already past it (a jump): the leg starts where the aircraft is.
    const leg = f.along(from, to).f >= 1 ? { ...f.pos, z: f.alt, terrain: false } : from;
    if (it.command === VTOL_LAND) {
      const hold = f.alt;
      flyLine(
        leg,
        to,
        () => 0,
        () => hold,
      );
      const z = fixed(to)();
      if (z !== null) f.vertical(z);
      if (items[flown[n]]?.command !== VTOL_TAKEOFF) break;
      prev = null;
      continue;
    }
    if (it.command === LAND) {
      const down = slope(leg, to, "land");
      flyLine(leg, to, () => 0, down, true);
      // Too steep for it: it flies on until it is down.
      const ahead = moved(f.pos, 1e5 * Math.cos(f.course), 1e5 * Math.sin(f.course));
      const begin = f.pos;
      for (let z = fixed(to)(); z !== null && f.alt > z + 0.01 && !f.spent; z = fixed(to)()) f.step(f.along(begin, ahead).acc, z, DT, true, false);
      break;
    }
    const circle = loiters.get(i)?.circle;
    if (circle) {
      const c: Circle = { lat: to.lat, lon: to.lon, radius: circle.radius, dir: circle.direction === "ccw" ? -1 : 1 };
      checkCircle(i, c, to);
      const turns = it.command === LOITER_TURNS ? (getField(it, "turns", PLANE) ?? 0) : 0;
      const seconds = it.command === LOITER_TIME ? (getField(it, "hold", PLANE) ?? 0) : 0;
      // Whole laps over the same circle add nothing to the line.
      const same = (s: CircleState) => s.laps >= 1 && (s.reachedAlt || s.stuck);
      flyCircle(c, leg, prev !== null, to, slope(leg, to, "auto"), next, (s) => {
        if (it.command === LOITER_TO_ALT) return s.reachedAlt || s.stuck;
        // Left early only where it would be at the end: a whole number of laps before it.
        if (it.command === LOITER_TURNS) return s.laps >= turns || (same(s) && (turns - s.laps) % 1 < 0.02);
        if (it.command === LOITER_TIME) return s.seconds >= seconds || same(s);
        return same(s);
      });
      // "Exit tangent": the next leg is tracked from where the circle is left, not its center.
      prev = getField(it, "exitTangent", PLANE) ? { ...f.pos, z: f.alt, terrain: false } : to;
      continue;
    }
    const own = getField(it, "acceptRadius", PLANE) ?? 0;
    const past = getField(it, "passRadius", PLANE) ?? 0;
    const track = courseTo(leg, to);
    const turn = next ? Math.abs(wrapPi(courseTo(to, next) - track)) : Math.PI / 2;
    const accept = () => (own > 0 ? own : past > 0 ? 0 : Math.min(a.wpRadius * f.ratio ** 2, f.l1) * Math.min(1, turn / (Math.PI / 2)));
    const goal = past > 0 ? moved(to, past * Math.cos(track), past * Math.sin(track)) : to;
    const stretch = past > 0 ? 1 + past / Math.max(1, dist(leg, to)) : 1;
    const along = slope(leg, to, "auto");
    flyLine(leg, goal, accept, (x) => along(x * stretch));
    prev = to;
  }
  f.cut();
  return { lines: f.lines, ground: f.looked, tight: [...tight.values()] };
}

interface CircleState {
  laps: number;
  reachedAlt: boolean;
  seconds: number;
  /** It gets no nearer to its altitude. */
  stuck: boolean;
}

/** The heading round the circle at `bearing` (from its center) points at `next`, within 10° and 10°
 *  more for each lap spent waiting. A `next` inside the circle never lines up: the tangent nearest
 *  to passing it counts, the earlier the nearer it is to the center. */
function linedUp(c: Circle, r: number, bearing: number, next: Pos, laps: number): boolean {
  const [n, e] = ne(c, next);
  const d = Math.hypot(n, e);
  if (d < 0.1) return true;
  const heading = bearing + (c.dir * Math.PI) / 2;
  const want =
    d >= r ? Math.atan2(e - r * Math.sin(bearing), n - r * Math.cos(bearing)) : Math.atan2(e, n) + c.dir * (Math.PI / 2 - 2 * Math.asin((r - d) / (2 * r)));
  return Math.abs(wrapPi(want - heading)) <= 10 * D2R * (1 + Math.floor(laps));
}

/** Points thinned at a time: on a line that keeps circling, the work grows with its square. */
const THIN_RUN = 500;

/** The line with the points within THIN_M of it left out (Douglas-Peucker): the 3D map draws every
 *  point every frame. */
function thin(line: Point3[]): Point3[] {
  const o = { lat: line[0][1], lon: line[0][0] };
  const p = line.map(([lon, lat, alt]) => [...ne(o, { lat, lon }), alt]);
  const keep = new Uint8Array(line.length);
  const todo: [number, number][] = [];
  for (let i = 0; i < line.length - 1; i += THIN_RUN) {
    const j = Math.min(i + THIN_RUN, line.length - 1);
    keep[i] = keep[j] = 1;
    todo.push([i, j]);
  }
  while (todo.length) {
    const [i, j] = todo.pop()!;
    const [a, b] = [p[i], p[j]];
    const [dx, dy, dz] = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    const len2 = dx * dx + dy * dy + dz * dz;
    let worst = THIN_M;
    let at = -1;
    for (let k = i + 1; k < j; k++) {
      const [x, y, z] = [p[k][0] - a[0], p[k][1] - a[1], p[k][2] - a[2]];
      const t = len2 > 0 ? clamp((x * dx + y * dy + z * dz) / len2, 0, 1) : 0;
      const off = Math.hypot(x - t * dx, y - t * dy, z - t * dz);
      if (off > worst) [worst, at] = [off, k];
    }
    if (at < 0) continue;
    keep[at] = 1;
    todo.push([i, at], [at, j]);
  }
  return line.filter((_, k) => keep[k]);
}

// ---------------------------------------------------------------- on the map

/** Why there is no expected path (the checkbox is greyed out), or null when there can be one. */
export function expectedPathOff(family: Family, loaded: boolean, aircraft: Aircraft | null): string | null {
  if (family !== PLANE) return t`Only for ArduPlane aircraft.`;
  if (!loaded) return t`No parameters loaded: read them first (VEHICLE > Refresh Params).`;
  if (!aircraft) return t`This vehicle's parameters have no cruise airspeed or TECS climb and sink rates.`;
  return null;
}

/** The list loaded is the autopilot's of vehicle `sysid`, read on this link. */
export const paramsLoaded = (s: ParamState, sysid: number | null): boolean =>
  sysid !== null && s.sysid === sysid && s.component === null && s.byName.size > 0 && onThisLink(s);

const NO_LINES: Point3[][] = [];
const NO_POINTS: Pos[] = [];
const NONE_TIGHT: TightLoiter[] = [];

/** The vehicle's parameters, and why they give no expected path (null: they do). */
function useAircraftParams(family: Family, sysid: number | null): { param: Lookup; off: string | null } {
  const params = useStore(paramStore);
  useStore(linkStore); // onThisLink
  const loaded = paramsLoaded(params, sysid);
  // The list's own map: a new one only when a value changed or it was read again.
  const { byName } = params;
  const param = useMemo<Lookup>(() => (n) => byName.get(n)?.value, [byName]);
  const aircraft = useMemo(() => (loaded ? aircraftOf(param) : null), [loaded, param]);
  return { param, off: expectedPathOff(family, loaded, aircraft) };
}

/** Why there can't be an expected path for vehicle `sysid` now, or null (its switch). */
export const useExpectedPathOff = (family: Family, sysid: number | null): string | null => useAircraftParams(family, sysid).off;

/** The expected path of the mission shown (none while `on` is false), worked out again when the
 *  mission, a parameter or the ground under a Terrain leg changes; `off`: why there can't be one.
 *  Only the full list counts as loaded: MCS never reads it on its own. */
export function useExpectedPath(
  on: boolean,
  family: Family,
  sysid: number | null,
  route: Omit<ExpectedPathInput, "param" | "ground"> | null,
): { lines: Point3[][]; tight: TightLoiter[]; off: string | null } {
  const { param, off } = useAircraftParams(family, sysid);
  const [points, setPoints] = useState<Pos[]>(NO_POINTS);
  const version = useGroundLookup(points);
  const path = useMemo(
    () => {
      if (!on || off !== null || !route) return null;
      return expectedPath({
        ...route,
        param,
        ground: (lat, lon) => {
          const g = groundAt(lat, lon);
          return typeof g === "number" ? g : null;
        },
      });
    },
    // `version`: more ground is known (it matters only where a leg follows it).
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [on, off, route, param, points.length ? version : 0],
  );
  useEffect(() => setPoints(path?.ground.length ? path.ground : NO_POINTS), [path]);
  return { lines: path?.lines ?? NO_LINES, tight: path?.tight ?? NONE_TIGHT, off };
}
