// Map types offered in the map panel. `layers` are Mission Planner cache folder names
// (see crates/mcs-core/src/tiles.rs), drawn bottom to top.
import type { StyleSpecification } from "maplibre-gl";
import { TILE_BASE } from "../../core/api";

export interface MapType {
  id: string;
  label: string;
  layers: string[];
}

export const MAP_TYPES: MapType[] = [
  { id: "google-hybrid", label: "Google Hybrid", layers: ["GoogleSatelliteMap", "GoogleHybridMap"] },
  { id: "google-sat", label: "Google Satellite", layers: ["GoogleSatelliteMap"] },
  { id: "google-map", label: "Google Map", layers: ["GoogleMap"] },
  { id: "bing-sat", label: "Bing Satellite", layers: ["BingSatelliteMap"] },
  { id: "bing-hybrid", label: "Bing Hybrid", layers: ["BingHybridMap"] },
  // FAA VFR sectional chart over satellite (the satellite shows outside the US and below level 8).
  { id: "faa-sectional", label: "FAA VFR Sectional", layers: ["GoogleSatelliteMap", "FaaVfrSectional"] },
];

/** The FAA VFR sectional layer (also offered as a see-through overlay on any map type). */
export const SECTIONAL_LAYER = "FaaVfrSectional";
export const SECTIONAL_TYPE = "faa-sectional";

const MAX_ZOOM: Record<string, number> = { BingSatelliteMap: 20, BingHybridMap: 20, FaaVfrSectional: 12 };
/** The FAA service has tile levels 8-12 only (the level numbers MCS shows); MapLibre enlarges 12. */
const MIN_ZOOM: Record<string, number> = { FaaVfrSectional: 8 };

const ALL_LAYERS = [...new Set(MAP_TYPES.flatMap((t) => t.layers))];

/** Tile URL template for a layer. `tileKey` tags the data folder (see core/dataDir.ts); the
 *  Rust side ignores the query, it only keeps tiles from different folders apart in caches. */
export function tileUrl(name: string, tileKey: string, reload = 0): string {
  const q = [tileKey && `d=${tileKey}`, name === SECTIONAL_LAYER && reload > 0 && `r=${reload}`].filter(Boolean);
  return `${TILE_BASE}/${name}/{z}/{x}/{y}${q.length ? `?${q.join("&")}` : ""}`;
}

/** One style holding every tile layer; switching map type only toggles visibility, so the
 *  vehicle/track overlays are never torn down. */
export function buildStyle(activeId: string, tileKey = ""): StyleSpecification {
  const active = MAP_TYPES.find((t) => t.id === activeId) ?? MAP_TYPES[0];
  const style: StyleSpecification = {
    version: 8,
    sources: {},
    layers: [{ id: "background", type: "background", paint: { "background-color": "#1b1d1f" } }],
  };
  for (const name of ALL_LAYERS) {
    style.sources[name] = {
      type: "raster",
      tiles: [tileUrl(name, tileKey)],
      tileSize: 256,
      maxzoom: MAX_ZOOM[name] ?? 21,
      ...(MIN_ZOOM[name] !== undefined ? { minzoom: MIN_ZOOM[name] } : {}),
    };
  }
  // Order layers so overlays (hybrid labels) end up above imagery.
  for (const t of MAP_TYPES) {
    for (const name of t.layers) {
      if (style.layers.some((l) => l.id === name)) continue;
      style.layers.push({
        id: name,
        type: "raster",
        source: name,
        layout: { visibility: active.layers.includes(name) ? "visible" : "none" },
      });
    }
  }
  // Ensure GoogleHybridMap (transparent overlay) is drawn after all imagery layers.
  const idx = style.layers.findIndex((l) => l.id === "GoogleHybridMap");
  if (idx >= 0) style.layers.push(style.layers.splice(idx, 1)[0]);
  return style;
}

/** Layers shown for a map type, plus the sectional when it's laid over the map. */
export function visibleLayers(activeId: string, sectionalOverlay = false): Set<string> {
  const vis = new Set((MAP_TYPES.find((t) => t.id === activeId) ?? MAP_TYPES[0]).layers);
  if (sectionalOverlay) vis.add(SECTIONAL_LAYER);
  return vis;
}

export { ALL_LAYERS };
