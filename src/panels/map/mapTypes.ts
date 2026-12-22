// Map types offered in the map panel, picked in two steps: the kind of map (satellite, street
// map, VFR sectional…) and, when there is more than one, its source (open data, Google, Bing,
// the user's own servers). A map type's id is what the `map.type` setting saves. `layers` are
// tile cache folder names (Mission Planner's for its layers; see crates/mcs-map/src/tiles.rs),
// drawn bottom to top. The open sources come first in each kind (the very first map type is the
// default); Google / Bing download only when the user allows it (tilePolicy.ts). Every layer
// carries its attribution, shown on the map while it is visible.
import { t } from "@lingui/core/macro";
import type { RasterSourceSpecification, StyleSpecification } from "maplibre-gl";
import { TILE_BASE } from "../../core/api";
import { dataDirStore } from "../../core/dataDir";
import { OPEN_TILE_LAYERS } from "../../core/generated/tileLayers";
import { DEMO, WEB } from "../../core/platform";
import { type CustomServer, customLayerName, customServersStore, escapeHtml, isOverlayKind } from "./customTiles";
import { tilePolicyStore } from "./tilePolicy";

/** What a map shows, the first menu; in menu order. */
export const MAP_KINDS = [
  {
    id: "satellite",
    get label() {
      return t({ message: "Satellite", context: "map kind" });
    },
  },
  {
    id: "hybrid",
    get label() {
      return t({ message: "Hybrid", context: "map kind: satellite with labels" });
    },
  },
  {
    id: "street",
    get label() {
      return t`Street map`;
    },
  },
  {
    id: "topo",
    get label() {
      return t({ message: "Topographic", context: "map kind" });
    },
  },
  {
    id: "sectional",
    get label() {
      return t`FAA VFR Sectional`;
    },
  },
  {
    id: "custom",
    get label() {
      return t({ message: "Other", context: "map kind: the user's own tile servers" });
    },
  },
] as const;
export type MapKind = (typeof MAP_KINDS)[number]["id"];

export interface MapType {
  id: string;
  kind: MapKind;
  /** Who provides it, the second menu (shown when a kind has more than one source). */
  source: string;
  layers: string[];
  /** Google / Bing: downloaded only when allowed (SYSTEM > Online services); cached tiles always show. */
  commercial?: boolean;
}

/** Open imagery: Sentinel-2 everywhere, the sharper USGS imagery on top of it in the US. */
const OPEN_IMAGERY = ["EoxS2Cloudless", "UsgsImagery"];

// The ids are saved settings (Mission Planner-era ones like "google-hybrid" included): keep them.
export const MAP_TYPES: MapType[] = [
  {
    id: "open-sat",
    kind: "satellite",
    get source() {
      return t({ message: "Open (Sentinel-2, USGS)", context: "map source: open data" });
    },
    layers: OPEN_IMAGERY,
  },
  { id: "google-sat", kind: "satellite", source: "Google", layers: ["GoogleSatelliteMap"], commercial: true },
  { id: "bing-sat", kind: "satellite", source: "Bing", layers: ["BingSatelliteMap"], commercial: true },
  { id: "google-hybrid", kind: "hybrid", source: "Google", layers: ["GoogleSatelliteMap", "GoogleHybridMap"], commercial: true },
  { id: "bing-hybrid", kind: "hybrid", source: "Bing", layers: ["BingHybridMap"], commercial: true },
  { id: "osm", kind: "street", source: "OpenStreetMap", layers: ["OpenStreetMap"] },
  { id: "google-map", kind: "street", source: "Google", layers: ["GoogleMap"], commercial: true },
  // USGS topo covers the US only: OpenStreetMap shows elsewhere.
  { id: "usgs-topo", kind: "topo", source: "USGS (US)", layers: ["OpenStreetMap", "UsgsTopo"] },
  // FAA VFR sectional chart over the open imagery (which shows outside the US and below level 8).
  { id: "faa-sectional", kind: "sectional", source: "FAA", layers: [...OPEN_IMAGERY, "FaaVfrSectional"] },
];

/** "Satellite · Google": a map type in one line (window titles, tests, messages). */
export function mapTypeLabel(type: MapType): string {
  const kind = MAP_KINDS.find((k) => k.id === type.kind)?.label ?? type.kind;
  return `${kind} · ${type.source}`;
}

/** The kinds that have at least one map type, in menu order. */
export function kindsOf(types: MapType[]): (typeof MAP_KINDS)[number][] {
  return MAP_KINDS.filter((k) => types.some((type) => type.kind === k.id));
}

/** The source last chosen for each kind (map type id by kind), so Satellite → Hybrid → Satellite
 *  comes back to the same satellite source. */
export const KIND_SOURCE_KEY = "map.kindSource";

/** The map type to show when the user picks another kind: the source last chosen for that kind
 *  (`remembered`), else the same source if the kind has it (Google satellite → Google hybrid),
 *  else the kind's first (open) source. */
export function typeForKind(kind: string, current: MapType, types: MapType[], remembered: Record<string, string> = {}): MapType {
  const ofKind = types.filter((type) => type.kind === kind);
  return ofKind.find((type) => type.id === remembered[kind]) ?? ofKind.find((type) => type.source === current.source) ?? ofKind[0] ?? current;
}

/** Google / Bing layers (their sources are reloaded when downloads are turned on). */
export const COMMERCIAL_LAYERS = new Set(MAP_TYPES.filter((type) => type.commercial).flatMap((type) => type.layers));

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

/** Every map type: the built-in ones, then the user's tile servers. Every one has its layers in
 *  the map style; the menus offer only `shownMapTypes()`. */
export function mapTypes(custom: CustomServer[] = customServersStore.get()): MapType[] {
  return [
    ...MAP_TYPES,
    // Overlay servers are in the maps' overlay menu instead (overlaySetting.ts).
    ...custom
      .flatMap((c) => (isOverlayKind(c.kind) ? [] : [{ ...c, kind: c.kind }]))
      .map((c) => ({
        id: `custom:${c.id}`,
        kind: c.kind,
        source: c.name,
        layers: c.overlay ? [...OPEN_IMAGERY, customLayerName(c)] : [customLayerName(c)],
      })),
  ];
}

/** The map types the menus offer: all of them, except a Google / Bing source with nothing in the
 *  cache while downloading it is off (it would only show an empty map). For Hybrid that means
 *  imagery and labels both. `cached`: layers with tiles in the data folder (Rust
 *  `layers_present`, in dataDirStore). The web planner never offers Google / Bing (it has no
 *  cache, and they are not for other programs). */
export function shownMapTypes(
  custom: CustomServer[] = customServersStore.get(),
  downloads: boolean = tilePolicyStore.get()?.commercialDownloads ?? false,
  cached: string[] = dataDirStore.get().info?.mapLayers ?? [],
): MapType[] {
  return mapTypes(custom).filter(
    (type) => !type.commercial || (!WEB && (downloads || type.layers.every((l) => !COMMERCIAL_LAYERS.has(l) || cached.includes(l)))),
  );
}

/** The web demo: the Google / Bing map types, listed in the menus greyed out and marked "Not
 *  available in the web demo" so they are seen (never chosen: nothing is downloaded from them). */
export const notInDemoMapTypes = (): MapType[] => (DEMO ? MAP_TYPES.filter((type) => type.commercial) : []);

/** The map type with this id among `shown`, else the default: a deleted custom server, or a
 *  Google / Bing source not offered now. The saved setting is left as it is, so the choice comes
 *  back when it is offered again. */
export function mapTypeOf(id: string, shown: MapType[] = shownMapTypes()): MapType {
  return shown.find((type) => type.id === id) ?? shown[0] ?? MAP_TYPES[0];
}

/** Every tile layer, bottom to top: imagery in map-type order, the user's servers (their static
 *  overlays last), then TOP_LAYERS. A loop overlay's frames are added and removed as they come
 *  and go (loopOverlay.ts). */
export function allLayers(custom: CustomServer[] = customServersStore.get()): string[] {
  const names = [...new Set(mapTypes(custom).flatMap((type) => type.layers))].filter((n) => !TOP_LAYERS.includes(n));
  const overlays = custom.filter((c) => c.kind === "overlay").map(customLayerName);
  return [...names, ...overlays, ...TOP_LAYERS];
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
  // The web planner has no tile cache: tiles come straight from the open sources (Rust's list).
  if (WEB) return OPEN_TILE_LAYERS.find((l) => l.name === name)?.url ?? "";
  const q = [tileKey && `d=${tileKey}`, reload > 0 && `r=${reload}`].filter(Boolean);
  return `${TILE_BASE}/${name}/{z}/{x}/{y}${q.length ? `?${q.join("&")}` : ""}`;
}

/** One style holding every tile layer; switching map type only toggles visibility, so the
 *  vehicle/track overlays are never torn down. */
export function buildStyle(activeId: string, tileKey = "", custom?: CustomServer[], shown = shownMapTypes(custom)): StyleSpecification {
  const active = mapTypeOf(activeId, shown);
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

/** Layers shown for a map type, plus a static overlay's layer (the sectional, a user's overlay
 *  server) when one is laid over the map. */
export function visibleLayers(activeId: string, overlayLayer: string | null = null, shown = shownMapTypes()): Set<string> {
  const vis = new Set(mapTypeOf(activeId, shown).layers);
  if (overlayLayer) vis.add(overlayLayer);
  return vis;
}

/** Where a newly added custom layer goes: under TOP_LAYERS (and so under every overlay). */
export const CUSTOM_LAYER_BEFORE = TOP_LAYERS[0];
/** Where the radar frames go (radar.ts): over the sectional, under Google's hybrid labels and
 *  everything MCS draws (mission, vehicles). */
export const RADAR_BEFORE = TOP_LAYERS[1];
