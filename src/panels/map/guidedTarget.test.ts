// Unit + store test: the DATA map's guided target (green pin) lasts while the vehicle stays in
// Guided, and its circle is the vehicle's own loiter radius.
import { describe, expect, it } from "vitest";
import { startApp, vehicle } from "../../test/harness";
import { GUIDED_SEEN_GRACE_MS, type GuidedTarget, pruneGuidedTargets } from "./guidedTarget";

const GUIDED = 15;
const target = (over: Partial<GuidedTarget> = {}): GuidedTarget => ({
  sysid: 1, lat: -35.36, lon: 149.16, alt: 100, frame: 3, mode: GUIDED, seen: false, at: 1000, ...over,
});
const targets = (...t: GuidedTarget[]) => new Map(t.map((x) => [x.sysid, x]));

describe("pruneGuidedTargets", () => {
  it("keeps the target while the vehicle is in Guided, marking it seen", () => {
    const before = targets(target());
    const after = pruneGuidedTargets(before, [vehicle({ modeNum: GUIDED })], 1500);
    expect(after.get(1)?.seen).toBe(true);
    // Nothing changes on the next snapshot: the same map comes back.
    expect(pruneGuidedTargets(after, [vehicle({ modeNum: GUIDED })], 1600)).toBe(after);
  });

  it("drops it once the vehicle leaves Guided", () => {
    const after = pruneGuidedTargets(targets(target({ seen: true })), [vehicle({ modeNum: 11 })], 1500);
    expect(after.size).toBe(0);
  });

  it("waits a moment for a snapshot still showing the old mode", () => {
    const t = targets(target());
    expect(pruneGuidedTargets(t, [vehicle({ modeNum: 10 })], 1000 + GUIDED_SEEN_GRACE_MS - 1)).toBe(t);
    expect(pruneGuidedTargets(t, [vehicle({ modeNum: 10 })], 1000 + GUIDED_SEEN_GRACE_MS + 1).size).toBe(0);
  });

  it("drops it when the vehicle disconnects or is gone; other vehicles' targets stay", () => {
    const t = targets(target({ seen: true }), target({ sysid: 2, seen: true }));
    const after = pruneGuidedTargets(t, [vehicle({ sysid: 2, modeNum: GUIDED }), vehicle({ sysid: 3, modeNum: GUIDED })], 1500);
    expect([...after.keys()]).toEqual([2]);
    expect(pruneGuidedTargets(after, [vehicle({ sysid: 2, modeNum: GUIDED, connected: false })], 1600).size).toBe(0);
  });
});

describe("guided target store", () => {
  it("follows the telemetry: set when sent, gone when the vehicle leaves Guided", async () => {
    const app = await startApp();
    await app.sendTelemetry(vehicle({ modeNum: GUIDED, modeName: "Guided" }));
    const { guidedTargetStore, setGuidedTarget } = await import("./guidedTarget");
    setGuidedTarget({ sysid: 1, lat: -35.36, lon: 149.16, alt: 100, frame: 3, mode: GUIDED });
    await app.sendTelemetry(vehicle({ modeNum: GUIDED, modeName: "Guided" }));
    expect(guidedTargetStore.get().get(1)).toMatchObject({ lat: -35.36, lon: 149.16, seen: true });
    await app.sendTelemetry(vehicle({ modeNum: 11, modeName: "RTL" }));
    expect(guidedTargetStore.get().size).toBe(0);
  });

  it("the circle is the vehicle's loiter radius (WP_LOITER_RAD; anticlockwise sign ignored)", async () => {
    await startApp();
    const { paramStore } = await import("../../vehicle/paramStore");
    const { guidedLoiterRadius } = await import("./guidedTarget");
    expect(guidedLoiterRadius(1)).toBeNull(); // parameters not read
    const p = { name: "WP_LOITER_RAD", value: -80, ptype: 4, default: 80 };
    paramStore.set({ ...paramStore.get(), sysid: 1, link: 1, params: [p], byName: new Map([[p.name, p]]) });
    expect(guidedLoiterRadius(1)).toBe(80);
    expect(guidedLoiterRadius(2)).toBeNull(); // another vehicle's list
  });

  it("the chevrons follow the sign of WP_LOITER_RAD; none for a rover's LOIT_RADIUS", async () => {
    await startApp();
    const { paramStore } = await import("../../vehicle/paramStore");
    const { guidedLoiterDirection } = await import("./guidedTarget");
    const set = (name: string, value: number) => {
      const p = { name, value, ptype: 4, default: 80 };
      paramStore.set({ ...paramStore.get(), sysid: 1, link: 1, params: [p], byName: new Map([[p.name, p]]) });
    };
    expect(guidedLoiterDirection(1)).toBeNull();
    set("WP_LOITER_RAD", -80);
    expect(guidedLoiterDirection(1)).toBe("ccw");
    set("WP_LOITER_RAD", 80);
    expect(guidedLoiterDirection(1)).toBe("cw");
    set("LOIT_RADIUS", 5);
    expect(guidedLoiterDirection(1)).toBeNull();
  });
});
