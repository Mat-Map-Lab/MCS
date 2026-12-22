// VEHICLE > Radio Calibration, the logic: ArduPilot's RC input channels from its parameters, the
// lowest / highest PWM seen while the user moves every stick and switch, what that calibration
// would write (RCn_MIN / MAX / TRIM) and what looks wrong with it, and the flight mode switch.
import { t } from "@lingui/core/macro";

/** ArduPilot reads up to 16 RC input channels (RC1_* … RC16_*). */
export const MAX_RC = 16;

/** The RC channels this vehicle has parameters for (RCn_MIN), 1-based. */
export function rcChannels(has: (name: string) => boolean): number[] {
  const out: number[] = [];
  for (let n = 1; n <= MAX_RC; n++) if (has(`RC${n}_MIN`)) out.push(n);
  return out;
}

export type Axis = "roll" | "pitch" | "throttle" | "yaw";
export const AXES: Axis[] = ["roll", "pitch", "throttle", "yaw"];
// Getters: `t` runs when the text is shown, in the language of the moment.
export const AXIS_LABEL: Record<Axis, string> = {
  get roll() {
    return t({ message: "Roll", context: "stick axis" });
  },
  get pitch() {
    return t({ message: "Pitch", context: "stick axis" });
  },
  get throttle() {
    return t({ message: "Throttle", context: "stick axis" });
  },
  get yaw() {
    return t({ message: "Yaw", context: "stick axis" });
  },
};

/** Which channel each stick axis is on (RCMAP_*, ArduPilot's defaults 1-4). */
export function rcMap(get: (name: string) => number | undefined): Record<Axis, number> {
  const ch = (name: string, def: number) => {
    const v = get(name);
    return v !== undefined && v >= 1 && v <= MAX_RC ? v : def;
  };
  return { roll: ch("RCMAP_ROLL", 1), pitch: ch("RCMAP_PITCH", 2), throttle: ch("RCMAP_THROTTLE", 3), yaw: ch("RCMAP_YAW", 4) };
}

/** The RCMAP parameter of each axis. */
export const RCMAP_PARAM: Record<Axis, string> = { roll: "RCMAP_ROLL", pitch: "RCMAP_PITCH", throttle: "RCMAP_THROTTLE", yaw: "RCMAP_YAW" };

/** Give channel `ch` the stick axis `axis`: the two axes swap channels (so each axis keeps one
 *  channel). The RCMAP writes that does, nothing when `ch` already has it. */
export function remapWrites(map: Record<Axis, number>, ch: number, axis: Axis): [string, number][] {
  if (map[axis] === ch) return [];
  const old = AXES.find((a) => map[a] === ch);
  const writes: [string, number][] = [[RCMAP_PARAM[axis], ch]];
  if (old) writes.push([RCMAP_PARAM[old], map[axis]]);
  return writes;
}

/** How each stick should move its channel's PWM (ArduPilot's convention, channel not reversed);
 *  shown so the user can tick Reversed where it doesn't. */
export const DIRECTION_HINT: Record<Axis, string> = {
  get roll() {
    return t`Roll stick right → PWM goes up`;
  },
  get pitch() {
    return t`Pitch stick forward (away from you) → PWM goes DOWN`;
  },
  get throttle() {
    return t`Throttle up → PWM goes up`;
  },
  get yaw() {
    return t`Yaw stick right → PWM goes up`;
  },
};

/** A PWM worth taking: receivers report 0 (or nothing) for a channel they don't have. */
export const validPwm = (v: number | undefined): v is number => v !== undefined && v >= 800 && v <= 2200;

/** Lowest / highest PWM seen per channel (index 0 = channel 1); null = not seen. */
export interface Capture {
  min: (number | null)[];
  max: (number | null)[];
}

export const emptyCapture = (): Capture => ({ min: Array(MAX_RC).fill(null), max: Array(MAX_RC).fill(null) });

/** Widen the capture with the channels' values now. Returns the same object when nothing changed. */
export function capture(c: Capture, pwm: number[]): Capture {
  let changed = false;
  const min = [...c.min];
  const max = [...c.max];
  for (let i = 0; i < MAX_RC; i++) {
    const v = pwm[i];
    if (!validPwm(v)) continue;
    if (min[i] === null || v < min[i]!) {
      min[i] = v;
      changed = true;
    }
    if (max[i] === null || v > max[i]!) {
      max[i] = v;
      changed = true;
    }
  }
  return changed ? { min, max } : c;
}

/** A channel that moved less than this (µs) wasn't touched: its parameters stay as they are. */
export const MIN_SPAN = 100;
/** A stick that moves less than this (µs) is probably limited on the transmitter (rates, end
 *  points below 100 %). */
export const NARROW_SPAN = 600;

export interface CalRow {
  ch: number;
  min: number;
  max: number;
  trim: number;
  /** Moved enough to be calibrated (written unless the user unticks it). */
  moved: boolean;
  warnings: string[];
}

/**
 * What the calibration would write: per channel the range seen, and the trim from where the
 * channel is now (sticks centered, throttle down, switches at rest), kept inside the range.
 * `fsThrottle`: the throttle failsafe PWM (FS_THR_VALUE / THR_FS_VALUE) when it is on.
 */
export function planCalibration(c: Capture, now: number[], channels: number[], map: Record<Axis, number>, fsThrottle: number | null): CalRow[] {
  const axisOf = (ch: number) => AXES.find((a) => map[a] === ch);
  return channels.map((ch) => {
    const lo = c.min[ch - 1];
    const hi = c.max[ch - 1];
    const axis = axisOf(ch);
    const name = axis ? AXIS_LABEL[axis] : "";
    const warnings: string[] = [];
    if (lo === null || hi === null) {
      if (axis) warnings.push(t`${name}: no signal on channel ${ch}`);
      return { ch, min: 0, max: 0, trim: 0, moved: false, warnings };
    }
    const moved = hi - lo >= MIN_SPAN;
    const cur = validPwm(now[ch - 1]) ? now[ch - 1] : Math.round((lo + hi) / 2);
    const trim = Math.min(hi, Math.max(lo, cur));
    const travel = hi - lo;
    if (axis && !moved) warnings.push(t`${name} (channel ${ch}) didn't move`);
    else if (axis && hi - lo < NARROW_SPAN) warnings.push(t`${name}: only ${travel} µs of travel (transmitter end points or rates below 100 %?)`);
    if (axis && axis !== "throttle" && moved && (trim - lo < (hi - lo) * 0.25 || hi - trim < (hi - lo) * 0.25))
      warnings.push(t`${name}: trim ${trim} is far from the center (was the stick centered?)`);
    if (axis === "throttle" && moved && trim - lo > (hi - lo) * 0.1) warnings.push(t`Throttle trim ${trim} isn't at the bottom (was the throttle down?)`);
    if (axis === "throttle" && moved && fsThrottle !== null && lo <= fsThrottle + 10)
      warnings.push(t`Throttle low ${lo} µs is not above the throttle failsafe ${fsThrottle} µs + 10: the failsafe would trigger at idle`);
    return { ch, min: lo, max: hi, trim, moved, warnings };
  });
}

/** The 6-position flight mode switch: which position a PWM selects (ArduPilot's bands), 1-6,
 *  or null for no signal. */
export function modeSlot(pwm: number | undefined): number | null {
  if (!validPwm(pwm)) return null;
  if (pwm <= 1230) return 1;
  if (pwm <= 1360) return 2;
  if (pwm <= 1490) return 3;
  if (pwm <= 1620) return 4;
  if (pwm <= 1749) return 5;
  return 6;
}

/** The mode switch's channel parameter and the mode parameters (FLTMODE_CH + FLTMODE1-6 on
 *  Copter and Plane, MODE_CH + MODE1-6 on Rover); null when the vehicle has neither. */
export function modeParams(has: (name: string) => boolean): { channel: string; mode: (slot: number) => string } | null {
  if (has("FLTMODE_CH")) return { channel: "FLTMODE_CH", mode: (n) => `FLTMODE${n}` };
  if (has("MODE_CH")) return { channel: "MODE_CH", mode: (n) => `MODE${n}` };
  return null;
}

/** The throttle failsafe PWM when the failsafe is on (Copter / Rover FS_THR_*, Plane THR_FS*). */
export function throttleFailsafe(get: (name: string) => number | undefined): number | null {
  const on = get("FS_THR_ENABLE") ?? get("THR_FAILSAFE");
  const value = get("FS_THR_VALUE") ?? get("THR_FS_VALUE");
  return on && value !== undefined && value > 0 ? value : null;
}

/** -1 … 1 for a stick display: where `pwm` is between min and max (reversed flips it). */
export function stickPos(pwm: number | undefined, min: number | undefined, max: number | undefined, reversed: boolean): number {
  if (!validPwm(pwm) || min === undefined || max === undefined || max <= min) return 0;
  const f = Math.max(-1, Math.min(1, ((pwm - min) / (max - min)) * 2 - 1));
  return reversed ? -f : f;
}
