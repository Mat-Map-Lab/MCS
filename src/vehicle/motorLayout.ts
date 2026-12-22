// Where each motor of an ArduPilot multicopter sits, which way it spins and when the motor test
// runs it, from FRAME_CLASS / FRAME_TYPE (QuadPlane: Q_FRAME_CLASS / Q_FRAME_TYPE). For VEHICLE >
// Motor Test's diagram.
//
// The geometry is ArduPilot's (AP_MotorsMatrix / AP_MotorsTri at Copter-4.5.7) written down as
// data: no ArduPilot code. Each table lists the motors in MOTn order, as ArduPilot does (row i is
// Motor i + 1), never in test-letter order. A frame defined there by an angle has its motor
// at (sin a, cos a); one defined by roll / pitch factors at (-roll, pitch). Positions are body
// frame, x to the right and y to the front, as seen from above. Motor n is the autopilot's
// MOTn: the servo output whose SERVOx_FUNCTION is "Motor n".
// A frame not listed here (V-tail, A-tail, single, coax, heli, scripted) gets no diagram: the
// page still tests by letter.
import { t } from "@lingui/core/macro";

export type Spin = "cw" | "ccw";

export interface MotorPos {
  /** MOTn (1-based): the output set to "Motor n". */
  n: number;
  /** Right (+) / left (-), front (+) / back (-), up to about 1. */
  x: number;
  y: number;
  /** Which way the propeller turns seen from above; null when the frame doesn't care (no yaw
   *  from the motors). */
  spin: Spin | null;
  /** The motor test's number for it (1 = A): what MAV_CMD_DO_MOTOR_TEST names. */
  order: number;
}

export interface FrameLayout {
  name: string;
  motors: MotorPos[];
  /** A note under the diagram (the tri's tail servo, coaxial pairs). */
  note?: string;
}

const CW: Spin = "cw";
const CCW: Spin = "ccw";
type Row = [number, Spin | null, number];
type RawRow = [number, number, Spin | null, number];

const rad = (deg: number) => (deg * Math.PI) / 180;
const round = (v: number) => Math.round(v * 1000) / 1000 || 0;
/** Motors by angle from the nose (clockwise, degrees). */
const byAngle = (rows: Row[]): MotorPos[] =>
  rows.map(([a, spin, order], i) => ({ n: i + 1, x: round(Math.sin(rad(a))), y: round(Math.cos(rad(a))), spin, order }));
/** Motors by roll / pitch factor, scaled so the farthest is 1 from the center. */
const byFactor = (rows: RawRow[]): MotorPos[] => {
  const far = Math.max(...rows.map(([r, p]) => Math.hypot(r, p)));
  return rows.map(([r, p, spin, order], i) => ({ n: i + 1, x: round(-r / far), y: round(p / far), spin, order }));
};

/** Note ids in the tables; frameLayout puts the note's text in (`t` runs when shown). */
const COAX = "coax";
const TRI_TAIL = "triTail";
const noteText = (note: string): string =>
  note === COAX
    ? t`Two motors at one place are a coaxial pair (one above the other).`
    : note === TRI_TAIL
      ? t`Test C moves the tail servo, not a motor.`
      : note;

// FRAME_CLASS → FRAME_TYPE → layout.
const QUAD: Record<number, FrameLayout> = {
  0: {
    name: "Quad +",
    motors: byAngle([
      [90, CCW, 2],
      [-90, CCW, 4],
      [0, CW, 1],
      [180, CW, 3],
    ]),
  },
  1: {
    name: "Quad X",
    motors: byAngle([
      [45, CCW, 1],
      [-135, CCW, 3],
      [-45, CW, 4],
      [135, CW, 2],
    ]),
  },
  2: {
    name: "Quad V",
    motors: byAngle([
      [45, CCW, 1],
      [-135, CCW, 3],
      [-45, CW, 4],
      [135, CW, 2],
    ]),
  },
  3: {
    name: "Quad H",
    motors: byAngle([
      [45, CW, 1],
      [-135, CW, 3],
      [-45, CCW, 4],
      [135, CCW, 2],
    ]),
  },
  6: {
    name: "Quad + (reversed)",
    motors: byAngle([
      [90, CW, 2],
      [-90, CW, 4],
      [0, CCW, 1],
      [180, CCW, 3],
    ]),
  },
  12: {
    name: "Quad X (Betaflight)",
    motors: byAngle([
      [135, CW, 2],
      [45, CCW, 1],
      [-135, CCW, 3],
      [-45, CW, 4],
    ]),
  },
  13: {
    name: "Quad X (DJI)",
    motors: byAngle([
      [45, CCW, 1],
      [-45, CW, 4],
      [-135, CCW, 3],
      [135, CW, 2],
    ]),
  },
  14: {
    name: "Quad X (clockwise)",
    motors: byAngle([
      [45, CCW, 1],
      [135, CW, 2],
      [-135, CCW, 3],
      [-45, CW, 4],
    ]),
  },
  16: {
    name: "Quad + (no yaw torque)",
    motors: byAngle([
      [90, null, 2],
      [-90, null, 4],
      [0, null, 1],
      [180, null, 3],
    ]),
  },
  17: {
    name: "Quad X (no yaw torque)",
    motors: byAngle([
      [45, null, 1],
      [-135, null, 3],
      [-45, null, 4],
      [135, null, 2],
    ]),
  },
  18: {
    name: "Quad X (Betaflight, reversed)",
    motors: byAngle([
      [135, CCW, 2],
      [45, CW, 1],
      [-135, CW, 3],
      [-45, CCW, 4],
    ]),
  },
  19: {
    name: "Quad Y4",
    motors: byFactor([
      [-1, 1, CCW, 1],
      [0, -1, CW, 2],
      [0, -1, CCW, 3],
      [1, 1, CW, 4],
    ]),
    note: COAX,
  },
};

const HEXA: Record<number, FrameLayout> = {
  0: {
    name: "Hexa +",
    motors: byAngle([
      [0, CW, 1],
      [180, CCW, 4],
      [-120, CW, 5],
      [60, CCW, 2],
      [-60, CCW, 6],
      [120, CW, 3],
    ]),
  },
  1: {
    name: "Hexa X",
    motors: byAngle([
      [90, CW, 2],
      [-90, CCW, 5],
      [-30, CW, 6],
      [150, CCW, 3],
      [30, CCW, 1],
      [-150, CW, 4],
    ]),
  },
  3: {
    name: "Hexa H",
    motors: byFactor([
      [-1, 0, CW, 2],
      [1, 0, CCW, 5],
      [1, 1, CW, 6],
      [-1, -1, CCW, 3],
      [-1, 1, CCW, 1],
      [1, -1, CW, 4],
    ]),
  },
  13: {
    name: "Hexa X (DJI)",
    motors: byAngle([
      [30, CCW, 1],
      [-30, CW, 6],
      [-90, CCW, 5],
      [-150, CW, 4],
      [150, CCW, 3],
      [90, CW, 2],
    ]),
  },
  14: {
    name: "Hexa X (clockwise)",
    motors: byAngle([
      [30, CCW, 1],
      [90, CW, 2],
      [150, CCW, 3],
      [-150, CW, 4],
      [-90, CCW, 5],
      [-30, CW, 6],
    ]),
  },
};

const OCTA: Record<number, FrameLayout> = {
  0: {
    name: "Octa +",
    motors: byAngle([
      [0, CW, 1],
      [180, CW, 5],
      [45, CCW, 2],
      [135, CCW, 4],
      [-45, CCW, 8],
      [-135, CCW, 6],
      [-90, CW, 7],
      [90, CW, 3],
    ]),
  },
  1: {
    name: "Octa X",
    motors: byAngle([
      [22.5, CW, 1],
      [-157.5, CW, 5],
      [67.5, CCW, 2],
      [157.5, CCW, 4],
      [-22.5, CCW, 8],
      [-112.5, CCW, 6],
      [-67.5, CW, 7],
      [112.5, CW, 3],
    ]),
  },
  2: {
    name: "Octa V",
    motors: byFactor([
      [0.83, 0.34, CW, 7],
      [-0.67, -0.32, CW, 3],
      [0.67, -0.32, CCW, 6],
      [-0.5, -1, CCW, 4],
      [1, 1, CCW, 8],
      [-0.83, 0.34, CCW, 2],
      [-1, 1, CW, 1],
      [0.5, -1, CW, 5],
    ]),
  },
  3: {
    name: "Octa H",
    motors: byFactor([
      [-1, 1, CW, 1],
      [1, -1, CW, 5],
      [-1, 0.333, CCW, 2],
      [-1, -1, CCW, 4],
      [1, 1, CCW, 8],
      [1, -0.333, CCW, 6],
      [1, 0.333, CW, 7],
      [-1, -0.333, CW, 3],
    ]),
  },
  13: {
    name: "Octa X (DJI)",
    motors: byAngle([
      [22.5, CCW, 1],
      [-22.5, CW, 8],
      [-67.5, CCW, 7],
      [-112.5, CW, 6],
      [-157.5, CCW, 5],
      [157.5, CW, 4],
      [112.5, CCW, 3],
      [67.5, CW, 2],
    ]),
  },
  14: {
    name: "Octa X (clockwise)",
    motors: byAngle([
      [22.5, CCW, 1],
      [67.5, CW, 2],
      [112.5, CCW, 3],
      [157.5, CW, 4],
      [-157.5, CCW, 5],
      [-112.5, CW, 6],
      [-67.5, CCW, 7],
      [-22.5, CW, 8],
    ]),
  },
  15: {
    name: "Octa I",
    motors: byFactor([
      [0.333, -1, CW, 5],
      [-0.333, 1, CW, 1],
      [1, -1, CCW, 6],
      [0.333, 1, CCW, 8],
      [-0.333, -1, CCW, 4],
      [-1, 1, CCW, 2],
      [-1, -1, CW, 3],
      [1, 1, CW, 7],
    ]),
  },
};

const octaQuad = (name: string, rows: Row[]): FrameLayout => ({ name, motors: byAngle(rows), note: COAX });
const OCTAQUAD: Record<number, FrameLayout> = {
  0: octaQuad("OctaQuad +", [
    [0, CCW, 1],
    [-90, CW, 7],
    [180, CCW, 5],
    [90, CW, 3],
    [-90, CCW, 8],
    [0, CW, 2],
    [90, CCW, 4],
    [180, CW, 6],
  ]),
  1: octaQuad("OctaQuad X", [
    [45, CCW, 1],
    [-45, CW, 7],
    [-135, CCW, 5],
    [135, CW, 3],
    [-45, CCW, 8],
    [45, CW, 2],
    [135, CCW, 4],
    [-135, CW, 6],
  ]),
  2: octaQuad("OctaQuad V", [
    [45, CCW, 1],
    [-45, CW, 7],
    [-135, CCW, 5],
    [135, CW, 3],
    [-45, CCW, 8],
    [45, CW, 2],
    [135, CCW, 4],
    [-135, CW, 6],
  ]),
  3: octaQuad("OctaQuad H", [
    [45, CW, 1],
    [-45, CCW, 7],
    [-135, CW, 5],
    [135, CCW, 3],
    [-45, CW, 8],
    [45, CCW, 2],
    [135, CW, 4],
    [-135, CCW, 6],
  ]),
  12: octaQuad("OctaQuad X (Betaflight)", [
    [135, CW, 3],
    [45, CCW, 1],
    [-135, CCW, 5],
    [-45, CW, 7],
    [135, CCW, 4],
    [45, CW, 2],
    [-135, CW, 6],
    [-45, CCW, 8],
  ]),
  14: octaQuad("OctaQuad X (clockwise)", [
    [45, CCW, 1],
    [45, CW, 2],
    [135, CW, 3],
    [135, CCW, 4],
    [-135, CCW, 5],
    [-135, CW, 6],
    [-45, CW, 7],
    [-45, CCW, 8],
  ]),
  18: octaQuad("OctaQuad X (Betaflight, reversed)", [
    [135, CCW, 3],
    [45, CW, 1],
    [-135, CW, 5],
    [-45, CCW, 7],
    [135, CW, 4],
    [45, CCW, 2],
    [-135, CCW, 6],
    [-45, CW, 8],
  ]),
};

const y6 = (name: string, rows: RawRow[]): FrameLayout => ({ name, motors: byFactor(rows), note: COAX });
/** Y6: B and F by type; every other type is the original Y6. */
const Y6_DEFAULT = y6("Y6", [
  [-1, 0.666, CCW, 2],
  [1, 0.666, CW, 5],
  [1, 0.666, CCW, 6],
  [0, -1.333, CW, 4],
  [-1, 0.666, CW, 1],
  [0, -1.333, CCW, 3],
]);
const Y6: Record<number, FrameLayout> = {
  10: y6("Y6B", [
    [-1, 0.5, CW, 1],
    [-1, 0.5, CCW, 2],
    [0, -1, CW, 3],
    [0, -1, CCW, 4],
    [1, 0.5, CW, 5],
    [1, 0.5, CCW, 6],
  ]),
  11: y6("Y6F", [
    [0, -1, CCW, 3],
    [-1, 0.5, CCW, 1],
    [1, 0.5, CCW, 5],
    [0, -1, CW, 4],
    [-1, 0.5, CW, 2],
    [1, 0.5, CW, 6],
  ]),
};

const DODECAHEXA: Record<number, FrameLayout> = {
  0: {
    name: "DodecaHexa +",
    note: COAX,
    motors: byAngle([
      [0, CCW, 1],
      [0, CW, 2],
      [60, CW, 3],
      [60, CCW, 4],
      [120, CCW, 5],
      [120, CW, 6],
      [180, CW, 7],
      [180, CCW, 8],
      [-120, CCW, 9],
      [-120, CW, 10],
      [-60, CW, 11],
      [-60, CCW, 12],
    ]),
  },
  1: {
    name: "DodecaHexa X",
    note: COAX,
    motors: byAngle([
      [30, CCW, 1],
      [30, CW, 2],
      [90, CW, 3],
      [90, CCW, 4],
      [150, CCW, 5],
      [150, CW, 6],
      [-150, CW, 7],
      [-150, CCW, 8],
      [-90, CCW, 9],
      [-90, CW, 10],
      [-30, CW, 11],
      [-30, CCW, 12],
    ]),
  },
};

const DECA_X = byAngle([
  [18, CCW, 1],
  [54, CW, 2],
  [90, CCW, 3],
  [126, CW, 4],
  [162, CCW, 5],
  [-162, CW, 6],
  [-126, CCW, 7],
  [-90, CW, 8],
  [-54, CCW, 9],
  [-18, CW, 10],
]);
const DECA: Record<number, FrameLayout> = {
  0: {
    name: "Deca +",
    motors: byAngle([
      [0, CCW, 1],
      [36, CW, 2],
      [72, CCW, 3],
      [108, CW, 4],
      [144, CCW, 5],
      [180, CW, 6],
      [-144, CCW, 7],
      [-108, CW, 8],
      [-72, CCW, 9],
      [-36, CW, 10],
    ]),
  },
  1: { name: "Deca X", motors: DECA_X },
  14: { name: "Deca X (clockwise)", motors: DECA_X },
};

/** Tri: MOT1 front right, MOT2 front left, MOT4 at the back; test step C moves the tail servo.
 *  Spin directions aren't fixed by the frame (the tail servo yaws). Reversed tri (type 6) puts
 *  the single motor in front: not drawn. */
const TRI: FrameLayout = {
  name: "Tri",
  motors: [
    { n: 1, x: 0.866, y: 0.5, spin: null, order: 1 },
    { n: 2, x: -0.866, y: 0.5, spin: null, order: 4 },
    { n: 4, x: 0, y: -1, spin: null, order: 2 },
  ],
  note: TRI_TAIL,
};

/** The layout for a FRAME_CLASS / FRAME_TYPE, or null when there's no diagram for it. */
export function frameLayout(frameClass: number | undefined, frameType: number | undefined): FrameLayout | null {
  const l = rawLayout(frameClass, frameType);
  return l?.note ? { ...l, note: noteText(l.note) } : l;
}

function rawLayout(frameClass: number | undefined, frameType: number | undefined): FrameLayout | null {
  if (frameClass === undefined) return null;
  const t = frameType ?? 1;
  switch (frameClass) {
    case 1:
      return QUAD[t] ?? null;
    case 2:
      return HEXA[t] ?? null;
    case 3:
      return OCTA[t] ?? null;
    case 4:
      return OCTAQUAD[t] ?? null;
    case 5:
      return Y6[t] ?? Y6_DEFAULT;
    case 7:
      return t === 6 ? null : TRI;
    case 12:
      return DODECAHEXA[t] ?? null;
    case 14:
      return DECA[t] ?? null;
    default:
      return null;
  }
}

/** FRAME_CLASS names (ArduPilot's numbering), for the page's heading when there's no diagram. */
export const FRAME_CLASS_NAMES: Record<number, string> = {
  0: "Undefined",
  1: "Quad",
  2: "Hexa",
  3: "Octa",
  4: "OctaQuad",
  5: "Y6",
  6: "Heli",
  7: "Tri",
  8: "Single",
  9: "Coax",
  10: "Tailsitter",
  11: "Heli Dual",
  12: "DodecaHexa",
  13: "Heli Quad",
  14: "Deca",
  15: "Scripting Matrix",
  16: "6DoF Scripting",
  17: "Dynamic Scripting Matrix",
};

/** Test order number → letter (1 = A). */
export const testLetter = (order: number) => String.fromCharCode(64 + order);

/** Which parameters say the frame: Copter's, or a QuadPlane's Q_ ones. null: not a multicopter
 *  the motor test knows (a plane without Q_ENABLE, a rover, PX4). */
export function frameParams(get: (name: string) => number | undefined): { cls: string; type: string } | null {
  if (get("FRAME_CLASS") !== undefined) return { cls: "FRAME_CLASS", type: "FRAME_TYPE" };
  if (get("Q_ENABLE") !== undefined && get("Q_ENABLE") !== 0 && get("Q_FRAME_CLASS") !== undefined) return { cls: "Q_FRAME_CLASS", type: "Q_FRAME_TYPE" };
  return null;
}

/** How many motors to offer test buttons for: the layout's, else the number of outputs set to a
 *  motor function (SERVOn_FUNCTION 33-40 = Motor 1-8, 82-85 = Motor 9-12). */
export function motorCount(layout: FrameLayout | null, get: (name: string) => number | undefined): number {
  if (layout) return Math.max(...layout.motors.map((m) => m.order));
  let n = 0;
  for (let i = 1; i <= 32; i++) {
    const f = get(`SERVO${i}_FUNCTION`);
    if (f !== undefined && ((f >= 33 && f <= 40) || (f >= 82 && f <= 85))) n++;
  }
  return n;
}
