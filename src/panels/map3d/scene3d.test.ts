import { describe, expect, it } from "vitest";
import { behindCamera } from "./scene3d";

// Points: x east, y south, z up (height from sea level); the camera at x = y = 0, height 100.
describe("behindCamera", () => {
  const north = { yaw: 0, pitch: 0 };

  it("drops the newest points ahead of the camera", () => {
    const pts: [number, number, number][] = [[0, 30, 100], [0, 10, 100], [0, -2, 100]];
    expect(behindCamera(pts, north, 100)).toEqual([[0, 30, 100], [0, 10, 100]]);
  });

  it("keeps older points ahead once a newer one is behind (a loiter)", () => {
    const pts: [number, number, number][] = [[0, -50, 100], [20, 0, 100], [0, 5, 100]];
    expect(behindCamera(pts, north, 100)).toEqual(pts);
  });

  it("measures heights from the camera, not from sea level", () => {
    // Pitched down 45°: a point level with the camera just behind it stays, one below ahead goes.
    const down = { yaw: 0, pitch: -45 };
    expect(behindCamera([[0, 1, 100]], down, 100)).toEqual([[0, 1, 100]]);
    expect(behindCamera([[0, 0, 90]], down, 100)).toEqual([]);
  });
});
