// VEHICLE > Accelerometer, the logic: the six positions of ArduPilot's accelerometer calibration,
// whether the vehicle's attitude looks like the position asked for, and which IMUs look
// calibrated (from their INS_ACC* parameters).
import { t } from "@lingui/core/macro";
import type { AccelPosition } from "../core/types";

export const POSITIONS: AccelPosition[] = ["level", "left", "right", "noseDown", "noseUp", "back"];

// Getters: `t` runs when the text is shown, in the language of the moment.
export const POSITION_TEXT: Record<AccelPosition, { label: string; how: string }> = {
  level: {
    get label() {
      return t({ message: "Level", context: "accelerometer calibration position" });
    },
    get how() {
      return t`Put the vehicle level on a flat surface, the right way up.`;
    },
  },
  left: {
    get label() {
      return t`Left side`;
    },
    get how() {
      return t`Put the vehicle on its LEFT side (left wing / arms down).`;
    },
  },
  right: {
    get label() {
      return t`Right side`;
    },
    get how() {
      return t`Put the vehicle on its RIGHT side (right wing / arms down).`;
    },
  },
  noseDown: {
    get label() {
      return t`Nose down`;
    },
    get how() {
      return t`Stand the vehicle on its nose (nose pointing straight down).`;
    },
  },
  noseUp: {
    get label() {
      return t`Nose up`;
    },
    get how() {
      return t`Stand the vehicle on its tail (nose pointing straight up).`;
    },
  },
  back: {
    get label() {
      return t`Upside down`;
    },
    get how() {
      return t`Turn the vehicle upside down (on its back).`;
    },
  },
};

/** How far from the ideal attitude (degrees) still counts as "in position". The autopilot only
 *  needs the vehicle roughly there and still. */
const TOLERANCE = 30;

/** Whether roll / pitch (degrees, ArduPilot: roll + = right side down, pitch + = nose up) look
 *  like `p`. Near nose up / down roll means nothing (gimbal lock), so only pitch is checked. */
export function inPosition(p: AccelPosition, roll: number, pitch: number): boolean {
  const near = (a: number, b: number) => Math.abs(((a - b + 540) % 360) - 180) < TOLERANCE;
  switch (p) {
    case "level":
      return near(roll, 0) && near(pitch, 0);
    case "left":
      return near(roll, -90) && near(pitch, 0);
    case "right":
      return near(roll, 90) && near(pitch, 0);
    case "noseDown":
      return pitch < -90 + TOLERANCE;
    case "noseUp":
      return pitch > 90 - TOLERANCE;
    case "back":
      return near(roll, 180) && near(pitch, 0);
  }
}

/** Held still: roll and pitch moved less than this (degrees) over the samples kept. */
export const STILL_DEG = 3;
/** Auto-continue: in position and still for this long. */
export const HOLD_MS = 2000;

export interface AttitudeSample {
  t: number;
  roll: number;
  pitch: number;
}

/** Still for the last `ms`: the samples cover that long and stay within STILL_DEG. */
export function heldStill(samples: AttitudeSample[], now: number, ms = HOLD_MS): boolean {
  const recent = samples.filter((s) => now - s.t <= ms);
  if (!recent.length || now - recent[0].t < ms * 0.8) return false;
  const span = (k: "roll" | "pitch") => Math.max(...recent.map((s) => s[k])) - Math.min(...recent.map((s) => s[k]));
  return span("roll") < STILL_DEG && span("pitch") < STILL_DEG;
}

export interface ImuStatus {
  /** 1, 2, 3. */
  n: number;
  /** The IMU is fitted (its INS_ACC*_ID is set), when the vehicle reports ids. */
  present: boolean;
  /** Offsets and scales are not all at their defaults (0 and 1). */
  calibrated: boolean;
  offsets: [number, number, number] | null;
}

/** The parameter prefix of IMU `n` (1-based): INS_ACC, INS_ACC2, INS_ACC3. */
const prefix = (n: number) => (n === 1 ? "INS_ACC" : `INS_ACC${n}`);

/** Each accelerometer the parameters describe (up to 3). */
export function imuStatus(get: (name: string) => number | undefined): ImuStatus[] {
  const out: ImuStatus[] = [];
  for (let n = 1; n <= 3; n++) {
    const p = prefix(n);
    const id = get(n === 1 ? "INS_ACC_ID" : `INS_ACC${n}_ID`);
    const ofs = ["X", "Y", "Z"].map((a) => get(`${p}OFFS_${a}`));
    const scl = ["X", "Y", "Z"].map((a) => get(`${p}SCAL_${a}`));
    if (ofs.some((v) => v === undefined)) continue;
    if (id === 0) continue; // no such IMU on this board
    const calibrated = ofs.some((v) => v !== 0) || scl.some((v) => v !== undefined && v !== 0 && v !== 1);
    out.push({ n, present: id !== undefined, calibrated, offsets: ofs as [number, number, number] });
  }
  return out;
}
