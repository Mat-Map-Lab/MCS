// Switching between a tab's 2D map and its 3D view keeps the place and the scale.
import { describe, expect, it } from "vitest";
import { Orbit } from "./orbit";
import { distOfZoom, seenGround, zoomOfDist } from "./viewLink";

describe("the scale of both views", () => {
  it("shows as much ground from the distance as the 2D map at its zoom", () => {
    // Zoom 15 on the equator: 2.39 m per pixel, so 1911 m over 800 px.
    const d = distOfZoom(15, 0, 800, 36.87);
    expect(2 * d * Math.tan((36.87 * Math.PI) / 360)).toBeCloseTo((800 * 40_075_016.686) / 512 / 2 ** 15, 3);
  });

  it("comes back to the same zoom", () => {
    for (const [zoom, lat] of [
      [10, 0],
      [15.3, 41.86],
      [19, -70],
    ])
      expect(zoomOfDist(distOfZoom(zoom, lat, 777, 36.87), lat, 777, 36.87)).toBeCloseTo(zoom, 9);
  });
});

describe("the ground in the middle of the view", () => {
  // Looking north and down at 45°, from 1000 m up at the equator.
  const camera: [number, number, number] = [0, 0, 1000];
  const m = (north: number) => north / 111_320;
  it("is the pivot when that is on the ground, and farther on when the ground there is lower", () => {
    expect(seenGround(camera, [0, m(1000), 0], () => 0)![1]).toBeCloseTo(m(1000), 6);
    expect(seenGround(camera, [0, m(500), 500], () => 0)![1]).toBeCloseTo(m(1000), 6);
    // A ridge before the pivot hides it.
    expect(seenGround(camera, [0, m(1000), 0], (_, lat) => (lat > m(300) ? 700 : 0))![1]).toBeCloseTo(m(300), 5);
  });
  it("is nowhere in the sky or before the terrain has loaded", () => {
    expect(seenGround(camera, [0, m(1000), 1000], () => 0)).toBeNull();
    expect(seenGround(camera, [0, m(1000), 0], () => null)).toBeNull();
  });
});

describe("the camera taking over a place", () => {
  it("is there at once, without a glide, and keeps the turn it is given", () => {
    const o = new Orbit();
    o.step(16, 0, [10, 10, 0]); // was at the vehicle
    o.place({ fixed: [-87.6, 41.86, 180], dist: 2500, bearing: 40, pitch: 30 });
    o.start(270); // the vehicle's heading doesn't turn it
    const at = o.step(16, 16, [10, 10, 0])!;
    expect(at.pivot).toEqual([-87.6, 41.86, 180]);
    expect([o.dist, o.bearing, o.pitch]).toEqual([expect.closeTo(2500, 6), 40, 30]);
    expect(o.following).toBe(false);
  });
});
