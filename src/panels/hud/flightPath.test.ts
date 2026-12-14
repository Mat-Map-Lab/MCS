import { describe, expect, it, vi } from "vitest";
import { type HudData, WIDGET_BY_ID, flightPathOffset } from "./hudWidgets";
import type { VehicleState } from "../../core/types";

const level = { flightPath: { course: 90, angle: 0 }, heading: 90, pitch: 0, roll: 0 };
const ppd = 10;

describe("flight path marker", () => {
  it("sits on the boresight when flying straight where the nose points", () => {
    const at = flightPathOffset(level, ppd)!;
    expect(at.x).toBeCloseTo(0);
    expect(at.y).toBeCloseTo(0);
  });

  it("drifts toward the course and sits on the horizon in level flight", () => {
    // Nose 3° up but not climbing: the marker is 3° below center (on the horizon).
    const at = flightPathOffset({ ...level, flightPath: { course: 98, angle: 0 }, pitch: 3 }, ppd)!;
    expect(at.x).toBeCloseTo(80);
    expect(at.y).toBeCloseTo(30);
  });

  it("drift wraps through north", () => {
    expect(flightPathOffset({ ...level, heading: 355, flightPath: { course: 5, angle: 0 } }, ppd)!.x).toBeCloseTo(100);
  });

  it("is above center while climbing steeper than the nose, and rolls with the horizon", () => {
    const climb = { ...level, flightPath: { course: 90, angle: 5 } };
    expect(flightPathOffset(climb, ppd)!.y).toBeCloseTo(-50);
    // Banked 90° right, "up" in the horizon's frame is screen left.
    const banked = flightPathOffset({ ...climb, roll: 90 }, ppd)!;
    expect(banked.x).toBeCloseTo(-50);
    expect(banked.y).toBeCloseTo(0);
  });

  it("is held at ±20°, and hidden without a flight path (slow or stale)", () => {
    expect(flightPathOffset({ ...level, flightPath: { course: 180, angle: 0 } }, ppd)!.x).toBeCloseTo(200);
    expect(flightPathOffset({ ...level, flightPath: null }, ppd)).toBeNull();
  });

  /** Where the widget draws its circle, in HUD px (its box at `place`). */
  function drawnAt(v: Partial<VehicleState>, place: HudData["place"], editing = false) {
    const translate = vi.fn();
    const ctx = new Proxy({ translate }, { get: (t, k) => (k in t ? t[k as "translate"] : () => {}), set: () => true });
    const d = { v: { ...level, ...v } as VehicleState, units: {} as HudData["units"], message: null, now: new Date(), editing, ppd, place } as HudData;
    const drew = WIDGET_BY_ID.get("flightPath")!.draw(ctx as unknown as CanvasRenderingContext2D, 60, 36, 1, d);
    if (drew === false) return null;
    const [x, y] = translate.mock.calls[0];
    return { x: x + place!.x, y: y + place!.y };
  }

  it("stays on a HUD narrower than ±20°", () => {
    // 240 px wide HUD, box centered: 20° right = 200 px would put it past the edge.
    const at = drawnAt({ flightPath: { course: 110, angle: 0 } }, { x: 90, y: 282, W: 240, H: 600 })!;
    expect(at.x).toBeCloseTo(240 - 20);
    // It fits: where the angles say.
    expect(drawnAt({ flightPath: { course: 95, angle: 0 } }, { x: 90, y: 282, W: 240, H: 600 })!.x).toBeCloseTo(120 + 50);
  });

  it("is drawn at its box on LAYOUT, where it is grabbed", () => {
    const at = drawnAt({ flightPath: { course: 110, angle: 0 } }, { x: 250, y: 192, W: 560, H: 420 }, true)!;
    expect(at).toEqual({ x: 280, y: 210 });
    expect(drawnAt({ flightPath: null }, { x: 250, y: 192, W: 560, H: 420 })).toBeNull();
  });
});
