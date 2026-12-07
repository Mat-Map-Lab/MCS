import { describe, expect, it } from "vitest";
import { type Pt, boxOutline, pointInPolygon } from "./areaSelect";

describe("area select outlines", () => {
  it("a box contains the points inside it, whichever way it was dragged", () => {
    const box = boxOutline([100, 80], [20, 10]);
    expect(pointInPolygon([50, 50], box)).toBe(true);
    expect(pointInPolygon([150, 50], box)).toBe(false);
    expect(pointInPolygon([50, 5], box)).toBe(false);
  });

  it("a lasso follows its shape: not the gap of a U", () => {
    const u: Pt[] = [[0, 0], [30, 0], [30, 70], [70, 70], [70, 0], [100, 0], [100, 100], [0, 100]];
    expect(pointInPolygon([15, 50], u)).toBe(true);
    expect(pointInPolygon([50, 30], u)).toBe(false);
    expect(pointInPolygon([50, 85], u)).toBe(true);
  });
});
