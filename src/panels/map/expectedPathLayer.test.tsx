// The Expected path on the 2D map (ExpectedPathLayer.tsx): drawn over the mission's line and under
// the track, only while the tab's switch is on, and taken off again.
import { beforeEach, describe, expect, it, vi } from "vitest";
import { act, render, screen } from "@testing-library/react";
import type { Map as MlMap } from "maplibre-gl";
import { useEffect } from "react";
import type { MissionItem } from "../../core/types";

const labels = new Set<HTMLElement>();
vi.mock("maplibre-gl", () => {
  class Marker {
    constructor(private opts: { element: HTMLElement }) {}
    setLngLat() {
      return this;
    }
    addTo() {
      labels.add(this.opts.element);
      return this;
    }
    remove() {
      labels.delete(this.opts.element);
      return this;
    }
  }
  return { Marker, LngLat: class {}, LngLatBounds: class {}, Map: class {}, setWorkerUrl() {} };
});
window.matchMedia ??= (() => ({ matches: false, addEventListener() {}, removeEventListener() {} })) as never;

const { ExpectedPathLayer, ExpectedPathOverlay, ExpectedPathSwitch } = await import("./ExpectedPathLayer");
const { EXPECTED_KEY } = await import("../map3d/expectedPathUi");
const { setSetting, getSetting } = await import("../../core/settings");
const { METRIC } = await import("../../core/units");
const { PLANE } = await import("../../mission/catalog");
const { planStore } = await import("../../mission/planStore");
const { paramStore } = await import("../../vehicle/paramStore");
const expected = await import("../map3d/expectedPath");

type Data = { features: { geometry: { coordinates: number[][][] } }[] };
function fakeMap() {
  const layers: string[] = [];
  const sources = new Map<string, { data: Data; setData(d: Data): void }>();
  const container = document.createElement("div");
  const map = {
    getContainer: () => container,
    isStyleLoaded: () => true,
    getSource: (id: string) => sources.get(id),
    addSource: (id: string, s: { data: Data }) =>
      sources.set(id, {
        data: s.data,
        setData(d) {
          this.data = d;
        },
      }),
    removeSource: (id: string) => sources.delete(id),
    getLayer: (id: string) => (layers.includes(id) ? { id } : undefined),
    addLayer: (l: { id: string }, before?: string) => layers.splice(before ? layers.indexOf(before) : layers.length, 0, l.id),
    removeLayer: (id: string) => layers.splice(layers.indexOf(id), 1),
  };
  return { map: map as unknown as MlMap, layers, sources };
}

beforeEach(() => {
  localStorage.clear();
  setSetting(EXPECTED_KEY, false);
  labels.clear();
});

describe("expected path on the 2D map", () => {
  it("draws the line, cut at the antimeridian, and labels loiters too tight", () => {
    const { map, layers, sources } = fakeMap();
    const o = new ExpectedPathOverlay(map);
    o.setLines([
      [
        [179.9, 10, 100],
        [180.1, 10, 100],
      ],
    ]);
    expect(sources.get("expected-path")!.data.features[0].geometry.coordinates).toHaveLength(2);
    const tight = { index: 2, at: [1, 2, 3] as [number, number, number], radius: 20, least: 41, speed: 20, bank: 45 };
    o.setTight([tight], METRIC);
    expect([...labels].map((l) => l.textContent)).toEqual(["Too tight: min ~41 m"]);
    expect([...labels][0].title).toMatch(/^Item 3: a 20 m circle/);
    o.remove();
    expect(layers).toEqual([]);
    expect(sources.size).toBe(0);
    expect(labels.size).toBe(0);
  });

  it("goes over the mission and under the track the mode draws, while the switch is on", () => {
    const { map, layers } = fakeMap();
    const Mode = () => {
      useEffect(() => {
        map.addLayer({ id: "mission" } as never);
        map.addLayer({ id: "track" } as never);
      }, []);
      return <ExpectedPathLayer map={map} mode="flight" />;
    };
    setSetting(EXPECTED_KEY, true);
    render(<Mode />);
    expect(layers).toEqual(["mission", "expected-path-casing", "expected-path", "track"]);
    act(() => setSetting(EXPECTED_KEY, false));
    expect(layers).toEqual(["mission", "track"]);
  });

  it("follows the plan in Plan mode", () => {
    const fly = vi.spyOn(expected, "useExpectedPath");
    const wp = (x: number): MissionItem => ({ command: 16, frame: 3, param1: 0, param2: 0, param3: 0, param4: 0, x, y: 8, z: 100, autocontinue: true });
    planStore.set({ ...planStore.get(), home: { ...wp(47), frame: 0 }, items: [{ ...wp(47.01), uid: 1 }] as never });
    setSetting(EXPECTED_KEY, true);
    render(<ExpectedPathLayer map={fakeMap().map} mode="plan" />);
    expect(fly.mock.lastCall?.[3]?.items.map((i) => i.x)).toEqual([47.01]);
    fly.mockRestore();
  });

  it("has the 3D view's switch: greyed out with why, else saved for the tab", () => {
    const { unmount } = render(<ExpectedPathSwitch />);
    const box = screen.getByRole<HTMLInputElement>("checkbox", { name: "Expected path" });
    expect(box.disabled).toBe(true);
    expect(box.closest("label")!.title).not.toMatch(/^An estimate/);
    unmount();
    expect(expected.expectedPathOff(PLANE, false, null)).toMatch(/Refresh Params/);
    expect(paramStore.get().byName.size).toBe(0);
    expect(getSetting(EXPECTED_KEY, false)).toBe(false);
  });
});
