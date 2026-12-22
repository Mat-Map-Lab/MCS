// Draws a geofence (inclusion/exclusion polygons and circles, return point) and rally points on
// a MapLibre map. Editable on the PLAN map in Fence / Rally mode (drag corners, centers, the
// circle radius handle; ⊕ on each polygon edge inserts a corner); read-only elsewhere (DATA map,
// and PLAN in other modes, where clicks pass through to the map).
import { t } from "@lingui/core/macro";
import { type GeoJSONSource, type Map as MlMap, Marker, MercatorCoordinate } from "maplibre-gl";
import { onStyleReady } from "./styleReady";
import { type Reveal, revealNearMouse } from "./insertReveal";
import { type Emphasis, type LayerGroup, groupClass } from "./layerGroups";
import type { MissionItem } from "../../core/types";
import { distanceM } from "../../core/fields";
import { type FenceShapes, fenceShapes } from "../../mission/fence";
import { circleRing } from "../../mission/radii";
import type { FeatureCollection, LineString, Polygon } from "geojson";

const INCLUSION = "#3ddc84";
const EXCLUSION = "#ff453a";
/** Fence areas: inclusion faint green, exclusion red (map data colors). Shared with the 3D map. */
export const FENCE_FILL_PAINT = {
  "fill-color": ["case", ["get", "inclusion"], INCLUSION, EXCLUSION],
  "fill-opacity": ["case", ["get", "inclusion"], 0.07, 0.22],
} as const;
export const FENCE_LINE_PAINT = { "line-color": ["case", ["get", "inclusion"], INCLUSION, EXCLUSION], "line-width": 2.2, "line-opacity": 0.95 } as const;

/** A fence's polygons and circles as GeoJSON (`inclusion` on each); a polygon of 2 corners is a
 *  line (the vehicle rejects it, but it is shown). */
export function fenceFeatures(shapes: FenceShapes): FeatureCollection<Polygon | LineString, { inclusion: boolean }> {
  return {
    type: "FeatureCollection",
    features: [
      ...shapes.polygons
        .filter((p) => p.vertices.length >= 2)
        .map((p) => {
          const ring = p.vertices.map((v): [number, number] => [v.lon, v.lat]);
          ring.push(ring[0]);
          return {
            type: "Feature" as const,
            properties: { inclusion: p.inclusion },
            geometry: p.vertices.length >= 3 ? { type: "Polygon" as const, coordinates: [ring] } : { type: "LineString" as const, coordinates: ring },
          };
        }),
      ...shapes.circles
        .filter((c) => c.radius > 0)
        .map((c) => ({
          type: "Feature" as const,
          properties: { inclusion: c.inclusion },
          geometry: { type: "Polygon" as const, coordinates: [circleRing(c.lat, c.lon, c.radius)] },
        })),
    ],
  };
}
/** ⊕ markers are hidden on edges shorter than this on screen. */
const MIN_EDGE_PX = 40;

export interface FenceOverlayOptions {
  id: string;
  editable: boolean;
  /** The group its markers belong to (layerGroups.ts), for hiding them by group. */
  group?: LayerGroup;
  /** Click on a marker; `add`: Ctrl was held (add it to the selection, or take it out), `range`: Shift was held (select the run from the last clicked one). */
  onSelect?: (index: number, add: boolean, range: boolean) => void;
  /** Drag of a corner, a circle center or the return point. */
  onDrag?: (index: number, lat: number, lon: number, phase: "start" | "move" | "end") => void;
  /** Drag of a circle's radius handle (meters). */
  onRadius?: (index: number, radius: number, phase: "start" | "move" | "end") => void;
  /** Insert a corner after corner `afterIndex` (an edge's ⊕ clicked or dragged). */
  onInsert?: (afterIndex: number, lat: number, lon: number) => void;
  onContextMenu?: (index: number, x: number, y: number) => void;
}

type FenceItem = MissionItem & { uid?: number; poly?: number };

/** A point `m` meters east of (lat, lon). */
const east = (lat: number, lon: number, m: number): [number, number] => [lon + m / (111320 * Math.cos((lat * Math.PI) / 180)), lat];

export class FenceOverlay {
  /** Stops a pending first draw: an overlay removed before the style loaded must never draw
   *  afterwards (the map outlives its modes: MapView.tsx). */
  private cancelReady: () => void = () => {};
  private markers: Marker[] = [];
  /** Per marker: how to place it from the current shapes. */
  private placers: ((s: FenceShapes) => void)[] = [];
  private edges: { el: HTMLElement; marker: Marker; a: [number, number]; b: [number, number] }[] = [];
  private structure = "";
  private ready = false;
  private pending: (() => void) | null = null;
  private onZoom = () => this.updateEdgeVisibility();
  /** Puts the edge ⊕s near the mouse on the map. */
  private reveal: Reveal;

  constructor(
    private map: MlMap,
    private opts: FenceOverlayOptions,
  ) {
    map.on("zoom", this.onZoom);
    this.reveal = revealNearMouse(map, () => this.edges.map((e) => e.marker));
    const init = () => {
      const src = `${opts.id}-fence`;
      if (!map.getSource(src)) {
        map.addSource(src, { type: "geojson", data: { type: "FeatureCollection", features: [] } });
        map.addLayer({
          id: `${src}-fill`,
          type: "fill",
          source: src,
          paint: FENCE_FILL_PAINT as never,
        });
        map.addLayer({
          id: `${src}-line`,
          type: "line",
          source: src,
          paint: FENCE_LINE_PAINT as never,
        });
      }
      this.ready = true;
      this.pending?.();
      this.pending = null;
      this.applyEditable();
    };
    this.cancelReady = onStyleReady(map, init);
  }

  /** Editable on the PLAN map only in Fence mode; otherwise shown faded, clicks pass through. */
  setEditable(editable: boolean) {
    if (editable === this.opts.editable) return;
    this.opts.editable = editable;
    this.structure = ""; // rebuild markers (draggable or not, ⊕ shown or not)
    this.applyEditable();
  }

  private emphasis: Emphasis = "normal";
  /** How strongly the fence's lines are drawn (layerGroups.ts: the vehicle's and the plan's together). */
  setEmphasis(e: Emphasis) {
    this.emphasis = e;
    this.applyEditable();
  }

  private applyEditable() {
    if (!this.ready) return;
    const src = `${this.opts.id}-fence`;
    const e = this.emphasis;
    this.map.setPaintProperty(`${src}-line`, "line-opacity", this.opts.editable ? 0.95 : 0.6);
    this.map.setPaintProperty(`${src}-line`, "line-width", e === "loud" ? 3.2 : e === "quiet" ? 1.6 : 2.2);
    this.map.setPaintProperty(`${src}-line`, "line-dasharray", e === "quiet" ? [2, 1.5] : (null as never));
    // A quiet fence's areas barely tinted, so the vehicle's show through.
    this.map.setPaintProperty(
      `${src}-fill`,
      "fill-opacity",
      (e === "quiet" ? ["case", ["get", "inclusion"], 0.03, 0.08] : FENCE_FILL_PAINT["fill-opacity"]) as never,
    );
  }

  /** `selected`: indexes of the selected items. */
  update(items: FenceItem[], selected: ReadonlySet<number> | null) {
    if (!this.ready) {
      this.pending = () => this.update(items, selected);
      return;
    }
    const shapes = fenceShapes(items);

    (this.map.getSource(`${this.opts.id}-fence`) as GeoJSONSource | undefined)?.setData(fenceFeatures(shapes));

    // Markers: rebuilt when the shape structure changes, otherwise just moved (so a marker
    // being dragged is never replaced mid-drag).
    const structure = JSON.stringify([
      this.opts.editable,
      shapes.polygons.map((p) => [p.key, p.inclusion, p.vertices.map((v) => v.index)]),
      shapes.circles.map((c) => [c.index, c.inclusion]),
      shapes.returnPoint?.index ?? null,
    ]);
    if (structure !== this.structure) {
      this.structure = structure;
      this.build(shapes);
    }
    this.lastShapes = shapes;
    for (const place of this.placers) place(shapes);
    for (const m of this.markers) {
      const el = m.getElement();
      el.classList.toggle("selected", el.dataset.index !== undefined && (selected?.has(Number(el.dataset.index)) ?? false));
    }
    this.updateEdgeVisibility();
    this.reveal.refresh(); // new or moved ⊕s: on the map if near the mouse
  }

  private clear() {
    this.markers.forEach((m) => m.remove());
    this.markers = [];
    this.placers = [];
    this.edges = [];
  }

  private build(shapes: FenceShapes) {
    this.clear();
    const editable = this.opts.editable;

    shapes.polygons.forEach((poly, pi) => {
      poly.vertices.forEach((v, vi) => {
        const el = this.el(`fence-vertex ${poly.inclusion ? "incl" : "excl"}`, "", v.index);
        const polygon = pi + 1;
        const corner = vi + 1;
        el.title = poly.inclusion ? t`Inclusion polygon ${polygon}, corner ${corner}` : t`Exclusion polygon ${polygon}, corner ${corner}`;
        this.point(el, (s) => s.polygons[pi]?.vertices[vi], editable);
      });
      if (!editable || !this.opts.onInsert) return;
      // ⊕ on every edge, including the closing one.
      poly.vertices.forEach((_, vi) => {
        const el = this.el(`wp-insert fence-insert ${poly.inclusion ? "incl" : "excl"}`, "+");
        el.title = t`Insert a corner here (click, or drag to place)`;
        const at = (s: FenceShapes) => {
          const vs = s.polygons[pi]?.vertices;
          if (!vs || vs.length < 2) return null;
          const a = vs[vi];
          const b = vs[(vi + 1) % vs.length];
          return { a, b };
        };
        // Off the map until the mouse comes near (revealNearMouse puts it on).
        const marker = new Marker({ element: el, draggable: true }).setLngLat([0, 0]);
        const edge = { el, marker, a: [0, 0] as [number, number], b: [0, 0] as [number, number] };
        this.edges.push(edge);
        this.markers.push(marker);
        let dragged = false;
        this.placers.push((s) => {
          const e = at(s);
          if (!e) return;
          edge.a = [e.a.lon, e.a.lat];
          edge.b = [e.b.lon, e.b.lat];
          if (dragged) return;
          const ma = MercatorCoordinate.fromLngLat(edge.a);
          const mb = MercatorCoordinate.fromLngLat(edge.b);
          marker.setLngLat(new MercatorCoordinate((ma.x + mb.x) / 2, (ma.y + mb.y) / 2).toLngLat());
        });
        el.addEventListener("click", (ev) => {
          ev.stopPropagation();
          if (dragged) return;
          const e = at(this.lastShapes!);
          const p = marker.getLngLat();
          if (e) this.opts.onInsert?.(e.a.index, p.lat, p.lng);
        });
        marker.on("dragstart", () => (dragged = true));
        marker.on("dragend", () => {
          const e = at(this.lastShapes!);
          const p = marker.getLngLat();
          if (e) this.opts.onInsert?.(e.a.index, p.lat, p.lng);
          setTimeout(() => (dragged = false), 0);
        });
        el.addEventListener("contextmenu", (ev) => {
          ev.preventDefault();
          ev.stopPropagation();
        });
      });
    });

    shapes.circles.forEach((c, ci) => {
      const el = this.el(`fence-center ${c.inclusion ? "incl" : "excl"}`, "", c.index);
      el.title = c.inclusion ? t`Inclusion circle (drag to move)` : t`Exclusion circle (drag to move)`;
      this.point(el, (s) => s.circles[ci], editable);
      if (!editable || !this.opts.onRadius) return;
      // Radius handle on the circle's east edge.
      const h = this.el(`fence-radius ${c.inclusion ? "incl" : "excl"}`, "", c.index);
      h.title = t`Drag to change the radius`;
      const marker = new Marker({ element: h, draggable: true }).setLngLat([0, 0]).addTo(this.map);
      this.markers.push(marker);
      let dragging = false;
      this.placers.push((s) => {
        const cc = s.circles[ci];
        if (cc && !dragging) marker.setLngLat(east(cc.lat, cc.lon, cc.radius));
      });
      const report = (phase: "start" | "move" | "end") => {
        const cc = this.lastShapes?.circles[ci];
        if (!cc) return;
        const p = marker.getLngLat();
        this.opts.onRadius?.(cc.index, Math.max(1, Math.round(distanceM(cc.lat, cc.lon, p.lat, p.lng))), phase);
      };
      marker.on("dragstart", () => {
        dragging = true;
        report("start");
      });
      marker.on("drag", () => report("move"));
      marker.on("dragend", () => {
        report("end");
        dragging = false;
        this.placers.forEach((pl) => pl(this.lastShapes!));
      });
    });

    if (shapes.returnPoint) {
      const el = this.el("fence-return", "R", shapes.returnPoint.index);
      el.title = t`Fence return point`;
      this.point(el, (s) => s.returnPoint ?? undefined, editable);
    }
  }

  private lastShapes: FenceShapes | null = null;

  private el(className: string, text: string, index?: number): HTMLDivElement {
    const el = document.createElement("div");
    el.className = `${className} ${this.opts.editable ? "" : "inactive"}${groupClass(this.opts.group)}`;
    el.textContent = text;
    if (index !== undefined) el.dataset.index = String(index);
    return el;
  }

  /** A marker at a fence point: select on click, drag to move, right-click for the menu. */
  private point(el: HTMLDivElement, get: (s: FenceShapes) => { index: number; lat: number; lon: number } | undefined, draggable: boolean) {
    const marker = new Marker({ element: el, draggable }).setLngLat([0, 0]).addTo(this.map);
    this.markers.push(marker);
    this.placers.push((s) => {
      const p = get(s);
      if (p) {
        marker.setLngLat([p.lon, p.lat]);
        el.dataset.index = String(p.index);
      }
    });
    const idx = () => Number(el.dataset.index);
    el.addEventListener("click", (e) => {
      e.stopPropagation();
      this.opts.onSelect?.(idx(), e.ctrlKey || e.metaKey, e.shiftKey);
    });
    el.addEventListener("contextmenu", (e) => {
      e.preventDefault();
      e.stopPropagation();
      this.opts.onContextMenu?.(idx(), e.clientX, e.clientY);
    });
    if (draggable) {
      const report = (phase: "start" | "move" | "end") => {
        const p = marker.getLngLat();
        this.opts.onDrag?.(idx(), p.lat, p.lng, phase);
      };
      marker.on("dragstart", () => report("start"));
      marker.on("drag", () => report("move"));
      marker.on("dragend", () => report("end"));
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
    this.reveal.stop();
    const src = `${this.opts.id}-fence`;
    for (const id of [`${src}-fill`, `${src}-line`]) if (this.map.getLayer(id)) this.map.removeLayer(id);
    if (this.map.getSource(src)) this.map.removeSource(src);
  }
}

export interface RallyOverlayOptions {
  editable: boolean;
  /** The group its markers belong to (layerGroups.ts), for hiding them by group. */
  group?: LayerGroup;
  /** Click on a marker; `add`: Ctrl was held (add it to the selection, or take it out), `range`: Shift was held (select the run from the last clicked one). */
  onSelect?: (index: number, add: boolean, range: boolean) => void;
  onDrag?: (index: number, lat: number, lon: number, phase: "start" | "move" | "end") => void;
  onContextMenu?: (index: number, x: number, y: number) => void;
}

/** Rally points: numbered "R" markers (no lines between them). */
export class RallyOverlay {
  private markers: Marker[] = [];

  constructor(
    private map: MlMap,
    private opts: RallyOverlayOptions,
  ) {}

  setEditable(editable: boolean) {
    if (editable === this.opts.editable) return;
    this.opts.editable = editable;
    this.markers.forEach((m) => {
      m.setDraggable(editable);
      m.getElement().classList.toggle("inactive", !editable);
    });
  }

  update(items: MissionItem[], selected: ReadonlySet<number> | null) {
    const points = items.map((it, index) => ({ it, index })).filter(({ it }) => it.x !== 0 || it.y !== 0);
    while (this.markers.length > points.length) this.markers.pop()!.remove();
    points.forEach(({ it, index }, k) => {
      let m = this.markers[k];
      if (!m) m = this.markers[k] = this.make();
      const el = m.getElement();
      el.dataset.index = String(index);
      el.textContent = `R${index + 1}`;
      const n = index + 1;
      el.title = t`Rally point ${n}`;
      el.classList.toggle("selected", selected?.has(index) ?? false);
      m.setLngLat([it.y, it.x]);
    });
  }

  private make(): Marker {
    const el = document.createElement("div");
    el.className = `rally-marker ${this.opts.editable ? "" : "inactive"}${groupClass(this.opts.group)}`;
    const marker = new Marker({ element: el, draggable: this.opts.editable }).setLngLat([0, 0]).addTo(this.map);
    const idx = () => Number(el.dataset.index);
    el.addEventListener("click", (e) => {
      e.stopPropagation();
      this.opts.onSelect?.(idx(), e.ctrlKey || e.metaKey, e.shiftKey);
    });
    el.addEventListener("contextmenu", (e) => {
      e.preventDefault();
      e.stopPropagation();
      this.opts.onContextMenu?.(idx(), e.clientX, e.clientY);
    });
    const report = (phase: "start" | "move" | "end") => {
      const p = marker.getLngLat();
      this.opts.onDrag?.(idx(), p.lat, p.lng, phase);
    };
    marker.on("dragstart", () => report("start"));
    marker.on("drag", () => report("move"));
    marker.on("dragend", () => report("end"));
    return marker;
  }

  remove() {
    this.markers.forEach((m) => m.remove());
    this.markers = [];
  }
}
