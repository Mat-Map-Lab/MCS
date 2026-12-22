// The PID loops offered for streaming: per firmware, limited to the GCS_PID_MASK bits that
// release documents and to the loops the vehicle has.
import { describe, expect, it } from "vitest";
import type { ParamMeta } from "../core/types";
import { loopOfSource, pidIds, pidLoops } from "./pidLoops";

/** A vehicle with GCS_PID_MASK (0) and these parameters (name or [name, value]; a name alone is 0). */
const has =
  (...params: (string | [string, number])[]) =>
  (n: string): number | undefined => {
    const all = new Map<string, number>([["GCS_PID_MASK", 0], ...params.map((p): [string, number] => (typeof p === "string" ? [p, 0] : p))]);
    return all.get(n);
  };
/** GCS_PID_MASK's docs listing these bits (as each release's dictionary does). */
const maskDocs = (bits: [number, string][]) => ({ bitmask: bits }) as unknown as ParamMeta;
const summary = (loops: ReturnType<typeof pidLoops>) => loops.map((l) => [l.id, l.bit, l.axis]);

describe("PID loops", () => {
  it("Copter and Sub: roll, pitch, yaw rate and vertical acceleration, bits 0-3 as axes 1-4", () => {
    const want = [
      ["roll", 0, 1],
      ["pitch", 1, 2],
      ["yaw", 2, 3],
      ["accz", 3, 4],
    ];
    expect(summary(pidLoops("ArduCopter", has()))).toEqual(want);
    expect(summary(pidLoops("ArduSub", has()))).toEqual(want);
  });

  it("Plane: AccZ only on a QuadPlane and only where the release documents bit 5 (4.7)", () => {
    expect(pidLoops("ArduPlane", has()).map((l) => l.id)).toEqual(["roll", "pitch", "yaw", "steer", "landing"]);
    expect(pidLoops("ArduPlane", has("Q_A_RAT_RLL_P")).map((l) => l.id)).toContain("accz");
    // Plane 4.6's docs: 0:Roll,1:Pitch,2:Yaw,3:Steering,4:Landing.
    const plane46 = maskDocs([
      [0, "Roll"],
      [1, "Pitch"],
      [2, "Yaw"],
      [3, "Steering"],
      [4, "Landing"],
    ]);
    expect(pidLoops("ArduPlane", has("Q_A_RAT_RLL_P"), plane46).map((l) => l.id)).not.toContain("accz");
    const accz = pidLoops("ArduPlane", has("Q_A_RAT_RLL_P")).find((l) => l.id === "accz")!;
    expect([accz.bit, accz.axis, accz.section]).toEqual([5, 4, "Q_P_pos"]);
  });

  it("Rover: throttle (speed) arrives as axis 4; velocity loops only where documented (not 4.1); balance, wheels and sail only when fitted", () => {
    // Every Rover has these parameters: off, the loops aren't offered.
    expect(summary(pidLoops("ArduRover", has(["FRAME_CLASS", 1], "ATC_BAL_P", "WRC_ENABLE", "SAIL_ENABLE")))).toEqual([
      ["steer", 0, 5],
      ["speed", 1, 4],
      ["velN", 6, 10],
      ["velE", 7, 11],
    ]);
    const rover41 = maskDocs([0, 1, 2, 3, 4, 5].map((b) => [b, ""]));
    expect(pidLoops("ArduRover", has(), rover41).map((l) => l.id)).toEqual(["steer", "speed"]);
    expect(pidLoops("ArduRover", has(["FRAME_CLASS", 3], ["WRC_ENABLE", 1], ["SAIL_ENABLE", 1])).map((l) => l.id)).toEqual([
      "steer",
      "speed",
      "pitch",
      "wheelL",
      "wheelR",
      "heel",
      "velN",
      "velE",
    ]);
  });

  it("desired / achieved get a unit only where measured: Copter rad/s shown as °/s, Plane and Rover as sent; Sub, AccZ and a QuadPlane's rate loops none", () => {
    const unit = (fw: Parameters<typeof pidLoops>[0], id: string, ...p: (string | [string, number])[]) =>
      pidLoops(fw, has(...p)).find((l) => l.id === id)?.unit;
    expect(unit("ArduCopter", "roll")).toEqual({ label: "°/s", scale: 180 / Math.PI });
    expect(unit("ArduCopter", "accz")).toBeUndefined();
    expect(unit("ArduSub", "roll")).toBeUndefined();
    expect(unit("ArduPlane", "pitch")).toEqual({ label: "°/s", scale: 1 });
    expect(unit("ArduPlane", "pitch", "Q_A_RAT_RLL_P")).toBeUndefined();
    expect(pidLoops("ArduPlane", has("Q_A_RAT_RLL_P")).find((l) => l.id === "roll")?.when).toMatch(/quadplane's rate PIDs/);
    expect([unit("ArduRover", "steer"), unit("ArduRover", "speed"), unit("ArduRover", "velE")]).toEqual([
      { label: "°/s", scale: 1 },
      { label: "m/s", scale: 1 },
      { label: "m/s", scale: 1 },
    ]);
  });

  it("none without GCS_PID_MASK, or on PX4", () => {
    expect(pidLoops("ArduCopter", () => undefined)).toEqual([]);
    expect(pidLoops("Px4", has())).toEqual([]);
  });

  it("a loop's values are its axis's PID_TUNING sources", () => {
    const [steer, speed] = pidLoops("ArduRover", has());
    expect(pidIds(speed)).toEqual({ response: ["pid4desired", "pid4achieved"], terms: ["pid4P", "pid4I", "pid4D", "pid4FF"] });
    expect(loopOfSource(pidLoops("ArduRover", has()), "pid5FF")).toBe(steer);
  });
});
