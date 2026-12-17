import { describe, expect, it } from "vitest";
import type { VehicleState } from "../../core/types";
import { Motion } from "./motion";

const state = (o: Partial<VehicleState>) =>
  ({
    hasPosition: true,
    lat: 36,
    lon: -112,
    altMsl: 2000,
    velocityNed: [10, 0, 0],
    roll: 0,
    pitch: 0,
    yaw: 0,
    rollRate: 0,
    pitchRate: 0,
    yawRate: 0,
    ...o,
  }) as VehicleState;

describe("Motion", () => {
  it("has no pose before a position", () => {
    const m = new Motion();
    m.update(state({ hasPosition: false }), 0);
    expect(m.at(0)).toBeNull();
  });

  it("carries the position on with the velocity, at most a second", () => {
    const m = new Motion();
    m.update(state({}), 0);
    expect((m.at(500)!.lat - 36) * 111_320).toBeCloseTo(5, 3);
    expect((m.at(5000)!.lat - 36) * 111_320).toBeCloseTo(10, 3);
  });

  it("carries the attitude on with the body rates", () => {
    const m = new Motion();
    m.update(state({ rollRate: 20, yawRate: 10 }), 0);
    const p = m.at(500)!;
    expect(p.roll).toBeCloseTo(10, 6);
    expect(p.yaw).toBeCloseTo(5, 6);
  });

  it("fades a new message in instead of jumping", () => {
    const m = new Motion();
    m.update(state({ velocityNed: [0, 0, 0] }), 0);
    // The next message says 20 m further north: at first the pose is where it was, then it follows.
    m.update(state({ lat: 36 + 20 / 111_320, velocityNed: [0, 0, 0] }), 250);
    expect((m.at(250)!.lat - 36) * 111_320).toBeCloseTo(0, 3);
    const mid = (m.at(400)!.lat - 36) * 111_320;
    expect(mid).toBeGreaterThan(5);
    expect(mid).toBeLessThan(15);
    expect((m.at(600)!.lat - 36) * 111_320).toBeCloseTo(20, 3);
  });

  it("takes new rates or velocity with the same angles or position", () => {
    const m = new Motion();
    m.update(state({ velocityNed: [0, 0, 0] }), 0);
    m.update(state({ yawRate: 10, velocityNed: [10, 0, 0] }), 100);
    const p = m.at(600)!;
    expect(p.yaw).toBeCloseTo(5, 6);
    expect((p.lat - 36) * 111_320).toBeCloseTo(5, 3);
  });

  it("starts a new correction from where the vehicle is drawn", () => {
    const m = new Motion();
    m.update(state({ velocityNed: [0, 0, 0] }), 0);
    m.update(state({ lat: 36 + 20 / 111_320, velocityNed: [0, 0, 0] }), 250);
    const before = m.at(400)!.lat;
    // Another message mid-fade: the vehicle stays where it was drawn, no jump.
    m.update(state({ lat: 36 + 21 / 111_320, velocityNed: [0, 0, 0] }), 400);
    expect((m.at(400)!.lat - before) * 111_320).toBeCloseTo(0, 6);
  });

  it("fades across the antimeridian the short way, without a jump", () => {
    const m = new Motion();
    m.update(state({ lon: 179.9999, velocityNed: [0, 0, 0] }), 0);
    m.update(state({ lon: -179.9999, velocityNed: [0, 0, 0] }), 250);
    // ~18 m apart, not a world: faded in from where it was drawn.
    expect(m.at(250)!.lon).toBeCloseTo(179.9999, 6);
    expect(Math.abs(m.at(600)!.lon)).toBeCloseTo(179.9999, 6);
  });

  it("keeps the angles near straight up instead of carrying them on", () => {
    const m = new Motion();
    m.update(state({ pitch: 89, rollRate: 30, yawRate: 30 }), 0);
    const p = m.at(500)!;
    expect([p.roll, p.pitch, p.yaw]).toEqual([0, 89, 0]);
  });

  it("jumps to a far position (a new vehicle, a reposition)", () => {
    const m = new Motion();
    m.update(state({}), 0);
    m.update(state({ lat: 37 }), 250);
    expect(m.at(250)!.lat).toBeCloseTo(37, 9);
  });

  it("a log played fast: carried on at its pace, a correction faded as fast", () => {
    const m = new Motion();
    m.setRate(25, 0);
    m.update(state({}), 0);
    // 10 m/s north, 25 s of flight a second: 40 ms later it has flown 10 m.
    expect((m.at(40)!.lat - 36) * 111_320).toBeCloseTo(10, 3);
    // The next sample (40 ms later, 10 m on, turned east): followed within a few frames, not
    // 300 ms (by then, at 25×, the vehicle is 7.5 s further on).
    m.update(state({ lat: 36 + 10 / 111_320, velocityNed: [0, 10, 0] }), 40);
    const p = m.at(60)!;
    expect((p.lat - 36) * 111_320).toBeCloseTo(10, 3);
    expect((p.lon + 112) * 111_320 * Math.cos(36 * (Math.PI / 180))).toBeCloseTo(5, 1);
  });

  it("paused, the vehicle stays where it was drawn (not pulled back, not carried on)", () => {
    const m = new Motion();
    m.update(state({}), 0);
    m.setRate(0, 500); // carried 5 m on by then
    expect((m.at(500)!.lat - 36) * 111_320).toBeCloseTo(5, 3);
    expect((m.at(3000)!.lat - 36) * 111_320).toBeCloseTo(5, 3);
    m.setRate(1, 3000); // playing again: on from there
    expect((m.at(3200)!.lat - 36) * 111_320).toBeCloseTo(7, 3);
  });
});
