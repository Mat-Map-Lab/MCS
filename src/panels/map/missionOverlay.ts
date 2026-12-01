// Draws a mission on a MapLibre map: numbered markers + path line. Used read-only on the DATA
// map and editable (draggable markers) on the PLAN map. Markers are reused between updates so
// dragging and redrawing stay smooth with hundreds of waypoints.
import { type GeoJSONSource, type Map as MlMap, Marker } from "maplibre-gl";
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
}

interface Slot {
  marker: Marker;
  el: HTMLDivElement;
}

export class MissionOverlay {
  private slots: Slot[] = [];
  private home: Slot | null = null;
  private ready = false;
  private pathKey = "";
  private pending: (() => void) | null = null;

  constructor(private map: MlMap, private opts: MissionOverlayOptions) {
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
    const path = missionPath(home, items).map((p): LonLat => [p.lon, p.lat]);
    const pathKey = path.join(";");
    if (pathKey !== this.pathKey) {
      this.pathKey = pathKey;
      const coordinates = splitAntimeridian(greatCirclePath(path));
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
    const id = `${this.opts.id}-path`;
    if (this.map.getLayer(id)) this.map.removeLayer(id);
    if (this.map.getSource(id)) this.map.removeSource(id);
  }
}
