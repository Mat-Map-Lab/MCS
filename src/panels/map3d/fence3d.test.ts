import { afterEach, describe, expect, it, vi } from "vitest";
import type { MissionItem } from "../../core/types";
import { selectedSysidStore } from "../../core/telemetry";
import { fenceShapes } from "../../mission/fence";
import { CMD, loadMission } from "../../mission/planStore";
import { vehicleListStore } from "../../mission/vehicleMission";
import { fenceFeatures } from "../map/fenceOverlay";
import { selectedFence } from "./fence3d";

const item = (command: number, x: number, y: number, param1 = 0): MissionItem => ({
  command,
  frame: 0,
  param1,
  param2: 0,
  param3: 0,
  param4: 0,
  x,
  y,
  z: 0,
  autocontinue: true,
});

/** As read from a vehicle: a 4-corner inclusion polygon (P1 = corner count), an exclusion circle,
 *  the return point. */
const FENCE = [
  item(CMD.POLY_IN, 41.86, -87.62, 4),
  item(CMD.POLY_IN, 41.86, -87.6, 4),
  item(CMD.POLY_IN, 41.87, -87.6, 4),
  item(CMD.POLY_IN, 41.87, -87.62, 4),
  item(CMD.CIRCLE_OUT, 41.865, -87.61, 150),
  item(CMD.RETURN, 41.861, -87.611),
];

afterEach(() => {
  vehicleListStore("fence").set(null);
  vi.restoreAllMocks();
});

describe("the 3D views' fence", () => {
  it("is the selected vehicle's, as the DATA map shows it", () => {
    vehicleListStore("fence").set({ sysid: 1, mission: { home: null, items: FENCE } });
    // The selection follows the telemetry snapshot (no vehicles here): stubbed.
    const sel = vi.spyOn(selectedSysidStore, "get").mockReturnValue(1);
    expect(selectedFence()).toEqual(FENCE);
    sel.mockReturnValue(2);
    expect(selectedFence()).toEqual([]);
  });

  it("is the plan's with no vehicle, where the plan is shown", () => {
    loadMission({ home: null, items: FENCE }, false, "fence");
    const planned = selectedFence(true).map((i) => [i.command, i.x]);
    expect(planned).toEqual(FENCE.map((i) => [i.command, i.x]));
    expect(selectedFence()).toEqual([]); // Synthetic Vision: the vehicle's only
    vi.spyOn(selectedSysidStore, "get").mockReturnValue(1);
    expect(selectedFence(true)).toEqual([]);
    // A map in 3D editing the plan: the plan's, whatever the vehicle.
    expect(selectedFence(true, true).map((i) => [i.command, i.x])).toEqual(planned);
    loadMission({ home: null, items: [] }, false, "fence");
  });

  it("draws inclusion and exclusion areas, not the return point", () => {
    const f = fenceFeatures(fenceShapes(FENCE)).features;
    expect(f.map((x) => [x.geometry.type, x.properties.inclusion])).toEqual([
      ["Polygon", true],
      ["Polygon", false],
    ]);
    // The polygon's ring is closed, lon / lat.
    const ring = (f[0].geometry as GeoJSON.Polygon).coordinates[0];
    expect(ring[0]).toEqual([-87.62, 41.86]);
    expect(ring.at(-1)).toEqual(ring[0]);
  });
});
