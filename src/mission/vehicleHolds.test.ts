// What counts as "the vehicle holds this plan": every value the plan's, or what ArduPilot makes of it.
import { beforeAll, describe, expect, it } from "vitest";
import type { MissionItem } from "../core/types";
import { catalogStore } from "./catalog";
import { vehicleHolds } from "./vehicleHolds";

const item = (command: number, over: Partial<MissionItem> = {}): MissionItem => ({
  command,
  frame: 3,
  param1: 0,
  param2: 0,
  param3: 0,
  param4: 0,
  x: 0,
  y: 0,
  z: 0,
  autocontinue: true,
  ...over,
});
const at = { x: 41.8781136, y: -87.6297982, z: 100 };

beforeAll(() => {
  const def = (id: number, hasLocation: boolean, hasAlt: boolean, kind: "mission" | "fence" | "rally" = "mission") => ({
    id,
    name: `C${id}`,
    description: "",
    kind,
    vehicles: 15,
    hasLocation,
    hasAlt,
    params: [],
  });
  catalogStore.set({
    fields: [],
    commands: [
      ...[16, 17, 18, 19, 21, 31].map((id) => def(id, true, true)),
      def(22, false, true),
      def(178, false, false),
      def(206, false, false),
      def(5003, true, false, "fence"),
      def(5100, true, true, "rally"),
    ],
  });
});

const same = (plan: MissionItem, read: Partial<MissionItem>, fw: Parameters<typeof vehicleHolds>[2] = "ArduPlane") =>
  vehicleHolds([plan], [{ ...plan, ...read }], fw);

describe("vehicleHolds", () => {
  it("finds any real difference", () => {
    const wp = item(16, { ...at, param2: 30 });
    expect(same(wp, {})).toBe(true);
    for (const d of [{ x: at.x + 1e-6 }, { y: at.y - 1e-6 }, { z: 100.01 }, { frame: 0 }, { param2: 0 }, { param2: 31 }, { param3: 5 }, { command: 17 }])
      expect(same(wp, d), JSON.stringify(d)).toBe(false);
    expect(vehicleHolds([wp], [wp, wp], "ArduPlane")).toBe(false);
    expect(vehicleHolds([wp, item(178)], [item(178), wp], "ArduPlane")).toBe(false);
    expect(same(item(178, { param2: 20 }), { param2: 0 })).toBe(false);
  });

  it("takes what 32-bit floats and whole centimeters make of a value", () => {
    const wp = item(16, { ...at, z: 30.48768 }); // 100.025 ft
    expect(same(wp, { x: at.x + 1e-9, z: Math.fround(30.48) })).toBe(true);
    expect(same(wp, { z: Math.fround(30.49) })).toBe(false);
    expect(same(wp, { z: Math.fround(30.48) }, "Px4")).toBe(false);
    expect(same(item(206, { param1: 12.3 }), { param1: Math.fround(12.3) })).toBe(true);
    expect(same(item(5100, { ...at, z: 80.7 }), { z: 80, autocontinue: false })).toBe(true); // rally: whole meters
  });

  it("takes what ArduPilot sends back for parameters and frames it doesn't keep", () => {
    expect(same(item(178, { param2: 20 }), { frame: 0 })).toBe(true); // no altitude: any frame
    expect(same(item(21, at), { param4: 1 })).toBe(true); // LAND: a yaw direction it always fills in
    expect(same(item(19, { ...at, param1: 30, param3: -60 }), { param3: -1 })).toBe(true);
    expect(same(item(19, { ...at, param1: 30, param3: -60 }), { param3: 1 })).toBe(false); // the other way round
    expect(same(item(18, { ...at, param1: 0.5, param3: 305 }), { param3: 300 })).toBe(true);
    expect(same(item(16, { ...at, param1: 5 }), { param1: 0 }, "ArduPlane")).toBe(true); // Plane has no delay
    expect(same(item(16, { ...at, param1: 5 }), { param1: 0 }, "ArduCopter")).toBe(false);
    expect(same(item(16, { ...at, param4: 90 }), { param4: 0 }, "Px4")).toBe(false); // PX4 keeps the yaw
    expect(same(item(16, { ...at, param4: null as never }), { param4: 0 })).toBe(true); // NaN, not set
    expect(same(item(5003, { ...at, param1: 200 }), { frame: 0, z: 0, autocontinue: false })).toBe(true); // fence: no altitude
  });
});
