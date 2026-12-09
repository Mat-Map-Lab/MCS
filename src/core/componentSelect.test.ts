// The connection bar's vehicle list (Mission Planner's sysid list): it starts on a vehicle's
// autopilot (never on the ADS-B receiver heard first), follows the vehicle shown, and VEHICLE reads
// and writes the parameters of the component picked, without the vehicle's dictionary.
import { describe, expect, it } from "vitest";
import type { LinkComponent } from "./types";
import { startApp, vehicle } from "../test/harness";

const adsb: LinkComponent = { sysid: 1, compid: 0, name: "ADSB", autopilot: false };
const radio: LinkComponent = { sysid: 51, compid: 68, name: "TELEMETRY_RADIO", autopilot: false };

describe("vehicle list", () => {
  it("defaults to a vehicle's autopilot, not a component heard before it", async () => {
    const app = await startApp();
    const t = app.telemetry;
    await app.sendTelemetry([], [adsb]); // the receiver's heartbeat came first
    expect(t.selectedComponentStore.get()).toBeNull();
    await app.sendTelemetry(vehicle(), [adsb]);
    expect(t.selectedComponentStore.get()).toEqual({ sysid: 1, compid: 1 });
  });

  it("follows the vehicle shown, and a picked component shows its vehicle", async () => {
    const app = await startApp();
    const t = app.telemetry;
    const two = [vehicle(), vehicle({ sysid: 2 })];
    await app.sendTelemetry(two, [adsb, radio]);
    t.selectComponent({ sysid: 1, compid: 0 });
    await app.sendTelemetry(two, [adsb, radio]);
    expect([t.selectedComponentStore.get(), t.selectedSysidStore.get()]).toEqual([{ sysid: 1, compid: 0 }, 1]);
    // Another vehicle shown (a click on its map marker): its autopilot is picked.
    t.selectedSysidStore.set(2);
    expect(t.selectedComponentStore.get()).toEqual({ sysid: 2, compid: 1 });
    t.selectComponent({ sysid: 1, compid: 0 });
    expect([t.selectedComponentStore.get(), t.selectedSysidStore.get()]).toEqual([{ sysid: 1, compid: 0 }, 1]);
    // A system with no vehicle (a radio): picked, while the HUD stays on the vehicle.
    t.selectComponent({ sysid: 51, compid: 68 });
    await app.sendTelemetry(two, [adsb, radio]);
    expect([t.selectedComponentStore.get(), t.selectedSysidStore.get()]).toEqual([{ sysid: 51, compid: 68 }, 1]);
    // It leaves the link: back to the vehicle's autopilot.
    await app.sendTelemetry(two, [adsb]);
    expect(t.selectedComponentStore.get()).toEqual({ sysid: 1, compid: 1 });
  });

  it("VEHICLE reads and writes the picked component's parameters", async () => {
    const app = await startApp({
      reply: (cmd, a) => {
        if (cmd === "params_download") {
          const name = a.compid === 0 ? "ADSB_SQUAWK" : "ARSPD_USE";
          return { params: [{ name, value: 1, ptype: 6, default: null }], hasDefaults: false, via: "list" };
        }
        if (cmd === "param_set") return a.value;
        return undefined;
      },
    });
    const ps = await import("../vehicle/paramStore");
    ps.metaStore.set({
      source: "ArduPilot", docsMatch: "latest", docsVersion: null, vehicleVersion: null, fileDate: "2026-11-30", firmware: "ArduPlane", key: "ArduPlane|",
      params: { ADSB_SQUAWK: { displayName: "Squawk", description: "", units: "", range: null, increment: null, values: [], bitmask: [], readOnly: false, rebootRequired: false, user: "Standard" } },
    });
    await app.sendTelemetry(vehicle(), [adsb]);
    app.telemetry.selectComponent({ sysid: 1, compid: 0 });
    await ps.refreshParams();
    const s = ps.paramStore.get();
    expect([s.sysid, s.compid, s.component, s.firmware, s.params.map((p) => p.name)]).toEqual([1, 0, "1-ADSB", null, ["ADSB_SQUAWK"]]);
    // The vehicle's dictionary doesn't describe the receiver's parameters, nor do the vehicle's
    // own pages use them.
    expect(ps.metaFor("ADSB_SQUAWK")).toBeUndefined();
    expect(ps.findParam(1, ["ADSB_SQUAWK"])).toBeUndefined();
    expect(ps.fromAutopilot(s, app.telemetry.vehicleStore.get())).toBe(false);
    expect(ps.fromLink(s)).toBe(true);

    ps.setPending("ADSB_SQUAWK", 1200);
    expect((await ps.writePending()).written).toEqual(["ADSB_SQUAWK"]);
    await ps.commitToFlash();
    const sent = app.commands().filter((c) => c.cmd.startsWith("param"));
    expect(sent.map((c) => [c.cmd, c.args.sysid, c.args.compid])).toEqual([
      ["params_download", 1, 0],
      ["param_set", 1, 0],
      ["params_commit", 1, 0],
    ]);

    // The receiver leaves the link: its edits can't be written any more.
    await app.sendTelemetry(vehicle());
    ps.setPending("ADSB_SQUAWK", 7000);
    await expect(ps.writePending()).rejects.toThrow("1-ADSB is no longer on the link");
  });
});
