// Unit test: exit-tangent lines leave the loiter circle on the side it is flown, at a point where
// the line to the next waypoint is tangent to the circle.
import { beforeAll, describe, expect, it } from "vitest";
import { distanceM } from "../core/fields";
import type { MissionItem } from "../core/types";
import { PLANE, catalogueStore } from "./catalogue";
import { bearingDeg } from "./geo";
import { missionRadii } from "./radii";
import { missionTangents } from "./tangents";

const item = (command: number, lat: number, lon: number, p: Partial<MissionItem> = {}): MissionItem => ({
  command, frame: 3, param1: 0, param2: 0, param3: 0, param4: 0, x: lat, y: lon, z: 100, autocontinue: true, ...p,
});
const LOITER_TURNS = 18;
const WAYPOINT = 16;

// The two commands used, as mission_commands.rs defines them (the catalogue comes from Rust).
beforeAll(() => {
  const pm = (field: string, slot: 1 | 2 | 3 | 4) => ({ field, slot, vehicles: PLANE, choices: [] });
  const cmd = (id: number, params: ReturnType<typeof pm>[]) => ({
    id, name: String(id), description: "", kind: "mission" as const, vehicles: PLANE, hasLocation: true, hasAlt: true, params,
  });
  catalogueStore.set({
    fields: [],
    commands: [cmd(WAYPOINT, []), cmd(LOITER_TURNS, [pm("turns", 1), pm("radius", 3), pm("exitTangent", 4)])],
  });
});

const tangents = (items: MissionItem[]) => missionTangents(items, PLANE, missionRadii(items, PLANE, () => undefined));

describe("missionTangents", () => {
  // Loiter at 41.86, -87.6; next waypoint ~1.1 km due north.
  const next = item(WAYPOINT, 41.87, -87.6);

  it("draws nothing when Exit tangent is off", () => {
    expect(tangents([item(LOITER_TURNS, 41.86, -87.6, { param3: 100 }), next])).toEqual([]);
  });

  it("leaves a clockwise circle on its west side, counter-clockwise on its east, tangent to the circle", () => {
    for (const [radius, west] of [[100, true], [-100, false]] as const) {
      const [t] = tangents([item(LOITER_TURNS, 41.86, -87.6, { param3: radius, param4: 1 }), next]);
      expect(t.index).toBe(0);
      expect(t.to).toEqual([-87.6, 41.87]);
      const [lon, lat] = t.from;
      expect(distanceM(41.86, -87.6, lat, lon)).toBeCloseTo(100, 0);
      expect(lon < -87.6).toBe(west);
      // Tangent: the radius to the exit point is at right angles to the line onward.
      const radial = bearingDeg(41.86, -87.6, lat, lon);
      const onward = bearingDeg(lat, lon, 41.87, -87.6);
      expect(Math.abs(((onward - radial + 540) % 360) - 180)).toBeCloseTo(90, 0);
    }
  });

  it("draws nothing when the next waypoint is inside the circle or there is none", () => {
    expect(tangents([item(LOITER_TURNS, 41.86, -87.6, { param3: 2000, param4: 1 }), next])).toEqual([]);
    expect(tangents([item(LOITER_TURNS, 41.86, -87.6, { param3: 100, param4: 1 })])).toEqual([]);
  });
});
