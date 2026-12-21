// An overlay removed before the map's style loaded never draws afterwards. The map outlives its
// modes (MapView.tsx), so a mode mounted and unmounted early (React's dev double mount, or a
// quick mode switch) used to leave a second set of markers on it, seen once one was dragged.
import { describe, expect, it, vi } from "vitest";
import type { Map as MlMap } from "maplibre-gl";

const live = new Set<object>();
vi.mock("maplibre-gl", () => {
  class Marker {
    constructor(public opts: unknown) {}
    setLngLat() {
      return this;
    }
    addTo() {
      live.add(this);
      return this;
    }
    remove() {
      live.delete(this);
      return this;
    }
    on() {
      return this;
    }
    setDraggable() {
      return this;
    }
    getLngLat() {
      return { lat: 0, lng: 0 };
    }
  }
  return { Marker, LngLat: class {} };
});

// jsdom has no matchMedia (the theme asks it).
window.matchMedia ??= (() => ({ matches: false, addEventListener() {}, removeEventListener() {} })) as never;

const { MissionOverlay } = await import("./missionOverlay");
const { FenceOverlay } = await import("./fenceOverlay");

/** A map whose style has not loaded yet: `load()` loads it. */
function loadingMap() {
  const onLoad = new Set<() => void>();
  const container = document.createElement("div");
  const map = {
    getContainer: () => container,
    isStyleLoaded: () => false,
    once: (_: string, f: () => void) => onLoad.add(f),
    off: (_: string, f: () => void) => onLoad.delete(f),
    on: () => ({ unsubscribe() {} }),
    getSource: () => undefined,
    addSource: () => {},
    getLayer: () => undefined,
    addLayer: () => {},
    removeLayer: () => {},
    removeSource: () => {},
    setPaintProperty: () => {},
    project: () => ({ x: 0, y: 0 }),
    hasImage: () => true,
    addImage: () => {},
    getZoom: () => 10,
  };
  return { map: map as unknown as MlMap, load: () => [...onLoad].forEach((f) => f()), waiting: () => onLoad.size };
}

const wp = (x: number, y: number) => ({ command: 16, frame: 3, param1: 0, param2: 0, param3: 0, param4: 0, x, y, z: 100, autocontinue: true });

describe("an overlay removed before the style loaded", () => {
  it("draws no mission markers once it loads", () => {
    const { map, load, waiting } = loadingMap();
    const o = new MissionOverlay(map, { id: "t", editable: true, showHome: true });
    o.update(null, [wp(1, 1), wp(1, 2)], null); // queued: the style isn't ready
    o.remove();
    expect(waiting()).toBe(0); // its first draw was cancelled
    load();
    expect(live.size).toBe(0);
  });

  it("draws no fence markers once it loads", () => {
    const { map, load } = loadingMap();
    const o = new FenceOverlay(map, { id: "f", editable: true });
    o.update([{ ...wp(1, 1), command: 5003, param1: 50 }], null);
    o.remove();
    load();
    expect(live.size).toBe(0);
  });

  it("still draws when it is kept", () => {
    const { map, load } = loadingMap();
    const o = new MissionOverlay(map, { id: "k", editable: true, showHome: true });
    o.update(null, [wp(1, 1), wp(1, 2)], null);
    load();
    expect(live.size).toBeGreaterThan(0);
    o.remove();
    expect(live.size).toBe(0);
  });
});
