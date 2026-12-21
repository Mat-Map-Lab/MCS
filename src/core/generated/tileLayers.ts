// Generated from src-tauri/crates/mcs-map/src/tiles.rs (LAYERS) by `npm run check:contract`. Do not edit.

import type { ServiceGroup } from "./ServiceGroup";

/** The open map layers' tile servers (the web planner fetches tiles from them directly). */
export const OPEN_TILE_LAYERS: { name: string; url: string; minZoom: number; maxZoom: number }[] = [
  { name: "EoxS2Cloudless", url: "https://tiles.maps.eox.at/wmts/1.0.0/s2cloudless_3857/default/g/{z}/{y}/{x}.jpg", minZoom: 0, maxZoom: 15 },
  { name: "UsgsImagery", url: "https://basemap.nationalmap.gov/arcgis/rest/services/USGSImageryOnly/MapServer/tile/{z}/{y}/{x}", minZoom: 0, maxZoom: 16 },
  { name: "UsgsTopo", url: "https://basemap.nationalmap.gov/arcgis/rest/services/USGSTopo/MapServer/tile/{z}/{y}/{x}", minZoom: 0, maxZoom: 16 },
  { name: "OpenStreetMap", url: "https://tile.openstreetmap.org/{z}/{x}/{y}.png", minZoom: 0, maxZoom: 19 },
  { name: "FaaVfrSectional", url: "https://tiles.arcgis.com/tiles/ssFJjBXIUyZDrSYZ/arcgis/rest/services/VFR_Sectional/MapServer/tile/{z}/{y}/{x}", minZoom: 8, maxZoom: 12 },
];

/** The download group (SYSTEM > Online services) of every built-in layer and radar loop. */
export const LAYER_GROUPS: Record<string, ServiceGroup> = {
  EoxS2Cloudless: "eox",
  UsgsImagery: "usgs",
  UsgsTopo: "usgs",
  OpenStreetMap: "openStreetMap",
  GoogleSatelliteMap: "google",
  GoogleHybridMap: "google",
  GoogleMap: "google",
  BingSatelliteMap: "bing",
  BingHybridMap: "bing",
  FaaVfrSectional: "faa",
  IemRadar: "iem",
  NoaaRadar: "noaa",
};
