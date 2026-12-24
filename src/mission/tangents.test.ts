// Unit test: legs out of an exit-tangent loiter leave the loiter circle on the side it is flown, at a point where
// the line to the next waypoint is tangent to the circle.
import { beforeAll, describe, expect, it } from "vitest";
import { distanceM } from "../core/fields";
import type { MissionItem } from "../core/types";
import { PLANE, catalogStore } from "./catalog";
import { bearingDeg, missionPath } from "./geo";
import { missionRadii } from "./radii";
import { drawnLegs } from "./tangents";

const item = (command: number, lat: number, lon: number, p: Partial<MissionItem> = {}): MissionItem => ({
  command,
  frame: 3,
  param1: 0,
  param2: 0,
  param3: 0,
  param4: 0,
  x: lat,
  y: lon,
  z: 100,
  autocontinue: true,
  ...p,
});
const LOITER_TURNS = 18;
const WAYPOINT = 16;

// The two commands used, as mission_commands.rs defines them (the catalog comes from Rust).
beforeAll(() => {
  const pm = (field: string, slot: 1 | 2 | 3 | 4) => ({ field, slot, vehicles: PLANE, choices: [] });
  const cmd = (id: number, params: ReturnType<typeof pm>[]) => ({
    id,
    name: String(id),
    description: "",
    kind: "mission" as const,
    vehicles: PLANE,
    hasLocation: true,
    hasAlt: true,
    params,
  });
  catalogStore.set({
    fields: [],
    commands: [cmd(WAYPOINT, []), cmd(LOITER_TURNS, [pm("turns", 1), pm("radius", 3), pm("exitTangent", 4)])],
  });
});

const legs = (items: MissionItem[]) =>
  drawnLegs(
    missionPath(null, items),
    items,
    PLANE,
    missionRadii(items, PLANE, () => undefined),
  );

describe("drawnLegs", () => {
  // Loiter at 41.86, -87.6; next waypoint ~1.1 km due north.
  const next = item(WAYPOINT, 41.87, -87.6);

  it("starts at the loiter's center when Exit tangent is off", () => {
    expect(legs([item(LOITER_TURNS, 41.86, -87.6, { param3: 100 }), next])).toEqual([
      { a: { index: 0, lat: 41.86, lon: -87.6 }, b: { index: 1, lat: 41.87, lon: -87.6 } },
    ]);
  });

  it("leaves a clockwise circle on its west side, counter-clockwise on its east, tangent to the circle", () => {
    for (const [radius, west] of [
      [100, true],
      [-100, false],
    ] as const) {
      const [{ a, b }] = legs([item(LOITER_TURNS, 41.86, -87.6, { param3: radius, param4: 1 }), next]);
      expect(a.index).toBe(0);
      expect(b).toEqual({ index: 1, lat: 41.87, lon: -87.6 });
      const { lat, lon } = a;
      expect(distanceM(41.86, -87.6, lat, lon)).toBeCloseTo(100, 0);
      expect(lon < -87.6).toBe(west);
      // Tangent: the radius to the exit point is at right angles to the line onward.
      const radial = bearingDeg(41.86, -87.6, lat, lon);
      const onward = bearingDeg(lat, lon, 41.87, -87.6);
      expect(Math.abs(((onward - radial + 540) % 360) - 180)).toBeCloseTo(90, 0);
    }
  });

  it("starts at the center when the next waypoint is inside the circle; no leg when there is none", () => {
    expect(legs([item(LOITER_TURNS, 41.86, -87.6, { param3: 2000, param4: 1 }), next])[0].a).toEqual({ index: 0, lat: 41.86, lon: -87.6 });
    expect(legs([item(LOITER_TURNS, 41.86, -87.6, { param3: 100, param4: 1 })])).toEqual([]);
  });

  it("after a DO_JUMP, runs on the tangent toward the waypoint flown to once its repeats are spent", () => {
    const loiter = item(LOITER_TURNS, 41.86, -87.6, { param3: 100, param4: 1 });
    const jump = item(177, 0, 0, { param1: 1, param2: 2 });
    const out = legs([item(WAYPOINT, 41.85, -87.6), loiter, jump, next]);
    expect(out[1].b.index).toBe(3);
    expect(out[1].a.lon).toBeLessThan(-87.6);
  });
});
