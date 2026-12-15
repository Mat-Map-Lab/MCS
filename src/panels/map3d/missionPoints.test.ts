import { describe, expect, it, vi } from "vitest";
import type { MissionItem } from "../../core/types";

/** terrain_elevations: the ground under each point asked for (null: unknown). */
let ground: (number | null)[] = [];
vi.mock("../../core/api", () => ({ api: { terrainElevations: (pts: unknown[]) => Promise.resolve(pts.map((_, i) => ground[i] ?? null)) } }));
const { missionPoints } = await import("./Map3dPanel");

const wp = (frame: number, lat: number, z: number): MissionItem =>
  ({ command: 16, frame, param1: 0, param2: 0, param3: 0, param4: 0, x: lat, y: -112, z, autocontinue: true }) as MissionItem;
const home = wp(0, 36, 2000);

describe("missionPoints", () => {
  it("leaves a point whose ground is unknown out, with a gap in the line there", async () => {
    ground = [null];
    const r = await missionPoints(home, [wp(3, 36.01, 100), wp(10, 36.02, 50), wp(3, 36.03, 100)]);
    expect(r.unknown).toBe(true);
    expect(r.marks.map((m) => m.label)).toEqual(["H", "1", "3"]);
    expect(r.path).toEqual([
      [[-112, 36, 2000], [-112, 36.01, 2100]],
      [[-112, 36.03, 2100]],
    ]);
    ground = [1500];
    const back = await missionPoints(home, [wp(3, 36.01, 100), wp(10, 36.02, 50), wp(3, 36.03, 100)]);
    expect(back.unknown).toBe(false);
    expect(back.path).toEqual([[[-112, 36, 2000], [-112, 36.01, 2100], [-112, 36.02, 1550], [-112, 36.03, 2100]]]);
  });

  it("measures points above home from the vehicle's home when the mission has none, else waits", async () => {
    expect((await missionPoints(null, [wp(3, 36.01, 100)], 1800)).path).toEqual([[[-112, 36.01, 1900]]]);
    const none = await missionPoints(null, [wp(3, 36.01, 100), wp(0, 36.02, 2500)]);
    expect(none.marks.map((m) => m.label)).toEqual(["2"]);
    expect(none.unknown).toBe(false); // nothing to ask again: the home's arrival redraws it
  });
});
