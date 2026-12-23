// VEHICLE > ESC Calibration, the logic: which calibration the vehicle's parameters offer, whether
// one is still set, and which outputs drive ESCs that aren't calibrated. From ArduPilot's docs:
// - Copter: https://ardupilot.org/copter/docs/esc-calibration.html ("Semi Automatic")
// - QuadPlane: https://ardupilot.org/plane/docs/quadplane-esc-calibration.html
// - Plane's throttle, Rover: https://ardupilot.org/plane/docs/common-esc-calibration.html
// What ESC_CALIBRATION = 3 does at start-up is from Copter-4.6.3 esc_calibration.cpp: it clears the
// parameter, waits for the safety switch, sends full throttle for 5 s, then zero until powered off;
// a start whose radio isn't calibrated clears it without calibrating; brushed motors and
// helicopters don't calibrate.
import type { VehicleState } from "../core/types";

export type Get = (name: string) => number | undefined;
type Firmware = VehicleState["firmware"] | null;

/** ESC_CALIBRATION values. */
export const COPTER_CAL_NONE = 0;
export const COPTER_CAL_AUTO = 3;
export const COPTER_CAL_DISABLED = 9;
/** Q_ESC_CAL values. */
export const QUAD_CAL_STICK = 1;
export const QUAD_CAL_FULL = 2;

/** Copter: the calibration mode set for its next start (1, 2 or 3), else null. */
export function copterCalPending(get: Get): number | null {
  const v = get("ESC_CALIBRATION");
  return v !== undefined && v !== COPTER_CAL_NONE && v !== COPTER_CAL_DISABLED ? v : null;
}

/** QuadPlane: Q_ESC_CAL when it isn't 0 (in QSTABILIZE, armed: motors follow the stick or run at full). */
export function quadCalSet(get: Get): number | null {
  const v = get("Q_ESC_CAL");
  return v ? v : null;
}

/** How the motor outputs talk to their ESCs, from the …PWM_TYPE parameter. */
export type PwmKind = "pwm" | "digital" | "brushed" | "fixed" | "unknown";

/** MOT_PWM_TYPE / Q_M_PWM_TYPE as documented (parameter lists read 2026-12): Rover numbers them its own way. */
export function pwmKind(type: number | undefined, firmware: Firmware): PwmKind {
  if (type === undefined) return "unknown";
  if (type >= 0 && type <= 2) return "pwm"; // Normal, OneShot, OneShot125
  if (firmware === "ArduRover") return type <= 4 ? "brushed" : type <= 8 ? "digital" : "unknown";
  if (type === 3) return "brushed";
  if (type >= 4 && type <= 7) return "digital"; // DShot150 … DShot1200
  if (type === 8 || type === 9) return "fixed"; // PWMRange, PWMAngle: "ESCs that dont calibrate normally"
  return "unknown";
}

/** SERVOn_FUNCTION values of a throttle that isn't one of a copter's motors: Throttle, ThrottleLeft, ThrottleRight. */
const THROTTLE_FUNCTIONS = [70, 73, 74];
/** Rover's Motor1-Motor4 (omni frames). */
const ROVER_MOTORS = [33, 34, 35, 36];

export const isThrottle = (fn: number | undefined, firmware: Firmware) =>
  fn !== undefined && (THROTTLE_FUNCTIONS.includes(fn) || (firmware === "ArduRover" && ROVER_MOTORS.includes(fn)));

const bit = (mask: number | undefined, output: number) => mask !== undefined && (mask & (1 << (output - 1))) !== 0;

/** The output's ESC needs no calibration: sent over DroneCAN (CAN_Dn_UC_ESC_BM), or DShot
 *  (SERVO_BLH_OTYPE 4-7 on the outputs of SERVO_BLH_MASK). */
export function uncalibratedOutput(output: number, get: Get): "can" | "dshot" | null {
  if ([1, 2, 3].some((d) => bit(get(`CAN_D${d}_UC_ESC_BM`), output))) return "can";
  const type = get("SERVO_BLH_OTYPE") ?? 0;
  return type >= 4 && type <= 7 && bit(get("SERVO_BLH_MASK"), output) ? "dshot" : null;
}

/** ArduPlane's and Rover's MANUAL mode number (FLTMODE1 / MODE1 in their parameter lists). */
export const MANUAL_MODE = 0;

/** A stick or output this close to an end of its range (fraction of MIN…MAX) counts as there. */
const END_BAND = 0.05;

/** Where a PWM value sits in its MIN…MAX range: "high", "low", "mid", or null when not reported. */
export function pwmEnd(us: number | undefined, min: number | undefined, max: number | undefined): "high" | "low" | "mid" | null {
  if (!us || min === undefined || max === undefined || max <= min) return null;
  const band = (max - min) * END_BAND;
  return us >= max - band ? "high" : us <= min + band ? "low" : "mid";
}

/** The steps of the by-hand calibration (https://ardupilot.org/plane/docs/common-esc-calibration.html),
 *  in order: what the vehicle must show before the next one. */
export type ThrottleStep = "prep" | "manual" | "safety" | "arm" | "stickHigh" | "battery" | "stickLow" | "check" | "done";
export const THROTTLE_STEPS: ThrottleStep[] = ["prep", "manual", "safety", "arm", "stickHigh", "battery", "stickLow", "check", "done"];

/** What the page reads live from the vehicle. */
export interface ThrottleLive {
  modeNum: number;
  /** null: the vehicle doesn't report a safety switch. */
  outputsActive: boolean | null;
  armed: boolean;
  /** Throttle stick (RC input of RCMAP_THROTTLE) against RCn_MIN / RCn_MAX. */
  stick: "high" | "low" | "mid" | null;
  /** Every throttle output against its SERVOn_MIN / SERVOn_MAX, null where not reported. */
  outputs: ("high" | "low" | "mid" | null)[];
}

/** What the user said or the page saw happen, in the order it happened. */
export interface ThrottleProgress {
  propsOff: boolean;
  /** The user connected the battery with the stick high and heard the ESC's calibration beeps. */
  battery: boolean;
  /** The stick (and outputs) reached zero after that. */
  lowered: boolean;
  /** The vehicle disarmed after the stick reached zero: finished. */
  finished: boolean;
}

export const NO_PROGRESS: ThrottleProgress = { propsOff: false, battery: false, lowered: false, finished: false };

const outputsAt = (live: ThrottleLive, end: "high" | "low") => live.outputs.every((o) => o === null || o === end);

/** The stick is at `end`, and every throttle output reported follows it. */
export const stickAt = (live: ThrottleLive, end: "high" | "low") => live.stick === end && outputsAt(live, end);

/** The step to do now: the first one not done, from the vehicle's state and what came before. */
export function throttleStep(live: ThrottleLive, p: ThrottleProgress): ThrottleStep {
  if (p.finished) return "done";
  if (!p.propsOff) return "prep";
  if (p.battery) return p.lowered ? "check" : "stickLow";
  if (live.modeNum !== MANUAL_MODE) return "manual";
  if (live.outputsActive === false) return "safety";
  if (!live.armed) return "arm";
  return stickAt(live, "high") ? "battery" : "stickHigh";
}

/** The progress after the vehicle's state changed: the stick reaching zero, the vehicle
 *  disarming. `aborted` says the calibration stopped before the ESC learned the range. */
export function advanceThrottle(live: ThrottleLive, p: ThrottleProgress): { progress: ThrottleProgress; aborted: boolean } {
  if (p.battery && !p.lowered) {
    if (!live.armed) return { progress: { ...p, battery: false }, aborted: true };
    if (stickAt(live, "low")) return { progress: { ...p, lowered: true }, aborted: false };
  }
  if (p.lowered && !p.finished && !live.armed) return { progress: { ...p, finished: true }, aborted: false };
  return { progress: p, aborted: false };
}
