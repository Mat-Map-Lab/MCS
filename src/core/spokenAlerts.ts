// Spoken alerts (SYSTEM > Settings > Spoken alerts, the only place they are edited): MCS reads out
// what changes on each vehicle, as Mission Planner's speech does. Armed / disarmed, the flight
// mode, low battery, failsafes (the autopilot's CRITICAL / EMERGENCY state, a fence breach,
// any message about a failsafe), vehicle messages (STATUSTEXT) down to a chosen severity, a
// waypoint reached, the link to a vehicle lost and back, and altitude / distance callouts while
// armed. Nothing is said for what a vehicle already was when it was first heard (except a low
// battery), nor while a telemetry log is played back. With more than one vehicle, each line starts "Vehicle <id>".
// Logic functions' own "Speak" action is separate (always on); both use the voice chosen here
// (core/speech.ts). `vehicleAlerts` is pure: tested in spokenAlerts.test.ts.
import { plural, t } from "@lingui/core/macro";
import { onEvent } from "./events";
import { getSetting, setSetting, subscribeSetting, useSetting } from "./settings";
import { speak, stopSpeaking } from "./speech";
import { linkStore, snapshotStore } from "./telemetry";
import { type Units, convert, getUnits } from "./units";
import type { StatusText, VehicleState } from "./types";

export const SPOKEN_ALERTS_KEY = "speech.alerts.v1";

export interface SpokenAlerts {
  /** Every spoken alert on / off; off until the user turns it on (logic functions' "Speak" is not affected). */
  enabled: boolean;
  armed: boolean;
  mode: boolean;
  /** Vehicle messages (STATUSTEXT) of this MAV_SEVERITY or more severe (0 emergency … 6 info); -1 none. */
  messages: number;
  failsafe: boolean;
  battery: boolean;
  /** Low battery at or below this percent left; 0 = not by percent. */
  batteryPercent: number;
  /** Low battery at or below these volts; 0 = not by voltage. */
  batteryVoltage: number;
  waypoint: boolean;
  link: boolean;
  /** The joystick turned off by itself (device unplugged, link lost, one of its buttons). */
  joystick: boolean;
  /** Altitude above home callout every this many meters while armed; 0 = off. */
  altStep: number;
  /** Distance from home callout every this many meters while armed; 0 = off. */
  distStep: number;
}

export const SPOKEN_ALERTS_DEFAULT: SpokenAlerts = {
  enabled: false,
  armed: true,
  mode: true,
  messages: 2,
  failsafe: true,
  battery: true,
  batteryPercent: 20,
  batteryVoltage: 0,
  waypoint: false,
  link: true,
  joystick: true,
  altStep: 0,
  distStep: 0,
};

export const getSpokenAlerts = (): SpokenAlerts => ({ ...SPOKEN_ALERTS_DEFAULT, ...getSetting<Partial<SpokenAlerts>>(SPOKEN_ALERTS_KEY, {}) });
export function useSpokenAlerts(): [SpokenAlerts, (s: SpokenAlerts) => void] {
  const [s, set] = useSetting<Partial<SpokenAlerts>>(SPOKEN_ALERTS_KEY, {});
  return [{ ...SPOKEN_ALERTS_DEFAULT, ...s }, set];
}
export const setSpokenAlerts = (s: SpokenAlerts) => setSetting(SPOKEN_ALERTS_KEY, s);

/** The severity choices, as MAV_SEVERITY numbers. */
export const SEVERITY_CHOICES: { value: number; label: string }[] = [
  {
    value: -1,
    get label() {
      return t({ message: "None", context: "vehicle messages spoken" });
    },
  },
  {
    value: 2,
    get label() {
      return t`Critical and worse`;
    },
  },
  {
    value: 3,
    get label() {
      return t`Error and worse`;
    },
  },
  {
    value: 4,
    get label() {
      return t`Warning and worse`;
    },
  },
  {
    value: 5,
    get label() {
      return t`Notice and worse`;
    },
  },
  {
    value: 6,
    get label() {
      return t`Info and worse`;
    },
  },
];

/** A low battery is said again this often while armed and still low. */
export const BATTERY_REPEAT_MS = 60_000;
/** The same vehicle message is said once in this time (ArduPilot repeats PreArm every 30 s). */
export const MESSAGE_REPEAT_MS = 60_000;
/** A callout is said near its mark: within this part of a step. */
const NEAR = 0.2;
/** MAV_STATE_CRITICAL / MAV_STATE_EMERGENCY. */
const STATE_CRITICAL = 5;
const STATE_EMERGENCY = 6;

/** What was last seen of one vehicle (the alerts say what changes). */
export interface Track {
  armed: boolean;
  mode: string;
  connected: boolean;
  status: number;
  fence: boolean;
  batteryLow: boolean;
  batterySaidAt: number;
  wp: number | null;
  altMark: number | null;
  distMark: number | null;
}

/** "400 feet": `n` (already rounded, shown as `shown`) of unit `unit`, spoken. */
function lengthWords(n: number, unit: string): string {
  const shown = String(n);
  switch (unit) {
    case "m":
      return plural(n, { one: `${shown} meter`, other: `${shown} meters` });
    case "ft":
      return plural(n, { one: `${shown} foot`, other: `${shown} feet` });
    case "mi":
      return plural(n, { one: `${shown} mile`, other: `${shown} miles` });
    case "nm":
      return plural(n, { one: `${shown} nautical mile`, other: `${shown} nautical miles` });
    default:
      return `${shown} ${unit}`;
  }
}

/** "400 feet": a mark `si` meters in the chosen unit, rounded as the step is. */
function spokenLength(q: "alt" | "dist", si: number, step: number, units: Units): string {
  const shownStep = convert(q, step, units);
  const decimals = shownStep >= 1 ? 0 : shownStep >= 0.1 ? 1 : 2;
  const n = Number(convert(q, si, units).toFixed(decimals));
  return lengthWords(n, units[q]);
}

/** The mark (a whole number of steps) `value` is near, else null. */
function nearMark(value: number, step: number): number | null {
  if (!(step > 0) || !Number.isFinite(value)) return null;
  const mark = Math.round(value / step);
  return mark >= 1 && Math.abs(value - mark * step) <= step * NEAR ? mark : null;
}

function isBatteryLow(v: VehicleState, s: SpokenAlerts, wasLow: boolean): boolean {
  // Back to normal only clearly above the line (5 %, 0.2 V), so a reading at the line isn't said over and over.
  const pctLine = s.batteryPercent + (wasLow ? 5 : 0);
  const voltLine = s.batteryVoltage + (wasLow ? 0.2 : 0);
  const byPct = s.batteryPercent > 0 && v.batteryRemaining >= 0 && v.batteryRemaining <= pctLine;
  const byVolt = s.batteryVoltage > 0 && v.batteryVoltage > 0.5 && v.batteryVoltage <= voltLine;
  return byPct || byVolt;
}

function batteryLine(v: VehicleState, s: SpokenAlerts): string {
  if (s.batteryPercent > 0 && v.batteryRemaining >= 0 && v.batteryRemaining <= s.batteryPercent + 5) {
    const percent = Math.round(v.batteryRemaining);
    return t`Battery low, ${percent} percent`;
  }
  const volts = v.batteryVoltage.toFixed(1);
  return t`Battery low, ${volts} volts`;
}

const distHome = (v: VehicleState): number | null => {
  const d = v.readouts.distHome;
  return typeof d === "number" && v.home ? d : null;
};

/** What to say about vehicle `v` since `prev` (undefined: first heard), and what to
 *  remember for next time. */
export function vehicleAlerts(
  prev: Track | undefined,
  v: VehicleState,
  s: SpokenAlerts,
  now: number,
  units: Units = getUnits(),
): { say: string[]; track: Track } {
  const batteryLow = s.battery && isBatteryLow(v, s, prev?.batteryLow ?? false);
  const track: Track = {
    armed: v.armed,
    mode: v.modeName,
    connected: v.connected,
    status: v.systemStatus,
    fence: v.fenceBreached === true,
    batteryLow,
    batterySaidAt: prev?.batterySaidAt ?? now,
    wp: v.lastWpReached,
    altMark: v.armed ? (nearMark(v.altRel, s.altStep) ?? prev?.altMark ?? null) : null,
    distMark: v.armed ? (nearMark(distHome(v) ?? NaN, s.distStep) ?? prev?.distMark ?? null) : null,
  };
  // First heard: only a battery that is already low is said.
  if (!prev) return { say: batteryLow ? [batteryLine(v, s)] : [], track };
  const say: string[] = [];
  if (s.link && prev.connected !== v.connected) say.push(v.connected ? t`Link regained` : t`Link lost`);
  if (!v.connected) return { say, track: { ...track, armed: prev.armed, mode: prev.mode, status: prev.status } };
  if (s.armed && prev.armed !== v.armed)
    say.push(v.armed ? t({ message: "Armed", context: "spoken alert" }) : t({ message: "Disarmed", context: "spoken alert" }));
  const mode = v.modeName;
  if (s.mode && prev.mode !== mode && mode) say.push(t({ message: `Mode ${mode}`, context: "spoken alert: the new flight mode" }));
  if (s.failsafe) {
    const bad = (st: number) => st === STATE_CRITICAL || st === STATE_EMERGENCY;
    if (v.systemStatus === STATE_EMERGENCY && prev.status !== STATE_EMERGENCY) say.push(t({ message: "Emergency", context: "spoken alert" }));
    else if (bad(v.systemStatus) && !bad(prev.status)) say.push(t({ message: "Failsafe", context: "spoken alert" }));
    if (track.fence && !prev.fence) say.push(t`Fence breached`);
  }
  if (batteryLow && (!prev.batteryLow || (v.armed && now - prev.batterySaidAt >= BATTERY_REPEAT_MS))) {
    say.push(batteryLine(v, s));
    track.batterySaidAt = now;
  }
  const wp = v.lastWpReached;
  if (s.waypoint && wp !== null && wp !== prev.wp) say.push(t({ message: `Waypoint ${wp}`, context: "spoken alert: waypoint reached" }));
  if (v.armed) {
    const alt = nearMark(v.altRel, s.altStep);
    if (alt !== null && alt !== prev.altMark) {
      const length = spokenLength("alt", alt * s.altStep, s.altStep, units);
      say.push(t({ message: `Altitude ${length}`, context: "spoken alert: altitude above home callout" }));
    }
    const dist = nearMark(distHome(v) ?? NaN, s.distStep);
    if (dist !== null && dist !== prev.distMark) {
      const length = spokenLength("dist", dist * s.distStep, s.distStep, units);
      say.push(t({ message: `Distance ${length}`, context: "spoken alert: distance from home callout" }));
    }
  }
  return { say, track };
}

/** Whether a vehicle message is said: its severity is on the list, or it is about a failsafe. */
export function saysMessage(m: Pick<StatusText, "severity" | "text">, s: SpokenAlerts): boolean {
  if (!m.text.trim()) return false;
  return m.severity <= s.messages || (s.failsafe && /fail ?safe/i.test(m.text));
}

// ------------------------------------------------------------------ watching the vehicles

const tracks = new Map<number, Track>();
const messageSaidAt = new Map<string, number>();
let started = false;

/** A line about vehicle `sysid`: "Vehicle 2, Armed" when there is more than one vehicle. */
const forVehicle = (sysid: number, line: string) => (snapshotStore.get().vehicles.length > 1 ? t`Vehicle ${sysid}, ${line}` : line);

/** Alerts are turned off, or a telemetry log is played back. */
const isQuiet = (s: SpokenAlerts = getSpokenAlerts()) => !s.enabled || linkStore.get().playback;

/** Going quiet takes back the alerts still waiting or being said (a logic function's "Speak" goes on). */
let wasQuiet = true;
function onQuietChange() {
  const quiet = isQuiet();
  if (quiet && !wasQuiet) stopSpeaking("alert");
  wasQuiet = quiet;
}

function onSnapshot() {
  const s = getSpokenAlerts();
  const now = Date.now();
  const quiet = isQuiet(s);
  const seen = new Set<number>();
  for (const v of snapshotStore.get().vehicles) {
    seen.add(v.sysid);
    const { say, track } = vehicleAlerts(tracks.get(v.sysid), v, s, now);
    tracks.set(v.sysid, track);
    if (!quiet) for (const line of say) speak(forVehicle(v.sysid, line), "alert");
  }
  // A vehicle gone from the list (link closed): heard again later counts as first heard.
  for (const id of [...tracks.keys()]) if (!seen.has(id)) tracks.delete(id);
}

function onStatusText(m: StatusText) {
  const s = getSpokenAlerts();
  if (isQuiet(s) || !saysMessage(m, s)) return;
  const key = `${m.sysid}:${m.text}`;
  const now = Date.now();
  const last = messageSaidAt.get(key);
  if (last !== undefined && now - last < MESSAGE_REPEAT_MS) return;
  messageSaidAt.set(key, now);
  if (messageSaidAt.size > 200) for (const [k, at] of messageSaidAt) if (now - at >= MESSAGE_REPEAT_MS) messageSaidAt.delete(k);
  speak(forVehicle(m.sysid, m.text), "alert");
}

/** Start reading out alerts (main.tsx, once, after startTelemetry has read the link status, so a
 *  log being played back is known before the first snapshot is looked at). */
export async function startSpokenAlerts() {
  if (started) return;
  started = true;
  wasQuiet = isQuiet();
  subscribeSetting(SPOKEN_ALERTS_KEY, onQuietChange);
  linkStore.subscribe(onQuietChange);
  snapshotStore.subscribe(onSnapshot);
  await onEvent("status-text", onStatusText);
}
