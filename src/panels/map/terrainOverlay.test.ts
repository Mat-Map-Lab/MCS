// The Terrain overlay's colour scale: the ramp MapLibre colours the elevation tiles with, and
// the legend's text.
import { describe, expect, it } from "vitest";
import { setUnit } from "../../core/units";
import { TERRAIN_COLOURS, legendText, reliefRamp } from "./terrainOverlay";

/** [elevation, colour] pairs of an interpolate expression. */
function stops(ramp: unknown[]): [number, string][] {
  const rest = ramp.slice(3);
  return Array.from({ length: rest.length / 2 }, (_, i) => [rest[2 * i] as number, rest[2 * i + 1] as string]);
}

describe("terrain colour ramp", () => {
  it("spreads the colours from the lowest to the highest ground in view", () => {
    const s = stops(reliefRamp({ min: 200, max: 800 }));
    // Rust's NO_DATA (-12000 m) is transparent; anything real below the view's lowest is its colour.
    expect(s[0]).toEqual([-11999, "rgba(0,0,0,0)"]);
    expect(s[1]).toEqual([-11998, TERRAIN_COLOURS[0]]);
    expect(s.slice(2)).toEqual(TERRAIN_COLOURS.map((c, i) => [200 + i * 100, c]));
  });

  it("keeps its stops strictly ascending however flat the view is", () => {
    for (const scale of [{ min: 0, max: 0 }, { min: 50, max: 52 }, { min: -430, max: -428 }]) {
      const e = stops(reliefRamp(scale)).map(([h]) => h);
      for (let i = 1; i < e.length; i++) expect(e[i]).toBeGreaterThan(e[i - 1]);
      expect(e[e.length - 1] - e[2]).toBeGreaterThanOrEqual(10);
    }
  });
});

describe("terrain legend", () => {
  it("shows the scale in the altitude unit", () => {
    expect(legendText({ kind: "scale", scale: { min: 180.4, max: 1219.2 }, downloading: false })).toEqual({ low: "180 m", high: "1219 m", note: "" });
    setUnit("alt", "ft");
    expect(legendText({ kind: "scale", scale: { min: 0, max: 1219.2 }, downloading: true })).toEqual({ low: "0 ft", high: "4000 ft", note: "downloading…" });
  });

  it("says why there is no scale", () => {
    expect(legendText({ kind: "zoomIn" }).note).toBe("Terrain: zoom in to level 9");
    expect(legendText({ kind: "none", downloading: true }).note).toBe("Terrain: downloading…");
    expect(legendText({ kind: "none", downloading: false }).note).toBe("Terrain: no data here");
  });
});
