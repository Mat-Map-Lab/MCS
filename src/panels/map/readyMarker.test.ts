import { describe, expect, it } from "vitest";
import { markMapReady, type ReadyEvents } from "./readyMarker";

/** A map with a raster base map ("base") and a GeoJSON layer ("vehicle"). */
function fakeMap() {
  const handlers: Record<string, ((e: { sourceId?: string }) => void)[]> = {};
  /** The sources still loading. */
  const loading = new Set<string>();
  const types: Record<string, string> = { base: "raster", vehicle: "geojson" };
  const map: ReadyEvents = {
    on: (type, fn) => (handlers[type] ??= []).push(fn),
    getSource: (id) => (types[id] ? { type: types[id] } : undefined),
    isSourceLoaded: (id) => !loading.has(id),
  };
  const fire = (type: string, sourceId?: string) => handlers[type]?.forEach((fn) => fn({ sourceId }));
  /** The style and its base map loading, as MapLibre says it. */
  const load = () => {
    fire("dataloading");
    fire("dataloading", "base");
    fire("style.load");
  };
  return { map, fire, loading, load };
}

describe("map readiness marker", () => {
  it("is set when the map is idle and removed while the base map loads again", () => {
    const { map, fire, load } = fakeMap();
    const el = document.createElement("div");
    markMapReady(map, el);
    load();
    expect(el.hasAttribute("data-ready")).toBe(false);
    fire("idle");
    expect(el.getAttribute("data-ready")).toBe("true");
    fire("dataloading", "base");
    expect(el.hasAttribute("data-ready")).toBe(false);
    fire("idle");
    expect(el.getAttribute("data-ready")).toBe("true");
  });

  it("ignores data drawn over the map: a moving vehicle keeps it ready", () => {
    const { map, fire, load } = fakeMap();
    const el = document.createElement("div");
    markMapReady(map, el);
    load();
    fire("idle");
    fire("dataloading", "vehicle");
    expect(el.getAttribute("data-ready")).toBe("true");
  });

  it("is set on a frame with every tile drawn, without waiting for idle (which a moving vehicle never gives)", () => {
    const { map, fire, loading, load } = fakeMap();
    const el = document.createElement("div");
    markMapReady(map, el);
    load();
    loading.add("base");
    fire("render");
    expect(el.hasAttribute("data-ready")).toBe(false);
    loading.delete("base");
    fire("render");
    expect(el.getAttribute("data-ready")).toBe("true");
  });

  it("is set while the data drawn over the map is still loading (on a slow PC a moving vehicle's always is)", () => {
    const { map, fire, loading, load } = fakeMap();
    const el = document.createElement("div");
    markMapReady(map, el);
    load();
    fire("dataloading", "vehicle");
    loading.add("vehicle");
    fire("render");
    expect(el.getAttribute("data-ready")).toBe("true");
  });

  it("waits for the style", () => {
    const { map, fire } = fakeMap();
    const el = document.createElement("div");
    markMapReady(map, el);
    fire("dataloading");
    fire("render");
    expect(el.hasAttribute("data-ready")).toBe(false);
    fire("style.load");
    fire("render");
    expect(el.getAttribute("data-ready")).toBe("true");
  });

  it("says error when a source failed after it started loading, until the next clean load", () => {
    const { map, fire, load } = fakeMap();
    const el = document.createElement("div");
    markMapReady(map, el);
    load();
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
