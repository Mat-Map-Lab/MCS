// Unit test: Terrain waypoints are marked, with one caution toast, only while a connected vehicle
// has its terrain system off (Plane: TERRAIN_ENABLE 0; Copter: and no rangefinder) and the
// mission has a Terrain waypoint. Unknown parameters (not read, or PX4) leave it off.
import { afterEach, describe, expect, it } from "vitest";
import { singleParamStore } from "../vehicle/paramStore";
import { vehicleStore } from "../core/telemetry";
import type { MissionItem } from "../core/types";
import { vehicle } from "../test/harness";
import { COPTER, PLANE } from "./catalog";
import { planStore } from "./planStore";
import { hasTerrainWaypoint, startTerrainOffWatch, terrainOffFor, terrainOffStore } from "./terrainOff";

const wp = (frame: number): MissionItem => ({
  command: 16, frame, param1: 0, param2: 0, param3: 0, param4: 0, x: 40, y: -87, z: 100, autocontinue: true,
});
const values = (o: Record<string, number>) => (n: string) => o[n];

afterEach(() => {
  vehicleStore.set(null);
  singleParamStore.set({ sysid: null, values: new Map() });
  planStore.set({ ...planStore.get(), items: [] });
  document.querySelectorAll(".toast").forEach((t) => t.remove());
});

describe("terrainOffFor", () => {
  it("Plane: TERRAIN_ENABLE 0 only", () => {
    expect(terrainOffFor(PLANE, values({ TERRAIN_ENABLE: 0 }))?.plane).toBe(true);
    expect(terrainOffFor(PLANE, values({ TERRAIN_ENABLE: 1 }))).toBeNull();
    expect(terrainOffFor(PLANE, values({}))).toBeNull(); // not read yet
  });

  it("Copter: only with no rangefinder either", () => {
    expect(terrainOffFor(COPTER, values({ TERRAIN_ENABLE: 0, WPNAV_RFND_USE: 0 }))?.plane).toBe(false);
    expect(terrainOffFor(COPTER, values({ TERRAIN_ENABLE: 0, WPNAV_RFND_USE: 1 }))).toBeNull();
    expect(terrainOffFor(COPTER, values({ TERRAIN_ENABLE: 0 }))).toBeNull(); // PX4: no such parameters
  });

  it("only positioned Terrain items count", () => {
    expect(hasTerrainWaypoint([wp(3), wp(0)])).toBe(false);
    expect(hasTerrainWaypoint([wp(3), wp(10)])).toBe(true);
    expect(hasTerrainWaypoint([{ ...wp(10), x: 0, y: 0 }])).toBe(false);
  });
});

describe("startTerrainOffWatch", () => {
  it("marks while connected with TERRAIN_ENABLE 0 and a Terrain waypoint, toasting once", () => {
    startTerrainOffWatch();
    planStore.set({ ...planStore.get(), items: [wp(3)] as never });
    vehicleStore.set(vehicle());
    singleParamStore.set({ sysid: 1, values: new Map([["TERRAIN_ENABLE", 0]]) });
    expect(terrainOffStore.get()).toBeNull(); // no Terrain waypoint yet

    planStore.set({ ...planStore.get(), items: [wp(3), wp(10)] as never });
    expect(terrainOffStore.get()?.plane).toBe(true);
    planStore.set({ ...planStore.get(), items: [wp(10), wp(10)] as never }); // another edit: no second toast
    expect(document.querySelectorAll(".toast")).toHaveLength(1);

    vehicleStore.set(vehicle({ connected: false }));
    expect(terrainOffStore.get()).toBeNull();
  });
});
