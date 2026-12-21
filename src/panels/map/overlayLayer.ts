// Draws the map overlays (mission/overlays.ts) as plain lines and dots on a MapLibre map. No
// markers and no event handlers: clicks go straight through to the map, so overlays never
// interfere with editing the mission, fence or rally points. Created before the mission
// overlays, so it is drawn underneath them.
import type { GeoJSONSource, Map as MlMap } from "maplibre-gl";
import { onStyleReady } from "./styleReady";
import type { Feature } from "geojson";
import { overlayStore } from "../../mission/overlays";

export class OverlayLayer {
  /** Stops a pending first draw: an overlay removed before the style loaded must never draw
   *  afterwards (the map outlives its modes: MapView.tsx). */
  private cancelReady: () => void = () => {};
  private unsub: () => void;

  constructor(
    private map: MlMap,
    private id = "kml-overlays",
  ) {
    const init = () => {
      if (!map.getSource(id)) {
        map.addSource(id, { type: "geojson", data: { type: "FeatureCollection", features: [] } });
        map.addLayer({
          id: `${id}-lines`,
          type: "line",
          source: id,
          filter: ["!=", ["geometry-type"], "Point"],
          paint: { "line-color": ["get", "color"], "line-width": 2, "line-opacity": 0.9 },
          layout: { "line-join": "round", "line-cap": "round" },
        });
        map.addLayer({
          id: `${id}-points`,
          type: "circle",
          source: id,
          filter: ["==", ["geometry-type"], "Point"],
          paint: { "circle-color": ["get", "color"], "circle-radius": 4, "circle-stroke-color": "#000", "circle-stroke-width": 1 },
        });
      }
      this.draw();
    };
    this.cancelReady = onStyleReady(map, init);
    this.unsub = overlayStore.subscribe(() => this.draw());
  }

  private draw() {
    const src = this.map.getSource(this.id) as GeoJSONSource | undefined;
    if (!src) return;
    const features: Feature[] = [];
    for (const o of overlayStore.get()) {
      if (!o.visible) continue;
      const props = { color: o.color };
      const line = (pts: [number, number][], close: boolean): Feature => ({
        type: "Feature",
        properties: props,
        geometry: { type: "LineString", coordinates: [...pts, ...(close && pts.length ? [pts[0]] : [])].map(([lat, lon]) => [lon, lat]) },
      });
      for (const s of o.shapes) {
        if (s.type === "polygon") {
          features.push(line(s.outer, true));
          for (const h of s.holes) features.push(line(h, true));
        } else if (s.type === "line") features.push(line(s.points, false));
        else features.push({ type: "Feature", properties: props, geometry: { type: "Point", coordinates: [s.lon, s.lat] } });
      }
    }
    src.setData({ type: "FeatureCollection", features });
  }

  remove() {
    this.cancelReady();
    this.unsub();
    for (const l of [`${this.id}-lines`, `${this.id}-points`]) if (this.map.getLayer(l)) this.map.removeLayer(l);
    if (this.map.getSource(this.id)) this.map.removeSource(this.id);
  }
}
