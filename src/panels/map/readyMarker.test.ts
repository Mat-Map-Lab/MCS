import { describe, expect, it } from "vitest";
import { markMapReady, type ReadyEvents } from "./readyMarker";

/** A map with a raster base map ("base") and a GeoJSON layer ("vehicle"). */
function fakeMap() {
  const handlers: Record<string, ((e: { sourceId?: string }) => void)[]> = {};
  const state = { style: true, tiles: true };
  const types: Record<string, string> = { base: "raster", vehicle: "geojson" };
  const map: ReadyEvents = {
    on: (type, fn) => (handlers[type] ??= []).push(fn),
    getSource: (id) => (types[id] ? { type: types[id] } : undefined),
    isStyleLoaded: () => state.style,
    areTilesLoaded: () => state.tiles,
  };
  const fire = (type: string, sourceId?: string) => handlers[type]?.forEach((fn) => fn({ sourceId }));
  return { map, fire, state };
}

describe("map readiness marker", () => {
  it("is set when the map is idle and removed while the base map loads again", () => {
    const { map, fire } = fakeMap();
    const el = document.createElement("div");
    markMapReady(map, el);
    expect(el.hasAttribute("data-ready")).toBe(false);
    fire("idle");
    expect(el.getAttribute("data-ready")).toBe("true");
    fire("dataloading", "base");
    expect(el.hasAttribute("data-ready")).toBe(false);
    fire("idle");
    expect(el.getAttribute("data-ready")).toBe("true");
  });

  it("ignores data drawn over the map: a moving vehicle keeps it ready", () => {
    const { map, fire } = fakeMap();
    const el = document.createElement("div");
    markMapReady(map, el);
    fire("idle");
    fire("dataloading", "vehicle");
    expect(el.getAttribute("data-ready")).toBe("true");
  });

  it("is set on a frame with every tile drawn, without waiting for idle (which a moving vehicle never gives)", () => {
    const { map, fire, state } = fakeMap();
    const el = document.createElement("div");
    markMapReady(map, el);
    state.tiles = false;
    fire("render");
    expect(el.hasAttribute("data-ready")).toBe(false);
    state.tiles = true;
    fire("render");
    expect(el.getAttribute("data-ready")).toBe("true");
  });

  it("says error when a source failed after it started loading, until the next clean load", () => {
    const { map, fire } = fakeMap();
    const el = document.createElement("div");
    markMapReady(map, el);
    fire("dataloading", "base");
    fire("error");
    fire("idle");
    expect(el.getAttribute("data-ready")).toBe("error");
    fire("idle"); // a repaint alone doesn't clear it
    expect(el.getAttribute("data-ready")).toBe("error");
    fire("dataloading", "base");
    fire("idle");
    expect(el.getAttribute("data-ready")).toBe("true");
  });
});
