import { describe, expect, it } from "vitest";
import type { ExtraLines } from "../../mission/extraLines";
import { jumpLines3d } from "./jumpMarks3d";

describe("jumpLines3d", () => {
  // A jump from the second waypoint (at 200 m) back to the first (at 100 m).
  const line: [number, number][] = [
    [0.01, 0],
    [0.005, 0],
    [0, 0],
  ];
  const extra: ExtraLines = {
    jumpPts: new Map([[2, line]]),
    tangents: [],
    rtl: null,
    lines: [{ index: 2, pts: line }],
    labels: [{ pts: line, text: "3 ↪ 1 ×2", title: "DO_JUMP" }],
  };
  const pts: [number, number, number][] = [
    [0, 0, 100],
    [0.01, 0, 200],
  ];

  it("runs each line from its start's altitude to its end's", () => {
    const { lines } = jumpLines3d(extra, pts, "plan");
    expect(lines[0].map((p) => p[2])).toEqual([200, 150, 100]);
  });

  it("gives each label its middle, its arrowhead and a point past it", () => {
    const { points, marks } = jumpLines3d(extra, pts, "plan");
    expect(points).toHaveLength(3);
    expect(points[0][0]).toBeCloseTo(0.005, 4);
    expect(points[1][0]).toBeLessThan(points[0][0]); // toward the end
    expect(points[2][0]).toBeLessThan(points[1][0]);
    expect(marks).toEqual([{ text: "3 ↪ 1 ×2", title: "DO_JUMP", group: "plan" }]);
  });

  it("draws nothing before the mission's points are known", () => {
    expect(jumpLines3d(extra, [], "plan")).toEqual({ lines: [], points: [], marks: [] });
  });
});
