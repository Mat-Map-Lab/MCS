// Unit test: a mission field left at 0 falls back to the vehicle's parameter (ArduPlane loiter
// radius → WP_LOITER_RAD, acceptance radius → WP_RADIUS), drawn from the full parameter list or,
// when that wasn't read, from the parameters read one by one on connect.
import { afterEach, beforeAll, describe, expect, it } from "vitest";
import { autopilotParamValue, paramStore, singleParamStore } from "../vehicle/paramStore";
import { vehicleStore } from "../core/telemetry";
import type { MissionItem, VehicleState } from "../core/types";
import { COPTER, PLANE, catalogStore } from "./catalog";
import { fallbackParam, fallbackParams, fieldFallback, loiterTimeRadiusMisleads, radiusIgnored } from "./fallbacks";
import { missionRadii } from "./radii";

const WAYPOINT = 16;
const LOITER_TURNS = 18;
const LOITER_TIME = 19;
const EXCLUSION_CIRCLE = 5004;
const item = (command: number, p: Partial<MissionItem> = {}): MissionItem => ({
  command,
  frame: 3,
  param1: 0,
  param2: 0,
  param3: 0,
  param4: 0,
  x: 41.86,
  y: -87.6,
  z: 100,
  autocontinue: true,
  ...p,
});

// The commands used, as mission_commands.rs defines them (the catalog comes from Rust).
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
    commands: [
      cmd(WAYPOINT, [pm("acceptRadius", 2)]),
      cmd(LOITER_TURNS, [pm("turns", 1), pm("radius", 3)]),
      cmd(LOITER_TIME, [pm("hold", 1), pm("radius", 3)]),
    ],
  });
});

const empty = { ...paramStore.get() };
afterEach(() => {
  paramStore.set(empty);
  singleParamStore.set({ sysid: null, values: new Map() });
  vehicleStore.set(null);
});

describe("fallbackParam", () => {
  it("maps a plane's loiter radius and acceptance radius to their parameters only", () => {
    expect(fallbackParam(LOITER_TURNS, "radius", PLANE)).toBe("WP_LOITER_RAD");
    expect(fallbackParam(WAYPOINT, "acceptRadius", PLANE)).toBe("WP_RADIUS");
    expect(fallbackParam(EXCLUSION_CIRCLE, "radius", PLANE)).toBeUndefined(); // a fence circle's 0 is just 0
    expect(fallbackParam(LOITER_TURNS, "radius", COPTER)).toBeUndefined();
    expect(fallbackParams(PLANE).sort()).toEqual([
      "AIRSPEED_CRUISE",
      "ALT_HOLD_RTL",
      "ALT_SLOPE_MIN",
      "RALLY_INCL_HOME",
      "RALLY_LIMIT_KM",
      "TECS_CLMB_MAX",
      "TECS_SINK_MAX",
      "TERRAIN_ENABLE",
      "TRIM_ARSPD_CM",
      "WP_LOITER_RAD",
      "WP_RADIUS",
    ]);
    expect(fallbackParams(COPTER).sort()).toEqual(
      expect.arrayContaining([
        "RALLY_INCL_HOME",
        "RALLY_LIMIT_KM",
        "RTL_ALT",
        "RTL_ALT_M",
        "RTL_ALT_TYPE",
        "RTL_CLIMB_MIN",
        "RTL_CLIMB_MIN_M",
        "RTL_CONE_SLOPE",
        "TERRAIN_ENABLE",
        "WPNAV_RFND_USE",
      ]),
    );
  });
});

describe("fieldFallback", () => {
  const LAND = 21;
  const TAKEOFF = 22;
  const none = () => undefined;
  const home = item(0, { z: 180 });

  it("a plane's takeoff pitch of 0 is ArduPlane's 4°", () => {
    expect(fieldFallback([item(TAKEOFF)], 0, home, "takeoffPitch", PLANE, none)?.value).toBe(4);
    expect(fieldFallback([item(TAKEOFF)], 0, home, "takeoffPitch", COPTER, none)).toBeUndefined();
  });

  it("a land's abort altitude of 0 is the takeoff before it (above home), else 30 m", () => {
    const rel = [item(TAKEOFF, { z: 60 }), item(WAYPOINT), item(LAND)];
    expect(fieldFallback(rel, 2, home, "abortAlt", PLANE, none)?.value).toBe(60);
    const abs = [item(TAKEOFF, { frame: 0, z: 250 }), item(LAND)];
    expect(fieldFallback(abs, 1, home, "abortAlt", PLANE, none)?.value).toBe(70);
    expect(fieldFallback([item(WAYPOINT), item(LAND)], 1, home, "abortAlt", PLANE, none)?.value).toBe(30);
    expect(fieldFallback([item(LAND), item(TAKEOFF, { z: 60 })], 0, home, "abortAlt", PLANE, none)?.value).toBe(30); // only one before it
  });

  it("a parameter fallback uses the parameter's value, or its default (assumed) until it is read", () => {
    expect(fieldFallback([item(LOITER_TURNS)], 0, home, "radius", PLANE, none)).toEqual({
      value: 60,
      source: "WP_LOITER_RAD's default (60), assumed until the vehicle's is read",
    });
    expect(fieldFallback([item(WAYPOINT)], 0, home, "acceptRadius", PLANE, none)).toBeUndefined(); // no default assumed
    expect(fieldFallback([item(LOITER_TURNS)], 0, home, "radius", PLANE, () => -80)).toEqual({ value: -80, source: "the vehicle's WP_LOITER_RAD (-80)" });
  });
});

describe("missionRadii with a 0 radius", () => {
  const params: Record<string, number> = { WP_LOITER_RAD: -80, WP_RADIUS: 30 };
  it("draws the parameter's circle, its sign giving the direction", () => {
    const circles = missionRadii([item(LOITER_TURNS, { param1: 2 }), item(WAYPOINT)], PLANE, (n) => params[n]);
    expect(circles).toEqual([
      expect.objectContaining({ index: 0, kind: "loiter", radius: 80, fromParam: true, direction: "ccw" }),
      expect.objectContaining({ index: 1, kind: "accept", radius: 30, fromParam: true }),
    ]);
  });
  it("draws the parameter's default (assumed) when it isn't known, and the item's own radius when set", () => {
    expect(missionRadii([item(LOITER_TURNS)], PLANE, () => undefined)).toEqual([
      expect.objectContaining({ radius: 60, fromParam: true, assumed: true, direction: "cw" }),
    ]);
    expect(missionRadii([item(LOITER_TURNS, { param3: 120 })], PLANE, (n) => params[n])).toEqual([
      expect.objectContaining({ radius: 120, fromParam: false, direction: "cw" }),
    ]);
  });
});

describe("autopilotParamValue", () => {
  const vehicle = { sysid: 1, connected: true } as VehicleState;
  const list = (sysid: number | null, value: number) =>
    paramStore.set({ ...empty, sysid, byName: new Map([["WP_LOITER_RAD", { name: "WP_LOITER_RAD", value, ptype: 4, default: 80 }]]) });

  it("uses the connected vehicle's full list, else the single reads for that vehicle", () => {
    vehicleStore.set(vehicle);
    singleParamStore.set({ sysid: 1, values: new Map([["WP_LOITER_RAD", 70]]) });
    expect(autopilotParamValue("WP_LOITER_RAD")).toBe(70);
    list(1, 90);
    expect(autopilotParamValue("WP_LOITER_RAD")).toBe(90);
    list(2, 90); // another vehicle's list
    expect(autopilotParamValue("WP_LOITER_RAD")).toBe(70);
    singleParamStore.set({ sysid: 2, values: new Map([["WP_LOITER_RAD", 60]]) });
    expect(autopilotParamValue("WP_LOITER_RAD")).toBeUndefined();
  });

  it("with no vehicle, uses the list on VEHICLE (e.g. from a file)", () => {
    list(null, 55);
    expect(autopilotParamValue("WP_LOITER_RAD")).toBe(55);
  });
});

describe("ArduPlane loiter radius rules (update_loiter)", () => {
  const circle = (it: MissionItem, wpLoiterRad: number | undefined) =>
    missionRadii([it], PLANE, (n) => (n === "WP_LOITER_RAD" ? wpLoiterRad : undefined)).map(({ radius, direction, fromParam }) => ({
      radius,
      direction,
      fromParam,
    }));

  it("LOITER_TIME always flies WP_LOITER_RAD; only a negative radius changes its direction", () => {
    expect(circle(item(LOITER_TIME, { param3: 200 }), 80)).toEqual([{ radius: 80, direction: "cw", fromParam: true }]);
    expect(circle(item(LOITER_TIME, { param3: -200 }), 80)).toEqual([{ radius: 80, direction: "ccw", fromParam: true }]);
    expect(circle(item(LOITER_TIME, { param3: 1 }), -80)).toEqual([{ radius: 80, direction: "ccw", fromParam: true }]);
    // Parameter not known: ArduPlane's default (assumed), the item's minus sign still kept.
    expect(missionRadii([item(LOITER_TIME, { param3: -200 })], PLANE, () => undefined)).toEqual([
      expect.objectContaining({ radius: 60, direction: "ccw", assumed: true }),
    ]);
  });

  it("a radius of 1 m or less flies WP_LOITER_RAD (60 m when that is 1 or less), the item's minus sign kept", () => {
    expect(circle(item(LOITER_TURNS, { param3: -1 }), 80)).toEqual([{ radius: 80, direction: "ccw", fromParam: true }]);
    expect(circle(item(LOITER_TURNS, { param3: 0 }), 0)).toEqual([{ radius: 60, direction: "cw", fromParam: true }]);
    expect(circle(item(LOITER_TURNS, { param3: 150 }), 80)).toEqual([{ radius: 150, direction: "cw", fromParam: false }]);
  });

  it("only a plane's LOITER_TIME radius is ignored", () => {
    expect(radiusIgnored(LOITER_TIME, "radius", PLANE)).toBe(true);
    expect(radiusIgnored(LOITER_TURNS, "radius", PLANE)).toBe(false);
    expect(radiusIgnored(LOITER_TIME, "radius", COPTER)).toBe(false);
  });
});

describe("loiterTimeRadiusMisleads", () => {
  it("accepts 0, ±1 and WP_LOITER_RAD's value in either sign", () => {
    for (const v of [0, 1, -1, 80, -80, 80.0004]) expect(loiterTimeRadiusMisleads(v, 80)).toBe(false);
    expect(loiterTimeRadiusMisleads(-60, 0)).toBe(false); // WP_LOITER_RAD 0: the plane flies 60 m
  });
  it("marks any other radius, and a positive one while WP_LOITER_RAD is negative (still counter-clockwise)", () => {
    expect(loiterTimeRadiusMisleads(200, 80)).toBe(true);
    expect(loiterTimeRadiusMisleads(80, -80)).toBe(true);
    expect(loiterTimeRadiusMisleads(-80, -80)).toBe(false);
    expect(loiterTimeRadiusMisleads(80, undefined)).toBe(true); // can't tell
  });
});
