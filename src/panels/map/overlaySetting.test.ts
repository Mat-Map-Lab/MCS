// The overlay menu: built-in entries, the user's overlay servers (static and loop; map kinds are
// not overlays), the setting made safe, and the old "Sectional" checkbox carried over.
import { describe, expect, it } from "vitest";
import type { CustomServer } from "./customTiles";
import { SECTIONAL_LAYER } from "./mapTypes";
import { BUILT_IN_OVERLAYS, OLD_SECTIONAL_KEY, defaultOverlay, normOverlay, opacityOf, overlayDefs, overlayOf } from "./overlaySetting";

const server = (over: Partial<CustomServer> = {}): CustomServer => ({
  id: "org",
  name: "Org",
  kind: "satellite",
  url: "https://tiles.example.org/{z}/{x}/{y}.png",
  maxZoom: 12,
  attribution: "© Org <b>x</b>",
  overlay: false,
  ...over,
});

describe("overlay menu", () => {
  it("offers the sectional, both radars and the terrain, each with its own default opacity", () => {
    expect(BUILT_IN_OVERLAYS.map((d) => [d.id, d.label])).toEqual([
      ["sectional", "Sectional"],
      ["iem", "IEM Radar"],
      ["noaa", "NOAA Radar"],
      ["terrain", "Terrain"],
    ]);
    expect(overlayOf("terrain", overlayDefs([]))).toMatchObject({ kind: "terrain", defaultOpacity: 0.6 });
    expect(normOverlay({ id: "terrain", opacity: { terrain: 0.8 } })).toEqual({ id: "terrain", opacity: { terrain: 0.8 } });
    const sectional = overlayOf("sectional", overlayDefs([]));
    expect(sectional).toMatchObject({ kind: "static", layer: SECTIONAL_LAYER, defaultOpacity: 0.6 });
    for (const id of ["iem", "noaa"]) {
      const d = overlayOf(id, overlayDefs([]));
      expect(d).toMatchObject({ kind: "loop", radar: true });
      expect(d?.kind === "loop" && d.attribution).toBeTruthy(); // every layer shows its attribution
    }
    // Both radars load their loop only while it plays. NOAA draws every image: 512 px (a quarter
    // of the requests, the same detail a level lower).
    expect(overlayOf("iem", overlayDefs([]))).toMatchObject({ maxZoom: 9, tileSize: 256, preload: "playing" });
    expect(overlayOf("noaa", overlayDefs([]))).toMatchObject({ maxZoom: 8, tileSize: 512, preload: "playing" });
  });

  it("lists the user's overlay servers after the built-in ones, never a map-kind server", () => {
    const defs = overlayDefs([
      server({ id: "sat" }),
      server({ id: "charts", name: "Charts", kind: "overlay" }),
      server({ id: "wx", name: "Wx", kind: "overlayLoop", loop: { timeFormat: "iso", stepMinutes: 10, frames: 6, delayMinutes: 5 } }),
    ]);
    expect(defs.map((d) => d.id)).toEqual(["sectional", "iem", "noaa", "terrain", "custom:charts", "custom:wx"]);
    expect(overlayOf("custom:charts", defs)).toMatchObject({ kind: "static", layer: "Custom-charts", label: "Charts" });
    expect(overlayOf("custom:wx", defs)).toMatchObject({
      kind: "loop",
      source: { kind: "custom", id: "wx" },
      base: "Custom-wx",
      maxZoom: 12,
      radar: false,
      attribution: "© Org &lt;b&gt;x&lt;/b&gt;", // plain text, never markup
    });
  });

  it("shows no overlay for a removed server, and keeps the setting", () => {
    expect(overlayOf("custom:gone", overlayDefs([]))).toBeNull();
    expect(normOverlay({ id: "custom:gone", opacity: {} }).id).toBe("custom:gone");
  });

  it("uses an overlay's own opacity, else its default", () => {
    const iem = overlayOf("iem", overlayDefs([]))!;
    expect(opacityOf({ id: "iem", opacity: {} }, iem)).toBe(0.7);
    expect(opacityOf({ id: "iem", opacity: { iem: 0.4, sectional: 0.9 } }, iem)).toBe(0.4);
  });
});

describe("overlay setting", () => {
  it("makes a hand-edited setting safe", () => {
    expect(normOverlay(null)).toEqual({ id: "none", opacity: {} });
    expect(normOverlay({ id: "<script>", opacity: "x" })).toEqual({ id: "none", opacity: {} });
    expect(normOverlay({ id: "noaa", opacity: { noaa: 5, iem: 0, sectional: "1", "bad id": 0.5 } })).toEqual({
      id: "noaa",
      opacity: { noaa: 1, iem: 0.1 },
    });
  });

  it("carries the old sectional checkbox over once", () => {
    expect(defaultOverlay()).toEqual({ id: "none", opacity: {} });
    localStorage.setItem(`mcs.${OLD_SECTIONAL_KEY}`, JSON.stringify({ overlay: true, opacity: 0.45 }));
    expect(defaultOverlay()).toEqual({ id: "sectional", opacity: { sectional: 0.45 } });
  });
});
