// The parameter dictionary follows the vehicle's firmware version: asked for again (with the vehicle)
// when its version arrives after it connected, never twice for the same version, and an older
// request answering late doesn't replace a newer one.
import { describe, expect, it, vi } from "vitest";
import type { MetaSet } from "../core/types";
import { startApp, vehicle } from "../test/harness";

const v457 = { major: 4, minor: 5, patch: 7, release: "official", git: null } as const;

function docs(version: string | null, over: Partial<MetaSet> = {}): MetaSet {
  return {
    source: version ? `ArduPilot ${version}` : "ArduPilot (latest)",
    docsMatch: version ? "exact" : "latest",
    docsVersion: version,
    vehicleVersion: version,
    fileDate: "2026-11-30",
    params: { ARSPD_USE: { displayName: "Airspeed use", description: "", units: "", range: null, increment: null, values: [], bitmask: [], readOnly: false, rebootRequired: false, user: "Standard" } },
    ...over,
  };
}

const settle = () => new Promise((r) => setTimeout(r, 20));

describe("a parameter list read before the link changed", () => {
  it("is neither used nor written, though the same ids are back, until read again", async () => {
    const p = { name: "WP_LOITER_RAD", value: 80, ptype: 9, default: null };
    const app = await startApp({
      reply: (cmd) => (cmd === "params_download" ? { params: [p], hasDefaults: false, via: "ftp" } : cmd === "param_set" ? 90 : undefined),
    });
    const ps = await import("./paramStore");
    await app.sendTelemetry(vehicle());
    const v = app.telemetry.snapshotStore.get().vehicles[0];
    await ps.refreshParams();
    expect(ps.findParam(1, ["WP_LOITER_RAD"])?.value).toBe(80);
    ps.paramStore.set({ ...ps.paramStore.get(), pending: new Map([["WP_LOITER_RAD", 90]]) });

    const status = { link: 2, connected: true, description: "mock", error: null, playback: false, reconnecting: false };
    await app.emit("link-status", status);
    await app.sendTelemetry(vehicle());
    expect(ps.findParam(1, ["WP_LOITER_RAD"])).toBeUndefined();
    expect(ps.autopilotParamValue("WP_LOITER_RAD")).toBeUndefined();
    expect(ps.fromAutopilot(ps.paramStore.get(), v)).toBe(false);
    await expect(ps.writePending()).rejects.toThrow(/earlier connection/);
    await expect(ps.commitToFlash()).rejects.toThrow(/earlier connection/);
    expect(app.commands().map((c) => c.cmd)).not.toContain("param_set");

    await ps.refreshParams();
    expect(ps.fromAutopilot(ps.paramStore.get(), v)).toBe(true);
    expect(ps.paramStore.get().pending.get("WP_LOITER_RAD")).toBe(90); // still the user's to write
    expect((await ps.writePending()).written).toHaveLength(1);
    expect(app.commands().filter((c) => c.cmd === "param_set").map((c) => c.args.link)).toEqual([2]); // Rust refuses any other
  });
});

describe("parameter dictionary", () => {
  it("switch to the vehicle's release when it reports its version", async () => {
    const app = await startApp({
      reply: (cmd) => {
        if (cmd === "param_meta") {
          const v = app.telemetry.snapshotStore.get().vehicles[0]?.firmwareVersion;
          return docs(v ? "4.5.7" : null);
        }
        if (cmd === "params_download") return { params: [], hasDefaults: false, via: "ftp" };
        return undefined;
      },
    });
    const ps = await import("./paramStore");
    await ps.startParams();
    await app.sendTelemetry(vehicle());
    await settle();
    expect(ps.metaStore.get()).toMatchObject({ docsMatch: "latest", key: "ArduPlane|" });
    await app.sendTelemetry(vehicle()); // same version: not asked again
    await app.sendTelemetry(vehicle({ firmwareVersion: v457 }));
    await settle();
    await app.sendTelemetry(vehicle({ firmwareVersion: v457 }));
    await settle();
    const asked = app.commands().filter((c) => c.cmd === "param_meta").map((c) => c.args);
    expect(asked).toEqual([{ firmware: "ArduPlane", sysid: 1 }, { firmware: "ArduPlane", sysid: 1 }]);
    expect(ps.metaStore.get()).toMatchObject({ docsMatch: "exact", docsVersion: "4.5.7", key: "ArduPlane|4.5.7" });
    expect(ps.describeMeta(ps.metaStore.get()).text).toBe("ArduPilot 4.5.7 (matches the vehicle)");
    expect(ps.docsName(ps.metaStore.get())).toBe("ArduPilot 4.5.7");
  });

  it("an older request answering late doesn't replace the newer one", async () => {
    let n = 0;
    const app = await startApp({
      reply: (cmd) => {
        if (cmd !== "param_meta") return undefined;
        const first = n++ === 0;
        return new Promise((r) => setTimeout(() => r(docs(first ? null : "4.5.7")), first ? 60 : 0));
      },
    });
    const ps = await import("./paramStore");
    await app.sendTelemetry(vehicle());
    const slow = ps.loadMeta("ArduPlane", 1);
    await app.sendTelemetry(vehicle({ firmwareVersion: v457 }));
    await ps.loadMeta("ArduPlane", 1);
    await slow;
    expect(ps.metaStore.get()).toMatchObject({ docsVersion: "4.5.7" });
  });

  it("say how well they fit the vehicle", async () => {
    await startApp();
    const ps = await import("./paramStore");
    expect(ps.describeMeta(docs("4.7.1", { docsMatch: "closest", vehicleVersion: "4.7.3" }))).toMatchObject({ text: "ArduPilot 4.7.1 (closest to the vehicle's 4.7.3)", warn: false });
    expect(ps.describeMeta(docs(null, { vehicleVersion: "4.8.0-dev" }))).toMatchObject({ text: "ArduPilot (latest), not the vehicle's 4.8.0-dev", warn: true });
    expect(ps.describeMeta(docs(null))).toMatchObject({ text: "ArduPilot (latest) (vehicle version unknown)", warn: false });
    const mp = docs(null, { source: "Mission Planner", docsMatch: "missionPlanner" });
    expect([ps.describeMeta(mp).warn, ps.docsName(mp)]).toEqual([true, "Mission Planner"]);
    expect(ps.docsName(docs(null))).toBe("latest ArduPilot");
  });
});

describe("a telemetry log playing", () => {
  it("reads the parameters from the log even when the vehicle was armed and Pull params is off", async () => {
    vi.useFakeTimers();
    try {
      const app = await startApp({
        playback: true,
        reply: (cmd) => (cmd === "params_download" ? { params: [{ name: "RTL_ALT", value: 1500, ptype: 9, default: null }], hasDefaults: false, via: "log" } : undefined),
      });
      const { setSetting } = await import("../core/settings");
      setSetting("conn.pullParams", false);
      const ps = await import("./paramStore");
      await ps.startParams();
      await app.sendTelemetry(vehicle({ armed: true }));
      await vi.advanceTimersByTimeAsync(3500);
      expect(app.commands().filter((c) => c.cmd === "params_download").map((c) => c.args)).toEqual([{ sysid: 1, compid: 1 }]);
      expect(ps.paramStore.get()).toMatchObject({ source: ps.LOG_SOURCE, waitingForDisarm: null });
      expect(ps.paramStore.get().byName.get("RTL_ALT")?.value).toBe(1500);
    } finally {
      vi.useRealTimers();
    }
  });
});
