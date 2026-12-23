// One map: each Map tab opens in its own mode (its variant, titled by it; set in its tab settings),
// and which maps in Plan mode turn the planning shortcuts on.
import { beforeEach, describe, expect, it, vi } from "vitest";
import { getSetting, removeSettings, setSetting } from "../../core/settings";
import { markPlanning, planningMapShown } from "../../shell/planShortcuts";
import { MAP_KEYS, MAP_MODULE, mapModeOf, mapVariants, migrateSimMaps, newMapTab, newSimMapTab, setMapMode } from "./mapModes";

beforeEach(() => removeSettings((k) => k.startsWith("omniMap.")));

describe("Map tabs", () => {
  it("a new tab is a copy of its own, opening in the mode asked", () => {
    const a = newMapTab("plan");
    const b = newMapTab("review");
    expect(a.startsWith(`${MAP_MODULE}~`)).toBe(true);
    expect(a).not.toBe(b);
    expect(getSetting(`${MAP_KEYS.mode}@${a}`, null)).toBe("plan");
    expect(mapModeOf(a)).toBe("plan");
    expect(mapModeOf(b)).toBe("review");
  });

  it("is titled by its mode, and retitled when its tab settings change it", () => {
    const id = newMapTab("flight");
    const retitle = vi.fn();
    const stop = mapVariants.subscribe(retitle);
    setMapMode(id, "plan");
    stop();
    expect(retitle).toHaveBeenCalledTimes(1);
    expect(mapModeOf(id)).toBe("plan");
    expect(mapVariants.titleOf("plan")).toBe("Mission Map");
    expect(mapVariants.titleOf("flight")).toBe("Flight Map");
    expect(mapVariants.list().map((v) => v.title)).toEqual(["Flight Map", "Mission Map", "Log Map"]);
  });

  it("opens in Flight when it has no mode, or one MCS doesn't know", () => {
    expect(mapModeOf(`${MAP_MODULE}~none`)).toBe("flight");
    setMapMode(`${MAP_MODULE}~odd`, "nope" as never);
    expect(mapModeOf(`${MAP_MODULE}~odd`)).toBe("flight");
  });
});

describe("the simulator's start on Flight Maps", () => {
  it("SIMULATE's new map is a Flight Map with the flag on, in 2D even when the first map is in 3D", () => {
    setSetting(MAP_KEYS.threeD, true);
    const id = newSimMapTab();
    expect(getSetting(`${MAP_KEYS.threeD}@${id}`, null)).toBe(false);
    expect(mapModeOf(id)).toBe("flight");
    expect(getSetting(`${MAP_KEYS.flightHidden}@${id}`, null)).toEqual(["+simstart"]);
  });

  it("a saved Simulator Start map becomes one, keeping its other layers; other maps stay", () => {
    setSetting(MAP_KEYS.mode, "sim");
    setSetting(MAP_KEYS.flightHidden, ["track"]);
    const plan = newMapTab("plan");
    const flight = newMapTab("flight");
    migrateSimMaps();
    migrateSimMaps(); // again at the next startup: nothing more
    expect(getSetting(MAP_KEYS.mode, null)).toBe("flight");
    expect(getSetting(MAP_KEYS.flightHidden, null)).toEqual(["track", "+simstart"]);
    expect(mapModeOf(plan)).toBe("plan");
    expect(getSetting(`${MAP_KEYS.flightHidden}@${flight}`, null)).toBeNull();
  });
});

describe("maps in Plan mode", () => {
  /** jsdom lays nothing out: a map is "shown" when it says it has a box. */
  const mapEl = (shown: boolean) => {
    const el = document.createElement("div");
    el.getClientRects = () => (shown ? [new DOMRect(0, 0, 100, 100)] : []) as unknown as DOMRectList;
    document.body.appendChild(el);
    return el;
  };

  it("turn the shortcuts on while one is shown, and off when it leaves Plan mode", () => {
    const el = mapEl(true);
    expect(planningMapShown(document)).toBe(false);
    const off = markPlanning(el);
    expect(planningMapShown(document)).toBe(true);
    off();
    expect(planningMapShown(document)).toBe(false);
    el.remove();
  });

  it("not from a hidden screen or tab, nor another window", () => {
    const hidden = mapEl(false);
    const offHidden = markPlanning(hidden);
    expect(planningMapShown(document)).toBe(false);
    const other = document.implementation.createHTMLDocument("pop-out");
    const there = other.createElement("div");
    there.getClientRects = () => [new DOMRect(0, 0, 100, 100)] as unknown as DOMRectList;
    other.body.appendChild(there);
    const offThere = markPlanning(there);
    expect(planningMapShown(document)).toBe(false);
    expect(planningMapShown(other)).toBe(true);
    offHidden();
    offThere();
    hidden.remove();
  });
});
