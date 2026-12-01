// Shared map setup for every map in MCS (DATA, PLAN, SIMULATION): same tile layers, controls,
// map-type switching and per-map saved view.
import "./maplibreSetup";
import "maplibre-gl/dist/maplibre-gl.css";
import { useEffect } from "react";
import { Map as MlMap, NavigationControl, ScaleControl } from "maplibre-gl";
import { api } from "../../core/api";
import { getSetting, setSetting, useSetting } from "../../core/settings";
import { ALL_LAYERS, MAP_TYPES, buildStyle, visibleLayers } from "./mapTypes";

interface View {
  center: [number, number];
  zoom: number;
}

export const MAP_TYPE_KEY = "map.type";
export const MAP_ONLINE_KEY = "map.online";

/** Create a map in `container`. `viewKey` names the setting its centre/zoom is saved under. */
export function createBaseMap(container: HTMLElement, viewKey: string): MlMap {
  // First launch: over the former Meigs Field, Chicago (lon, lat).
  const fallback = getSetting<View>("map.view", { center: [-87.6084718, 41.8593747], zoom: 14 });
  const view = getSetting<View>(viewKey, fallback);
  const map = new MlMap({
    container,
    style: buildStyle(getSetting(MAP_TYPE_KEY, MAP_TYPES[0].id)),
    center: view.center,
    zoom: view.zoom,
    maxZoom: 21,
    attributionControl: false,
    fadeDuration: 0,
  });
  map.addControl(new NavigationControl({ visualizePitch: false }), "top-right");
  map.addControl(new ScaleControl({ unit: "metric" }), "bottom-left");
  map.dragRotate.disable();
  map.touchZoomRotate.disableRotation();
  map.doubleClickZoom.disable(); // double-click is used for editing on the PLAN map
  map.on("moveend", () => {
    const c = map.getCenter();
    setSetting<View>(viewKey, { center: [c.lng, c.lat], zoom: map.getZoom() });
  });
  const ro = new ResizeObserver(() => map.resize());
  ro.observe(container);
  map.on("remove", () => ro.disconnect());
  return map;
}

/** Keep a map's tile layers in sync with the chosen map type. */
export function useMapTypeSync(map: MlMap | null) {
  const [mapType] = useSetting(MAP_TYPE_KEY, MAP_TYPES[0].id);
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

/** Map type dropdown + "Online" toggle (shared settings across all maps). */
export function MapTypeControls() {
  const [mapType, setMapType] = useSetting(MAP_TYPE_KEY, MAP_TYPES[0].id);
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
