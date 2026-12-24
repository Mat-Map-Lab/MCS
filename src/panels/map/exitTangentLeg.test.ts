// The 2D maps' path leaves a loiter with "Exit tangent" 1 from its circle, as the path's own solid
// leg: no line from the center, nothing dashed; and it moves when the radius parameter arrives.
import { beforeAll, describe, expect, it, vi } from "vitest";
import type { Map as MlMap } from "maplibre-gl";
import { distanceM } from "../../core/fields";
import { PLANE, catalogStore } from "../../mission/catalog";

vi.mock("maplibre-gl", async (original) => {
  class Marker {
    setLngLat = () => this;
    addTo = () => this;
    remove = () => this;
    on = () => this;
  }
  return { ...(await original<object>()), Marker };
});
let loiterRad: number | undefined;
vi.mock("../../vehicle/paramStore", async (original) => ({
  ...(await original<object>()),
  autopilotParamValue: (n: string) => (n === "WP_LOITER_RAD" ? loiterRad : undefined),
}));

// jsdom has no matchMedia (the theme asks it).
window.matchMedia ??= (() => ({ matches: false, addEventListener() {}, removeEventListener() {} })) as never;

const { MissionOverlay } = await import("./missionOverlay");
const { singleParamStore } = await import("../../vehicle/paramStore");

type Lines = { features: { geometry: { coordinates: [number, number][][] } }[] };

/** A loaded map that keeps what each source was last given. */
function fakeMap() {
  const data = new Map<string, Lines>();
  const map = {
    isStyleLoaded: () => true,
    getSource: (id: string) => (data.has(id) ? { setData: (d: Lines) => data.set(id, d) } : undefined),
    addSource: (id: string, s: { data: Lines }) => data.set(id, s.data),
    getLayer: () => undefined,
    addLayer() {},
    removeLayer() {},
    removeSource() {},
    hasImage: () => true,
    addImage() {},
    on() {},
    once() {},
    off() {},
  };
  return { map: map as unknown as MlMap, lines: (id: string) => data.get(id)!.features.map((f) => f.geometry.coordinates[0]) };
}

const item = (command: number, x: number, y: number, p = {}) => ({
  command,
  frame: 3,
  param1: 0,
  param2: 0,
  param3: 0,
  param4: 0,
  x,
  y,
  z: 100,
  autocontinue: true,
  ...p,
});

beforeAll(() => {
  const pm = (field: string, slot: 1 | 2 | 3 | 4) => ({ field, slot, vehicles: PLANE, choices: [] });
  const cmd = (id: number, params: ReturnType<typeof pm>[]) => ({
    id,
    name: String(id),
    description: "",
    kind: "mission" as const,
    vehicles: PLANE,
    hasLocation: true,
    hasAlt: true,
    params,
  });
  catalogStore.set({ fields: [], commands: [cmd(16, []), cmd(18, [pm("turns", 1), pm("radius", 3), pm("exitTangent", 4)])] });
});

describe("the leg out of a loiter with an exit tangent", () => {
  const draw = (radius: number, exitTangent: number) => {
    const { map, lines } = fakeMap();
    const o = new MissionOverlay(map, { id: "t", editable: false, showHome: false });
    o.update(null, [item(16, 41.85, -87.6), item(18, 41.86, -87.6, { param1: 2, param3: radius, param4: exitTangent }), item(16, 41.87, -87.6)], null);
    /** How far from the loiter's center the leg on starts, m. */
    const start = () => distanceM(41.86, -87.6, lines("t-path")[1][0][1], lines("t-path")[1][0][0]);
    return { o, lines, start };
  };

  it("is a solid leg from the circle, with nothing dashed", () => {
    const { o, lines, start } = draw(100, 1);
    expect(lines("t-path")).toHaveLength(2);
    expect(start()).toBeCloseTo(100, 0);
    expect(lines("t-jumps")).toEqual([]);
    o.remove();
  });

  it("starts at the center with Exit tangent 0", () => {
    const { o, start } = draw(100, 0);
    expect(start()).toBeCloseTo(0, 3);
    o.remove();
  });

  it("moves when the radius parameter arrives", () => {
    loiterRad = 60;
    const { o, start } = draw(0, 1);
    expect(start()).toBeCloseTo(60, 0);
    loiterRad = 150;
    singleParamStore.set(new Map() as never);
    expect(start()).toBeCloseTo(150, 0);
    o.remove();
  });
});
