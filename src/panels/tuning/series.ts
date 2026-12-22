// What a Tuning graph shows: the values the user picked, each with its line color, and the sets
// offered to start from.
import { t } from "@lingui/core/macro";
import { currentSourceId } from "../../core/sourceRenames";

/** A value on the graph; `color`: its line color's number, kept while others come and go. */
export interface GraphLine {
  id: string;
  color: number;
}

/** As many as there are colors told apart (LivePlot); another copy of the panel shows more. */
export const MAX_LINES = 8;

interface LineSet {
  /** Its id (the menu's value); English, never shown. */
  name: string;
  /** As shown in the menu. */
  readonly label: string;
  ids: string[];
}

/** A set whose shown label is `label()` (called where it is shown, in the language of the moment). */
const set = (name: string, label: () => string, ids: string[]): LineSet => ({
  name,
  get label() {
    return label();
  },
  ids,
});

/** An axis's two PID sets; `name`: the axis in English (the ids), the labels as shown. */
const pid = (axis: number, name: string, desired: () => string, terms: () => string): LineSet[] => [
  set(`${name} PID: desired and achieved`, desired, [`pid${axis}desired`, `pid${axis}achieved`]),
  set(`${name} PID: terms`, terms, [`pid${axis}P`, `pid${axis}I`, `pid${axis}D`, `pid${axis}FF`]),
];

export const LINE_SETS: LineSet[] = [
  set("Pitch and demanded pitch", () => t`Pitch and demanded pitch`, ["pitch", "navPitch"]),
  set("Roll and demanded roll", () => t`Roll and demanded roll`, ["roll", "navRoll"]),
  set("Roll, pitch and yaw rates", () => t`Roll, pitch and yaw rates`, ["rollRate", "pitchRate", "yawRate"]),
  set("Altitude and target", () => t`Altitude and target`, ["altRel", "targetAlt"]),
  set("Airspeed, target and throttle", () => t`Airspeed, target and throttle`, ["airspeed", "targetAirspeed", "throttle"]),
  set("Servo / motor outputs 1-4", () => t`Servo / motor outputs 1-4`, ["servo1", "servo2", "servo3", "servo4"]),
  set("Battery sag: voltage, current, throttle", () => t`Battery sag: voltage, current, throttle`, ["batteryVoltage", "batteryCurrent", "throttle"]),
  set("Vibration", () => t`Vibration`, ["vibeX", "vibeY", "vibeZ"]),
  ...pid(
    1,
    "Roll",
    () => t`Roll PID: desired and achieved`,
    () => t`Roll PID: terms`,
  ),
  ...pid(
    2,
    "Pitch",
    () => t`Pitch PID: desired and achieved`,
    () => t`Pitch PID: terms`,
  ),
  ...pid(
    3,
    "Yaw",
    () => t`Yaw PID: desired and achieved`,
    () => t`Yaw PID: terms`,
  ),
  // Axis 4 is Copter's / Sub's vertical acceleration and Rover's throttle (speed) loop.
  ...pid(
    4,
    "Vertical accel / speed",
    () => t`Vertical accel / speed PID: desired and achieved`,
    () => t`Vertical accel / speed PID: terms`,
  ),
  ...pid(
    5,
    "Steering",
    () => t`Steering PID: desired and achieved`,
    () => t`Steering PID: terms`,
  ),
  ...pid(
    10,
    "Velocity north",
    () => t`Velocity north PID: desired and achieved`,
    () => t`Velocity north PID: terms`,
  ),
  ...pid(
    11,
    "Velocity east",
    () => t`Velocity east PID: desired and achieved`,
    () => t`Velocity east PID: terms`,
  ),
];

export const linesOf = (ids: string[]): GraphLine[] => ids.slice(0, MAX_LINES).map((id, color) => ({ id, color }));
export const DEFAULT_LINES = linesOf(LINE_SETS[0].ids);

/** With `id` too, in the first color not in use. */
export function addLine(lines: GraphLine[], id: string): GraphLine[] {
  if (lines.length >= MAX_LINES || lines.some((l) => l.id === id)) return lines;
  let color = 0;
  while (lines.some((l) => l.color === color)) color++;
  return [...lines, { id, color }];
}

/** The saved lines; anything malformed (an edited profile) is put right or left out. */
export function cleanLines(saved: unknown): GraphLine[] {
  if (!Array.isArray(saved)) return DEFAULT_LINES;
  let out: GraphLine[] = [];
  for (const s of saved as Partial<GraphLine>[]) {
    if (typeof s?.id !== "string" || !s.id) continue;
    const id = currentSourceId(s.id);
    if (out.length >= MAX_LINES || out.some((l) => l.id === id)) continue;
    const { color } = s;
    const usable = Number.isInteger(color) && color! >= 0 && color! < MAX_LINES && !out.some((l) => l.color === color);
    out = usable ? [...out, { id, color: color! }] : addLine(out, id);
  }
  return out;
}
