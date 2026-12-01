// Draws a mission on a MapLibre map: numbered markers + path line. Used read-only on the DATA
// map and editable (draggable markers) on the PLAN map. Markers are reused between updates so
// dragging and redrawing stay smooth with hundreds of waypoints.
import { type GeoJSONSource, type Map as MlMap, Marker, MercatorCoordinate } from "maplibre-gl";
import type { MissionItem } from "../../core/types";
import { isPositional } from "../../mission/catalogue";
import { missionPath } from "../../mission/geo";
import { type LonLat, greatCirclePath, splitAntimeridian } from "../../mission/greatCircle";

export interface MissionOverlayOptions {
  /** Unique prefix for this overlay's map sources/layers. */
  id: string;
  editable: boolean;
  showHome: boolean;
  lineColor?: string;
  onSelect?: (index: number) => void;
  /** Drag of item `index` (-1 = home). */
  onDrag?: (index: number, lat: number, lon: number, phase: "start" | "move" | "end") => void;
  onContextMenu?: (index: number, x: number, y: number) => void;
  /** Editable maps: a ⊕ at the middle of each leg inserts a waypoint into it. `index` is the
   *  list position to insert at (the leg's end item); click inserts at the midpoint, drag
   *  inserts where the ⊕ is dropped. */
  onInsert?: (index: number, lat: number, lon: number) => void;
}

interface Slot {
  marker: Marker;
  el: HTMLDivElement;
}

/** ⊕ markers are hidden on legs shorter than this on screen (they'd sit on the waypoints). */
const MIN_LEG_PX = 48;

export class MissionOverlay {
  private slots: Slot[] = [];
  private home: Slot | null = null;
  private inserts: (Slot & { a: [number, number]; b: [number, number] })[] = [];
  private ready = false;
  private pathKey = "";
  private pending: (() => void) | null = null;
  private onZoom = () => this.updateInsertVisibility();

  constructor(private map: MlMap, private opts: MissionOverlayOptions) {
    if (opts.editable && opts.onInsert) map.on("zoom", this.onZoom);
    const init = () => {
      const src = `${opts.id}-path`;
      if (!map.getSource(src)) {
        map.addSource(src, { type: "geojson", data: { type: "FeatureCollection", features: [] } });
        map.addLayer({
          id: src,
          type: "line",
          source: src,
          paint: { "line-color": opts.lineColor ?? "#ffe14d", "line-width": 2.5, "line-opacity": 0.9 },
          layout: { "line-join": "round", "line-cap": "round" },
        });
      }
      this.ready = true;
      this.pending?.();
      this.pending = null;
    };
    if (map.isStyleLoaded()) init();
    else map.once("load", init);
  }

  update(home: MissionItem | null, items: MissionItem[], selected: number | null, current: number | null = null) {
    if (!this.ready) {
      this.pending = () => this.update(home, items, selected, current);
      return;
    }
    // Path line: great circles, as a straight Mercator line is not the shortest way on long legs.
    // Only rebuilt when the path changes (the DATA map calls this on every telemetry snapshot).
    const path = missionPath(home, items);
    const points = path.map((p): LonLat => [p.lon, p.lat]);
    const pathKey = points.join(";");
    if (pathKey !== this.pathKey) {
      this.pathKey = pathKey;
      const coordinates = splitAntimeridian(greatCirclePath(points));
      (this.map.getSource(`${this.opts.id}-path`) as GeoJSONSource | undefined)?.setData({
        type: "FeatureCollection",
        features: coordinates.length
          ? [{ type: "Feature", properties: {}, geometry: { type: "MultiLineString", coordinates } }]
          : [],
      });
    }

    // Item markers (positional items only), reusing marker objects by position in the list.
    const shown = items.map((it, index) => ({ it, index })).filter(({ it }) => isPositional(it));
    while (this.slots.length > shown.length) this.slots.pop()!.marker.remove();
    shown.forEach(({ it, index }, k) => {
      let slot = this.slots[k];
      if (!slot) {
        slot = this.makeMarker("wp-marker");
        this.slots.push(slot);
      }
      slot.el.dataset.index = String(index);
      slot.el.textContent = String(index + 1); // item number as in the table (home = H)
      slot.el.classList.toggle("selected", index === selected);
      // `current` is an item index (callers convert MISSION_CURRENT's seq per autopilot).
      slot.el.classList.toggle("current", current === index);
      slot.marker.setLngLat([it.y, it.x]);
    });

    // Home.
    if (this.opts.showHome && home && (home.x !== 0 || home.y !== 0)) {
      if (!this.home) {
        this.home = this.makeMarker("wp-marker home");
        this.home.el.textContent = "H";
        this.home.el.dataset.index = "-1";
      }
      this.home.marker.setLngLat([home.y, home.x]);
    } else if (this.home) {
      this.home.marker.remove();
      this.home = null;
    }

    if (this.opts.editable && this.opts.onInsert) this.updateInserts(path);
  }

  /** One ⊕ per leg of the path, at the leg's midpoint (on the drawn great circle). */
  private updateInserts(path: { index: number; lat: number; lon: number }[]) {
    const legs = path.slice(1).map((q, k) => ({ p: path[k], q }));
    while (this.inserts.length > legs.length) this.inserts.pop()!.marker.remove();
    legs.forEach(({ p, q }, k) => {
      let slot = this.inserts[k];
      if (!slot) {
        slot = { ...this.makeInsertMarker(), a: [0, 0], b: [0, 0] };
        this.inserts.push(slot);
      }
      slot.el.dataset.index = String(q.index);
      slot.el.title = `Insert a waypoint before ${q.index + 1} (click, or drag to place)`;
      const leg = greatCirclePath([[p.lon, p.lat], [q.lon, q.lat]]);
      slot.a = leg[0];
      slot.b = leg[leg.length - 1]; // longitude continuous with a, also across the antimeridian
      // Middle of the drawn line; between two points, halfway in Web Mercator.
      const ma = MercatorCoordinate.fromLngLat(leg[Math.floor((leg.length - 1) / 2)]);
      const mb = MercatorCoordinate.fromLngLat(leg[Math.ceil((leg.length - 1) / 2)]);
      const mid = new MercatorCoordinate((ma.x + mb.x) / 2, (ma.y + mb.y) / 2).toLngLat();
      slot.marker.setLngLat(mid);
    });
    this.updateInsertVisibility();
  }

  private updateInsertVisibility() {
    for (const s of this.inserts) {
      const pa = this.map.project(s.a);
      const pb = this.map.project(s.b);
      s.el.style.display = Math.hypot(pa.x - pb.x, pa.y - pb.y) < MIN_LEG_PX ? "none" : "";
    }
  }

  private makeInsertMarker(): Slot {
    const el = document.createElement("div");
    el.className = "wp-insert";
    el.textContent = "+";
    const marker = new Marker({ element: el, draggable: true }).setLngLat([0, 0]).addTo(this.map);
    const idx = () => Number(el.dataset.index);
    let dragged = false;
    el.addEventListener("click", (e) => {
      e.stopPropagation();
      if (dragged) {
        dragged = false;
        return;
      }
      const p = marker.getLngLat();
      this.opts.onInsert?.(idx(), p.lat, p.lng);
    });
    el.addEventListener("contextmenu", (e) => {
      e.preventDefault();
      e.stopPropagation();
    });
    marker.on("drag", () => {
      dragged = true;
    });
    marker.on("dragend", () => {
      const p = marker.getLngLat();
      this.opts.onInsert?.(idx(), p.lat, p.lng);
      // A click may or may not follow a drag; don't let a stale flag eat the next real click.
      setTimeout(() => {
        dragged = false;
      }, 0);
    });
    return { marker, el };
  }

  private makeMarker(className: string): Slot {
    const el = document.createElement("div");
    el.className = className;
    const marker = new Marker({ element: el, draggable: this.opts.editable }).setLngLat([0, 0]).addTo(this.map);
    const idx = () => Number(el.dataset.index);
    el.addEventListener("click", (e) => {
      e.stopPropagation();
      this.opts.onSelect?.(idx());
    });
    el.addEventListener("contextmenu", (e) => {
      e.preventDefault();
      e.stopPropagation();
      this.opts.onContextMenu?.(idx(), e.clientX, e.clientY);
    });
    if (this.opts.editable) {
      const report = (phase: "start" | "move" | "end") => {
        const p = marker.getLngLat();
        this.opts.onDrag?.(idx(), p.lat, p.lng, phase);
      };
      marker.on("dragstart", () => report("start"));
      marker.on("drag", () => report("move"));
      marker.on("dragend", () => report("end"));
    }
    return { marker, el };
  }

  remove() {
    this.slots.forEach((s) => s.marker.remove());
    this.slots = [];
    this.home?.marker.remove();
    this.home = null;
    this.inserts.forEach((s) => s.marker.remove());
    this.inserts = [];
    this.map.off("zoom", this.onZoom);
    const id = `${this.opts.id}-path`;
    if (this.map.getLayer(id)) this.map.removeLayer(id);
    if (this.map.getSource(id)) this.map.removeSource(id);
  }
}
