// The 3D Flight Map with no vehicle: where it is (the plan's home, else the last one used) and the
// plan it shows.
import { act, renderHook } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { setSetting } from "../../core/settings";
import { LAST_HOME_KEY, keepLastHome } from "../../mission/lastHome";
import { addItem, loadMission, newWaypoint, planStore, setHome } from "../../mission/planStore";
import { defaultView } from "../map/baseMap";
import { Orbit } from "./orbit";
import { PLAN_MS, planPlace, usePlanShown } from "./planView";

const empty = () => loadMission({ home: null, items: [] }, false, "mission");

beforeEach(() => {
  vi.useFakeTimers();
  setSetting(LAST_HOME_KEY, null);
  empty();
});
afterEach(() => vi.useRealTimers());

describe("where the view is", () => {
  it("is the plan's home, as it is set", () => {
    setHome(29.29, -102.17, 1086);
    expect(planPlace()).toEqual({ lat: 29.29, lon: -102.17, alt: 1086 });
    setHome(41.86, -87.6, 180);
    expect(planPlace()).toEqual({ lat: 41.86, lon: -87.6, alt: 180 });
  });

  it("is the last home used when the plan has none (or one at 0, 0)", () => {
    setHome(29.29, -102.17, 1086);
    keepLastHome();
    empty();
    keepLastHome(); // none now: the last one stays
    expect(planPlace()).toEqual({ lat: 29.29, lon: -102.17, alt: 1086 });
    setHome(0, 0, 0);
    keepLastHome();
    expect(planPlace()).toEqual({ lat: 29.29, lon: -102.17, alt: 1086 });
  });

  it("is where the 2D maps start when there never was one, or what is saved is no place", () => {
    const [lon, lat] = defaultView().center;
    expect(planPlace()).toEqual({ lat, lon, alt: 0 });
    setSetting(LAST_HOME_KEY, { lat: "x", lon: 5 });
    expect(planPlace()).toEqual({ lat, lon, alt: 0 });
  });
});

describe("the plan shown", () => {
  it("follows the plan, many changes at once as one, and not a selection", () => {
    setHome(41.86, -87.6, 180);
    let renders = 0;
    const { result } = renderHook(() => (renders++, usePlanShown(true)));
    const n = renders;
    act(() => {
      for (let i = 1; i <= 20; i++) setHome(41.86 + i / 1000, -87.6);
      addItem(newWaypoint(41.9, -87.6));
      vi.advanceTimersByTime(PLAN_MS);
    });
    expect(result.current?.mission.home?.x).toBeCloseTo(41.88);
    expect(result.current?.mission.items).toHaveLength(1);
    expect(renders - n).toBe(1);
    const was = result.current;
    act(() => {
      planStore.set({ ...planStore.get(), selected: null, dirty: false } as never);
      vi.advanceTimersByTime(PLAN_MS);
    });
    expect(result.current).toBe(was);
  });

  it("is none while a vehicle is shown, and the plan as it is now after", () => {
    const { result, rerender } = renderHook(({ on }) => usePlanShown(on), { initialProps: { on: false } });
    expect(result.current).toBeNull();
    act(() => setHome(41.86, -87.6, 180));
    rerender({ on: true });
    expect(result.current?.mission.home?.x).toBe(41.86);
  });
});

it("Orbit goes back to its home at once, not through a glide", () => {
  const o = new Orbit();
  o.step(16, 0, [-87.6, 41.86, 180]);
  o.moveTo([-87.61, 41.87, 180], 0);
  o.recenter();
  expect(o.following).toBe(true);
  expect(o.step(16, 16, [-102.17, 29.29, 1086])?.pivot).toEqual([-102.17, 29.29, 1086]);
});
