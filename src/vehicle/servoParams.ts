// VEHICLE > Servo Output (ArduPilot): one row per output the vehicle has (SERVO<n>_FUNCTION in
// its parameter list, n = 1…32) with its live position (SERVO_OUTPUT_RAW) and the five
// parameters Mission Planner's Servo Output page shows: reversed, function, min, trim, max.
// Each change is written straight away (as Mission Planner does), not held for "Write Params".
import type { Param } from "../core/types";
import { writeSetupParam } from "./setupParams";

/** ArduPilot numbers outputs 1…32 (SERVO_OUTPUT_RAW port 0 = 1-16, port 1 = 17-32). */
export const MAX_OUTPUTS = 32;

/** The parameter fields of one output, in table order after the position bar. */
export const FIELDS = ["REVERSED", "FUNCTION", "MIN", "TRIM", "MAX"] as const;
export type Field = (typeof FIELDS)[number];

export interface ServoRow {
  /** Output number, from 1. */
  n: number;
  params: Partial<Record<Field, Param>>;
}

export const paramName = (n: number, f: Field) => `SERVO${n}_${f}`;

/** The outputs this vehicle has, in order. */
export function servoRows(byName: Map<string, Param>): ServoRow[] {
  const rows: ServoRow[] = [];
  for (let n = 1; n <= MAX_OUTPUTS; n++) {
    if (!byName.has(paramName(n, "FUNCTION"))) continue;
    const params: ServoRow["params"] = {};
    for (const f of FIELDS) {
      const p = byName.get(paramName(n, f));
      if (p) params[f] = p;
    }
    rows.push({ n, params });
  }
  return rows;
}

/** Scale of the position bar, in µs (wide enough for any normal servo or ESC range). */
export const BAR_MIN = 800;
export const BAR_MAX = 2200;

/** Where `pwm` sits on the bar, 0…1. */
export const barFraction = (pwm: number) => Math.min(1, Math.max(0, (pwm - BAR_MIN) / (BAR_MAX - BAR_MIN)));

// ---------------------------------------------------------------------------------------------
// Trim slider and "Equidistant": dragging the trim can carry Min and Max along, the same distance
// either side of it. SERVOn_MIN / _TRIM / _MAX meanings and ranges (MIN 500-2200, TRIM and MAX
// 800-2200 µs): https://ardupilot.org/plane/docs/parameters.html#servo1-min (shown from the
// parameter docs at run time, not hard-coded here).
// ---------------------------------------------------------------------------------------------

/** Saved: whether dragging the trim slider also sets Min and Max equidistant. */
export const EQUIDISTANT_KEY = "setup.servoEquidistant";

/**
 * Min and Max the same distance either side of `trim`: half the present Min…Max span (whole
 * µs), shrunk so neither leaves its documented range.
 */
export function equidistant(
  trim: number,
  min: number,
  max: number,
  minRange?: [number, number] | null,
  maxRange?: [number, number] | null,
): { min: number; max: number } {
  let d = Math.max(0, Math.floor((max - min) / 2));
  if (minRange) d = Math.min(d, trim - minRange[0]);
  if (maxRange) d = Math.min(d, maxRange[1] - trim);
  d = Math.max(0, d);
  return { min: trim - d, max: trim + d };
}

/** `v` rounded to a whole µs and kept within `range` (if documented). */
export const clampPwm = (v: number, range?: [number, number] | null) => {
  const r = Math.round(v);
  return range ? Math.min(range[1], Math.max(range[0], r)) : r;
};

/** Write one output parameter now: see `writeSetupParam`. */
export const writeServoParam = writeSetupParam;

// ---------------------------------------------------------------------------------------------
// Arrow step multipliers (the 1× / 5× / 10× / 100× selector above the table; the user can edit
// the four amounts). Saved: the amounts, and which one is chosen.
// ---------------------------------------------------------------------------------------------

export const DEFAULT_STEPS = [1, 5, 10, 100];
export const STEPS_KEY = "setup.servoSteps.v1";
export const STEP_INDEX_KEY = "setup.servoStepIdx";
/** Largest multiplier that can be typed (a step of 10000 µs is already past any servo range). */
export const MAX_STEP = 10000;

/** A typed multiplier: a whole number 1 … MAX_STEP, else null. */
export function parseStep(text: string): number | null {
  const t = text.trim();
  if (!/^\d+$/.test(t)) return null;
  const n = Number(t);
  return n >= 1 && n <= MAX_STEP ? n : null;
}

/** The saved amounts if they are four valid multipliers, else the defaults. */
export function validSteps(v: unknown): number[] {
  return Array.isArray(v) && v.length === DEFAULT_STEPS.length && v.every((n) => typeof n === "number" && parseStep(String(n)) === n) ? v : DEFAULT_STEPS;
}
