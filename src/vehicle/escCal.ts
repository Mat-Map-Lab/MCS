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
