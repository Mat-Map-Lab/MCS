// Measure distance on a MapLibre map (Flight Map, Planner Map and the 3D view of a plan, draped on its
// terrain; from their right-click menu).
// Start at a point; a dashed line follows the mouse with the leg's distance and bearing. Each
// left-click adds a point (legs and the running total are labeled); double-click, Enter or
// "Finish measuring" ends it and leaves it on the map until cleared; Esc cancels.
// Great-circle distances and lines (a leg across the antimeridian takes the short way, split at
// ±180), shown in the chosen units.
import { t } from "@lingui/core/macro";
import { type GeoJSONSource, type Map as MlMap, type MapMouseEvent, Marker } from "maplibre-gl";
import { onStyleReady } from "./styleReady";
import type { Feature } from "geojson";
import { distanceM } from "../../core/fields";
import { createStore } from "../../core/store";
import { formatQ, getUnits, unit } from "../../core/units";
import { bearingDeg } from "../../mission/geo";
import { greatCircleMidpoint, greatCirclePath, splitAntimeridian, wrapLon } from "../../mission/greatCircle";

type LonLat = [number, number];

/** In the chosen distance unit: "523 m", "1.2 km", "15 km", "287 km", "1716 ft", "1.31 mi", "0.28 nm".
 *  Meters switch to km from 1 km: 2 significant figures, but whole km are never rounded away. */
export function formatDistance(m: number, units = getUnits()): string {
  if (unit("dist", units).id === "m" && Math.abs(m) >= 999.5) {
    const km = m / 1000;
    return Math.abs(km) >= 9.95 ? `${Math.round(km)} km` : `${Number(km.toPrecision(2))} km`;
  }
  return formatQ("dist", m, 0, units);
}

const legLength = (a: LonLat, b: LonLat) => distanceM(a[1], a[0], b[1], b[0]);
const legBearing = (a: LonLat, b: LonLat) => String(Math.round(bearingDeg(a[1], a[0], b[1], b[0])) % 360).padStart(3, "0");

export interface MeasureOptions {
  /** Whether the pointer is on the ground (the 3D view: not in the sky). Default: always. */
  onGround?: (at: { x: number; y: number }) => boolean;
  /** The layer the measurement is drawn under (default: on top). */
  under?: string;
}

export class MeasureTool {
  /** Stops a pending first draw: an overlay removed before the style loaded must never draw
   *  afterwards (the map outlives its modes: MapView.tsx). */
  private cancelReady: () => void = () => {};
  /** For menus: whether a measurement is being drawn, and whether one is on the map. */
  readonly state = createStore({ measuring: false, shown: false });
  private points: LonLat[] = [];
  private cursor: LonLat | null = null;
  /** Double-click zoom was on, and is off while measuring (the 3D view never has it). */
  private zoomOff = false;
  private labels: Marker[] = [];
  private readonly id: string;
  private onMove = (e: MapMouseEvent) => {
    if (!this.state.get().measuring || !this.onGround(e)) return;
    this.cursor = [wrapLon(e.lngLat.lng), e.lngLat.lat];
    this.draw();
  };
  private onClick = (e: MapMouseEvent) => {
    if (!this.state.get().measuring || !this.onGround(e)) return;
    this.points.push([wrapLon(e.lngLat.lng), e.lngLat.lat]);
    this.draw();
  };
  private onDblClick = (e: MapMouseEvent) => {
    if (!this.state.get().measuring) return;
    e.preventDefault();
    // The double-click's two clicks added the same point twice: keep one.
    const n = this.points.length;
    if (n >= 2 && legLength(this.points[n - 1], this.points[n - 2]) < 0.5) this.points.pop();
    this.finish();
  };
  private onGround = (e: MapMouseEvent) => this.opts.onGround?.(e.point) ?? true;
  private onKey = (e: KeyboardEvent) => {
    if (e.key === "Escape") this.clear();
    else if (e.key === "Enter") this.finish();
  };

  constructor(
    private map: MlMap,
    id: string,
    private opts: MeasureOptions = {},
  ) {
    this.id = `${id}-measure`;
    const init = () => {
      if (map.getSource(this.id)) return;
      map.addSource(this.id, { type: "geojson", data: { type: "FeatureCollection", features: [] } });
      map.addLayer({
        id: `${this.id}-casing`,
        type: "line",
        source: this.id,
        filter: ["==", ["geometry-type"], "LineString"],
        paint: { "line-color": "#000", "line-width": 4, "line-opacity": 0.5 },
      });
      map.addLayer({
        id: `${this.id}-line`,
        type: "line",
        source: this.id,
        filter: ["==", ["geometry-type"], "LineString"],
        paint: { "line-color": "#ffffff", "line-width": 2, "line-dasharray": [2, 1.5] },
      });
      map.addLayer({
        id: `${this.id}-points`,
        type: "circle",
        source: this.id,
        filter: ["==", ["geometry-type"], "Point"],
        paint: { "circle-radius": 4, "circle-color": "#ffffff", "circle-stroke-color": "#000", "circle-stroke-width": 1.5 },
      });
    };
    this.cancelReady = onStyleReady(map, init);
    map.on("mousemove", this.onMove);
    map.on("click", this.onClick);
    map.on("dblclick", this.onDblClick);
  }

  /** Clicks on the map belong to the measurement while one is being drawn. */
  get measuring() {
    return this.state.get().measuring;
  }

  start(lat: number, lon: number) {
    this.clearDrawing();
    this.points = [[wrapLon(lon), lat]];
    this.cursor = null;
    this.state.set({ measuring: true, shown: true });
    this.zoomOff ||= this.map.doubleClickZoom.isEnabled();
    this.map.doubleClickZoom.disable();
    this.map.getCanvas().style.cursor = "crosshair";
    // Above the mission / fence lines added after this tool.
    const under = this.opts.under && this.map.getLayer(this.opts.under) ? this.opts.under : undefined;
    for (const l of [`${this.id}-casing`, `${this.id}-line`, `${this.id}-points`]) if (this.map.getLayer(l)) this.map.moveLayer(l, under);
    this.win().addEventListener("keydown", this.onKey);
    this.draw();
  }

  /** Stop drawing; the measurement stays on the map. */
  finish() {
    if (!this.state.get().measuring) return;
    this.cursor = null;
    this.stopInput();
    if (this.points.length < 2) return this.clear();
    this.state.set({ measuring: false, shown: true });
    this.draw();
  }

  clear() {
    this.stopInput();
    this.clearDrawing();
    this.points = [];
    this.cursor = null;
    this.state.set({ measuring: false, shown: false });
  }

  remove() {
    this.cancelReady();
    this.clear();
    this.map.off("mousemove", this.onMove);
    this.map.off("click", this.onClick);
    this.map.off("dblclick", this.onDblClick);
    for (const l of [`${this.id}-casing`, `${this.id}-line`, `${this.id}-points`]) if (this.map.getLayer(l)) this.map.removeLayer(l);
    if (this.map.getSource(this.id)) this.map.removeSource(this.id);
  }

  private win() {
    return this.map.getContainer().ownerDocument.defaultView ?? window;
  }

  private stopInput() {
    this.win().removeEventListener("keydown", this.onKey);
    // Re-enabled after the double-click that may have ended the measurement has been handled.
    if (this.zoomOff) setTimeout(() => this.map.doubleClickZoom.enable(), 0);
    this.zoomOff = false;
    this.map.getCanvas().style.cursor = "";
  }

  private clearDrawing() {
    this.labels.forEach((m) => m.remove());
    this.labels = [];
    (this.map.getSource(this.id) as GeoJSONSource | undefined)?.setData({ type: "FeatureCollection", features: [] });
  }

  private label(at: LonLat, text: string, cls = "") {
    const el = document.createElement("div");
    el.className = `measure-label ${cls}`;
    el.textContent = text;
    this.labels.push(new Marker({ element: el, anchor: "bottom", offset: [0, -6] }).setLngLat(at).addTo(this.map));
  }

  private draw() {
    const pts = this.cursor ? [...this.points, this.cursor] : this.points;
    const features: Feature[] = pts.map((p) => ({ type: "Feature", properties: {}, geometry: { type: "Point", coordinates: p } }));
    // Great circle, cut at the antimeridian into separate lines.
    if (pts.length >= 2)
      for (const coordinates of splitAntimeridian(greatCirclePath(pts)))
        features.push({ type: "Feature", properties: {}, geometry: { type: "LineString", coordinates } });
    (this.map.getSource(this.id) as GeoJSONSource | undefined)?.setData({ type: "FeatureCollection", features });

    // Labels: each leg at its middle (distance · bearing), the total at the end.
    this.labels.forEach((m) => m.remove());
    this.labels = [];
    let total = 0;
    for (let i = 1; i < pts.length; i++) {
      const a = pts[i - 1];
      const b = pts[i];
      const d = legLength(a, b);
      total += d;
      if (pts.length > 2) this.label(greatCircleMidpoint(a, b), `${formatDistance(d)} · ${legBearing(a, b)}°`, "leg");
    }
    if (pts.length >= 2) {
      const last = pts[pts.length - 1];
      const prev = pts[pts.length - 2];
      const distance = formatDistance(total);
      const text =
        pts.length > 2 ? t({ message: `Total ${distance}`, context: "measured distance: the whole line" }) : `${distance} · ${legBearing(prev, last)}°`;
      this.label(last, text, "total");
    }
  }
}
