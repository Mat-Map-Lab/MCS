// The plan's runways (mission/runways.ts) on the maps that edit it. RunwayLayers: each runway's line
// and its approach (dashed, out to the last waypoint held on it), and the threshold of one being
// drawn; on the 2D map and draped on a 3D map's terrain. RunwayOverlay: the 2D map's, with a handle on
// each end, the landing threshold's tagged with the runway's name (a 3D map has its own handles).
import { t } from "@lingui/core/macro";
import type { Feature, FeatureCollection, LineString, Point } from "geojson";
import { type GeoJSONSource, type Map as MlMap, Marker } from "maplibre-gl";
import type { Runway } from "../../core/types";
import { greatCirclePath } from "../../mission/greatCircle";
import { approachStart } from "../../mission/runwayGeo";
import { CASING } from "./missionColors";
import { onStyleReady } from "./styleReady";

const COLOR = "#ffffff";
type LL = { lat: number; lon: number };
export type RunwayFeatures = FeatureCollection<LineString | Point, { kind: "strip" | "approach" | "start" }>;

/** The runways as GeoJSON; `held`: the waypoints held on a runway's approach; `drawing`: the
 *  threshold of the one being drawn. */
export function runwayFeatures(runways: readonly Runway[], held: (id: number) => readonly LL[], drawing: LL | null): RunwayFeatures {
  const features: Feature<LineString | Point, { kind: "strip" | "approach" | "start" }>[] = [];
  // Continuous across the 180th meridian.
  const line = (kind: "strip" | "approach", a: LL, b: LL) =>
    features.push({
      type: "Feature",
      properties: { kind },
      geometry: {
        type: "LineString",
        coordinates: greatCirclePath([
          [a.lon, a.lat],
          [b.lon, b.lat],
        ]),
      },
    });
  for (const r of runways) {
    line("approach", r, approachStart(r, held(r.id)));
    line("strip", r, { lat: r.endLat, lon: r.endLon });
  }
  if (drawing) features.push({ type: "Feature", properties: { kind: "start" }, geometry: { type: "Point", coordinates: [drawing.lon, drawing.lat] } });
  return { type: "FeatureCollection", features };
}

export class RunwayLayers {
  private data: RunwayFeatures = runwayFeatures([], () => [], null);
  private layers: string[];

  constructor(
    private map: MlMap,
    private src: string,
  ) {
    this.layers = ["approach", "casing", "strip", "start"].map((l) => `${src}-${l}`);
  }

  /** Puts the layers on the map (its style must be ready). */
  add() {
    const { map, src } = this;
    if (map.getSource(src)) return;
    map.addSource(src, { type: "geojson", data: this.data });
    const [approach, casing, strip, start] = this.layers;
    const kind = (k: string): ["==", ["get", string], string] => ["==", ["get", "kind"], k];
    map.addLayer({
      id: approach,
      type: "line",
      source: src,
      filter: kind("approach"),
      paint: { "line-color": COLOR, "line-width": 1.6, "line-dasharray": [5, 4], "line-opacity": 0.85 },
    });
    map.addLayer({ id: casing, type: "line", source: src, filter: kind("strip"), paint: { "line-color": CASING, "line-width": 9, "line-opacity": 0.8 } });
    map.addLayer({ id: strip, type: "line", source: src, filter: kind("strip"), paint: { "line-color": COLOR, "line-width": 5 } });
    map.addLayer({
      id: start,
      type: "circle",
      source: src,
      filter: kind("start"),
      paint: { "circle-color": COLOR, "circle-radius": 5, "circle-stroke-color": CASING, "circle-stroke-width": 2 },
    });
  }

  set(data: RunwayFeatures) {
    this.data = data;
    (this.map.getSource(this.src) as GeoJSONSource | undefined)?.setData(data);
  }

  remove() {
    for (const l of this.layers) if (this.map.getLayer(l)) this.map.removeLayer(l);
    if (this.map.getSource(this.src)) this.map.removeSource(this.src);
  }
}

/** The text and tooltip of a runway end's handle (0: the landing threshold). */
export const runwayEndTitle = (name: string, end: 0 | 1) =>
  end === 0 ? t`${name}, landing threshold: drag to move, right-click for the menu` : t`${name}, far end: drag to move, right-click for the menu`;

export interface RunwayOverlayOptions {
  onDrag: (id: number, end: 0 | 1, lat: number, lon: number, phase: "start" | "move" | "end") => void;
  onContextMenu: (id: number, end: 0 | 1, x: number, y: number) => void;
}

export class RunwayOverlay {
  private layers: RunwayLayers;
  private cancelReady: () => void;
  /** Each runway's two handles, by "id:end". */
  private ends = new Map<string, { marker: Marker; el: HTMLElement }>();

  constructor(
    private map: MlMap,
    id: string,
    private opts: RunwayOverlayOptions,
  ) {
    this.layers = new RunwayLayers(map, `${id}-runway`);
    this.cancelReady = onStyleReady(map, () => this.layers.add());
  }

  update(runways: readonly Runway[], held: (id: number) => readonly LL[], drawing: LL | null) {
    this.layers.set(runwayFeatures(runways, held, drawing));
    const gone = new Set(this.ends.keys());
    for (const r of runways)
      for (const end of [0, 1] as const) {
        const key = `${r.id}:${end}`;
        gone.delete(key);
        const h = this.ends.get(key) ?? this.make(key, r.id, end);
        h.el.textContent = end === 0 ? r.name : "";
        h.el.title = runwayEndTitle(r.name, end);
        h.marker.setLngLat(end === 0 ? [r.lon, r.lat] : [r.endLon, r.endLat]);
      }
    for (const key of gone) {
      this.ends.get(key)!.marker.remove();
      this.ends.delete(key);
    }
  }

  private make(key: string, id: number, end: 0 | 1) {
    const el = document.createElement("div");
    el.className = `runway-end${end === 0 ? " threshold" : ""}`;
    const marker = new Marker({ element: el, draggable: true }).setLngLat([0, 0]).addTo(this.map);
    const report = (phase: "start" | "move" | "end") => {
      const p = marker.getLngLat();
      this.opts.onDrag(id, end, p.lat, p.lng, phase);
    };
    marker.on("dragstart", () => report("start"));
    marker.on("drag", () => report("move"));
    marker.on("dragend", () => report("end"));
    el.addEventListener("click", (e) => e.stopPropagation());
    el.addEventListener("contextmenu", (e) => {
      e.preventDefault();
      e.stopPropagation();
      this.opts.onContextMenu(id, end, e.clientX, e.clientY);
    });
    const h = { marker, el };
    this.ends.set(key, h);
    return h;
  }

  remove() {
    this.cancelReady();
    this.ends.forEach((h) => h.marker.remove());
    this.ends.clear();
    this.layers.remove();
  }
}
