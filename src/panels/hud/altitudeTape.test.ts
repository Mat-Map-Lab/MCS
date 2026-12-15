// The altitude tape shows the altitude chosen under LAYOUT > Altitude tape: above home, above
// sea level or above terrain, tagged after its unit, its target bar keeping the climb still to go;
// above terrain in yellow while the vehicle's terrain reports have paused.
import { describe, expect, it } from "vitest";
import { type HudData, WIDGET_BY_ID } from "./hudWidgets";
import { altTapeValue } from "./tapeStyle";
import { METRIC } from "../../core/units";
import type { VehicleState } from "../../core/types";
import { vehicle } from "../../test/harness";

/** A canvas that records the texts drawn (with their color) and the rectangles filled. */
function recorder() {
  const texts: { s: string; color: string }[] = [];
  const rects: { y: number; h: number }[] = [];
  const state: Record<string, unknown> = { fillStyle: "" };
  const ctx = new Proxy(state, {
    get: (t, k) => {
      if (k === "fillText") return (s: string) => texts.push({ s, color: String(t.fillStyle) });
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

function draw(v: VehicleState | null, altSource?: HudData["altSource"]) {
  const { ctx, texts, rects } = recorder();
  const d: HudData = { v, units: METRIC, message: null, now: new Date(), editing: false, altSource };
  WIDGET_BY_ID.get("alt")!.draw(ctx, 62, 300, 1, d);
  return { texts: texts.map((t) => t.s), colorOf: (s: string) => texts.find((t) => t.s === s)?.color, rects };
}

const report = (over: Partial<NonNullable<VehicleState["terrain"]>> = {}) => ({ terrainHeight: 196, currentHeight: 105, spacing: 100, pending: 0, loaded: 56, stale: false, ...over });
const flying = (over: Partial<VehicleState> = {}) => vehicle({ altRel: 120, altMsl: 301, targetAltRel: 128, terrain: report(), ...over });

describe("altitude tape value", () => {
  it("each reference's altitude; the target keeps its distance from it", () => {
    const v = { altRel: 120, altMsl: 301, targetAltRel: 128, terrain: { currentHeight: 105, stale: false } };
    expect(altTapeValue(v, "relative")).toEqual({ value: 120, target: 128, stale: false });
    expect(altTapeValue(v, "msl")).toEqual({ value: 301, target: 309, stale: false });
    expect(altTapeValue(v, "terrain")).toEqual({ value: 105, target: 113, stale: false });
  });
  it("above terrain is unknown without a terrain height or a vehicle; no target altitude, no target", () => {
    const v = { altRel: 120, altMsl: 301, targetAltRel: 128, terrain: null };
    expect(altTapeValue(v, "terrain")).toEqual({ value: null, target: null, stale: false });
    expect(altTapeValue({ ...v, terrain: { currentHeight: null, stale: false } }, "terrain")).toEqual({ value: null, target: null, stale: false });
    expect(altTapeValue({ ...v, targetAltRel: null }, "msl")).toEqual({ value: 301, target: null, stale: false });
    expect(altTapeValue(null, "terrain")).toEqual({ value: null, target: null, stale: false });
    expect(altTapeValue(null, "relative")).toEqual({ value: 0, target: null, stale: false }); // as before
  });
  it("a stale terrain report is stale above terrain only", () => {
    const v = { altRel: 120, altMsl: 301, targetAltRel: 128, terrain: { currentHeight: 105, stale: true } };
    expect(altTapeValue(v, "terrain")).toEqual({ value: 105, target: 113, stale: true });
    expect(altTapeValue(v, "relative").stale).toBe(false);
    expect(altTapeValue(v, "msl").stale).toBe(false);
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
  it("AGL without a terrain report or a vehicle: \"---\"", () => {
    expect(draw(flying({ terrain: null }), "terrain").texts).toEqual(expect.arrayContaining(["---", "m AGL"]));
    expect(draw(null, "terrain").texts).toEqual(expect.arrayContaining(["---", "m AGL"]));
  });
  it("AGL in yellow while terrain reports have paused, white when fresh", () => {
    expect(draw(flying(), "terrain").colorOf("105")).toBe("#fff");
    expect(draw(flying({ terrain: report({ stale: true }) }), "terrain").colorOf("105")).toBe("#f0c000");
    expect(draw(flying({ terrain: report({ stale: true }) }), "msl").colorOf("301")).toBe("#fff");
  });
  it("an absurd terrain height still draws (the scale's ticks are counted)", () => {
    expect(draw(flying({ terrain: report({ currentHeight: 3e38 }) }), "terrain").texts).toContain("m AGL");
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
