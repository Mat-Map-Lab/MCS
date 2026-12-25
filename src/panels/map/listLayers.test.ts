// The vehicle's and the plan's mission lists on one map: the same list is drawn once, different
// ones both (the vehicle's loud, the plan's quiet), and the map says which.
import { describe, expect, it } from "vitest";
import type { MissionItem, MissionKind } from "../../core/types";
import { type Family, PLANE, catalogStore } from "../../mission/catalog";
import { type ListDraw, emphasisOf, listDraw, listsNote, sameReturns } from "./listLayers";

const wp = (x: number, y: number, z = 100): MissionItem => ({
  command: 16,
  frame: 3,
  param1: 0,
  param2: 0,
  param3: 0,
  param4: 0,
  x,
  y,
  z,
  autocontinue: true,
});
const A = [wp(41.86, -87.6), wp(41.87, -87.61)];
const BOTH = { vehicle: true, plan: true };

describe("what is drawn", () => {
  it("the same list in both groups is drawn once: by the vehicle in Flight, by the plan being edited in Plan", () => {
    expect(listDraw("flight", BOTH, A, A, "ArduPlane")).toEqual({ vehicle: true, plan: false, both: false, same: true });
    expect(listDraw("plan", BOTH, A, A, "ArduPlane")).toEqual({ vehicle: false, plan: true, both: false, same: true });
  });

  it("different lists are both drawn: the vehicle's loud, the plan's quiet", () => {
    const d = listDraw("flight", BOTH, A, A.slice(1), "ArduPlane");
    expect(d).toEqual({ vehicle: true, plan: true, both: true, same: false });
    expect([emphasisOf(d, "vehicle"), emphasisOf(d, "plan")]).toEqual(["loud", "quiet"]);
  });

  it("a list as ArduPilot sends it back is the same: drawn once, by the same rules as Read", () => {
    const land = { ...wp(41.88, -87.6, 30.489), command: 21 };
    const back = { ...land, z: Math.fround(30.48), param4: 1 }; // cut to cm, a yaw direction filled in
    catalogStore.set({
      fields: [],
      commands: [{ id: 21, name: "LAND", description: "", kind: "mission", vehicles: 15, hasLocation: true, hasAlt: true, params: [] }],
    });
    expect(listDraw("plan", BOTH, [back], [land], "ArduPlane")).toEqual({ vehicle: false, plan: true, both: false, same: true });
    expect(listDraw("plan", BOTH, [{ ...back, z: 31 }], [land], "ArduPlane").both).toBe(true);
    expect(listDraw("plan", BOTH, [back], [land], "Px4").both).toBe(true); // PX4 keeps what it was sent
    catalogStore.set(null);
  });

  it("one group alone is drawn as usual; the vehicle's not before it is read", () => {
    const vehicleOnly = listDraw("flight", { vehicle: true, plan: false }, A, A, "ArduPlane");
    expect(vehicleOnly).toEqual({ vehicle: true, plan: false, both: false, same: false });
    expect(emphasisOf(vehicleOnly, "vehicle")).toBe("normal");
    expect(listDraw("plan", BOTH, null, A, "ArduPlane")).toEqual({ vehicle: false, plan: true, both: false, same: false });
  });

  it("the same mission with a RETURN_TO_LAUNCH is drawn twice when the rally points differ (its leg back differs)", () => {
    const withRtl = [...A, { ...wp(0, 0, 0), command: 20 }];
    const rally = [wp(41.9, -87.6)];
    const plane = { family: PLANE as Family, param: () => undefined };
    expect(sameReturns(withRtl, rally, rally, plane, "ArduPlane")).toBe(true);
    // A nearer rally point in the plan: it goes there instead.
    expect(sameReturns(withRtl, rally, [...rally, wp(41.875, -87.61)], plane, "ArduPlane")).toBe(false);
    expect(sameReturns(withRtl, null, rally, plane, "ArduPlane")).toBe(false); // the vehicle's not read: home
    expect(sameReturns(A, rally, [], plane, "ArduPlane")).toBe(true); // no RETURN_TO_LAUNCH: rally points don't matter
    expect(listDraw("plan", BOTH, withRtl, withRtl, "ArduPlane", false)).toEqual({ vehicle: true, plan: true, both: true, same: false });
  });

  it("drawn once when the rally lists differ but each RETURN_TO_LAUNCH goes to the same place", () => {
    const withRtl = [...A, { ...wp(0, 0, 0), command: 20 }];
    const plane = { family: PLANE as Family, param: () => undefined };
    const near = wp(41.9, -87.6);
    // The plan has another rally point, farther: the nearest is the same one.
    expect(sameReturns(withRtl, [near], [near, wp(42.5, -87.6)], plane, "ArduPlane")).toBe(true);
    // Both lists' rally points past RALLY_LIMIT_KM (Plane: 5 km): home with both.
    expect(sameReturns(withRtl, [wp(43, -87.6)], [wp(43.1, -87.6)], plane, "ArduPlane")).toBe(true);
    expect(
      sameReturns(
        withRtl,
        [wp(43, -87.6)],
        [wp(43.1, -87.6)],
        { family: PLANE as Family, param: (n: string) => (n === "RALLY_LIMIT_KM" ? 0 : undefined) },
        "ArduPlane",
      ),
    ).toBe(false);
  });
});

describe("the note", () => {
  const none: ListDraw = { vehicle: false, plan: false, both: false, same: false };
  const draws = (d: Partial<Record<MissionKind, ListDraw>>) => ({ mission: none, fence: none, rally: none, ...d });
  const full = { mission: true, fence: true, rally: true };

  it("says the plan matches when every list compared is the same", () => {
    expect(listsNote(draws({ mission: listDraw("flight", BOTH, A, A, "ArduPlane"), fence: listDraw("flight", BOTH, [], [], "ArduPlane") }), full)).toBe(
      "Plan matches vehicle",
    );
  });

  it("says which is which when one differs", () => {
    expect(listsNote(draws({ mission: listDraw("flight", BOTH, A, A, "ArduPlane"), fence: listDraw("flight", BOTH, A, [], "ArduPlane") }), full)).toBe(
      "Plan differs from vehicle",
    );
  });

  it("says nothing when nothing is compared, or the lists are empty", () => {
    expect(listsNote(draws({ mission: listDraw("flight", { vehicle: true, plan: false }, A, A, "ArduPlane") }), full)).toBeNull();
    expect(listsNote(draws({ mission: listDraw("flight", BOTH, [], [], "ArduPlane") }), { mission: false, fence: false, rally: false })).toBeNull();
  });
});
