// Map types offered in the map panel. `layers` are tile cache folder names (Mission Planner's
// for its layers; see crates/mcs-core/src/tiles.rs), drawn bottom to top. The open map types
// come first (the first is the default); Google / Bing download only when the user allows it
// (tilePolicy.ts). Every layer carries its attribution, shown on the map while it is visible.
import type { RasterSourceSpecification, StyleSpecification } from "maplibre-gl";
import { TILE_BASE } from "../../core/api";
import { type CustomServer, customLayerName, customServersStore, escapeHtml } from "./customTiles";

export interface MapType {
  id: string;
  label: string;
  layers: string[];
  /** Google / Bing: downloaded only when allowed (CONFIG > System); cached tiles always show. */
  commercial?: boolean;
}

/** Open imagery: Sentinel-2 everywhere, the sharper USGS imagery on top of it in the US. */
const OPEN_IMAGERY = ["EoxS2Cloudless", "UsgsImagery"];

export const MAP_TYPES: MapType[] = [
  { id: "open-sat", label: "Satellite (open)", layers: OPEN_IMAGERY },
  { id: "osm", label: "OpenStreetMap", layers: ["OpenStreetMap"] },
  // USGS topo covers the US only: OpenStreetMap shows elsewhere.
  { id: "usgs-topo", label: "USGS Topo (US)", layers: ["OpenStreetMap", "UsgsTopo"] },
  // FAA VFR sectional chart over the open imagery (which shows outside the US and below level 8).
  { id: "faa-sectional", label: "FAA VFR Sectional", layers: [...OPEN_IMAGERY, "FaaVfrSectional"] },
  { id: "google-hybrid", label: "Google Hybrid", layers: ["GoogleSatelliteMap", "GoogleHybridMap"], commercial: true },
  { id: "google-sat", label: "Google Satellite", layers: ["GoogleSatelliteMap"], commercial: true },
  { id: "google-map", label: "Google Map", layers: ["GoogleMap"], commercial: true },
  { id: "bing-sat", label: "Bing Satellite", layers: ["BingSatelliteMap"], commercial: true },
  { id: "bing-hybrid", label: "Bing Hybrid", layers: ["BingHybridMap"], commercial: true },
];

/** Google / Bing layers (their sources are reloaded when downloads are turned on). */
export const COMMERCIAL_LAYERS = new Set(MAP_TYPES.filter((t) => t.commercial).flatMap((t) => t.layers));

/** Shown on the map while a layer is visible. EOX's and USGS's wording is copied from their tile
 *  services' own descriptions (EOX WMTS capabilities, the USGS MapServer copyrightText). */
export const ATTRIBUTION: Record<string, string> = {
  EoxS2Cloudless:
    'EOxCloudless <a href="https://cloudless.eox.at" target="_blank" rel="noopener">https://cloudless.eox.at</a> by EOX IT Services GmbH (Contains modified Copernicus Sentinel data 2016), <a href="https://creativecommons.org/licenses/by/4.0/" target="_blank" rel="noopener">CC BY 4.0</a>',
  UsgsImagery: "USDA, USGS The National Map: Orthoimagery",
  UsgsTopo: "USGS The National Map",
  OpenStreetMap: '© <a href="https://www.openstreetmap.org/copyright" target="_blank" rel="noopener">OpenStreetMap</a> contributors',
  FaaVfrSectional: "FAA Aeronautical Information Services",
  GoogleSatelliteMap: "© Google",
  GoogleHybridMap: "© Google",
  GoogleMap: "© Google",
  BingSatelliteMap: "© Microsoft",
  BingHybridMap: "© Microsoft",
};

/** The FAA VFR sectional layer (also offered as a see-through overlay on any map type). */
export const SECTIONAL_LAYER = "FaaVfrSectional";
export const SECTIONAL_TYPE = "faa-sectional";

/** The highest tile level each service has (Rust's `Layer::max_zoom`); MapLibre enlarges it beyond. */
const MAX_ZOOM: Record<string, number> = {
  BingSatelliteMap: 20,
  BingHybridMap: 20,
  FaaVfrSectional: 12,
  EoxS2Cloudless: 15,
  UsgsImagery: 16,
  UsgsTopo: 16,
  OpenStreetMap: 19,
};
/** The FAA service has tile levels 8-12 only (the level numbers MCS shows); MapLibre enlarges 12. */
const MIN_ZOOM: Record<string, number> = { FaaVfrSectional: 8 };

/** Drawn above every other tile layer, in this order: the chart, then Google's hybrid labels. */
const TOP_LAYERS = [SECTIONAL_LAYER, "GoogleHybridMap"];

/** Every map type: the built-in ones, then the user's tile servers. */
export function mapTypes(custom: CustomServer[] = customServersStore.get()): MapType[] {
  return [
    ...MAP_TYPES,
    ...custom.map((c) => ({
      id: `custom:${c.id}`,
      label: c.name,
      layers: c.overlay ? [...OPEN_IMAGERY, customLayerName(c)] : [customLayerName(c)],
    })),
  ];
}

/** The map type with this id, else the default (e.g. a deleted custom server). */
export function mapTypeOf(id: string, custom?: CustomServer[]): MapType {
  const all = mapTypes(custom);
  return all.find((t) => t.id === id) ?? all[0];
}

/** Every tile layer, bottom to top: imagery in map-type order, the user's servers, then
 *  TOP_LAYERS. */
export function allLayers(custom?: CustomServer[]): string[] {
  const names = [...new Set(mapTypes(custom).flatMap((t) => t.layers))].filter((n) => !TOP_LAYERS.includes(n));
  return [...names, ...TOP_LAYERS];
}

/** The MapLibre source of a tile layer (built-in or a user's server). */
export function layerSource(name: string, tileKey: string, reload = 0, custom: CustomServer[] = customServersStore.get()): RasterSourceSpecification {
  const server = custom.find((c) => customLayerName(c) === name);
  const attribution = server ? escapeHtml(server.attribution) : ATTRIBUTION[name];
  const maxzoom = server ? server.maxZoom : (MAX_ZOOM[name] ?? 21);
  return {
    type: "raster",
    tiles: [tileUrl(name, tileKey, reload)],
    tileSize: 256,
    maxzoom,
    ...(attribution ? { attribution } : {}),
    ...(MIN_ZOOM[name] !== undefined ? { minzoom: MIN_ZOOM[name] } : {}),
  };
}

/** Tile URL template for a layer. `tileKey` tags the data folder (see core/dataDir.ts); the
 *  Rust side ignores the query, it only keeps tiles from different folders apart in caches.
 *  `reload` > 0 makes a new URL so tiles are asked for again (the chart going online, Google /
 *  Bing downloads turned on). */
export function tileUrl(name: string, tileKey: string, reload = 0): string {
  const q = [tileKey && `d=${tileKey}`, reload > 0 && `r=${reload}`].filter(Boolean);
  return `${TILE_BASE}/${name}/{z}/{x}/{y}${q.length ? `?${q.join("&")}` : ""}`;
}

/** One style holding every tile layer; switching map type only toggles visibility, so the
 *  vehicle/track overlays are never torn down. */
export function buildStyle(activeId: string, tileKey = "", custom?: CustomServer[]): StyleSpecification {
  const active = mapTypeOf(activeId, custom);
  const style: StyleSpecification = {
    version: 8,
    sources: {},
    layers: [{ id: "background", type: "background", paint: { "background-color": "#1b1d1f" } }],
  };
  for (const name of allLayers(custom)) {
    style.sources[name] = layerSource(name, tileKey, 0, custom);
    style.layers.push({
      id: name,
      type: "raster",
      source: name,
      layout: { visibility: active.layers.includes(name) ? "visible" : "none" },
    });
  }
  return style;
}

/** Layers shown for a map type, plus the sectional when it's laid over the map. */
export function visibleLayers(activeId: string, sectionalOverlay = false, custom?: CustomServer[]): Set<string> {
  const vis = new Set(mapTypeOf(activeId, custom).layers);
  if (sectionalOverlay) vis.add(SECTIONAL_LAYER);
  return vis;
}

/** Where a newly added custom layer goes: under TOP_LAYERS (and so under every overlay). */
export const CUSTOM_LAYER_BEFORE = TOP_LAYERS[0];
