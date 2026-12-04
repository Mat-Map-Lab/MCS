// Map types: open imagery by default, attribution on every layer, the layer order (overlays on
// top), and the user's tile servers as map types with their attribution as plain text.
import type { RasterSourceSpecification } from "maplibre-gl";
import { describe, expect, it } from "vitest";
import type { CustomServer } from "./customTiles";
import { escapeHtml, newServerId } from "./customTiles";
import { ATTRIBUTION, COMMERCIAL_LAYERS, MAP_TYPES, allLayers, buildStyle, mapTypeOf, mapTypes, visibleLayers } from "./mapTypes";

const server = (over: Partial<CustomServer> = {}): CustomServer => ({
  id: "org",
  name: "Org imagery",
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
    expect(mapTypeOf("faa-sectional").layers.some((l) => COMMERCIAL_LAYERS.has(l))).toBe(false);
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

  it("a tile server becomes a map type, alone or over the open imagery", () => {
    const list = [server(), server({ id: "labels", name: "Labels", overlay: true })];
    expect(mapTypes(list).slice(-2).map((t) => [t.id, t.label])).toEqual([
      ["custom:org", "Org imagery"],
      ["custom:labels", "Labels"],
    ]);
    expect([...visibleLayers("custom:org", false, list)]).toEqual(["Custom-org"]);
    expect([...visibleLayers("custom:labels", false, list)]).toEqual(["EoxS2Cloudless", "UsgsImagery", "Custom-labels"]);
    const src = buildStyle("custom:org", "", list).sources["Custom-org"] as RasterSourceSpecification;
    expect(src.maxzoom).toBe(18);
    expect(src.attribution).toBe("© Org &lt;b&gt;x&lt;/b&gt;");
  });

  it("a deleted server's saved map type falls back to the default", () => {
    expect(mapTypeOf("custom:gone", []).id).toBe("open-sat");
  });

  it("server ids are safe and unique", () => {
    expect(newServerId("Org Imagery (2024)", [])).toBe("org-imagery-2024");
    expect(newServerId("Org Imagery", ["org-imagery"])).toBe("org-imagery-2");
    expect(newServerId("../..", [])).toBe("server");
    expect(escapeHtml(`<img src=x onerror="a()">&'`)).toBe("&lt;img src=x onerror=&quot;a()&quot;&gt;&amp;&#39;");
  });
});
