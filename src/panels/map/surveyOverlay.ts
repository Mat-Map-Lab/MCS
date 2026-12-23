// Survey areas on the PLAN map (mission/surveyStore.ts): each area's outline, and the path of a
// survey not in the mission yet (dashed: a preview; once added, its waypoints are the mission's).
// In Survey mode the selected survey's corners are markers: drag to move, ⊕ on an edge inserts a
// corner, right-click for the menu; a circular one has its center and a radius handle on its
// east edge instead, one along a line the line's points. Other modes: drawn faded, clicks pass through.
import { t } from "@lingui/core/macro";
import { type GeoJSONSource, type Map as MlMap, type PointLike, Marker, MercatorCoordinate } from "maplibre-gl";
import { unwrapLon } from "../../mission/greatCircle";
import { type LatLonPair, type Survey, surveyHandles } from "../../mission/survey";
import { onStyleReady } from "./styleReady";

/** Map layers take a color, not a CSS variable: the theme's --survey, read when the layers are made. */
const surveyColor = () => getComputedStyle(document.documentElement).getPropertyValue("--survey").trim() || "#ff9f43";
/** ⊕ markers are hidden on edges shorter than this on screen. */
const MIN_EDGE_PX = 40;

export interface SurveyOverlayOptions {
  id: string;
  editable: boolean;
  /** A corner dragged (`i`: its place in the area; a circle: 0 its center, 1 its edge). */
  onDrag?: (survey: number, i: number, lat: number, lon: number, phase: "start" | "move" | "end") => void;
  /** Insert a corner after corner `after` (an edge's ⊕ clicked or dragged). */
  onInsert?: (survey: number, after: number, lat: number, lon: number) => void;
  onContextMenu?: (survey: number, i: number, x: number, y: number) => void;
}

export class SurveyOverlay {
  /** Stops a pending first draw: an overlay removed before the style loaded must never draw
   *  afterwards (the map outlives its modes: MapView.tsx). */
  private cancelReady: () => void = () => {};
  private markers: Marker[] = [];
  private edges: { el: HTMLElement; a: [number, number]; b: [number, number] }[] = [];
  private placers: ((area: LatLonPair[]) => void)[] = [];
  private structure = "";
  private ready = false;
  private pending: (() => void) | null = null;
  /** The selected survey's handles (surveyHandles). */
  private area: LatLonPair[] = [];
  private circle = false;
  /** The selected survey goes along a line: its handles are the line's points. */
  private along = false;
  private selected: number | null = null;
  private onZoom = () => this.updateEdgeVisibility();
  private src: string;

  constructor(
    private map: MlMap,
    private opts: SurveyOverlayOptions,
  ) {
    this.src = `${opts.id}-survey`;
    map.on("zoom", this.onZoom);
    this.cancelReady = onStyleReady(map, () => {
      if (!map.getSource(this.src)) {
        const COLOR = surveyColor();
        map.addSource(this.src, { type: "geojson", data: { type: "FeatureCollection", features: [] } });
        map.addLayer({
          id: `${this.src}-fill`,
          type: "fill",
          source: this.src,
          filter: ["all", ["==", ["get", "kind"], "area"], ["==", ["geometry-type"], "Polygon"]],
          paint: { "fill-color": COLOR, "fill-opacity": ["case", ["get", "selected"], 0.16, 0.07] },
        });
        map.addLayer({
          id: `${this.src}-outline`,
          type: "line",
          source: this.src,
          filter: ["==", ["get", "kind"], "area"],
          paint: { "line-color": COLOR, "line-width": ["case", ["get", "selected"], 2.4, 1.4], "line-opacity": 0.9 },
        });
        map.addLayer({
          id: `${this.src}-path`,
          type: "line",
          source: this.src,
          filter: ["==", ["get", "kind"], "path"],
          paint: { "line-color": COLOR, "line-width": 1.6, "line-dasharray": [2, 2], "line-opacity": 0.9 },
        });
      }
      this.ready = true;
      this.pending?.();
      this.pending = null;
      this.applyEditable();
    });
  }

  setEditable(editable: boolean) {
    if (editable === this.opts.editable) return;
    this.opts.editable = editable;
    this.structure = "";
    this.applyEditable();
  }

  private applyEditable() {
    if (!this.ready) return;
    this.map.setPaintProperty(`${this.src}-outline`, "line-opacity", this.opts.editable ? 0.9 : 0.5);
    this.map.setPaintProperty(`${this.src}-path`, "line-opacity", this.opts.editable ? 0.9 : 0.4);
  }

  /** `paths`: the preview path of each survey not in the mission, by id. */
  update(surveys: Survey[], selected: number | null, paths: Map<number, LatLonPair[]>) {
    if (!this.ready) {
      this.pending = () => this.update(surveys, selected, paths);
      return;
    }
    // Longitudes continuous with the first point's: an area across the antimeridian is drawn as
    // the small area it is (MapLibre takes longitudes past ±180).
    const line = (a: LatLonPair[]) => a.map(([lat, lon]) => [unwrapLon(a[0][1], lon), lat]);
    const ring = (a: LatLonPair[]) => line([...a, a[0]]);
    (this.map.getSource(this.src) as GeoJSONSource | undefined)?.setData({
      type: "FeatureCollection",
      features: [
        ...surveys
          .filter((v) => v.area.length >= 2)
          .map((v) => ({
            type: "Feature" as const,
            properties: { kind: "area", id: v.id, selected: v.id === selected },
            geometry:
              v.area.length >= 3 ? { type: "Polygon" as const, coordinates: [ring(v.area)] } : { type: "LineString" as const, coordinates: ring(v.area) },
          })),
        // The line a survey goes along, down the middle of its strip.
        ...surveys
          .filter((v) => v.line && v.line.points.length >= 2)
          .map((v) => ({
            type: "Feature" as const,
            properties: { kind: "area", id: v.id, selected: v.id === selected },
            geometry: { type: "LineString" as const, coordinates: line(v.line!.points) },
          })),
        ...[...paths]
          .filter(([, p]) => p.length >= 2)
          .map(([id, p]) => ({
            type: "Feature" as const,
            properties: { kind: "path", id },
            geometry: { type: "LineString" as const, coordinates: line(p) },
          })),
      ],
    });
    // Markers for the selected survey's corners, rebuilt when it or its corner count changes
    // (otherwise moved, so a marker being dragged is never replaced mid-drag).
    const sel = this.opts.editable ? surveys.find((v) => v.id === selected) : undefined;
    this.selected = sel?.id ?? null;
    this.area = sel ? surveyHandles(sel) : [];
    this.circle = !!sel?.circle;
    this.along = !!sel?.line;
    const structure = JSON.stringify([this.opts.editable, this.selected, this.area.length, this.circle, this.along]);
    if (structure !== this.structure) {
      this.structure = structure;
      this.build();
    }
    for (const place of this.placers) place(this.area);
    this.updateEdgeVisibility();
  }

  /** The survey whose area is under a map point (the selected one first), or null. */
  surveyAt(point: PointLike): number | null {
    if (!this.ready || !this.map.getLayer(`${this.src}-fill`)) return null;
    const ids = this.map.queryRenderedFeatures(point, { layers: [`${this.src}-fill`] }).map((f) => Number(f.properties?.id));
    if (!ids.length) return null;
    return ids.includes(this.selected ?? -1) ? this.selected : ids[0];
  }

  private clear() {
    this.markers.forEach((m) => m.remove());
    this.markers = [];
    this.placers = [];
    this.edges = [];
  }

  private build() {
    this.clear();
    const id = this.selected;
    if (id === null) return;
    const n = this.area.length;
    for (let i = 0; i < n; i++) {
      const el = document.createElement("div");
      const { circle } = this;
      el.className = !circle ? "survey-corner" : i === 0 ? "survey-corner survey-center" : "survey-corner survey-radius";
      const corner = i + 1;
      el.title = !circle
        ? this.along
          ? t`Survey line point ${corner}: drag to move, right-click for the menu`
          : t`Survey corner ${corner}: drag to move, right-click for the menu`
        : i === 0
          ? t`Survey center: drag to move`
          : t`Drag to change the radius`;
      const marker = new Marker({ element: el, draggable: true }).setLngLat([0, 0]).addTo(this.map);
      this.markers.push(marker);
      // The radius handle follows the cursor while dragged, and goes back east when let go.
      let dragging = false;
      const place = (a: LatLonPair[]) => a[i] && !(circle && dragging) && marker.setLngLat([a[i][1], a[i][0]]);
      this.placers.push(place);
      el.addEventListener("click", (e) => e.stopPropagation());
      el.addEventListener("contextmenu", (e) => {
        e.preventDefault();
        e.stopPropagation();
        if (!circle) this.opts.onContextMenu?.(id, i, e.clientX, e.clientY);
      });
      const report = (phase: "start" | "move" | "end") => {
        const p = marker.getLngLat();
        this.opts.onDrag?.(id, i, p.lat, p.lng, phase);
      };
      marker.on("dragstart", () => {
        dragging = true;
        report("start");
      });
      marker.on("drag", () => report("move"));
      marker.on("dragend", () => {
        report("end");
        dragging = false;
        place(this.area);
      });
    }
    if (n < 2 || this.circle || !this.opts.onInsert) return;
    // ⊕ on every edge, the closing one too once it is an area.
    for (let i = 0; i < (n >= 3 && !this.along ? n : n - 1); i++) {
      const el = document.createElement("div");
      el.className = "wp-insert survey-insert";
      el.textContent = "+";
      el.title = this.along ? t`Insert a point here (click, or drag to place)` : t`Insert a corner here (click, or drag to place)`;
      const marker = new Marker({ element: el, draggable: true }).setLngLat([0, 0]).addTo(this.map);
      this.markers.push(marker);
      const edge = { el, a: [0, 0] as [number, number], b: [0, 0] as [number, number] };
      this.edges.push(edge);
      let dragged = false;
      this.placers.push((a) => {
        const p = a[i];
        const q = a[(i + 1) % a.length];
        if (!p || !q) return;
        // b on a's side of the antimeridian: the midpoint is on the edge, not half a world away.
        edge.a = [p[1], p[0]];
        edge.b = [unwrapLon(p[1], q[1]), q[0]];
        if (dragged) return;
        const ma = MercatorCoordinate.fromLngLat(edge.a);
        const mb = MercatorCoordinate.fromLngLat(edge.b);
        marker.setLngLat(new MercatorCoordinate((ma.x + mb.x) / 2, (ma.y + mb.y) / 2).toLngLat());
      });
      const insert = () => {
        const p = marker.getLngLat();
        this.opts.onInsert?.(id, i, p.lat, p.lng);
      };
      el.addEventListener("click", (e) => {
        e.stopPropagation();
        if (!dragged) insert();
      });
      marker.on("dragstart", () => (dragged = true));
      marker.on("dragend", () => {
        insert();
        setTimeout(() => (dragged = false), 0);
      });
      el.addEventListener("contextmenu", (e) => {
        e.preventDefault();
        e.stopPropagation();
      });
    }
  }

  private updateEdgeVisibility() {
    for (const e of this.edges) {
      const pa = this.map.project(e.a);
      const pb = this.map.project(e.b);
      e.el.style.display = Math.hypot(pa.x - pb.x, pa.y - pb.y) < MIN_EDGE_PX ? "none" : "";
    }
  }

  remove() {
    this.cancelReady();
    this.ready = false; // a late update() only queues, never draws
    this.pending = null;
    this.clear();
    this.map.off("zoom", this.onZoom);
    for (const l of [`${this.src}-fill`, `${this.src}-outline`, `${this.src}-path`]) if (this.map.getLayer(l)) this.map.removeLayer(l);
    if (this.map.getSource(this.src)) this.map.removeSource(this.src);
  }
}
