// The web demo's pretend plane: it flies its mission (waypoints in order, DO_JUMP), answers mode
// changes and refuses to disarm in the air unless forced.
import { describe, expect, it } from "vitest";
import { distanceM } from "../core/fields";
import type { Mission, MissionItem } from "../core/types";
import { MODE } from "./data";
import { DemoPlane, HOME } from "./vehicle";

const item = (command: number, x = 0, y = 0, z = 100, p: Partial<MissionItem> = {}): MissionItem => ({
  command, frame: 3, param1: 0, param2: 0, param3: 0, param4: 0, x, y, z, autocontinue: true, ...p,
});
// Two waypoints ~500 m north and east of home, then jump back to the first, twice.
const A = [HOME.lat + 0.0045, HOME.lon];
const B = [HOME.lat + 0.0045, HOME.lon + 0.006];
const mission: Mission = {
  home: null,
  items: [item(16, A[0], A[1]), item(16, B[0], B[1]), item(177, 0, 0, 0, { param1: 1, param2: 2 })],
};

function fly(p: DemoPlane, seconds: number, until?: () => boolean) {
  for (let t = 0; t < seconds * 10; t++) {
    p.step(0.1);
    if (until?.()) return true;
  }
  return false;
}

describe("demo plane", () => {
  it("flies its waypoints in order and follows DO_JUMP", () => {
    const said: string[] = [];
    const p = new DemoPlane((t) => said.push(t));
    p.startFlying(mission);
    expect(p.current).toBe(1);
    expect(fly(p, 120, () => p.current === 2)).toBe(true);
    expect(distanceM(p.lat, p.lon, A[0], A[1])).toBeLessThan(60);
    expect(fly(p, 120, () => p.current === 1)).toBe(true); // B reached, jumped back
    expect(said).toContain("Jump to 1, 1 left");
    expect(p.snapshot().readouts.modeName).toBe("Auto");
  });

  it("holds altitude near the mission's", () => {
    const p = new DemoPlane(() => {});
    p.startFlying(mission);
    fly(p, 60);
    expect(Math.abs(p.alt - (HOME.alt + 100))).toBeLessThan(10);
  });

  it("refuses to disarm in the air unless forced", () => {
    const p = new DemoPlane(() => {});
    p.startFlying(mission);
    expect(p.arm(false, false)).toMatch(/refused/);
    expect(p.armed).toBe(true);
    expect(p.arm(false, true)).toBeNull();
    expect(p.armed).toBe(false);
    // Engine off: it glides down and lands.
    expect(fly(p, 300, () => p.onGround)).toBe(true);
  });

  it("circles home in RTL", () => {
    const p = new DemoPlane(() => {});
    p.startFlying(mission);
    p.setMode(MODE.RTL);
    fly(p, 180);
    expect(distanceM(p.lat, p.lon, HOME.lat, HOME.lon)).toBeLessThan(150);
  });
});
