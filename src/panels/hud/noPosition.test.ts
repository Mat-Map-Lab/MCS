// Synthetic Vision's HUD warnings (issue #204): NO VEHICLE and LINK LOST as on the HUD, and
// NO POSITION while a connected vehicle has lost its position (only where the view needs one).
import { describe, expect, it } from "vitest";
import { drawHud, noPosition } from "./drawHud";
import { DEMO_VEHICLE } from "./hudDemo";
import type { HudData } from "./hudWidgets";
import type { VehicleState } from "../../core/types";

/** A canvas context that records the texts drawn and accepts every other call. */
function recordingCtx() {
  const texts: string[] = [];
  const gradient = { addColorStop() {} };
  const ctx = new Proxy({} as Record<string | symbol, unknown>, {
    get(target, key) {
      if (key in target) return target[key];
      if (key === "fillText" || key === "strokeText") return (s: string) => texts.push(s);
      if (key === "measureText") return (s: string) => ({ width: s.length * 7 });
      if (key === "createLinearGradient" || key === "createRadialGradient") return () => gradient;
      return () => {};
    },
    set(target, key, value) {
      target[key] = value;
      return true;
    },
  });
  return { ctx: ctx as unknown as CanvasRenderingContext2D, texts };
}

const draw = (v: VehicleState | null, positionNeeded: boolean) => {
  const { ctx, texts } = recordingCtx();
  const d = { v, units: {}, message: null, now: new Date(0), editing: false, overlay: true, positionNeeded } as unknown as HudData;
  drawHud(ctx, 800, 600, {}, d); // no widgets: the warnings are not part of the layout
  return texts;
};

/** EKF / estimator flags: 0x33f is attitude, velocities, positions (relative, absolute, vertical) and predicted positions. */
const GOOD = 0x33f;
const ekf = (flags: number) => ({ ...DEMO_VEHICLE.ekf!, flags });
const vehicle = (over: Partial<VehicleState>): VehicleState => ({ ...DEMO_VEHICLE, connected: true, hasPosition: true, gpsFix: 3, ekf: ekf(GOOD), ...over });

describe("NO POSITION", () => {
  it("the position lost, whatever the source, not the GPS fix", () => {
    expect(noPosition({ hasPosition: false, ekf: null })).toBe(true);
    expect(noPosition({ hasPosition: true, ekf: ekf(GOOD & ~16) })).toBe(true); // absolute horizontal position not good
    expect(noPosition({ hasPosition: true, ekf: ekf(GOOD | 128) })).toBe(true); // constant position mode
    expect(noPosition({ hasPosition: true, ekf: ekf(GOOD) })).toBe(false);
    expect(noPosition({ hasPosition: true, ekf: null })).toBe(false); // no estimator report: a reported position counts
    expect(noPosition(vehicle({ gpsFix: 0 }))).toBe(false); // no GPS, but a good position from another source
  });

  it("Synthetic Vision warns NO POSITION when it is lost; the HUD doesn't", () => {
    const lost = vehicle({ ekf: ekf(GOOD & ~16) });
    expect(draw(lost, true)).toContain("NO POSITION");
    expect(draw(lost, false)).not.toContain("NO POSITION");
    expect(draw(vehicle({}), true)).not.toContain("NO POSITION");
  });

  it("NO VEHICLE and LINK LOST come first", () => {
    const none = draw(null, true);
    expect(none).toContain("NO VEHICLE");
    expect(none).not.toContain("NO POSITION");
    const lost = draw(vehicle({ connected: false, hasPosition: false }), true);
    expect(lost).toContain("LINK LOST");
    expect(lost).not.toContain("NO POSITION");
  });
});
