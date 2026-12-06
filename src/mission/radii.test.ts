// Unit test: loiter circles run the way they are flown (the maps put direction chevrons along
// the ring in the order of its points).
import { describe, expect, it } from "vitest";
import { circleRing } from "./radii";

/** Signed area of a [lon, lat] ring (shoelace): positive = counter-clockwise on the map. */
const area = (ring: [number, number][]) =>
  ring.slice(1).reduce((a, [x, y], i) => a + (ring[i][0] * y - x * ring[i][1]), 0) / 2;

describe("circleRing", () => {
  it("runs clockwise by default and counter-clockwise when asked", () => {
    expect(area(circleRing(-35.36, 149.16, 100))).toBeLessThan(0);
    expect(area(circleRing(-35.36, 149.16, 100, "ccw"))).toBeGreaterThan(0);
  });

  it("stays closed with the asked number of segments", () => {
    const ring = circleRing(10, 20, 50, "ccw", 16);
    expect(ring).toHaveLength(17);
    expect(ring[0]).toEqual(ring[16]);
  });
});
