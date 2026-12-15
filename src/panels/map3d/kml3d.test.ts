import { afterEach, describe, expect, it, vi } from "vitest";
import type { KmlShape } from "../../core/types";
import { type MapOverlay, overlayStore } from "../../mission/overlays";
import { KmlLayers, airLines, drawable, groundPoints, rgba, splitOverlays } from "./kml3d";
import type { Scene3d } from "./scene3d";

/** terrain_elevations: what the next calls answer (null: unknown). */
let ground: (n: number) => (number | null)[] = (n) => Array(n).fill(null);
vi.mock("../../core/api", () => ({ api: { terrainElevations: (pts: unknown[]) => Promise.resolve(ground(pts.length)) } }));

const overlay = (shapes: KmlShape[], visible = true): MapOverlay => ({ id: 1, name: "t", file: "t.kml", color: "#ff0000", visible, shapes });
const line = (mode: "clampToGround" | "relativeToGround" | "absolute"): KmlShape => ({
  type: "line", name: "l", points: [[36, -112], [36.01, -112.01]], alts: [100, 200], altitudeMode: mode,
});

describe("splitOverlays", () => {
  it("drapes clampToGround shapes and keeps the rest for 3D", () => {
    const { draped, air } = splitOverlays([overlay([line("clampToGround"), line("absolute")])]);
    expect(draped.features).toHaveLength(1);
    expect(draped.features[0].geometry).toEqual({ type: "LineString", coordinates: [[-112, 36], [-112.01, 36.01]] });
    expect(air).toHaveLength(1);
  });
  it("treats shapes saved without an altitude mode as on the ground, and skips hidden overlays", () => {
    const old = { type: "line", name: "old", points: [[36, -112], [36.01, -112]] } as unknown as KmlShape;
    expect(splitOverlays([overlay([old])]).draped.features).toHaveLength(1);
    expect(splitOverlays([overlay([old], false)]).draped.features).toHaveLength(0);
  });
});

describe("airLines", () => {
  it("absolute: the altitudes as given", () => {
    expect(airLines(line("absolute"), () => 999)).toEqual([[[-112, 36, 100], [-112.01, 36.01, 200]]]);
  });
  it("relativeToGround: above the ground under each point", () => {
    expect(airLines(line("relativeToGround"), (i) => [1000, 1500][i])).toEqual([[[-112, 36, 1100], [-112.01, 36.01, 1700]]]);
  });
  it("a point: a line from the ground up to it", () => {
    const p: KmlShape = { type: "point", name: "p", lat: 36, lon: -112, alt: 50, altitudeMode: "relativeToGround" };
    expect(airLines(p, () => 800)).toEqual([[[-112, 36, 800], [-112, 36, 850]]]);
  });
  it("a polygon: its ring closed", () => {
    const poly: KmlShape = { type: "polygon", name: "a", outer: [[36, -112], [36, -112.01], [36.01, -112]], holes: [], outerAlts: [500, 510, 520], altitudeMode: "absolute" };
    const [ring] = airLines(poly, () => 0)!;
    expect(ring).toHaveLength(4);
    expect(ring[3]).toEqual(ring[0]);
  });
  it("a hole at its own altitudes, above the ground under each of its points", () => {
    const poly: KmlShape = {
      type: "polygon", name: "a", outer: [[36, -112], [36, -112.01], [36.01, -112]], holes: [[[36.002, -112.002], [36.002, -112.004], [36.004, -112.002]]],
      outerAlts: [10, 10, 10], holeAlts: [[30, 31, 32]], altitudeMode: "relativeToGround",
    };
    expect(groundPoints(poly)).toHaveLength(6);
    const [, hole] = airLines(poly, (i) => 100 * i)!;
    expect(hole.map((p) => p[2])).toEqual([330, 431, 532, 330]);
  });
  it("not drawn while a ground height it needs is unknown", () => {
    expect(airLines(line("relativeToGround"), (i) => (i === 0 ? 1000 : null))).toBeNull();
    expect(airLines(line("absolute"), () => null)).not.toBeNull();
    expect(airLines({ type: "point", name: "p", lat: 36, lon: -112, alt: 50, altitudeMode: "absolute" }, () => null)).toBeNull();
  });
});

describe("rgba", () => {
  it("reads #rrggbb", () => expect(rgba("#ff8000", 1)).toEqual([1, 128 / 255, 0, 1]));
});

describe("drawable", () => {
  it("leaves out positions that can't be drawn, with their altitudes", () => {
    const l = { type: "line", name: "l", points: [[36, -112], [Number.NaN, 0], [95, 0], [36.01, -112.01]], alts: [1, 2, 3, 4], altitudeMode: "absolute" } as KmlShape;
    expect(drawable(l)).toMatchObject({ points: [[36, -112], [36.01, -112.01]], alts: [1, 4] });
  });
  it("drops a shape with too little left, and holes that are empty or too small", () => {
    expect(drawable({ type: "line", name: "l", points: [[36, -112], [36, 200]] } as KmlShape)).toBeNull();
    expect(drawable({ type: "point", name: "p", lat: 36, lon: Number.POSITIVE_INFINITY, alt: 0 } as KmlShape)).toBeNull();
    expect(drawable({ type: "polygon", name: "a", outer: [[36, -112], [36, -112.01]], holes: [] } as KmlShape)).toBeNull();
    const poly = { type: "polygon", name: "a", outer: [[36, -112], [36, -112.01], [36.01, -112]], holes: [[], [[36, -112]]] } as KmlShape;
    expect(drawable(poly)).toMatchObject({ holes: [] });
  });
  it("keeps such shapes off the map", () => {
    const bad = { type: "polygon", name: "a", outer: [], holes: [[]] } as unknown as KmlShape;
    expect(splitOverlays([overlay([bad])]).draped.features).toHaveLength(0);
  });
});

describe("KmlLayers", () => {
  afterEach(() => {
    vi.useRealTimers();
    overlayStore.set([]);
  });
  const fakeMap = () => ({ addSource() {}, addLayer() {}, getSource: () => undefined, getLayer: () => undefined, setLayoutProperty() {} }) as never;

  it("keeps asking for unknown ground, less often, and draws the shape once it comes", async () => {
    vi.useFakeTimers();
    let calls = 0;
    ground = (n) => (++calls > 25 ? Array(n).fill(1000) : Array(n).fill(null));
    overlayStore.set([overlay([line("relativeToGround")])]);
    const scene = { extra: [] } as unknown as Scene3d;
    const k = new KmlLayers(fakeMap(), scene);
    k.add();
    for (let i = 0; i < 30 && !scene.extra.length; i++) await vi.advanceTimersByTimeAsync(60_000);
    expect(calls).toBeGreaterThan(25);
    expect(scene.extra[0].lines).toEqual([[[-112, 36, 1100], [-112.01, 36.01, 1200]]]);
    k.dispose();
  });

  it("drops a hidden overlay at once, while ground for the rest is pending", async () => {
    ground = (n) => Array(n).fill(1000);
    const a = { ...overlay([line("absolute")]), id: 1 };
    const b = { ...overlay([line("relativeToGround")]), id: 2 };
    overlayStore.set([a, b]);
    const scene = { extra: [] } as unknown as Scene3d;
    const k = new KmlLayers(fakeMap(), scene);
    k.add();
    await vi.waitFor(() => expect(scene.extra).toHaveLength(2));
    let asked = 0;
    ground = () => {
      asked++;
      return new Promise(() => {}) as never; // never answers
    };
    overlayStore.set([{ ...a, visible: false }, b]);
    // B's ground is asked for again and pending; A has left already, B is still drawn.
    expect(asked).toBe(1);
    expect(scene.extra.map((x) => (x as unknown as { id: number }).id)).toEqual([2]);
    k.dispose();
  });
});
