// VEHICLE > Failsafes, the logic: which failsafe parameters this vehicle has (Copter, Plane, Rover
// and Sub name them differently, so the page is built from the parameters present, not the
// vehicle type), the "failsafe flow" each one sets up (what triggers it, then which action after
// how long), and how close the vehicle is to tripping each one now.
import type { ParamMeta, VehicleState } from "../core/types";
import { monitors, reading, toMah } from "./battery";
import { rcMap } from "./radioCal";

export type Get = (name: string) => number | undefined;
export type GroupId = "radio" | "gcs" | "ekf" | "battery" | "fence" | "other";

export interface Field {
  name: string;
  label: string;
  /** A bitmask: shown as check boxes. */
  bits?: boolean;
}

export interface Group {
  id: GroupId;
  title: string;
  blurb: string;
  fields: Field[];
}

/** Every failsafe parameter MCS knows, per group; a vehicle has only some (each firmware its own). */
const CANDIDATES: { id: Exclude<GroupId, "battery">; title: string; blurb: string; fields: Field[] }[] = [
  {
    id: "radio",
    title: "Radio (RC)",
    blurb: "The receiver loses the transmitter, or the throttle channel drops below the failsafe value the receiver is set to send.",
    fields: [
      { name: "THR_FAILSAFE", label: "Throttle failsafe" },
      { name: "FS_THR_ENABLE", label: "Throttle failsafe" },
      { name: "THR_FS_VALUE", label: "Throttle below" },
      { name: "FS_THR_VALUE", label: "Throttle below" },
      { name: "RC_FS_TIMEOUT", label: "No RC for" },
      { name: "FS_SHORT_ACTN", label: "Short action" },
      { name: "FS_SHORT_TIMEOUT", label: "Short after" },
      { name: "FS_LONG_ACTN", label: "Long action" },
      { name: "FS_LONG_TIMEOUT", label: "Long after" },
      { name: "FS_ACTION", label: "Action" },
      { name: "FS_TIMEOUT", label: "After" },
      { name: "FS_PILOT_INPUT", label: "Pilot input lost" },
      { name: "FS_PILOT_TIMEOUT", label: "After" },
    ],
  },
  {
    id: "gcs",
    title: "Ground station (GCS)",
    blurb: "The autopilot stops hearing a ground station's heartbeat (only once it has heard one).",
    fields: [
      { name: "FS_GCS_ENABLE", label: "GCS failsafe" },
      { name: "FS_GCS_ENABL", label: "GCS failsafe" },
      { name: "FS_GCS_TIMEOUT", label: "No GCS for" },
      // Which GCS the vehicle counts (MCS's own id is the shared editor below these): with a
      // different id, or enforcement on, the GCS failsafe can be tested on the bench.
      { name: "MAV_GCS_SYSID", label: "Vehicle's GCS id" },
      { name: "SYSID_MYGCS", label: "Vehicle's GCS id" },
      { name: "SYSID_ENFORCE", label: "Only this GCS" },
      { name: "MAV_OPTIONS", label: "MAVLink options", bits: true },
    ],
  },
  {
    id: "ekf",
    title: "EKF (position estimate)",
    blurb: "The position estimate becomes untrustworthy: its variances stay above the threshold.",
    fields: [
      { name: "FS_EKF_ACTION", label: "Action" },
      { name: "FS_EKF_THRESH", label: "Variance above" },
      { name: "FS_DR_ENABLE", label: "Dead reckoning action" },
      { name: "FS_DR_TIMEOUT", label: "Dead reckon for" },
    ],
  },
  {
    id: "fence",
    title: "Geofence",
    blurb: "The vehicle crosses the fence: altitude, circle around home, or the polygons uploaded on PLAN › Fence.",
    fields: [
      { name: "FENCE_ENABLE", label: "Fence" },
      { name: "FENCE_AUTOENABLE", label: "Auto enable" },
      { name: "FENCE_TYPE", label: "Fences", bits: true },
      { name: "FENCE_ACTION", label: "Action on breach" },
      { name: "FENCE_ALT_MAX", label: "Max altitude" },
      { name: "FENCE_MAXALT", label: "Max altitude" },
      { name: "FENCE_ALT_MIN", label: "Min altitude" },
      { name: "FENCE_MINALT", label: "Min altitude" },
      { name: "FENCE_RADIUS", label: "Circle radius" },
      { name: "FENCE_MARGIN", label: "Margin" },
      { name: "FENCE_RET_ALT", label: "Return altitude" },
      { name: "FENCE_RETALT", label: "Return altitude" },
      { name: "FENCE_RET_RALLY", label: "Return to" },
      { name: "FENCE_OPTIONS", label: "Options", bits: true },
    ],
  },
  {
    id: "other",
    title: "Other failsafes",
    blurb: "Crash and vibration checks, failsafe options, and (Sub) leaks, pressure and temperature.",
    fields: [
      { name: "FS_OPTIONS", label: "Options", bits: true },
      { name: "FS_CRASH_CHECK", label: "Crash check" },
      { name: "FS_VIBE_ENABLE", label: "Vibration failsafe" },
      { name: "FS_LEAK_ENABLE", label: "Leak" },
      { name: "FS_PRESS_ENABLE", label: "Internal pressure" },
      { name: "FS_PRESS_MAX", label: "Pressure above" },
      { name: "FS_TEMP_ENABLE", label: "Internal temperature" },
      { name: "FS_TEMP_MAX", label: "Temperature above" },
      { name: "FS_TERRAIN_ENAB", label: "Terrain data lost" },
    ],
  },
];

/** The groups this vehicle has parameters for (battery excluded: it is per monitor). */
export function groups(has: (name: string) => boolean): Group[] {
  return CANDIDATES.map((g) => ({ ...g, fields: g.fields.filter((f) => has(f.name)) })).filter((g) => g.fields.length > 0);
}

export interface Stage {
  /** What starts this stage: "after 1.5 s", "below 14.0 V". */
  when: string;
  /** What the vehicle does (the documented label of the action parameter's value). */
  action: string;
  /** Seconds since the link was lost (timed lanes only). */
  at?: number;
}

export interface Lane {
  id: GroupId;
  /** Battery lanes: the monitor's prefix (BATT, BATT2…). */
  key: string;
  title: string;
  /** What trips it. */
  trigger: string;
  on: boolean;
  /** On: the stages in order. Off: empty. */
  stages: Stage[];
  /** The stages count seconds since a link was lost (rehearsable on the time line). */
  timed: boolean;
  /** Extra word on how it behaves (e.g. Plane's short / long shared by RC and GCS). */
  note?: string;
}

/** The documented label of a parameter's value, else "NAME = value". */
export type Label = (name: string, value: number) => string;

export const labelFrom =
  (meta: Record<string, ParamMeta> | undefined): Label =>
  (name, value) =>
    meta?.[name]?.values.find(([v]) => Math.abs(v - value) <= 1e-6 * Math.max(1, Math.abs(v)))?.[1] ?? `${name} = ${num(value)}`;

/** A parameter value as typed (float32 values read back as 0.800000011920929). */
const num = (v: number) => Number(v.toPrecision(6));
const secs = (s: number) => `${num(Number(s.toFixed(1)))} s`;

// What each firmware does, from ArduPilot's failsafe docs (checked 2026-12):
// - Copter: radio failsafe after RC_FS_TIMEOUT (default 1 s) → FS_THR_ENABLE's action; GCS after
//   FS_GCS_TIMEOUT (default 5 s) → FS_GCS_ENABLE's action (copter/docs/radio-failsafe,
//   gcs-failsafe).
// - Plane: RC failsafe detected after RC_FS_TIMEOUT (default 1 s), short (FS_SHORT_ACTN) "when it
//   detects RC Failsafe for more than 0.5 seconds" (FS_SHORT_TIMEOUT where the firmware has it),
//   then long (FS_LONG_ACTN after FS_LONG_TIMEOUT, drawn from the loss); the GCS
//   failsafe has only the long stage: "FS_LONG_ACTN applies just as in the case of a long
//   Throttle Failsafe", after FS_LONG_TIMEOUT (plane/docs/apms-failsafe-function).
// - Rover: one action, FS_ACTION, for both (rover/docs/rover-failsafes). From Rover-4.6.3's
//   source: failsafe_trigger acts once a failsafe has lasted FS_TIMEOUT, so RC loss (no valid
//   frame for 0.5 s, radio.cpp; throttle below FS_THR_VALUE at once) acts at 0.5 s + FS_TIMEOUT,
//   and GCS loss (flagged after FS_GCS_TIMEOUT, Rover.cpp) at FS_GCS_TIMEOUT + FS_TIMEOUT.
// - Plane reverses the throttle test when the throttle channel is reversed (rc_throttle_value_ok,
//   Plane-4.6.3 radio.cpp); Copter and Rover don't.
// - EKF (Copter-4.6.3 ekf_check.cpp, ekf_over_threshold): compass and velocity each vote when at
//   or above FS_EKF_THRESH; velocity at 2× the threshold counts twice unless optical flow is
//   healthy; position alone doesn't vote but trips with one vote. 2 votes, for 1 s (10 checks at
//   10 Hz). Height variance doesn't count (common-ekf-inav-failsafe says "any two").

/** Plane's long stage (the RC failsafe's second stage, the GCS failsafe's only one). */
function planeLong(get: Get, label: Label): Stage[] {
  const long = get("FS_LONG_TIMEOUT") ?? 5;
  const la = get("FS_LONG_ACTN");
  return la === undefined ? [] : [{ when: `after ${secs(long)}`, action: label("FS_LONG_ACTN", la), at: long }];
}

/** Plane's RC failsafe: short, then long. */
function planeStages(get: Get, label: Label): Stage[] {
  const short = get("FS_SHORT_TIMEOUT") ?? (get("RC_FS_TIMEOUT") ?? 1) + 0.5;
  const sa = get("FS_SHORT_ACTN");
  const first: Stage[] = sa === undefined ? [] : [{ when: `after ${secs(short)}`, action: label("FS_SHORT_ACTN", sa), at: short }];
  return [...first, ...planeLong(get, label)];
}

/** Rover flags RC loss after this long with no valid frame (a constant in its radio.cpp). */
const RC_LOST_S = { rover: 0.5 };

/** The throttle failsafe value, and whether it trips above it (Plane, throttle channel reversed). */
function throttleTest(get: Get): { value: number; above: boolean } | null {
  const value = get("THR_FS_VALUE") ?? get("FS_THR_VALUE");
  if (!value) return null;
  const plane = get("THR_FS_VALUE") !== undefined;
  return { value, above: plane && get(`RC${rcMap(get).throttle}_REVERSED`) === 1 };
}

function radioLane(get: Get, label: Label): Lane | null {
  const plane = get("FS_SHORT_ACTN") !== undefined;
  const enable = plane ? "THR_FAILSAFE" : "FS_THR_ENABLE";
  const en = get(enable);
  const thr = throttleTest(get);
  const trigger = `No RC${thr ? `, or throttle ${thr.above ? "above" : "below"} ${num(thr.value)} µs${thr.above ? " (reversed)" : ""}` : ""}`;
  const base = { id: "radio" as const, key: "radio", title: "Radio lost", timed: true };
  if (en !== undefined) {
    const on = en !== 0;
    if (!on) return { ...base, trigger, on, stages: [] };
    if (plane) {
      if (en === 2) return { ...base, trigger, on, stages: [{ when: "at once", action: label(enable, en), at: 0 }], note: "Detected and reported only: no failsafe action." };
      return { ...base, trigger, on, stages: planeStages(get, label), note: "Plane: short, then long (the GCS failsafe uses only the long stage)." };
    }
    const rover = get("FS_ACTION");
    if (rover !== undefined) {
      const t = RC_LOST_S.rover + (get("FS_TIMEOUT") ?? 1);
      return { ...base, trigger, on, stages: [{ when: `after ${secs(t)}`, action: label("FS_ACTION", rover), at: t }] };
    }
    const t = get("RC_FS_TIMEOUT") ?? 1;
    return { ...base, trigger, on, stages: [{ when: `after ${secs(t)}`, action: label(enable, en), at: t }] };
  }
  const pilot = get("FS_PILOT_INPUT"); // Sub: no RC receiver, a joystick over MAVLink
  if (pilot !== undefined) {
    const t = get("FS_PILOT_TIMEOUT") ?? 3;
    return { ...base, title: "Pilot input lost", trigger: "No joystick input from the GCS", on: pilot !== 0, stages: pilot ? [{ when: `after ${secs(t)}`, action: label("FS_PILOT_INPUT", pilot), at: t }] : [] };
  }
  return null;
}

function gcsLane(get: Get, label: Label): Lane | null {
  const name = get("FS_GCS_ENABLE") !== undefined ? "FS_GCS_ENABLE" : "FS_GCS_ENABL";
  const en = get(name);
  if (en === undefined) return null;
  const base = { id: "gcs" as const, key: "gcs", title: "GCS lost", trigger: "No GCS heartbeat", on: en !== 0, timed: true };
  if (!en) return { ...base, stages: [] };
  if (get("FS_LONG_ACTN") !== undefined) return { ...base, stages: planeLong(get, label), note: `Plane: the long stage only (${label(name, en)}).` };
  const t = get("FS_GCS_TIMEOUT") ?? 5;
  const rover = get("FS_ACTION");
  if (rover !== undefined) {
    const at = t + (get("FS_TIMEOUT") ?? 1); // flagged after FS_GCS_TIMEOUT, acted on FS_TIMEOUT later
    return { ...base, stages: [{ when: `after ${secs(at)}`, action: label("FS_ACTION", rover), at }], note: en === 2 ? label(name, en) : undefined };
  }
  return { ...base, stages: [{ when: `after ${secs(t)}`, action: label(name, en), at: t }] };
}

function ekfLane(get: Get, label: Label): Lane | null {
  const act = get("FS_EKF_ACTION");
  if (act === undefined) return null;
  const thresh = get("FS_EKF_THRESH") ?? 0.8;
  const on = thresh > 0; // FS_EKF_THRESH 0 turns it off; FS_EKF_ACTION 0 still reports
  return { id: "ekf", key: "ekf", title: "EKF bad", trigger: `Compass and velocity variances, or position and one of them, at ${num(thresh)} or more (velocity alone at ${num(2 * thresh)} without optical flow)`, on, timed: false, stages: on ? [{ when: "for 1 s", action: label("FS_EKF_ACTION", act) }] : [] };
}

function batteryLanes(get: Get, label: Label): Lane[] {
  return monitors(get)
    .filter((m) => m.type !== 0)
    .map((m) => {
      const p = m.prefix;
      const stage = (level: "LOW" | "CRT", word: string): Stage | null => {
        const v = get(`${p}_${level}_VOLT`) ?? 0;
        const mah = get(`${p}_${level}_MAH`) ?? 0;
        if (!(v > 0) && !(mah > 0)) return null;
        const act = get(`${p}_FS_${level === "LOW" ? "LOW" : "CRT"}_ACT`) ?? 0;
        const when = [v > 0 ? `below ${num(v)} V` : "", mah > 0 ? `${num(mah)} mAh left` : ""].filter(Boolean).join(" or ");
        return { when: `${word}: ${when}`, action: act ? label(`${p}_FS_${level === "LOW" ? "LOW" : "CRT"}_ACT`, act) : "Warn only" };
      };
      const stages = [stage("LOW", "Low"), stage("CRT", "Critical")].filter((s): s is Stage => !!s);
      return { id: "battery" as const, key: p, title: `Battery ${m.index + 1}`, trigger: "Pack voltage or capacity runs low", on: stages.length > 0, timed: false, stages };
    });
}

function fenceLane(get: Get, label: Label): Lane | null {
  const en = get("FENCE_ENABLE");
  const auto = get("FENCE_AUTOENABLE") ?? 0;
  const act = get("FENCE_ACTION");
  if (en === undefined && act === undefined) return null;
  const on = !!en || auto > 0;
  const type = get("FENCE_TYPE");
  const base = { id: "fence" as const, key: "fence", title: "Fence breach", trigger: "Outside the fence", on, timed: false };
  if (!on) return { ...base, stages: [] };
  if (type === 0) return { ...base, on: false, stages: [], note: "Enabled, but no fence type is ticked." };
  return { ...base, stages: [{ when: "on breach", action: act !== undefined ? label("FENCE_ACTION", act) : "?" }], note: !en && auto > 0 ? `Turns on by itself (${label("FENCE_AUTOENABLE", auto)}).` : undefined };
}

/** Every failsafe this vehicle has, as trigger → stages. */
export function lanes(get: Get, label: Label): Lane[] {
  return [radioLane(get, label), gcsLane(get, label), ekfLane(get, label), ...batteryLanes(get, label), fenceLane(get, label)].filter((l): l is Lane => !!l);
}

/** The stage a timed lane is in `t` seconds after the link was lost (-1: none yet). */
export function stageAt(lane: Lane, t: number): number {
  let at = -1;
  lane.stages.forEach((s, i) => {
    if (s.at !== undefined && t >= s.at) at = i;
  });
  return at;
}

/** The longest timeout among the timed lanes: how far the rehearsal time line goes. */
export const rehearsalSpan = (ls: Lane[]) => Math.max(10, ...ls.filter((l) => l.timed).flatMap((l) => l.stages.map((s) => (s.at ?? 0) * 1.25 + 2)));

export interface Live {
  text: string;
  /** Tripped now; null when the vehicle doesn't report what it would take. */
  tripped: boolean | null;
}

/** How the vehicle stands against a lane's trigger now. */
export function liveCheck(lane: Lane, get: Get, v: VehicleState | null, gcs?: GcsContext): Live {
  if (!v?.connected) return { text: "Not connected", tripped: null };
  switch (lane.id) {
    case "radio": {
      if (lane.title === "Pilot input lost") return { text: "Joystick input is sent by the GCS", tripped: null };
      const ch = rcMap(get).throttle;
      const pwm = v.rcChannels[ch - 1];
      const thr = throttleTest(get);
      if (!pwm) return { text: "No RC channels reported", tripped: null };
      return { text: `Throttle (ch ${ch}) ${pwm} µs`, tripped: !!thr && (thr.above ? pwm > thr.value : pwm < thr.value) };
    }
    case "gcs":
      return gcsCheck(get, v, gcs);
    case "ekf": {
      if (!v.ekf) return { text: "No EKF status reported", tripped: null };
      const e = v.ekf;
      const worst = `Compass ${e.compass.toFixed(2)}, velocity ${e.velocity.toFixed(2)}, position ${e.posHoriz.toFixed(2)}`;
      return { text: worst, tripped: ekfOver(e.compass, e.velocity, e.posHoriz, get("FS_EKF_THRESH") ?? 0.8, get("FLOW_TYPE")) };
    }
    case "battery": {
      const m = monitors(get).find((x) => x.prefix === lane.key);
      const b = m ? reading(v, m.index) : null;
      if (!b) return { text: "No reading", tripped: null };
      return { text: `${b.voltage.toFixed(2)} V now`, tripped: batteryTripped(lane.key, get, b) };
    }
    case "fence":
      if (v.fenceBreached === null) return { text: "No fence status reported", tripped: null };
      return { text: v.fenceBreached ? "Outside the fence" : "Inside the fence", tripped: v.fenceBreached };
    default:
      return { text: "", tripped: null };
  }
}

/** What the GCS lane's live check needs beyond the vehicle state. */
export interface GcsContext {
  /** The MAVLink system id MCS sends with (SYSTEM > Settings > This GCS ID). */
  gcsId: number;
  /** The message log, newest first (core/telemetry messagesStore). */
  messages: readonly { sysid: number; text: string; source: string }[];
}

// The vehicle's own word on its GCS failsafe, from ArduPilot's source (master, checked 2026-12):
// Copter announce_failsafe "GCS Failsafe" / "GCS Failsafe - <action>" / "GCS + Battery Failsafe -
// …"; Plane "GCS Failsafe On: <mode>" (older) / "GCS Failsafe On: switched to <mode>"; Rover
// "GCS Failsafe"; Sub "MYGCS: heartbeat lost". All four clear with "GCS Failsafe Cleared"; Plane
// 4.5 clears with "GCS Failsafe Off" (seen from a Cube Orange on ArduPlane 4.5.7).
const GCS_FS_ON = /^(GCS( \+ Battery)? Failsafe(?! (Cleared|Off))|MYGCS: heartbeat lost)/;
const GCS_FS_OFF = /^GCS Failsafe (Cleared|Off)/;

/**
 * The GCS lane: MCS hearing the vehicle says nothing about the vehicle hearing MCS. ArduPilot
 * counts only heartbeats from its SYSID_MYGCS (MAV_GCS_SYSID) for the GCS failsafe
 * (GCS_MAVLINK::handle_heartbeat, sysid_is_gcs), so a different id here is a GCS link lost to the
 * vehicle; and the vehicle's latest GCS failsafe message says whether it has tripped.
 */
export function gcsCheck(get: Get, v: VehicleState, ctx?: GcsContext): Live {
  const heard = `MCS heard the vehicle ${(v.msSinceHeartbeat / 1000).toFixed(1)} s ago`;
  const last = ctx?.messages.find((m) => m.source === "vehicle" && m.sysid === v.sysid && (GCS_FS_ON.test(m.text) || GCS_FS_OFF.test(m.text)));
  const reportedOn = last ? GCS_FS_ON.test(last.text) : null;
  const name = get("MAV_GCS_SYSID") !== undefined ? "MAV_GCS_SYSID" : "SYSID_MYGCS";
  const theirs = get(name);
  // Newer firmware may take a range of ids (MAV_GCS_SYSID_HI): no verdict from the id then.
  const mismatch = !!ctx && theirs !== undefined && get("MAV_GCS_SYSID_HI") === undefined && theirs !== ctx.gcsId;
  if (mismatch) {
    return {
      text: `The vehicle only counts GCS ${num(theirs)}'s heartbeats (${name}); MCS sends as ${ctx.gcsId}${reportedOn ? ". It reports its GCS failsafe on" : ""}`,
      tripped: true,
    };
  }
  if (reportedOn) return { text: `The vehicle reports its GCS failsafe on: "${last!.text}"`, tripped: true };
  return { text: reportedOn === false ? `${heard}; the vehicle cleared its GCS failsafe` : heard, tripped: null };
}

/** Copter's ekf_over_threshold (see the notes above). Null when it hangs on optical flow's
 *  health, which telemetry doesn't report (FLOW_TYPE set: a flow sensor may be healthy). */
export function ekfOver(compass: number, velocity: number, position: number, thresh: number, flowType: number | undefined): boolean | null {
  if (!(thresh > 0)) return false;
  const base = Number(compass >= thresh);
  const doubled = velocity >= 2 * thresh;
  const votes = (vel: number) => base + vel;
  const trips = (n: number) => n >= 2 || (position >= thresh && n >= 1);
  const single = votes(velocity >= thresh ? 1 : 0);
  if (!doubled) return trips(single);
  if (!flowType) return trips(votes(2)); // no flow sensor: never healthy
  return trips(single) || (trips(votes(2)) ? null : false);
}

/** Any configured low / critical voltage or capacity level crossed; null when one can't be
 *  checked (no capacity count) and none crossed. */
export function batteryTripped(p: string, get: Get, b: { voltage: number; consumed: number | null }): boolean | null {
  let unknown = false;
  for (const level of ["LOW", "CRT"]) {
    const volts = get(`${p}_${level}_VOLT`) ?? 0;
    const mah = get(`${p}_${level}_MAH`) ?? 0;
    if (volts > 0 && b.voltage < volts) return true;
    if (mah > 0) {
      const capacity = get(`${p}_CAPACITY`) ?? 0;
      if (b.consumed === null || !(capacity > 0)) unknown = true;
      else if (capacity - toMah(b.consumed) < mah) return true;
    }
  }
  return unknown ? null : false;
}

/** The VEHICLE page list's word on the failsafes: warns when radio or battery protection is off. */
export function failsafeSummary(get: Get): { level: "ok" | "warn"; text: string } | null {
  const ls = lanes(get, (n, v) => `${n}=${v}`);
  if (!ls.length) return null;
  const off: { title: string }[] = ls.filter((l) => !l.on && (l.id === "radio" || l.id === "battery"));
  if (get("BATT_MONITOR") === 0) off.push({ title: "Battery monitor" }); // its lane is left out
  if (off.length) return { level: "warn", text: `Off: ${off.map((l) => l.title).join(", ")}` };
  return { level: "ok", text: `${ls.filter((l) => l.on).length} on` };
}
