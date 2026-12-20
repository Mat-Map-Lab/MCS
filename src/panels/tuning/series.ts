// What a Tuning graph shows: the values the user picked, each with its line color, and the sets
// offered to start from.
import { currentSourceId } from "../../core/sourceRenames";

/** A value on the graph; `color`: its line color's number, kept while others come and go. */
export interface GraphLine {
  id: string;
  color: number;
}

/** As many as there are colors told apart (LivePlot); another copy of the panel shows more. */
export const MAX_LINES = 8;

interface LineSet {
  name: string;
  ids: string[];
}

const pid = (axis: number, name: string): LineSet[] => [
  { name: `${name} PID: desired and achieved`, ids: [`pid${axis}desired`, `pid${axis}achieved`] },
  { name: `${name} PID: terms`, ids: [`pid${axis}P`, `pid${axis}I`, `pid${axis}D`, `pid${axis}FF`] },
];

export const LINE_SETS: LineSet[] = [
  { name: "Pitch and demanded pitch", ids: ["pitch", "navPitch"] },
  { name: "Roll and demanded roll", ids: ["roll", "navRoll"] },
  { name: "Roll, pitch and yaw rates", ids: ["rollRate", "pitchRate", "yawRate"] },
  { name: "Altitude and target", ids: ["altRel", "targetAlt"] },
  { name: "Airspeed, target and throttle", ids: ["airspeed", "targetAirspeed", "throttle"] },
  { name: "Servo / motor outputs 1-4", ids: ["servo1", "servo2", "servo3", "servo4"] },
  { name: "Battery sag: voltage, current, throttle", ids: ["batteryVoltage", "batteryCurrent", "throttle"] },
  { name: "Vibration", ids: ["vibeX", "vibeY", "vibeZ"] },
  ...pid(1, "Roll"),
  ...pid(2, "Pitch"),
  ...pid(3, "Yaw"),
  // Axis 4 is Copter's / Sub's vertical acceleration and Rover's throttle (speed) loop.
  ...pid(4, "Vertical accel / speed"),
  ...pid(5, "Steering"),
  ...pid(10, "Velocity north"),
  ...pid(11, "Velocity east"),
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
