import { describe, expect, it } from "vitest";
import { flightPathOffset } from "./hudWidgets";

const level = { course: 90, heading: 90, climb: 0, groundspeed: 20, pitch: 0, roll: 0 };
const ppd = 10;

describe("flight path marker", () => {
  it("sits on the boresight when flying straight where the nose points", () => {
    const at = flightPathOffset(level, ppd)!;
    expect(at.x).toBeCloseTo(0);
    expect(at.y).toBeCloseTo(0);
  });

  it("drifts toward the course and sits on the horizon in level flight", () => {
    // Nose 3° up but not climbing: the marker is 3° below center (on the horizon).
    const at = flightPathOffset({ ...level, course: 98, pitch: 3 }, ppd)!;
    expect(at.x).toBeCloseTo(80);
    expect(at.y).toBeCloseTo(30);
  });

  it("drift wraps through north", () => {
    expect(flightPathOffset({ ...level, heading: 355, course: 5 }, ppd)!.x).toBeCloseTo(100);
  });

  it("is above center while climbing steeper than the nose, and rolls with the horizon", () => {
    const climb = { ...level, climb: 20 * Math.tan((5 * Math.PI) / 180) }; // 5° path, nose level
    expect(flightPathOffset(climb, ppd)!.y).toBeCloseTo(-50);
    // Banked 90° right, "up" in the horizon's frame is screen left.
    const banked = flightPathOffset({ ...climb, roll: 90 }, ppd)!;
    expect(banked.x).toBeCloseTo(-50);
    expect(banked.y).toBeCloseTo(0);
  });

  it("stays on the HUD for large drift, and is hidden without a course", () => {
    expect(flightPathOffset({ ...level, course: 180 }, ppd)!.x).toBeCloseTo(200);
    expect(flightPathOffset({ ...level, course: null }, ppd)).toBeNull();
  });
});
