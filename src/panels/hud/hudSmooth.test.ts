import { describe, expect, it } from "vitest";
import { AttitudeSmoother, BLEND_MS, FlightPathSmoother } from "./hudSmooth";

describe("AttitudeSmoother", () => {
  it("shows the first attitude at once, then glides to each new one", () => {
    const s = new AttitudeSmoother();
    expect(s.update({ roll: 0, pitch: 0, heading: 90 }, 0)).toEqual({ roll: 0, pitch: 0, heading: 90 });
    const early = s.update({ roll: 20, pitch: 10, heading: 100 }, 16);
    expect(early.roll).toBeGreaterThan(0);
    expect(early.roll).toBeLessThan(10);
    expect(early.pitch).toBeLessThan(5);
    expect(s.settling).toBe(true);
    const late = s.update({ roll: 20, pitch: 10, heading: 100 }, 16 + BLEND_MS);
    // About 95% of the way after BLEND_MS.
    expect(late.roll).toBeGreaterThan(19);
    expect(late.pitch).toBeGreaterThan(9.5);
    expect(late.heading).toBeGreaterThan(99.5);
  });

  it("goes the short way round north and through inverted", () => {
    const s = new AttitudeSmoother();
    s.update({ roll: 175, pitch: 0, heading: 355 }, 0);
    const a = s.update({ roll: -175, pitch: 0, heading: 5 }, 50);
    expect(Math.abs(a.roll)).toBeGreaterThan(175);
    expect(a.heading < 5 || a.heading > 355).toBe(true);
  });

  it("starts again after a reset", () => {
    const s = new AttitudeSmoother();
    s.update({ roll: 0, pitch: 0, heading: 0 }, 0);
    s.reset();
    expect(s.update({ roll: 30, pitch: 5, heading: 200 }, 16)).toEqual({ roll: 30, pitch: 5, heading: 200 });
  });
});

describe("FlightPathSmoother", () => {
  it("gives the course against the heading drawn", () => {
    const s = new FlightPathSmoother();
    // Drift 10° against the vehicle's heading 90, drawn against a smoothed heading of 85.
    expect(s.update({ course: 100, angle: 0 }, 90, 0, 1, 85)!.course).toBe(95);
  });

  it("shows the first value at once, then fades a change in over BLEND_MS", () => {
    const s = new FlightPathSmoother();
    expect(s.update({ course: 90, angle: 0 }, 90, 0)).toEqual({ course: 90, angle: 0 });
    expect(s.settling).toBe(false);
    // A 10° jump in drift and angle: part way after one frame, nearly there after BLEND_MS.
    const early = s.update({ course: 100, angle: 10 }, 90, 16)!;
    expect(early.course).toBeGreaterThan(90);
    expect(early.course).toBeLessThan(95);
    expect(early.angle).toBeLessThan(5);
    expect(s.settling).toBe(true);
    const late = s.update({ course: 100, angle: 10 }, 90, 16 + BLEND_MS)!;
    expect(late.course).toBeCloseTo(100, 0);
    expect(late.angle).toBeCloseTo(10, 0);
  });

  it("follows the heading at once: only the drift is smoothed", () => {
    const s = new FlightPathSmoother();
    s.update({ course: 90, angle: 0 }, 90, 0);
    // The vehicle turned 20° with its velocity: no drift change, nothing to fade.
    expect(s.update({ course: 110, angle: 0 }, 110, 16)!.course).toBeCloseTo(110, 6);
  });

  it("goes the short way round north", () => {
    const s = new FlightPathSmoother();
    s.update({ course: 355, angle: 0 }, 0, 0);
    const c = s.update({ course: 5, angle: 0 }, 0, 50)!.course;
    expect(c < 5 || c > 355).toBe(true);
  });

  it("fades as fast as a log plays, and starts again after a gap", () => {
    const fast = new FlightPathSmoother();
    fast.update({ course: 0, angle: 0 }, 0, 0, 10);
    expect(fast.update({ course: 0, angle: 10 }, 0, 50, 10)!.angle).toBeGreaterThan(9.9);
    const s = new FlightPathSmoother();
    s.update({ course: 0, angle: 0 }, 0, 0);
    expect(s.update(null, 0, 16)).toBeNull();
    expect(s.update({ course: 0, angle: 8 }, 0, 32)!.angle).toBe(8);
  });
});
