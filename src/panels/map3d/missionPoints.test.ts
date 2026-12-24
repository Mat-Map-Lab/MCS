import { describe, expect, it, vi } from "vitest";
import type { MissionItem } from "../../core/types";

/** terrain_elevations: the ground under each point asked for (null: unknown). */
let ground: (number | null)[] = [];
vi.mock("../../core/api", () => ({ api: { terrainElevations: (pts: unknown[]) => Promise.resolve(pts.map((_, i) => ground[i] ?? null)) } }));
const { followLatest, followMission, missionPoints } = await import("./Map3dPanel");

const wp = (frame: number, lat: number, z: number): MissionItem =>
  ({ command: 16, frame, param1: 0, param2: 0, param3: 0, param4: 0, x: lat, y: -112, z, autocontinue: true }) as MissionItem;
const home = wp(0, 36, 2000);

describe("missionPoints", () => {
  it("leaves a point whose ground is unknown out, with a gap in the line there", async () => {
    ground = [null];
    const r = await missionPoints(home, [wp(3, 36.01, 100), wp(10, 36.02, 50), wp(3, 36.03, 100)]);
    expect(r.unknown).toBe(true);
    expect(r.partial).toBe(true);
    expect(r.marks.map((m) => m.label)).toEqual(["H", "1", "3"]);
    expect(r.path).toEqual([
      [
        [-112, 36, 2000],
        [-112, 36.01, 2100],
      ],
      [[-112, 36.03, 2100]],
    ]);
    ground = [1500];
    const back = await missionPoints(home, [wp(3, 36.01, 100), wp(10, 36.02, 50), wp(3, 36.03, 100)]);
    expect(back.unknown).toBe(false);
    expect(back.partial).toBe(false);
    expect(back.path).toEqual([
      [
        [-112, 36, 2000],
        [-112, 36.01, 2100],
        [-112, 36.02, 1550],
        [-112, 36.03, 2100],
      ],
    ]);
  });

  it("measures points above home from the vehicle's home when the mission has none, else waits", async () => {
    expect((await missionPoints(null, [wp(3, 36.01, 100)], 1800)).path).toEqual([[[-112, 36.01, 1900]]]);
    // A home of 0, 0 is none (its altitude of 0 put the markers below the ground).
    const unset = { ...home, x: 0, y: 0, z: 0 };
    expect((await missionPoints(unset, [wp(3, 36.01, 100)], 1800)).path).toEqual([[[-112, 36.01, 1900]]]);
    const none = await missionPoints(null, [wp(3, 36.01, 100), wp(0, 36.02, 2500)]);
    expect(none.marks.map((m) => m.label)).toEqual(["2"]);
    expect(none.unknown).toBe(false); // nothing to ask again: the home's arrival redraws it
  });

  it("draws the vehicle's mission above the plan's home while the vehicle has none", async () => {
    ground = [1500];
    const { drawnVehicleMission } = await import("./planView");
    // As a Cube without GPS answers a read: every item, and a home of 0, 0.
    const read = { home: { ...home, x: 0, y: 0, z: 0 }, items: [wp(3, 36.01, 100), wp(10, 36.02, 50), wp(3, 36.03, 100)] };
    const labels = async (m: typeof read | ReturnType<typeof drawnVehicleMission>["mission"]) =>
      (await missionPoints(m.home, m.items)).marks.map((x) => x.label);
    expect(await labels(read)).toEqual(["2"]);
    const drawn = drawnVehicleMission(read, false, home);
    expect(drawn.fromPlan).toBe(true);
    expect(await labels(drawn.mission)).toEqual(["H", "1", "2", "3"]);
    // Its own home, once it has one, and never one that isn't set.
    expect(drawnVehicleMission(read, true, home)).toEqual({ mission: read, fromPlan: false });
    expect(drawnVehicleMission({ ...read, home }, false, wp(0, 40, 1))).toEqual({ mission: { ...read, home }, fromPlan: false });
    expect(drawnVehicleMission(read, false, null).fromPlan).toBe(false);
  });

  it("redraws the path and markers once the ground is known, then stops asking", async () => {
    vi.useFakeTimers();
    try {
      ground = [null];
      const drawn: { labels: string[]; path: unknown }[] = [];
      const stop = followMission(home, [wp(3, 36.01, 100), wp(10, 36.02, 50)], null, ({ marks, path }) => {
        drawn.push({ labels: marks.map((m) => m.label), path });
        return true;
      });
      await vi.advanceTimersByTimeAsync(0);
      expect(drawn).toHaveLength(1);
      expect(drawn[0].labels).toEqual(["H", "1"]); // the terrain-frame point left out for now
      ground = [1500]; // the terrain arrives
      await vi.advanceTimersByTimeAsync(3000);
      expect(drawn).toHaveLength(2);
      expect(drawn[1].labels).toEqual(["H", "1", "2"]);
      expect(drawn[1].path).toEqual([
        [
          [-112, 36, 2000],
          [-112, 36.01, 2100],
          [-112, 36.02, 1550],
        ],
      ]);
      await vi.advanceTimersByTimeAsync(120_000);
      expect(drawn).toHaveLength(2); // all known: no more asking
      stop();
    } finally {
      vi.useRealTimers();
    }
  });

  it("stops when there is nowhere to draw, or when stopped", async () => {
    vi.useFakeTimers();
    try {
      ground = [null];
      let calls = 0;
      followMission(home, [wp(10, 36.02, 50)], null, () => (++calls, false));
      await vi.advanceTimersByTimeAsync(120_000);
      expect(calls).toBe(1);
      calls = 0;
      const stop = followMission(home, [wp(10, 36.02, 50)], null, () => (++calls, true));
      await vi.advanceTimersByTimeAsync(0);
      stop();
      await vi.advanceTimersByTimeAsync(120_000);
      expect(calls).toBe(1);
    } finally {
      vi.useRealTimers();
    }
  });

  it("followLatest (a drag): a change doesn't drop the answer on its way, but an older one never draws over a newer", async () => {
    ground = [1500];
    const order = { started: 0, drawn: 0 };
    const drawn: number[] = [];
    // Three changes before any answer: each stopped by the next, all answer, in order.
    const stops = [100, 200, 300].map((z) => followLatest(order, home, [wp(3, 36.01, z)], null, ({ marks }) => (drawn.push(marks[1].p[2]), true)));
    stops.slice(0, 2).forEach((stop) => stop());
    await vi.waitFor(() => expect(order.drawn).toBe(3));
    expect(drawn).toEqual([2100, 2200, 2300]);
    // A newer one drawn first: the older answer is left out.
    drawn.length = 0;
    const late = { started: 5, drawn: 7 };
    followLatest(late, home, [wp(3, 36.01, 100)], null, ({ marks }) => (drawn.push(marks[1].p[2]), true));
    await Promise.resolve();
    await Promise.resolve();
    expect(drawn).toEqual([]);
  });
});
