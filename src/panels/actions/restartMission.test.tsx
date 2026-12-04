// Component test: the Actions tab's Restart Mission tile makes the mission's first item the
// current one (ArduPilot item 1, home being 0; PX4 item 0), after the usual two-click confirm.
import { act as reactAct, fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { VehicleState } from "../../core/types";
import { startApp, vehicle, type App } from "../../test/harness";

let app: App;

beforeEach(async () => {
  vi.useFakeTimers();
  app = await startApp();
});

const settle = (ms = 0) => reactAct(() => vi.advanceTimersByTimeAsync(ms));

/** The tile for `v`, with a mission of `n` waypoints read from it. */
async function showTile(v: VehicleState, n: number) {
  const { vehicleMissionStore } = await import("../../mission/vehicleMission");
  const items = Array.from({ length: n }, (_, i) => ({ command: 16, frame: 3, x: 41.87 + i / 1000, y: -87.61, z: 100, params: [0, 0, 0, 0] }));
  vehicleMissionStore.set({ sysid: v.sysid, mission: { home: null, items } } as never);
  const { TILE_BY_TYPE } = await import("./actionTiles");
  const def = TILE_BY_TYPE.get("restartMission")!;
  render(<>{def.render({ v, modes: [], tile: { key: "r", type: "restartMission", x: 0, y: 0, w: 1, h: 1 } })}</>);
  return screen.getByRole("button", { name: "Restart Mission" });
}

describe("Restart Mission tile", () => {
  it("asks, then sends ArduPilot back to item 1", async () => {
    const btn = await showTile(vehicle({ currentWp: 4 }), 5);
    fireEvent.click(btn);
    await settle();
    expect(app.commands()).toEqual([]); // first click only asks
    expect(btn).toHaveTextContent("Restart from 1?");
    fireEvent.click(btn);
    await settle();
    expect(app.commands()).toEqual([{ cmd: "set_mission_current", args: { sysid: 1, seq: 1 } }]);
  });

  it("PX4 has no home item: its first item is 0", async () => {
    const btn = await showTile(vehicle({ firmware: "Px4", currentWp: 3 }), 4);
    fireEvent.click(btn);
    fireEvent.click(btn);
    await settle();
    expect(app.commands()).toEqual([{ cmd: "set_mission_current", args: { sysid: 1, seq: 0 } }]);
  });

  it("is off until a mission has been read from the vehicle", async () => {
    const btn = await showTile(vehicle(), 0);
    expect(btn).toBeDisabled();
    expect(btn).toHaveAttribute("title", "No mission read from the vehicle");
  });
});
