// Data layers: a hidden one's style layers are set to "none" (also those added later), its
// markers hidden by the class on the map's container; other layers are never touched.
import { describe, expect, it } from "vitest";
import type { Map as MlMap } from "maplibre-gl";
import { type DataLayer, applyHiddenLayers, hiddenIn, isHiddenLayer, renamedList, toggledIn } from "./dataLayers";

const DEFS: DataLayer[] = [
  { id: "track", label: "Track", layers: ["track"] },
  { id: "mission", label: "Mission", layers: ["plan-path", "plan-jumps"] },
  { id: "rally", label: "Rally points" },
];

/** Just enough of a MapLibre map: layers in order with their visibility, styledata listeners. */
function fakeMap(ids: string[]) {
  const vis = new Map<string, string | undefined>(ids.map((id) => [id, undefined]));
  const listeners = new Set<() => void>();
  const container = document.createElement("div");
  const map = {
    getContainer: () => container,
    getLayersOrder: () => [...vis.keys()],
    getLayoutProperty: (id: string) => vis.get(id),
    setLayoutProperty: (id: string, _: string, v: string) => vis.set(id, v),
    isStyleLoaded: () => true,
    once: () => {},
    off: (_: string, f: () => void) => listeners.delete(f),
    on: (_: string, f: () => void) => listeners.add(f),
  };
  const addLayer = (id: string) => {
    vis.set(id, undefined);
    listeners.forEach((f) => f());
  };
  return { map: map as unknown as MlMap, vis, container, addLayer, listeners };
}

describe("data layers", () => {
  it("a style layer is hidden when its data layer is", () => {
    const hidden = new Set(["mission"]);
    expect(isHiddenLayer("plan-path", DEFS, hidden)).toBe(true);
    expect(isHiddenLayer("plan-survey-path", DEFS, hidden)).toBe(false);
    expect(isHiddenLayer("track", DEFS, hidden)).toBe(false);
  });

  it("hides and shows layers and markers, also layers added later, and stops cleanly", () => {
    const f = fakeMap(["OpenSat", "track", "plan-path"]);
    const stop = applyHiddenLayers(f.map, DEFS, new Set(["mission", "rally"]));
    expect(f.vis.get("plan-path")).toBe("none");
    expect(f.vis.get("track") ?? "visible").toBe("visible"); // unset is shown: left alone
    expect(f.vis.get("OpenSat")).toBeUndefined(); // not a data layer: never touched
    expect(f.container.classList.contains("hide-rally")).toBe(true);
    expect(f.container.classList.contains("hide-track")).toBe(false);
    f.addLayer("plan-jumps");
    expect(f.vis.get("plan-jumps")).toBe("none");
    stop();
    expect(f.listeners.size).toBe(0);
    applyHiddenLayers(f.map, DEFS, new Set());
    expect(f.vis.get("plan-path")).toBe("visible");
    expect(f.container.classList.contains("hide-rally")).toBe(false);
  });
});

describe("the hidden layers setting", () => {
  const defs: DataLayer[] = [
    { id: "track", label: "Track" },
    { id: "pmission", label: "Mission", off: true },
  ];

  it("a layer is shown until hidden; one that is off, hidden until switched on", () => {
    expect([...hiddenIn(defs, [])]).toEqual(["pmission"]);
    let list = toggledIn(defs, [], "pmission", true);
    expect(list).toEqual(["+pmission"]);
    list = toggledIn(defs, list, "track", false);
    expect([...hiddenIn(defs, list)]).toEqual(["track"]);
    list = toggledIn(defs, list, "pmission", false);
    list = toggledIn(defs, list, "track", true);
    expect(list).toEqual([]);
    expect([...hiddenIn(defs, list)]).toEqual(["pmission"]);
  });

  it("old layer ids saved before a rename are renamed, once, and nothing else changes", () => {
    const rename = { mission: "vmission", rally: "vrally" };
    expect(renamedList(["track", "mission", "rally"], rename)).toEqual(["track", "vmission", "vrally"]);
    expect(renamedList(["mission", "vmission"], rename)).toEqual(["vmission"]);
    expect(renamedList(["track", "vmission"], rename)).toBeNull();
  });
});
