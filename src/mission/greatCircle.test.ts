import { describe, expect, it } from "vitest";
import { alongLine } from "./greatCircle";

describe("alongLine", () => {
  it("a line of just its two ends (a short leg): the point between them, not an end", () => {
    const p = alongLine([[-87, 40], [-87, 40.001]], 0.5)!;
    expect(p.at[0]).toBe(-87);
    expect(p.at[1]).toBeCloseTo(40.0005, 9);
    expect(p.heading).toBeCloseTo(0, 6);
    expect(alongLine([[-87, 40], [-87, 40.001]], 0.8)!.at[1]).toBeCloseTo(40.0008, 9);
  });

  it("goes by length, across the points, with the heading of the segment it is on", () => {
    // East 1 unit (at the equator), then north 3: the middle is on the second segment.
    const p = alongLine([[0, 0], [1, 0], [1, 3]], 0.5)!;
    expect(p.at[0]).toBeCloseTo(1, 9);
    expect(p.at[1]).toBeCloseTo(1, 9);
    expect(p.heading).toBeCloseTo(0, 6);
    expect(alongLine([[0, 0], [1, 0], [1, 3]], 0.1)!.heading).toBeCloseTo(90, 6);
  });

  it("continuous longitudes past 180 stay on the line", () => {
    const p = alongLine([[179.99, 0], [180.01, 0]], 0.5)!;
    expect(p.at[0]).toBeCloseTo(180, 9);
  });

  it("no length (a jump back to the waypoint it is at): null", () => {
    expect(alongLine([[-87, 40]], 0.5)).toBeNull();
    expect(alongLine([[-87, 40], [-87, 40]], 0.5)).toBeNull();
  });
});
