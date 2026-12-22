// The ground check's marks (groundMarksOf): what the mission table shows on a waypoint's Alt and
// the PLAN map at the lowest point, from the legs' and loiter circles' clearances.
import { beforeAll, describe, expect, it } from "vitest";
import type { MissionItem } from "../core/types";
import { METRIC } from "../core/units";
import { PLANE, catalogStore } from "./catalog";
import { rallyUnreadNote, groundMarksOf, marksLevel } from "./groundCheck";
import type { LoiterState, TerrainLegState } from "./terrainLegs";

const item = (command: number, p: Partial<MissionItem> = {}): MissionItem => ({
  command,
  frame: 3,
  param1: 0,
  param2: 0,
  param3: 0,
  param4: 0,
  x: 40,
  y: -87,
  z: 100,
  autocontinue: true,
  ...p,
});
const WAYPOINT = 16;
const LOITER_TURNS = 18;
const DO_JUMP = 177;

beforeAll(() => {
  const pm = (field: string, slot: 1 | 2 | 3 | 4) => ({ field, slot, vehicles: PLANE, choices: [] });
  const cmd = (id: number, params: ReturnType<typeof pm>[], hasLocation = true) => ({
    id,
    name: String(id),
    description: "",
    kind: "mission" as const,
    vehicles: PLANE,
    hasLocation,
    hasAlt: hasLocation,
    params,
  });
  catalogStore.set({
    fields: [],
    commands: [cmd(WAYPOINT, []), cmd(LOITER_TURNS, [pm("turns", 1), pm("radius", 3)]), cmd(DO_JUMP, [pm("jumpTo", 1), pm("repeat", 2)], false)],
  });
});

const leg = (m: number, p: Partial<TerrainLegState> = {}): TerrainLegState => ({
  status: "ok",
  terrain: false,
  follows: false,
  follow: null,
  aboveHome: null,
  checked: true,
  clearance: { m, at: 120, lat: 40.001, lon: -86.999 },
  ...p,
});
const opts = { caution: 30, terrainOffPlane: false, units: METRIC };

describe("groundMarksOf", () => {
  const items = [item(WAYPOINT), item(LOITER_TURNS), item(DO_JUMP, { x: 0, y: 0 })];

  it("the return home, while the vehicle's rally points aren't read, says it may go to one instead", () => {
    const rtl = [item(WAYPOINT), item(20, { x: 0, y: 0 })];
    const text = (o: typeof opts & { rallyUnread?: boolean }, l = leg(-5)) => groundMarksOf(rtl, PLANE, new Map([[1, l]]), new Map(), o).get(1)![0].text;
    expect(text({ ...opts, rallyUnread: true })).toContain("the return home");
    expect(text({ ...opts, rallyUnread: true })).toContain(rallyUnreadNote());
    expect(text(opts)).not.toContain(rallyUnreadNote());
    // Going to a rally point: it knows of them.
    expect(text({ ...opts, rallyUnread: true }, leg(-5, { rally: 0 }))).not.toContain(rallyUnreadNote());
  });

  it("names the terrain it checked against (SYSTEM > Settings > Map and terrain data)", () => {
    const text = (terrain?: ("srtm" | "terrainTiles")[]) =>
      groundMarksOf(items, PLANE, new Map([[0, leg(10)]]), new Map(), { ...opts, terrain }).get(0)![0].text;
    expect(text()).toContain("the SRTM surface");
    expect(text(["terrainTiles"])).toContain("Mapzen Terrain Tiles");
    expect(text(["terrainTiles"])).not.toContain("SRTM");
    expect(text(["srtm", "terrainTiles"])).toMatch(/the SRTM surface .*, or where that has none the terrain \(Mapzen Terrain Tiles/);
  });

  it("marks a leg red into the ground, yellow within the caution distance, none above it, at its lowest point", () => {
    const marks = groundMarksOf(
      items,
      PLANE,
      new Map([
        [0, leg(-12)],
        [1, leg(10)],
      ]),
      new Map(),
      opts,
    );
    // `above`: how high the path is there (the 3D Flight Map puts the mark on it): 0 at an impact.
    expect(marks.get(0)).toEqual([expect.objectContaining({ level: "danger", lat: 40.001, lon: -86.999, above: 0 })]);
    expect(marks.get(0)![0].text).toContain("12 m below");
    expect(marks.get(1)![0]).toMatchObject({ level: "warn", above: 10 });
    expect(marks.get(1)![0].text).toContain("120 m along it");
    expect(groundMarksOf(items, PLANE, new Map([[0, leg(31)]]), new Map(), opts).size).toBe(0);
  });

  it("into the ground: a red mark at each stretch's first point of impact; deepest in the text", () => {
    const ter = leg(-30, {
      clearance: {
        m: -30,
        at: 900,
        lat: 40.009,
        lon: -87,
        impacts: [
          { at: 300, lat: 40.003, lon: -87 },
          { at: 800, lat: 40.008, lon: -87 },
        ],
      },
    });
    const marks = groundMarksOf(items, PLANE, new Map([[0, ter]]), new Map(), opts).get(0)!;
    expect(marks.map((m) => [m.level, m.lat])).toEqual([
      ["danger", 40.003],
      ["danger", 40.008],
    ]);
    expect(marks[0].text).toContain("300 m along it (first)");
    expect(marks[0].text).toContain("30 m below it at the deepest");
  });

  it("after a takeoff, only into the ground is marked", () => {
    expect(groundMarksOf(items, PLANE, new Map([[0, leg(10, { redOnly: true })]]), new Map(), opts).size).toBe(0);
    expect(groundMarksOf(items, PLANE, new Map([[0, leg(-10, { redOnly: true })]]), new Map(), opts).get(0)![0].level).toBe("danger");
  });

  it("names a DO_JUMP's leg as the jump", () => {
    const marks = groundMarksOf(items, PLANE, new Map([[2, leg(-5)]]), new Map(), opts);
    expect(marks.get(2)![0].text).toContain("the jump from the waypoint before it");
  });

  it("marks a loiter circle by its side, alongside the leg to it", () => {
    const loiter: LoiterState = {
      status: "ok",
      checked: true,
      terrain: false,
      aboveHome: null,
      clearance: { m: 5, at: 0, lat: 40.002, lon: -87.003, bearing: 268 },
    };
    const marks = groundMarksOf(items, PLANE, new Map([[1, leg(-1)]]), new Map([[1, loiter]]), opts).get(1)!;
    expect(marks.map((m) => m.level)).toEqual(["danger", "warn"]);
    expect(marks[1].text).toContain("on its west side");
    expect(marks[1]).toMatchObject({ lat: 40.002, lon: -87.003, kind: "loiter" });
    expect(marks[0]).toMatchObject({ kind: "leg" });
    expect(marksLevel(marks)).toBe("danger");
  });

  it("a loiter whose radius is assumed says so", () => {
    const loiter: LoiterState = {
      status: "ok",
      checked: true,
      terrain: false,
      aboveHome: null,
      assumed: true,
      clearance: { m: -4, at: 0, lat: 40.002, lon: -87.003, bearing: 90 },
    };
    const [m] = groundMarksOf(items, PLANE, new Map(), new Map([[1, loiter]]), opts).get(1)!;
    expect(m.text).toContain("ArduPlane's default WP_LOITER_RAD, 60 m");
  });

  it("no terrain data: a warning with no place on the map", () => {
    const marks = groundMarksOf(items, PLANE, new Map([[0, leg(0, { status: "missing", clearance: null })]]), new Map(), opts);
    expect(marks.get(0)![0]).toMatchObject({ level: "warn" });
    expect(marks.get(0)![0].lat).toBeUndefined();
  });

  it("a known danger stays while another departure to the row is loading or missing", () => {
    const loading = groundMarksOf(items, PLANE, new Map([[0, leg(-8, { status: "loading" })]]), new Map(), opts).get(0)!;
    expect(loading.map((m) => m.level)).toEqual(["danger"]);
    const missing = groundMarksOf(items, PLANE, new Map([[0, leg(-8, { status: "missing" })]]), new Map(), opts).get(0)!;
    expect(missing.map((m) => m.level)).toEqual(["danger", "warn"]);
    expect(missing[1].text).toContain("no terrain data");
  });

  it("a row flown to two ways (after a DO_JUMP) marks each leg into the ground where it is, worst first", () => {
    const pass = (m: number, lat: number) => ({ clearance: { m, at: 50, lat, lon: -87 }, aboveHome: null });
    const ter = leg(-20, { passes: [pass(-5, 40.01), pass(-20, 40.02), pass(80, 40.03)] });
    const marks = groundMarksOf(items, PLANE, new Map([[0, ter]]), new Map(), opts).get(0)!;
    expect(marks.map((m) => [m.level, m.lat])).toEqual([
      ["danger", 40.02],
      ["danger", 40.01],
    ]); // -20 m, then -5 m
    const warn = leg(10, { passes: [pass(10, 40.01), pass(-3, 40.02)] });
    expect(
      groundMarksOf(items, PLANE, new Map([[0, warn]]), new Map(), opts)
        .get(0)!
        .map((m) => m.level),
    ).toEqual(["danger", "warn"]);
  });

  it("with TERRAIN_ENABLE 0, a Terrain leg is checked as flown above home", () => {
    const ter = leg(50, { terrain: true, checked: false, clearance: null, aboveHome: { aoc: 0, clearance: { m: -3, at: 0, lat: 40, lon: -87 } } });
    expect(groundMarksOf(items, PLANE, new Map([[0, ter]]), new Map(), opts).size).toBe(0);
    expect(groundMarksOf(items, PLANE, new Map([[0, ter]]), new Map(), { ...opts, terrainOffPlane: true }).get(0)![0].text).toContain("Flown above home");
  });
});
