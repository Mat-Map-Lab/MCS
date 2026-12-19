// Synthetic Vision's HUD warnings (issue #204): NO VEHICLE and LINK LOST as on the HUD, and
// NO POSITION while a connected vehicle has lost its position (only where the view needs one).
import { describe, expect, it } from "vitest";
import { bannerY, drawHud, noPosition } from "./drawHud";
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

  it("the banner steps clear of DISARMED / ARMED wherever the layout put it", () => {
    const H = 600;
    const u = 1.4;
    const at = (cy: number) => ({ id: "armed", x: 300, y: cy - 35 * u, w: 230 * u, h: 70 * u });
    const span = (y: number) => [y - 15 * u, y + 29 * u];
    const text = (cy: number, armed: boolean) => [cy - ((armed ? 60 : 27) / 2 + 2) * u, cy + ((armed ? 60 : 27) / 2 + 2) * u];
    const clear = (y: number, cy: number, armed: boolean) => span(y)[1] < text(cy, armed)[0] || span(y)[0] > text(cy, armed)[1];
    expect(bannerY(H, u, null, false)).toBe(H * 0.3);
    expect(bannerY(H, u, at(H * 0.8), false)).toBe(H * 0.3); // out of the way: stays put
    for (const cy of [H * 0.355, H * 0.3, H * 0.2, H * 0.15]) {
      for (const armed of [false, true]) {
        const y = bannerY(H, u, at(cy), armed);
        expect(clear(y, cy, armed)).toBe(true);
        expect(y - 15 * u).toBeGreaterThanOrEqual(H * 0.12);
      }
    }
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
