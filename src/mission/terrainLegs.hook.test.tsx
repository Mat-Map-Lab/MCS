// useTerrainLegs: looks the ground up along legs with a Terrain end, one request at a time, asks
// again while a square downloads, and says when there is no data.
import { act as reactAct, renderHook } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { MissionItem } from "../core/types";
import { startApp } from "../test/harness";

const wp = (lon: number, frame: number, z = 100): MissionItem => ({
  command: 16, frame, param1: 0, param2: 0, param3: 0, param4: 0, x: 40, y: lon, z, autocontinue: true,
});
const home: MissionItem = { ...wp(-87.01, 0, 200) };
const settle = () => reactAct(() => new Promise((r) => setTimeout(r, 0)));

afterEach(() => vi.useRealTimers());

describe("useTerrainLegs", () => {
  it("works out the legs once the ground arrives, only for legs with a Terrain end", async () => {
    const app = await startApp({
      connected: false,
      reply: (cmd, a) => (cmd === "terrain_elevations" ? (a.points as [number, number][]).map(() => 200) : undefined),
    });
    const { useTerrainLegs } = await import("./terrainLegs");
    const items = [wp(-87, 3), wp(-86.99, 10), wp(-86.98, 3)];
    const { result } = renderHook(() => useTerrainLegs(home, items, true));
    expect(result.current.get(1)?.status).toBe("loading");
    await settle();
    await settle();
    expect([...result.current.keys()]).toEqual([1, 2]); // H → 1 is Abs → Rel
    const leg = result.current.get(1)!;
    expect(leg.status).toBe("ok");
    // 300 m AMSL (Rel 100 over home 200) to 100 m over 200 m ground: level.
    expect(leg.follow!.aoc).toBeCloseTo(0, 6);
    expect(leg.aboveHome!.clearance!.m).toBeCloseTo(100, 6);
    expect(app.commands().filter((c) => c.cmd === "terrain_elevations")).toHaveLength(1);
  });

  it("doesn't look the ground up before the old saved Online box is handed to Rust (it starts online)", async () => {
    const app = await startApp({
      connected: false,
      reply: (cmd, a) => (cmd === "terrain_elevations" ? (a.points as [number, number][]).map(() => 200) : undefined),
    });
    const { setSetting } = await import("../core/settings");
    setSetting("map.online", false);
    const { useTerrainLegs } = await import("./terrainLegs");
    renderHook(() => useTerrainLegs(home, [wp(-87, 3), wp(-86.99, 10)], true));
    await settle();
    await settle();
    const cmds = app.commands().map((c) => c.cmd);
    const off = cmds.indexOf("net_set_state");
    expect(off).toBeGreaterThanOrEqual(0);
    expect(app.commands()[off].args).toEqual({ network: "off" });
    expect(off).toBeLessThan(cmds.indexOf("terrain_elevations"));
  });

  it("hands the old box over once; then Rust's network state decides each download", async () => {
    const app = await startApp({
      connected: false,
      reply: (cmd, a) => (cmd === "terrain_elevations" ? (a.points as [number, number][]).map(() => 200) : undefined),
    });
    const { getSetting, setSetting } = await import("../core/settings");
    setSetting("map.online", true);
    const { useTerrainLegs } = await import("./terrainLegs");
    renderHook(() => useTerrainLegs(home, [wp(-87, 3), wp(-86.99, 10)], true));
    await settle();
    await settle();
    const cmds = app.commands().map((c) => c.cmd);
    expect(cmds).not.toContain("net_set_state"); // it was on: nothing to hand over
    expect(cmds).not.toContain("set_map_online");
    expect(cmds).toContain("terrain_elevations");
    expect(getSetting("net.migrated.v1", false)).toBe(true);
  });

  it("checks straight legs against the ground: not from home, not to or from a land; after a takeoff, red only", async () => {
    await startApp({
      connected: false,
      reply: (cmd, a) => (cmd === "terrain_elevations" ? (a.points as [number, number][]).map(([, lon]) => (lon > -86.985 && lon < -86.975 ? 350 : 200)) : undefined),
    });
    const { useTerrainLegs } = await import("./terrainLegs");
    const TAKEOFF = 22;
    const LAND = 21;
    // Home at 200 m; Rel 100 = 300 m AMSL, over a 350 m ridge between items 2 and 3.
    const items = [{ ...wp(-87, 3), command: TAKEOFF }, wp(-86.99, 3), wp(-86.97, 3), { ...wp(-86.96, 3, 0), command: LAND }, wp(-86.95, 10)];
    const { result } = renderHook(() => useTerrainLegs(home, items, true, true, 15));
    await settle();
    await settle();
    // Not looked at: H → 1 (from home), 3 → 4 (to the land). 1 → 2, after the takeoff: red only.
    expect([...result.current.keys()]).toEqual([1, 2, 4]);
    expect(result.current.get(1)).toMatchObject({ checked: true, redOnly: true });
    const ridge = result.current.get(2)!;
    expect(ridge.checked).toBe(true);
    expect(ridge.clearance!.m).toBeCloseTo(-50, 6);
    const ter = result.current.get(4)!; // from the land to a Terrain waypoint: follows the ground
    expect([ter.terrain, ter.checked]).toEqual([true, false]);
  });

  it("asks again while a square downloads, and says when there is no data", async () => {
    let downloading = true;
    await startApp({
      connected: false,
      reply: (cmd, a) => {
        if (cmd === "terrain_elevations") return (a.points as unknown[]).map(() => (downloading ? null : 150));
        if (cmd === "terrain_at") return { elevation: null, status: downloading ? "downloading" : "offline" };
        return undefined;
      },
    });
    const { useTerrainLegs } = await import("./terrainLegs");
    const items = [wp(-87, 10), wp(-86.99, 10)];
    vi.useFakeTimers();
    const { result } = renderHook(() => useTerrainLegs(home, items, true));
    await reactAct(() => vi.advanceTimersByTimeAsync(0));
    expect(result.current.get(1)?.status).toBe("loading");
    downloading = false;
    await reactAct(() => vi.advanceTimersByTimeAsync(2000)); // asked again: the square came in
    expect(result.current.get(1)?.status).toBe("ok");
    expect(result.current.get(1)!.follow!.aoc).toBeCloseTo(0, 6);
  });

  it("a tile with no data doesn't stop another in the same 1° square from being asked again", async () => {
    // Terrain Tiles: the leg crosses from tile column 1063 into 1064 (west of / at -86.484375).
    // The western tile is downloading, the eastern has none; both are in the square 40, -87.
    let downloading = true;
    const west = (lon: number) => lon < -86.484375;
    await startApp({
      connected: false,
      reply: (cmd, a) => {
        if (cmd === "terrain_elevations") return (a.points as [number, number][]).map(([, lon]) => (west(lon) && !downloading ? 150 : null));
        if (cmd === "terrain_at") {
          if (!west(a.lon as number)) return { elevation: null, status: "missing" };
          return downloading ? { elevation: null, status: "downloading" } : { elevation: 150, status: "ok" };
        }
        return undefined;
      },
    });
    const { useTerrainLegs, groundAt } = await import("./terrainLegs");
    const items = [wp(-86.5, 3), wp(-86.4, 10)];
    vi.useFakeTimers();
    renderHook(() => useTerrainLegs(home, items, true));
    await reactAct(() => vi.advanceTimersByTimeAsync(0));
    downloading = false;
    await reactAct(() => vi.advanceTimersByTimeAsync(2000)); // asked again: the western tile came in
    expect(groundAt(40, -86.5)).toBe(150);
    expect(groundAt(40, -86.4)).toBe("missing");
  });

  it("asks the new terrain source when it changes during a lookup", async () => {
    let answer: ((h: number[]) => void) | null = null;
    const app = await startApp({
      connected: false,
      reply: (cmd, a) => {
        if (cmd === "terrain_elevations") {
          const pts = a.points as unknown[];
          if (!answer) return new Promise((r) => (answer = () => r(pts.map(() => 999)))); // the old source, late
          return pts.map(() => 200);
        }
        return undefined;
      },
    });
    const { useTerrainLegs } = await import("./terrainLegs");
    const { terrainStore } = await import("../core/terrainSource");
    // Some ground already known, so the dropped answer leaves the cache no smaller than before.
    const first = renderHook(() => useTerrainLegs(home, [wp(-86.5, 3), wp(-86.4, 10)], true));
    await settle();
    answer!([]); // the first lookup: answered at once
    await settle();
    await settle();
    first.unmount();
    answer = null;
    const items = [wp(-87, 3), wp(-86.99, 10)];
    const { result } = renderHook(() => useTerrainLegs(home, items, true));
    await settle();
    expect(answer).not.toBeNull();
    await reactAct(async () => terrainStore.set({ ...terrainStore.get(), dataset: "terrainTiles" }));
    await reactAct(async () => answer!([]));
    await settle();
    await settle();
    expect(app.commands().filter((c) => c.cmd === "terrain_elevations").length).toBeGreaterThanOrEqual(3);
    expect(result.current.get(1)?.status).toBe("ok");
    expect(result.current.get(1)!.follow!.aoc).toBeCloseTo(0, 6);
  });

  it("no data (offline): missing, but the above-home slope is still known", async () => {
    await startApp({
      connected: false,
      reply: (cmd, a) => {
        if (cmd === "terrain_elevations") return (a.points as unknown[]).map(() => null);
        if (cmd === "terrain_at") return { elevation: null, status: "offline" };
        return undefined;
      },
    });
    const { useTerrainLegs } = await import("./terrainLegs");
    const items = [wp(-87, 10, 100), wp(-86.99, 10, 150)];
    const { result } = renderHook(() => useTerrainLegs(home, items, true));
    await settle();
    await settle();
    const leg = result.current.get(1)!;
    expect(leg.status).toBe("missing");
    expect(leg.follow).toBeNull();
    expect(leg.aboveHome!.aoc).toBeGreaterThan(0);
    expect(leg.aboveHome!.clearance).toBeNull();
  });

  it("looks again when the maps go back online, the mission unchanged (#126)", async () => {
    let online = false;
    await startApp({
      connected: false,
      reply: (cmd, a) => {
        if (cmd === "terrain_elevations") return (a.points as unknown[]).map(() => (online ? 150 : null));
        if (cmd === "terrain_at") return online ? { elevation: 150, status: "ok" } : { elevation: null, status: "offline" };
        return undefined;
      },
    });
    const { useTerrainLegs } = await import("./terrainLegs");
    const { mapsOnlineAgainStore } = await import("../core/mapOnline");
    const items = [wp(-87, 10), wp(-86.99, 10)];
    const { result } = renderHook(() => useTerrainLegs(home, items, true));
    await settle();
    await settle();
    expect(result.current.get(1)?.status).toBe("missing");
    online = true;
    await reactAct(async () => mapsOnlineAgainStore.update((n) => n + 1));
    await settle();
    await settle();
    expect(result.current.get(1)?.status).toBe("ok");
  });

  it("an offline answer arriving after the maps went back online doesn't hide the ground", async () => {
    let online = false;
    let answerOffline: (() => void) | null = null;
    await startApp({
      connected: false,
      reply: (cmd, a) => {
        if (cmd === "terrain_elevations") return (a.points as unknown[]).map(() => (online ? 150 : null));
        if (cmd === "terrain_at") {
          if (online) return { elevation: 150, status: "ok" };
          // Decided offline, answered late: after the maps are back online.
          return new Promise((r) => (answerOffline = () => r({ elevation: null, status: "offline" })));
        }
        return undefined;
      },
    });
    const { useTerrainLegs } = await import("./terrainLegs");
    const { mapsOnlineAgainStore } = await import("../core/mapOnline");
    // One leg, in one 1° square (not from home: it is in the next square).
    const items = [wp(-86.5, 3), wp(-86.4, 10)];
    const { result } = renderHook(() => useTerrainLegs(home, items, true));
    await settle();
    expect(answerOffline).not.toBeNull();
    online = true;
    await reactAct(async () => mapsOnlineAgainStore.update((n) => n + 1));
    await reactAct(async () => answerOffline!());
    await settle();
    await settle();
    expect(result.current.get(1)?.status).toBe("ok");
  });
});

describe("useTerrainLegs: part of a leg's ground known", () => {
  it("marks what it knows while the rest is missing", async () => {
    // Relative 100 legs (300 m AMSL, home 200): a 330 m ridge on the first half, no data after it.
    await startApp({
      connected: false,
      reply: (cmd, a) => {
        if (cmd === "terrain_elevations") return (a.points as [number, number][]).map(([, lon]) => (lon < -86.995 ? 330 : null));
        if (cmd === "terrain_at") return { elevation: null, status: "offline" };
        return undefined;
      },
    });
    const { useTerrainLegs } = await import("./terrainLegs");
    const items = [wp(-87, 3), wp(-86.99, 3)];
    const { result } = renderHook(() => useTerrainLegs(home, items, true, true));
    await settle();
    await settle();
    const leg = result.current.get(1)!;
    expect(leg.status).toBe("missing");
    expect(leg.clearance!.m).toBeCloseTo(-30, 6);
  });
});

describe("useTerrainLegs: a leg the route skips", () => {
  it("still works out its slope for the table, with no marks", async () => {
    await startApp({
      connected: false,
      reply: (cmd, a) => (cmd === "terrain_elevations" ? (a.points as unknown[]).map(() => 200) : undefined),
    });
    const { catalogStore, PLANE } = await import("./catalog");
    const pm = (field: string, slot: 1 | 2 | 3 | 4) => ({ field, slot, vehicles: PLANE, choices: [] });
    const cmd = (id: number, params: ReturnType<typeof pm>[], hasLocation = true) => ({
      id, name: String(id), description: "", kind: "mission" as const, vehicles: PLANE, hasLocation, hasAlt: hasLocation, params,
    });
    catalogStore.set({ fields: [], commands: [cmd(16, []), cmd(177, [pm("jumpTo", 1), pm("repeat", 2)], false)] });
    const { useTerrainLegs } = await import("./terrainLegs");
    // 0 A, 1 jump to item 3 (seq 4; skips 2), 2 a Terrain waypoint, 3 B.
    const jump = { ...wp(0, 3), x: 0, y: 0, command: 177, param1: 4, param2: 1 };
    const items = [wp(-87, 3), jump, wp(-86.99, 10), wp(-86.98, 3)];
    const { result } = renderHook(() => useTerrainLegs(home, items, true, true, null, { family: PLANE, firstSeq: 1 }));
    await settle();
    await settle();
    const w = result.current.get(2)!;
    expect(w.skipped).toBe(true);
    expect(w.status).toBe("ok");
    expect(w.follow).not.toBeNull();
  });
});

describe("useLoiterClearances", () => {
  it("marks what it knows of a circle while the rest of its ground is missing", async () => {
    // A Relative 100 loiter (300 m AMSL, home 200): ground 310 m on its west half, none on its east.
    await startApp({
      connected: false,
      reply: (cmd, a) => {
        if (cmd === "terrain_elevations") return (a.points as [number, number][]).map(([, lon]) => (lon < -86.99 ? 310 : null));
        if (cmd === "terrain_at") return { elevation: null, status: "offline" };
        return undefined;
      },
    });
    const { useLoiterClearances } = await import("./terrainLegs");
    const items = [{ ...wp(-86.99, 3), command: 18 }];
    const circles = [{ index: 0, lat: 40, lon: -86.99, radius: 300, kind: "loiter" as const, fromParam: false, direction: "cw" as const }];
    const { result } = renderHook(() => useLoiterClearances(home, items, circles, true));
    await settle();
    await settle();
    const l = result.current.get(0)!;
    expect(l.status).toBe("missing");
    expect(l.clearance!.m).toBeCloseTo(-10, 6);
    expect(l.clearance!.lon).toBeLessThan(-86.99);
  });

  it("above home, a Terrain arrival counts even before the ground where it was is known", async () => {
    // Home 200; a Terrain 50 waypoint (250 m above home) to a Relative 200 LOITER_TO_ALT over 280 m
    // ground. The waypoint's ground never comes; above home it isn't needed: 250 - 280 = -30.
    await startApp({
      connected: false,
      reply: (cmd, a) => {
        if (cmd === "terrain_elevations") return (a.points as [number, number][]).map(([, lon]) => (lon < -86.98 ? 280 : null));
        if (cmd === "terrain_at") return { elevation: null, status: "offline" };
        return undefined;
      },
    });
    const { useLoiterClearances } = await import("./terrainLegs");
    const items = [wp(-86.97, 10, 50), { ...wp(-86.99, 3, 200), command: 31 }];
    const circles = [{ index: 1, lat: 40, lon: -86.99, radius: 300, kind: "loiter" as const, fromParam: false, direction: "cw" as const }];
    const { result } = renderHook(() => useLoiterClearances(home, items, circles, true));
    await settle();
    await settle();
    const l = result.current.get(1)!;
    expect(l.status).toBe("missing");
    expect(l.aboveHome!.m).toBeCloseTo(-30, 6);
    // As flown the arrival can't be placed yet: the circle at its own altitude (400 - 280).
    expect(l.clearance!.m).toBeCloseTo(120, 6);
  });
});
