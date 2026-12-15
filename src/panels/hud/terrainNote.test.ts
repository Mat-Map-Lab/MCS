// "PreArm: waiting for terrain data" gets an explanation: what the vehicle's terrain database
// reports and what MCS couldn't send it; MCS's terrain messages reach the Messages panel as its own.
import { describe, expect, it } from "vitest";
import { startApp, vehicle } from "../../test/harness";
import { terrainNote } from "./terrainNote";

describe("terrain note", () => {
  it("says nothing for a vehicle without terrain", () => {
    expect(terrainNote(vehicle())).toEqual([]);
  });

  it("names the areas MCS can't send, then the vehicle's counts", () => {
    const v = vehicle({
      terrain: { terrainHeight: null, currentHeight: null, spacing: 0, pending: 54, loaded: 2, stale: false },
      terrainSupply: {
        requested: true,
        blocksSent: 2,
        noSource: false,
        areas: [
          { name: "N41W088", gap: "offline" },
          { name: "N42W088", gap: "downloading" },
        ],
      },
    });
    const note = terrainNote(v);
    expect(note).toHaveLength(3);
    expect(note[0]).toContain("N41W088");
    expect(note[0]).toContain("MCS is offline");
    expect(note[1]).toContain("Downloading terrain for N42W088");
    expect(note[2]).toBe("The vehicle lacks 54 terrain blocks and holds 2; MCS has sent 2.");
  });

  it("says a position and home are missing when no blocks are (a board with no GPS)", () => {
    const loaded = { terrainHeight: null, currentHeight: null, spacing: 100, pending: 0, loaded: 336, stale: false };
    const supply = { requested: true, blocksSent: 336, noSource: false, areas: [] };
    const noGps = terrainNote(vehicle({ hasPosition: false, home: null, terrain: loaded, terrainSupply: supply }));
    expect(noGps).toEqual([
      "The vehicle lacks 0 terrain blocks and holds 336; MCS has sent 336.",
      "It has all the blocks it asked for. The autopilot also needs its own position and home (a GPS fix) before this check passes.",
    ]);
    const placed = terrainNote(
      vehicle({ hasPosition: true, home: { lat: 41.86, lon: -87.61, alt: 180 }, terrain: { ...loaded, terrainHeight: 180 }, terrainSupply: supply }),
    );
    expect(placed).toEqual(["The vehicle lacks 0 terrain blocks and holds 336; MCS has sent 336."]);
  });

  it("shows MCS's terrain messages as MCS's, not the vehicle's", async () => {
    const app = await startApp();
    await app.emit("gcs-message", { sysid: 1, severity: 4, text: "Terrain: vehicle 1 needs N41W088", time: 0 });
    const [m] = app.telemetry.messagesStore.get();
    expect(m).toMatchObject({ source: "gcs", sysid: 1, severity: 4, text: "Terrain: vehicle 1 needs N41W088" });
  });
});
