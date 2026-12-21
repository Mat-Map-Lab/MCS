// The vehicle's and the plan's mission lists on one map: the same list is drawn once, different
// ones both (the vehicle's loud, the plan's quiet), and the map says which.
import { describe, expect, it } from "vitest";
import type { MissionItem, MissionKind } from "../../core/types";
import { type Family, PLANE } from "../../mission/catalog";
import { type ListDraw, emphasisOf, listDraw, listsNote, sameItem, sameList, sameReturns } from "./listLayers";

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

describe("the same list", () => {
  it("as read back from the vehicle: through MAVLink's floats and 1e-7 degree positions, and the plan's own fields aside", () => {
    const back = { ...wp(41.86 + 1e-7, -87.6 - 1e-7, 100.004), param1: Math.fround(0.1) };
    expect(sameItem({ ...wp(41.86, -87.6), param1: 0.1 }, back)).toBe(true);
    expect(
      sameList(
        A,
        A.map((it, i) => ({ ...it, uid: i + 1, locks: [] }) as MissionItem),
      ),
    ).toBe(true);
  });

  it("not when a point moved, an altitude or a command changed, or one was added", () => {
    expect(sameItem(wp(41.86, -87.6), wp(41.8601, -87.6))).toBe(false);
    expect(sameItem(wp(41.86, -87.6), wp(41.86004, -87.6))).toBe(false); // about 4 m
    expect(sameItem(wp(41.86, -87.6, 100), wp(41.86, -87.6, 101))).toBe(false);
    expect(sameItem(wp(41.86, -87.6), { ...wp(41.86, -87.6), command: 17 })).toBe(false);
    expect(sameList(A, [...A, wp(41.88, -87.62)])).toBe(false);
  });
});

describe("what is drawn", () => {
  it("the same list in both groups is drawn once: by the vehicle in Flight, by the plan being edited in Plan", () => {
    expect(listDraw("flight", BOTH, A, A)).toEqual({ vehicle: true, plan: false, both: false, same: true });
    expect(listDraw("plan", BOTH, A, A)).toEqual({ vehicle: false, plan: true, both: false, same: true });
  });

  it("different lists are both drawn: the vehicle's loud, the plan's quiet", () => {
    const d = listDraw("flight", BOTH, A, A.slice(1));
    expect(d).toEqual({ vehicle: true, plan: true, both: true, same: false });
    expect([emphasisOf(d, "vehicle"), emphasisOf(d, "plan")]).toEqual(["loud", "quiet"]);
  });

  it("one group alone is drawn as usual; the vehicle's not before it is read", () => {
    const vehicleOnly = listDraw("flight", { vehicle: true, plan: false }, A, A);
    expect(vehicleOnly).toEqual({ vehicle: true, plan: false, both: false, same: false });
    expect(emphasisOf(vehicleOnly, "vehicle")).toBe("normal");
    expect(listDraw("plan", BOTH, null, A)).toEqual({ vehicle: false, plan: true, both: false, same: false });
  });

  it("the same mission with a RETURN_TO_LAUNCH is drawn twice when the rally points differ (its leg back differs)", () => {
    const withRtl = [...A, { ...wp(0, 0, 0), command: 20 }];
    const rally = [wp(41.9, -87.6)];
    const plane = { family: PLANE as Family, param: () => undefined };
    expect(sameReturns(withRtl, rally, rally, plane)).toBe(true);
    // A nearer rally point in the plan: it goes there instead.
    expect(sameReturns(withRtl, rally, [...rally, wp(41.875, -87.61)], plane)).toBe(false);
    expect(sameReturns(withRtl, null, rally, plane)).toBe(false); // the vehicle's not read: home
    expect(sameReturns(A, rally, [], plane)).toBe(true); // no RETURN_TO_LAUNCH: rally points don't matter
    expect(listDraw("plan", BOTH, withRtl, withRtl, false)).toEqual({ vehicle: true, plan: true, both: true, same: false });
  });

  it("drawn once when the rally lists differ but each RETURN_TO_LAUNCH goes to the same place", () => {
    const withRtl = [...A, { ...wp(0, 0, 0), command: 20 }];
    const plane = { family: PLANE as Family, param: () => undefined };
    const near = wp(41.9, -87.6);
    // The plan has another rally point, farther: the nearest is the same one.
    expect(sameReturns(withRtl, [near], [near, wp(42.5, -87.6)], plane)).toBe(true);
    // Both lists' rally points past RALLY_LIMIT_KM (Plane: 5 km): home with both.
    expect(sameReturns(withRtl, [wp(43, -87.6)], [wp(43.1, -87.6)], plane)).toBe(true);
    expect(
      sameReturns(withRtl, [wp(43, -87.6)], [wp(43.1, -87.6)], { family: PLANE as Family, param: (n: string) => (n === "RALLY_LIMIT_KM" ? 0 : undefined) }),
    ).toBe(false);
  });
});

describe("the note", () => {
  const none: ListDraw = { vehicle: false, plan: false, both: false, same: false };
  const draws = (d: Partial<Record<MissionKind, ListDraw>>) => ({ mission: none, fence: none, rally: none, ...d });
  const full = { mission: true, fence: true, rally: true };

  it("says the plan matches when every list compared is the same", () => {
    expect(listsNote(draws({ mission: listDraw("flight", BOTH, A, A), fence: listDraw("flight", BOTH, [], []) }), full)).toBe("Plan matches vehicle");
  });

  it("says which is which when one differs", () => {
    expect(listsNote(draws({ mission: listDraw("flight", BOTH, A, A), fence: listDraw("flight", BOTH, A, []) }), full)).toBe("Plan differs from vehicle");
  });

  it("says nothing when nothing is compared, or the lists are empty", () => {
    expect(listsNote(draws({ mission: listDraw("flight", { vehicle: true, plan: false }, A, A) }), full)).toBeNull();
    expect(listsNote(draws({ mission: listDraw("flight", BOTH, [], []) }), { mission: false, fence: false, rally: false })).toBeNull();
  });
});
