// Shared map setup for every map in MCS (DATA, PLAN, SIMULATION): same tile layers, controls,
// map-type switching and per-map saved view.
import "./maplibreSetup";
import "maplibre-gl/dist/maplibre-gl.css";
import { useEffect } from "react";
import { type IControl, Map as MlMap, NavigationControl, RasterTileSource, ScaleControl } from "maplibre-gl";
import { api } from "../../core/api";
import { dataDirStore } from "../../core/dataDir";
import { getSetting, isSettingSaved, setSetting, useSetting } from "../../core/settings";
import { ALL_LAYERS, MAP_TYPES, buildStyle, tileUrl, visibleLayers } from "./mapTypes";

interface View {
  center: [number, number];
  zoom: number;
}

/** A map's zoom as a tile level: the number Mission Planner shows and MPDataFetcher packages
 *  ("level 18"). MapLibre counts 512 px tiles and our tiles are 256 px, so it is MapLibre's + 1. */
export const tileZoom = (mapZoom: number) => mapZoom + 1;

/** The zoom level under the +/- buttons; updated straight in the DOM (no React) while zooming. */
class ZoomLevelControl implements IControl {
  private el: HTMLDivElement | null = null;
  private map: MlMap | null = null;
  private readonly update = () => {
    if (this.el && this.map) this.el.textContent = tileZoom(this.map.getZoom()).toFixed(1);
  };
  onAdd(map: MlMap): HTMLElement {
    this.map = map;
    const el = (this.el = document.createElement("div"));
    el.className = "maplibregl-ctrl maplibregl-ctrl-group map-zoom-level";
    el.title = "Zoom level (as Mission Planner and MPDataFetcher count it)";
    map.on("zoom", this.update);
    this.update();
    return el;
  }
  onRemove(): void {
    this.map?.off("zoom", this.update);
    this.el?.remove();
    this.el = this.map = null;
  }
}

export const MAP_TYPE_KEY = "map.type";
export const MAP_ONLINE_KEY = "map.online";

/** Fresh install: over the former Meigs Field, Chicago (lon, lat; the user's chosen centre). */
const MEIGS_VIEW: View = { center: [-87.6084718, 41.8593747], zoom: 14 };

/** A usable map position: finite, on the map, and not "Null Island" (0,0 is what an autopilot
 *  reports before it has a position, so a view there is a leftover of following one). */
export function isRealPlace(lat: number, lon: number): boolean {
  if (!Number.isFinite(lat) || !Number.isFinite(lon) || Math.abs(lat) > 90) return false;
  const w = ((((lon + 180) % 360) + 360) % 360) - 180; // the map can report lon beyond ±180 after panning around
  return Math.abs(lat) > 0.001 || Math.abs(w) > 0.001;
}

const isValidView = (v: View | null | undefined): v is View =>
  !!v && Array.isArray(v.center) && isRealPlace(v.center[1], v.center[0]) && Number.isFinite(v.zoom);

/** Where a map starts when it has no (valid) saved view: the last SITL start location, else
 *  Meigs Field. */
export function defaultView(): View {
  // Only a location the user really set (SIMULATION reads the options with Meigs as its default).
  const sim = isSettingSaved("sim.options") ? getSetting<{ homeLat?: number; homeLon?: number } | null>("sim.options", null) : null;
  if (sim && typeof sim.homeLat === "number" && typeof sim.homeLon === "number" && isRealPlace(sim.homeLat, sim.homeLon)) {
    return { center: [sim.homeLon, sim.homeLat], zoom: 15 };
  }
  return MEIGS_VIEW;
}

/** Create a map in `container`. `viewKey` names the setting its centre/zoom is saved under
 *  (`startViewKey`: where it starts if that has none, e.g. a new copy of a map starts where the
 *  first one is); `typeKey` the setting for its map type (default: shared by all maps). */
export function createBaseMap(container: HTMLElement, viewKey: string, opts: { typeKey?: string; startViewKey?: string } = {}): MlMap {
  const saved = getSetting<View | null>(viewKey, null);
  const start = opts.startViewKey ? getSetting<View | null>(opts.startViewKey, null) : null;
  const view = isValidView(saved) ? saved : isValidView(start) ? start : defaultView();
  let tileKey = dataDirStore.get().tileKey;
  const map = new MlMap({
    container,
    style: buildStyle(getSetting(opts.typeKey ?? MAP_TYPE_KEY, getSetting(MAP_TYPE_KEY, MAP_TYPES[0].id)), tileKey),
    center: view.center,
    zoom: view.zoom,
    maxZoom: 21,
    attributionControl: false,
    fadeDuration: 0,
  });
  map.addControl(new NavigationControl({ visualizePitch: false }), "top-right");
  map.addControl(new ZoomLevelControl(), "top-right");
  map.addControl(new ScaleControl({ unit: "metric" }), "bottom-left");
  map.dragRotate.disable();
  map.touchZoomRotate.disableRotation();
  map.doubleClickZoom.disable(); // double-click is used for editing on the PLAN map
  map.on("moveend", () => {
    const c = map.getCenter();
    const v: View = { center: [c.lng, c.lat], zoom: map.getZoom() };
    if (isValidView(v)) setSetting<View>(viewKey, v);
  });
  const ro = new ResizeObserver(() => map.resize());
  ro.observe(container);
  // Another data folder (CONFIG > System): reload every tile layer from it.
  const unsubDataDir = dataDirStore.subscribe(() => {
    const key = dataDirStore.get().tileKey;
    if (key === tileKey) return;
    tileKey = key;
    for (const name of ALL_LAYERS) {
      const src = map.getSource(name);
      if (src instanceof RasterTileSource) src.setTiles([tileUrl(name, key)]);
    }
  });
  map.on("remove", () => {
    ro.disconnect();
    unsubDataDir();
  });
  return map;
}

/** Keep a map's tile layers in sync with the chosen map type (`typeKey`: its own type setting). */
export function useMapTypeSync(map: MlMap | null, typeKey = MAP_TYPE_KEY) {
  const [mapType] = useSetting(typeKey, getSetting(MAP_TYPE_KEY, MAP_TYPES[0].id));
  useEffect(() => {
    if (!map) return;
    const apply = () => {
      const vis = visibleLayers(mapType);
      for (const name of ALL_LAYERS) {
        if (map.getLayer(name)) map.setLayoutProperty(name, "visibility", vis.has(name) ? "visible" : "none");
      }
    };
    if (map.isStyleLoaded()) apply();
    else map.once("load", apply);
  }, [map, mapType]);
}

/** Map type dropdown + "Online" toggle. The type is shared by all maps unless `typeKey` gives a
 *  map its own (copies of the Flight Map); Online is always shared. */
export function MapTypeControls({ typeKey = MAP_TYPE_KEY }: { typeKey?: string }) {
  const [mapType, setMapType] = useSetting(typeKey, getSetting(MAP_TYPE_KEY, MAP_TYPES[0].id));
  const [online, setOnline] = useSetting(MAP_ONLINE_KEY, true);
  useEffect(() => {
    api.setMapOnline(online).catch(() => {});
  }, [online]);
  return (
    <>
      <select value={mapType} onChange={(e) => setMapType(e.target.value)} title="Map type">
        {MAP_TYPES.map((t) => (
          <option key={t.id} value={t.id}>{t.label}</option>
        ))}
      </select>
      <label title="Download tiles that are not in the Mission Planner cache (saved into it)">
        <input type="checkbox" checked={online} onChange={(e) => setOnline(e.target.checked)} /> Online
      </label>
    </>
  );
}
