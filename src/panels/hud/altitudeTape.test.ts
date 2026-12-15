// The altitude tape shows the altitude chosen under LAYOUT > Altitude tape: above home, above
// sea level or above terrain, tagged after its unit, its target bar keeping the climb still to go.
import { describe, expect, it } from "vitest";
import { type HudData, WIDGET_BY_ID } from "./hudWidgets";
import { altTapeValue } from "./tapeStyle";
import { METRIC } from "../../core/units";
import type { VehicleState } from "../../core/types";
import { vehicle } from "../../test/harness";

/** A canvas that records the texts drawn and the rectangles filled. */
function recorder() {
  const texts: string[] = [];
  const rects: { y: number; h: number }[] = [];
  const state: Record<string, unknown> = { fillStyle: "" };
  const ctx = new Proxy(state, {
    get: (t, k) => {
      if (k === "fillText") return (s: string) => texts.push(s);
      if (k === "fillRect") return (_x: number, y: number, _w: number, h: number) => rects.push({ y, h });
      if (k === "measureText") return (s: string) => ({ width: s.length * 7 });
      if (k in t) return t[k as string];
      return () => {};
    },
    set: (t, k, val) => {
      t[k as string] = val;
      return true;
    },
  });
  return { ctx: ctx as unknown as CanvasRenderingContext2D, texts, rects };
}

function draw(v: VehicleState, altSource?: HudData["altSource"]) {
  const { ctx, texts, rects } = recorder();
  const d: HudData = { v, units: METRIC, message: null, now: new Date(), editing: false, altSource };
  WIDGET_BY_ID.get("alt")!.draw(ctx, 62, 300, 1, d);
  return { texts, rects };
}

const flying = (over: Partial<VehicleState> = {}) =>
  vehicle({ altRel: 120, altMsl: 301, targetAltRel: 128, terrain: { terrainHeight: 196, currentHeight: 105, spacing: 100, pending: 0, loaded: 56 }, ...over });

describe("altitude tape value", () => {
  it("each reference's altitude; the target keeps its distance from it", () => {
    const v = { altRel: 120, altMsl: 301, targetAltRel: 128, terrain: { currentHeight: 105 } };
    expect(altTapeValue(v, "relative")).toEqual({ value: 120, target: 128 });
    expect(altTapeValue(v, "msl")).toEqual({ value: 301, target: 309 });
    expect(altTapeValue(v, "terrain")).toEqual({ value: 105, target: 113 });
  });
  it("above terrain is unknown without a terrain height; no target altitude, no target", () => {
    const v = { altRel: 120, altMsl: 301, targetAltRel: 128, terrain: null };
    expect(altTapeValue(v, "terrain")).toEqual({ value: null, target: null });
    expect(altTapeValue({ ...v, terrain: { currentHeight: null } }, "terrain")).toEqual({ value: null, target: null });
    expect(altTapeValue({ ...v, targetAltRel: null }, "msl")).toEqual({ value: 301, target: null });
  });
});

describe("altitude tape", () => {
  it("relative by default, with its unit alone as before", () => {
    const { texts } = draw(flying());
    expect(texts).toContain("120");
    expect(texts).toContain("m");
  });
  it("MSL and AGL: the number and a tag after the unit", () => {
    expect(draw(flying(), "msl").texts).toEqual(expect.arrayContaining(["301", "m MSL"]));
    expect(draw(flying(), "terrain").texts).toEqual(expect.arrayContaining(["105", "m AGL"]));
  });
  it("AGL without a terrain report: \"---\"", () => {
    expect(draw(flying({ terrain: null }), "terrain").texts).toEqual(expect.arrayContaining(["---", "m AGL"]));
  });
  it("the target bar is as long in every reference", () => {
    // The bar is the fill from the value box's middle (y = 150) toward the target.
    const bar = (src: HudData["altSource"]) => draw(flying(), src).rects.find((r) => r.y < 150 && r.y + r.h === 150 && r.h < 150);
    const rel = bar("relative");
    expect(rel).toBeDefined();
    expect(bar("msl")).toEqual(rel);
    expect(bar("terrain")).toEqual(rel);
  });
});
