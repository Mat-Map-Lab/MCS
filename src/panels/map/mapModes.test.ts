// One map: what a classic map panel hands to the Map panel that replaces it ("Unlock: switch to
// Map"), and which maps in Plan mode turn the planning shortcuts on.
import { beforeEach, describe, expect, it } from "vitest";
import { removeSettings, setSetting } from "../../core/settings";
import { markPlanning, planningMapShown } from "../../shell/planShortcuts";
import { CLASSIC_MAPS, MAP_KEYS, unlockSettings } from "./mapModes";

const VIEW = { center: [-87.6, 41.86], zoom: 15 };
const COPY = "map~abc12";

beforeEach(() => removeSettings((k) => /^(map|plan|sim|omniMap)\./.test(k)));

describe("unlocking a classic map", () => {
  it("a Flight Map copy brings its own view, follow and layers, and the first copy's map type it started from", () => {
    setSetting(`map.view@${COPY}`, VIEW);
    setSetting(`map.follow@${COPY}`, false);
    setSetting(`map.hidden@${COPY}`, ["track"]);
    setSetting("map.type", "osm");
    expect(unlockSettings("map", COPY)).toEqual({
      [MAP_KEYS.mode]: "flight",
      [MAP_KEYS.view]: VIEW,
      [MAP_KEYS.type]: "osm",
      [MAP_KEYS.follow]: false,
      [MAP_KEYS.flightHidden]: ["track"],
    });
  });

  it("the Planner Map opens in Plan with its view and its hidden layers as the Plan mode's", () => {
    setSetting("plan.view", VIEW);
    setSetting("plan.hidden", ["kml"]);
    expect(unlockSettings("planMap", "planMap")).toEqual({
      [MAP_KEYS.mode]: "plan",
      [MAP_KEYS.view]: VIEW,
      [MAP_KEYS.planHidden]: ["kml"],
    });
  });

  it("carries only what was saved: the rest starts from the Map's defaults", () => {
    expect(unlockSettings("simMap", "simMap")).toEqual({ [MAP_KEYS.mode]: "sim" });
    expect(unlockSettings("hud", "hud")).toEqual({});
  });

  it("each classic map is locked to the mode it always had", () => {
    expect(Object.fromEntries(Object.entries(CLASSIC_MAPS).map(([id, c]) => [id, c.mode]))).toEqual({
      map: "flight",
      planMap: "plan",
      simMap: "sim",
    });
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
