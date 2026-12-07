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
});
