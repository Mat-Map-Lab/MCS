// Motor Test's frame table: the diagram must put each motor where ArduPilot has it, with its test
// letter and spin direction (a wrong diagram leads to a wrongly wired vehicle).
import { describe, expect, it } from "vitest";
import { frameLayout, frameParams, motorCount, testLetter } from "./motorLayout";

const at = (cls: number, type: number) => {
  const l = frameLayout(cls, type);
  if (!l) throw new Error(`no layout for ${cls}/${type}`);
  return l;
};
const where = (m: { x: number; y: number }) => `${m.y > 0.1 ? "front" : m.y < -0.1 ? "back" : ""}${m.x > 0.1 ? " right" : m.x < -0.1 ? " left" : ""}`.trim();

describe("frame layouts", () => {
  it("Quad X: A front right CCW, then clockwise round, motor numbers as ArduPilot's", () => {
    const l = at(1, 1);
    const byOrder = [...l.motors].sort((a, b) => a.order - b.order);
    expect(byOrder.map((m) => [testLetter(m.order), m.n, where(m), m.spin])).toEqual([
      ["A", 1, "front right", "ccw"],
      ["B", 4, "back right", "cw"],
      ["C", 2, "back left", "ccw"],
      ["D", 3, "front left", "cw"],
    ]);
  });

  // Test letter → Motor n, per ArduPilot (Copter-4.5.7 AP_MotorsMatrix: row i is Motor i + 1).
  // Tables listed in letter order instead of motor order once got these wrong.
  const lettersToMotors = (cls: number, type: number) =>
    [...at(cls, type).motors].sort((a, b) => a.order - b.order).map((m) => `${testLetter(m.order)}${m.n}`).join(" ");
  it.each([
    [1, 1, "Quad X", "A1 B4 C2 D3"],
    [1, 0, "Quad +", "A3 B1 C4 D2"],
    [2, 1, "Hexa X", "A5 B1 C4 D6 E2 F3"],
    [3, 0, "Octa +", "A1 B3 C8 D4 E2 F6 G7 H5"],
    [3, 1, "Octa X", "A1 B3 C8 D4 E2 F6 G7 H5"],
    [5, 10, "Y6B", "A1 B2 C3 D4 E5 F6"],
    [5, 11, "Y6F", "A2 B5 C1 D4 E3 F6"],
    [5, 0, "Y6", "A5 B1 C6 D4 E2 F3"],
    [4, 1, "OctaQuad X", "A1 B6 C4 D7 E3 F8 G2 H5"],
  ])("%i/%i %s: %s", (cls, type, _name, expected) => {
    expect(lettersToMotors(cls, type)).toBe(expected);
  });

  it("Octa + spins and positions: Motor 2 at the back, Motor 3 front right", () => {
    const l = at(3, 0);
    const m = (n: number) => l.motors.find((x) => x.n === n)!;
    expect([where(m(2)), m(2).spin, m(2).order]).toEqual(["back", "cw", 5]);
    expect([where(m(3)), m(3).spin, m(3).order]).toEqual(["front right", "ccw", 2]);
  });

  it("Quad +: motor 3 at the front", () => {
    const m3 = at(1, 0).motors.find((m) => m.n === 3)!;
    expect([m3.x, m3.y, m3.order, m3.spin]).toEqual([0, 1, 1, "cw"]);
  });

  it("every layout: one motor per test letter, A..n, each inside the drawing", () => {
    const frames: [number, number][] = [];
    for (const cls of [1, 2, 3, 4, 5, 7, 12, 14]) for (let t = 0; t <= 21; t++) if (frameLayout(cls, t)) frames.push([cls, t]);
    expect(frames.length).toBeGreaterThan(35);
    for (const [cls, t] of frames) {
      const l = at(cls, t);
      const orders = l.motors.map((m) => m.order).sort((a, b) => a - b);
      // Tri: test C is its tail servo.
      const expected = cls === 7 ? [1, 2, 4] : orders.map((_, i) => i + 1);
      expect(orders, `${l.name}`).toEqual(expected);
      for (const m of l.motors) expect(Math.hypot(m.x, m.y), `${l.name} M${m.n}`).toBeLessThanOrEqual(1.001);
    }
  });

  it("A is the first motor clockwise from the nose on the regular frames", () => {
    for (const [cls, t] of [[1, 1], [1, 0], [2, 0], [2, 1], [3, 0], [3, 1], [14, 0], [14, 1]]) {
      const l = at(cls, t);
      const heading = (m: { x: number; y: number }) => (Math.atan2(m.x, m.y) * 180) / Math.PI;
      const norm = (d: number) => (d + 360) % 360;
      const sorted = [...l.motors].sort((a, b) => a.order - b.order).map((m) => norm(heading(m)));
      expect([...sorted].sort((a, b) => a - b), l.name).toEqual(sorted);
    }
  });

  it("no diagram for frames it doesn't know; Y6 types other than B / F are the original Y6", () => {
    expect(frameLayout(1, 4)).toBeNull(); // V-tail
    expect(frameLayout(6, 0)).toBeNull(); // heli
    expect(frameLayout(undefined, 1)).toBeNull();
    expect(frameLayout(5, 1)?.name).toBe("Y6");
    expect(frameLayout(5, 10)?.name).toBe("Y6B");
  });
});

describe("which parameters", () => {
  it("Copter's FRAME_ ones, a QuadPlane's Q_ ones, none for a plain plane", () => {
    const p = (o: Record<string, number>) => (n: string) => o[n];
    expect(frameParams(p({ FRAME_CLASS: 1 }))).toEqual({ cls: "FRAME_CLASS", type: "FRAME_TYPE" });
    expect(frameParams(p({ Q_ENABLE: 1, Q_FRAME_CLASS: 1 }))).toEqual({ cls: "Q_FRAME_CLASS", type: "Q_FRAME_TYPE" });
    expect(frameParams(p({ Q_ENABLE: 0, Q_FRAME_CLASS: 1 }))).toBeNull();
    expect(frameParams(p({}))).toBeNull();
  });

  it("without a diagram, counts the outputs set to a motor", () => {
    const p = { SERVO1_FUNCTION: 33, SERVO2_FUNCTION: 34, SERVO3_FUNCTION: 1, SERVO9_FUNCTION: 82 } as Record<string, number>;
    expect(motorCount(null, (n) => p[n])).toBe(3);
    expect(motorCount(frameLayout(2, 1), () => undefined)).toBe(6);
  });
});
