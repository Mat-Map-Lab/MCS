// Map types: open imagery by default, attribution on every layer, the layer order (overlays on
// top), and the user's tile servers as map types with their attribution as plain text.
import type { RasterSourceSpecification } from "maplibre-gl";
import { describe, expect, it } from "vitest";
import type { CustomServer } from "./customTiles";
import { escapeHtml, newServerId } from "./customTiles";
import {
  ATTRIBUTION,
  COMMERCIAL_LAYERS,
  MAP_TYPES,
  allLayers,
  buildStyle,
  kindsOf,
  mapTypeLabel,
  mapTypeOf,
  mapTypes,
  shownMapTypes,
  typeForKind,
  visibleLayers,
} from "./mapTypes";

const server = (over: Partial<CustomServer> = {}): CustomServer => ({
  id: "org",
  name: "Org imagery",
  kind: "satellite",
  url: "https://tiles.example.org/{z}/{x}/{y}.png",
  maxZoom: 18,
  attribution: "© Org <b>x</b>",
  overlay: false,
  ...over,
});

describe("map types", () => {
  it("the default map type is open imagery, never Google or Bing", () => {
    expect(MAP_TYPES[0].id).toBe("open-sat");
    expect(MAP_TYPES[0].commercial).toBeFalsy();
    expect(MAP_TYPES[0].layers.some((l) => COMMERCIAL_LAYERS.has(l))).toBe(false);
    // The sectional chart sits on open imagery too.
    expect(mapTypeOf("faa-sectional", mapTypes([])).layers.some((l) => COMMERCIAL_LAYERS.has(l))).toBe(false);
  });

  it("only Google and Bing layers are commercial", () => {
    expect([...COMMERCIAL_LAYERS].sort()).toEqual(["BingHybridMap", "BingSatelliteMap", "GoogleHybridMap", "GoogleMap", "GoogleSatelliteMap"]);
  });

  it("every built-in layer carries its attribution into the map style", () => {
    const style = buildStyle("open-sat", "", []);
    for (const name of allLayers([])) {
      expect(ATTRIBUTION[name], name).toBeTruthy();
      expect((style.sources[name] as RasterSourceSpecification).attribution).toBe(ATTRIBUTION[name]);
    }
  });

  it("draws the chart, then Google's labels, above every imagery layer", () => {
    const ids = buildStyle("google-sat", "", [server()]).layers.map((l) => l.id);
    expect(ids.slice(-2)).toEqual(["FaaVfrSectional", "GoogleHybridMap"]);
    expect(ids.indexOf("Custom-org")).toBeLessThan(ids.indexOf("FaaVfrSectional"));
    expect(ids.indexOf("GoogleSatelliteMap")).toBeLessThan(ids.indexOf("FaaVfrSectional"));
  });

  it("a tile server becomes a source of its kind, alone or over the open imagery", () => {
    const list = [server(), server({ id: "labels", name: "Labels", kind: "custom", overlay: true })];
    expect(mapTypes(list).slice(-2).map(mapTypeLabel)).toEqual(["Satellite · Org imagery", "Other · Labels"]);
    expect(mapTypes(list).filter((t) => t.kind === "satellite").map((t) => t.source)).toEqual([
      "Open (Sentinel-2, USGS)",
      "Google",
      "Bing",
      "Org imagery",
    ]);
    expect([...visibleLayers("custom:org", false, mapTypes(list))]).toEqual(["Custom-org"]);
    expect([...visibleLayers("custom:labels", false, mapTypes(list))]).toEqual(["EoxS2Cloudless", "UsgsImagery", "Custom-labels"]);
    const src = buildStyle("custom:org", "", list, mapTypes(list)).sources["Custom-org"] as RasterSourceSpecification;
    expect(src.maxzoom).toBe(18);
    expect(src.attribution).toBe("© Org &lt;b&gt;x&lt;/b&gt;");
  });

  it("is picked as a kind, then a source; saved ids keep working", () => {
    const types = mapTypes([]);
    expect(kindsOf(types).map((k) => k.id)).toEqual(["satellite", "hybrid", "street", "topo", "sectional"]);
    expect(kindsOf(mapTypes([server({ kind: "custom" })])).map((k) => k.id)).toContain("custom");
    // Another kind keeps the source when that kind has it, else takes the kind's first (open) one.
    expect(typeForKind("hybrid", mapTypeOf("google-sat", types), types).id).toBe("google-hybrid");
    expect(typeForKind("street", mapTypeOf("google-hybrid", types), types).id).toBe("google-map");
    expect(typeForKind("street", mapTypeOf("bing-sat", types), types).id).toBe("osm");
    expect(typeForKind("satellite", mapTypeOf("osm", types), types).id).toBe("open-sat");
    // The source last chosen for a kind wins: open satellite → (Google) hybrid → open satellite again.
    expect(typeForKind("satellite", mapTypeOf("google-hybrid", types), types, { satellite: "open-sat" }).id).toBe("open-sat");
    expect(typeForKind("satellite", mapTypeOf("osm", types), types, { satellite: "gone" }).id).toBe("open-sat");
    // Every kind offers an open source first, except hybrid (no open labels layer).
    for (const k of kindsOf(types)) {
      const first = types.find((t) => t.kind === k.id)!;
      expect(!!first.commercial, k.id).toBe(k.id === "hybrid");
    }
    // Ids saved before the two-step menu.
    for (const id of ["google-hybrid", "google-sat", "google-map", "bing-sat", "bing-hybrid", "faa-sectional"]) {
      expect(mapTypeOf(id, types).id).toBe(id);
    }
  });

  it("offers Google / Bing only with tiles in the cache or downloads on", () => {
    const ids = (downloads: boolean, cached: string[]) => shownMapTypes([], downloads, cached).map((t) => t.id);
    const open = ["open-sat", "osm", "usgs-topo", "faa-sectional"];
    expect(ids(false, [])).toEqual(open);
    expect(kindsOf(shownMapTypes([], false, [])).map((k) => k.id)).toEqual(["satellite", "street", "topo", "sectional"]);
    expect(ids(true, [])).toEqual(MAP_TYPES.map((t) => t.id));
    // Google satellite cached: Google satellite only; hybrid needs the labels too.
    expect(ids(false, ["GoogleSatelliteMap"])).toEqual(["open-sat", "google-sat", "osm", "usgs-topo", "faa-sectional"]);
    expect(ids(false, ["GoogleSatelliteMap", "GoogleHybridMap"])).toContain("google-hybrid");
    // A saved Google choice with no cache shows the default map; the choice itself is kept.
    expect(mapTypeOf("google-hybrid", shownMapTypes([], false, [])).id).toBe("open-sat");
    expect(visibleLayers("google-hybrid", false, shownMapTypes([], false, []))).toEqual(new Set(["EoxS2Cloudless", "UsgsImagery"]));
  });

  it("a deleted server's saved map type falls back to the default", () => {
    expect(mapTypeOf("custom:gone", mapTypes([])).id).toBe("open-sat");
  });

  it("server ids are safe and unique", () => {
    expect(newServerId("Org Imagery (2024)", [])).toBe("org-imagery-2024");
    expect(newServerId("Org Imagery", ["org-imagery"])).toBe("org-imagery-2");
    expect(newServerId("../..", [])).toBe("server");
    expect(escapeHtml(`<img src=x onerror="a()">&'`)).toBe("&lt;img src=x onerror=&quot;a()&quot;&gt;&amp;&#39;");
  });
});
