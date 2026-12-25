// The plan's runways (mission/runways.ts) on the maps that edit it. RunwayLayers: each runway's line
// and the approach to each of its ends (dashed, out past the last waypoint held there), and the
// threshold of one being drawn, and the held waypoints' distances; on the 2D map and draped on a 3D map's terrain. RunwayOverlay: the 2D
// map's, with a handle on each end, tagged with its direction's number (a 3D map has its own handles).
import { t } from "@lingui/core/macro";
import type { Feature, FeatureCollection, LineString, Point } from "geojson";
import { type GeoJSONSource, type Map as MlMap, Marker } from "maplibre-gl";
import type { Runway } from "../../core/types";
import { type LonLat, greatCirclePath } from "../../mission/greatCircle";
import { type HeldPoint, runwayDims } from "../../mission/runwayDims";
import { approachStart, reversed } from "../../mission/runwayGeo";
import { runwayEndLabels } from "../../mission/runwayNames";
import { formatQ } from "../../core/units";
import { CASING } from "./missionColors";
import { onStyleReady } from "./styleReady";

const COLOR = "#ffffff";
type LL = { lat: number; lon: number };
type Kind = "strip" | "approach" | "start" | "dim" | "dimLabel";
type Props = { kind: Kind; text?: string };
export type RunwayFeatures = FeatureCollection<LineString | Point, Props>;

/** The runways as GeoJSON; `held`: the waypoints held on a runway's approach; `drawing`: the
 *  threshold of the one being drawn; `dims`: with each held waypoint's distance (runwayDims.ts). */
export function runwayFeatures(runways: readonly Runway[], held: (id: number) => readonly HeldPoint[], drawing: LL | null, dims = false): RunwayFeatures {
  const features: Feature<LineString | Point, Props>[] = [];
  // Continuous across the 180th meridian.
  const path = (kind: Kind, pts: LonLat[]) =>
    features.push({ type: "Feature", properties: { kind }, geometry: { type: "LineString", coordinates: greatCirclePath(pts) } });
  const line = (kind: Kind, a: LL, b: LL) =>
    path(kind, [
      [a.lon, a.lat],
      [b.lon, b.lat],
    ]);
  for (const r of runways) {
    const on = held(r.id);
    const far = reversed(r); // landed on from the other end
    line("approach", r, approachStart(r, on));
    line("approach", far, approachStart(far, on));
    line("strip", r, far);
    if (!dims) continue;
    const { lines, labels } = runwayDims(r, on);
    for (const l of lines) path("dim", l);
    for (const { at, n, m } of labels) {
      const distance = formatQ("dist", m, 0);
      const text = t({ message: `WP ${n} [${distance}]`, comment: "On the map: a waypoint's number and its distance to the runway. WP: waypoint" });
      features.push({ type: "Feature", properties: { kind: "dimLabel", text }, geometry: { type: "Point", coordinates: at } });
    }
  }
  if (drawing) features.push({ type: "Feature", properties: { kind: "start" }, geometry: { type: "Point", coordinates: [drawing.lon, drawing.lat] } });
  return { type: "FeatureCollection", features };
}

export class RunwayLayers {
  private data: RunwayFeatures = runwayFeatures([], () => [], null);
  private layers: string[];
  /** The dimensions' distances: HTML, as the map styles have no fonts. */
  private labels: Marker[] = [];

  constructor(
    private map: MlMap,
    private src: string,
  ) {
    this.layers = ["approach", "dim", "casing", "strip", "start"].map((l) => `${src}-${l}`);
  }

  /** Puts the layers on the map (its style must be ready). */
  add() {
    const { map, src } = this;
    if (map.getSource(src)) return;
    map.addSource(src, { type: "geojson", data: this.data });
    const [approach, dim, casing, strip, start] = this.layers;
    const kind = (k: string): ["==", ["get", string], string] => ["==", ["get", "kind"], k];
    map.addLayer({
      id: approach,
      type: "line",
      source: src,
      filter: kind("approach"),
      paint: { "line-color": COLOR, "line-width": 1.6, "line-dasharray": [5, 4], "line-opacity": 0.85 },
    });
    map.addLayer({ id: dim, type: "line", source: src, filter: kind("dim"), paint: { "line-color": COLOR, "line-width": 1.2 } });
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
    const labels = data.features.filter((f) => f.properties.kind === "dimLabel");
    while (this.labels.length > labels.length) this.labels.pop()!.remove();
    labels.forEach((f, i) => {
      const at = (f.geometry as Point).coordinates as LonLat;
      const label = this.labels[i];
      if (label) label.setLngLat(at);
      else {
        const el = document.createElement("div");
        el.className = "measure-label runway-dim";
        this.labels.push(new Marker({ element: el }).setLngLat(at).addTo(this.map));
      }
      this.labels[i].getElement().textContent = f.properties.text ?? "";
    });
  }

  remove() {
    this.labels.forEach((m) => m.remove());
    this.labels = [];
    for (const l of this.layers) if (this.map.getLayer(l)) this.map.removeLayer(l);
    if (this.map.getSource(this.src)) this.map.removeSource(this.src);
  }
}

/** The tooltip of a runway end's handle (0: the landing threshold). */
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

  update(runways: readonly Runway[], held: (id: number) => readonly HeldPoint[], drawing: LL | null, dims: boolean) {
    this.layers.set(runwayFeatures(runways, held, drawing, dims));
    const gone = new Set(this.ends.keys());
    for (const r of runways) {
      const labels = runwayEndLabels(r);
      for (const end of [0, 1] as const) {
        const key = `${r.id}:${end}`;
        gone.delete(key);
        const h = this.ends.get(key) ?? this.make(key, r.id, end);
        h.el.textContent = labels[end];
        h.el.classList.toggle("tagged", labels[end] !== "");
        h.el.title = runwayEndTitle(r.name, end);
        h.marker.setLngLat(end === 0 ? [r.lon, r.lat] : [r.endLon, r.endLat]);
      }
    }
    for (const key of gone) {
      this.ends.get(key)!.marker.remove();
      this.ends.delete(key);
    }
  }

  private make(key: string, id: number, end: 0 | 1) {
    const el = document.createElement("div");
    el.className = "runway-end";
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
