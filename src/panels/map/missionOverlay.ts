// Draws a mission on a MapLibre map: numbered markers + path line. Used read-only on the DATA
// map and editable (draggable markers) on the PLAN map. Markers are reused between updates so
// dragging and redrawing stay smooth with hundreds of waypoints.
import { type GeoJSONSource, type Map as MlMap, Marker, MercatorCoordinate } from "maplibre-gl";
import { onStyleReady } from "./styleReady";
import type { MissionItem } from "../../core/types";
import { paramStore } from "../../config/paramStore";
import { subscribeSetting } from "../../core/settings";
import { isPositional } from "../../mission/catalogue";
import { bearingDeg, missionPath } from "../../mission/geo";
import { type LonLat, greatCirclePath, splitAntimeridian } from "../../mission/greatCircle";
import { missionJumps } from "../../mission/jumps";
import { currentFamily, firstSeq, isPinned, locksOf } from "../../mission/planStore";
import { circleRing, missionRadii } from "../../mission/radii";
import { missionTangents } from "../../mission/tangents";
import { addLoiterChevrons } from "./loiterChevrons";

/** Acceptance-radius circles; loiter circles use the path colour. */
const ACCEPT_COLOR = "#7fd0ff";
/** DO_JUMP lines and their labels. */
const JUMP_COLOR = "#ff9f43";
/** Names of the locks, for a marker's hover text. */
const LOCK_NAMES: Record<string, string> = { pos: "position", alt: "altitude", dist: "distance from previous", bearing: "bearing to next", aoc: "climb angle to next" };
/** Legs with a locked distance, bearing or climb angle (PLAN: mission/constraints.ts). */
const LOCK_COLOR = "#c084fc";

/** A loaded parameter's value (CONFIG), used where an item's radius is 0. */
const paramValue = (name: string) => paramStore.get().byName.get(name)?.value;

export interface MissionOverlayOptions {
  /** Unique prefix for this overlay's map sources/layers. */
  id: string;
  editable: boolean;
  showHome: boolean;
  lineColor?: string;
  /** Click on a marker; `add`: Ctrl was held (add it to the selection, or take it out). */
  onSelect?: (index: number, add: boolean) => void;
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
  private extrasKey = "";
  private lockedKey = "";
  private lastHome: MissionItem | null = null;
  private jumpMarkers: Marker[] = [];
  private lastItems: MissionItem[] = [];
  private onZoom = () => this.updateInsertVisibility();
  /** Redraw the radius circles when parameters (WP_RADIUS, WP_LOITER_RAD) arrive or change. */
  private unsubParams = paramStore.subscribe(() => this.updateExtras(this.lastHome, this.lastItems));
  /** ...and when the plan's vehicle type changes (which columns a command has depends on it). */
  private unsubFamily = subscribeSetting("plan.family", () => this.updateExtras(this.lastHome, this.lastItems));

  constructor(private map: MlMap, private opts: MissionOverlayOptions) {
    if (opts.onInsert) map.on("zoom", this.onZoom);
    const init = () => {
      // Radius circles (dashed), under the path line.
      const radii = `${opts.id}-radii`;
      if (!map.getSource(radii)) {
        map.addSource(radii, { type: "geojson", data: { type: "FeatureCollection", features: [] } });
        map.addLayer({
          id: radii,
          type: "line",
          source: radii,
          paint: {
            "line-color": ["match", ["get", "kind"], "accept", ACCEPT_COLOR, opts.lineColor ?? "#ffe14d"],
            "line-width": 1.6,
            "line-dasharray": [3, 2],
            // Fainter when the radius is the autopilot's parameter rather than set on the item.
            "line-opacity": ["case", ["get", "fromParam"], 0.5, 0.9],
          },
        });
      }
      // Chevrons on loiter circles: which way they are flown.
      addLoiterChevrons(map, {
        id: `${radii}-dir`,
        source: radii,
        color: opts.lineColor ?? "#ffe14d",
        filter: ["has", "direction"],
        opacity: ["case", ["get", "fromParam"], 0.55, 0.95],
      });
      // Legs lit from the waypoint table (PLAN): a wide band, in the accent colour for the
      // selection's legs and the muted text colour for those under the mouse.
      const lit = `${opts.id}-lit`;
      if (!map.getSource(lit)) {
        map.addSource(lit, { type: "geojson", data: { type: "FeatureCollection", features: [] } });
        const css = getComputedStyle(document.documentElement);
        const accent = css.getPropertyValue("--accent").trim() || "#8cc63f";
        const muted = css.getPropertyValue("--text-muted").trim() || "#9aa0a6";
        map.addLayer({
          id: lit,
          type: "line",
          source: lit,
          paint: { "line-color": ["case", ["get", "selected"], accent, muted], "line-width": 10, "line-opacity": 0.6 },
          layout: { "line-join": "round", "line-cap": "round" },
        });
      }
      // Locked legs: a wide band under the path line.
      const locked = `${opts.id}-locked`;
      if (!map.getSource(locked)) {
        map.addSource(locked, { type: "geojson", data: { type: "FeatureCollection", features: [] } });
        map.addLayer({
          id: locked,
          type: "line",
          source: locked,
          paint: { "line-color": LOCK_COLOR, "line-width": 8, "line-opacity": 0.55 },
          layout: { "line-join": "round", "line-cap": "round" },
        });
      }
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
      // DO_JUMP and loiter exit-tangent lines (dashed), above the path so they show where they run along it.
      const jumps = `${opts.id}-jumps`;
      if (!map.getSource(jumps)) {
        map.addSource(jumps, { type: "geojson", data: { type: "FeatureCollection", features: [] } });
        map.addLayer({
          id: jumps,
          type: "line",
          source: jumps,
          paint: { "line-color": JUMP_COLOR, "line-width": 2, "line-dasharray": [3, 2], "line-opacity": 0.95 },
        });
      }
      this.ready = true;
      this.pending?.();
      this.pending = null;
    };
    onStyleReady(map, init);
  }

  /** The PLAN map edits the mission only in Mission mode; in Fence / Rally mode it is shown
   *  faded and clicks on it pass through to the map. */
  setEditable(editable: boolean) {
    if (editable === this.opts.editable) return;
    this.opts.editable = editable;
    for (const s of [...this.slots, ...(this.home ? [this.home] : [])]) {
      s.marker.setDraggable(editable);
      s.el.classList.toggle("inactive", !editable);
    }
    for (const s of this.inserts) s.el.classList.toggle("inactive", !editable);
    if (this.ready) this.map.setPaintProperty(`${this.opts.id}-path`, "line-opacity", editable ? 0.9 : 0.45);
  }

  /** `selected`: indexes of the selected items. */
  update(home: MissionItem | null, items: MissionItem[], selected: ReadonlySet<number> | null, current: number | null = null) {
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
    this.updateExtras(home, items);
    this.updateLockedLegs(path, home, items);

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
      slot.el.classList.toggle("selected", selected?.has(index) ?? false);
      // `current` is an item index (callers convert MISSION_CURRENT's seq per autopilot).
      slot.el.classList.toggle("current", current === index);
      // Locks (PLAN): a badge; a locked position stays put when dragged (see makeMarker).
      const locks = locksOf(it as { locks?: [] });
      const pinned = isPinned(it as { locks?: [] });
      slot.el.classList.toggle("locked", locks.length > 0);
      slot.el.classList.toggle("pinned", pinned);
      slot.el.title = locks.length ? `Locked: ${locks.map((l) => LOCK_NAMES[l]).join(", ")}` : "";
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

    if (this.opts.onInsert) this.updateInserts(path);
  }

  /** Dashed extras: a circle for each item's loiter / acceptance radius, and a line from where
   *  each DO_JUMP runs to its target, labelled with the target and repeat count. Only rebuilt
   *  when they change (the DATA map calls update on every telemetry snapshot). */
  private updateExtras(home: MissionItem | null, items: MissionItem[]) {
    this.lastHome = home;
    this.lastItems = items;
    if (!this.ready) return;
    const family = currentFamily();
    const circles = missionRadii(items, family, paramValue);
    const seq0 = firstSeq();
    const jumps = missionJumps(home, items, family, seq0);
    const tangents = missionTangents(items, family, circles);
    const key = JSON.stringify([circles, jumps, tangents, seq0]);
    if (key === this.extrasKey) return;
    this.extrasKey = key;
    (this.map.getSource(`${this.opts.id}-radii`) as GeoJSONSource | undefined)?.setData({
      type: "FeatureCollection",
      features: circles.map((c) => ({
        type: "Feature",
        properties: { kind: c.kind, fromParam: c.fromParam, index: c.index, ...(c.direction ? { direction: c.direction } : {}) },
        geometry: { type: "LineString", coordinates: circleRing(c.lat, c.lon, c.radius, c.direction) },
      })),
    });

    // DO_JUMP lines and loiter exit-tangent lines share the dashed orange layer.
    const lines = [
      ...jumps.map((j) => ({ index: j.index, a: [j.from.lon, j.from.lat] as LonLat, b: [j.to.lon, j.to.lat] as LonLat })),
      ...tangents.map((t) => ({ index: t.index, a: t.from, b: t.to })),
    ];
    (this.map.getSource(`${this.opts.id}-jumps`) as GeoJSONSource | undefined)?.setData({
      type: "FeatureCollection",
      features: lines.map((l) => ({
        type: "Feature",
        properties: { index: l.index },
        geometry: { type: "MultiLineString", coordinates: splitAntimeridian(greatCirclePath([l.a, l.b])) },
      })),
    });

    // Label at the middle of each jump line, and an arrowhead near the target end.
    this.jumpMarkers.forEach((m) => m.remove());
    this.jumpMarkers = [];
    for (const j of jumps) {
      const at = (f: number): [number, number] => [j.from.lon + (j.to.lon - j.from.lon) * f, j.from.lat + (j.to.lat - j.from.lat) * f];
      const label = document.createElement("div");
      label.className = "jump-label";
      // Row numbers as on the markers and in the table (PX4's sequence numbers start at 0).
      const row = j.index + 1;
      const targetRow = j.target - seq0 + 1;
      const times = j.repeat < 0 ? "∞" : `×${j.repeat}`;
      label.textContent = `${row} ↪ ${targetRow} ${times}`;
      label.title = `DO_JUMP (item ${row}): back to item ${targetRow}, ${j.repeat < 0 ? "forever" : `${j.repeat} time${j.repeat === 1 ? "" : "s"}`}`;
      const same = j.from.lat === j.to.lat && j.from.lon === j.to.lon;
      this.jumpMarkers.push(new Marker({ element: label, offset: same ? [0, -22] : [0, 0] }).setLngLat(at(0.5)).addTo(this.map));
      if (same) continue; // jumps back to the waypoint it is at: no line to draw
      const arrow = document.createElement("div");
      arrow.className = "jump-arrow";
      arrow.textContent = "▲";
      this.jumpMarkers.push(
        new Marker({ element: arrow, rotation: bearingDeg(j.from.lat, j.from.lon, j.to.lat, j.to.lon), rotationAlignment: "map" })
          .setLngLat(at(0.8))
          .addTo(this.map),
      );
    }
  }

  /** Light the legs that go to these items (indices), from the previous point on the path: the
   *  selection's in the accent colour, those under the mouse muted. */
  lightLegs(selected: readonly number[], hovered: readonly number[] = []) {
    const items = this.lastItems;
    const home = this.lastHome;
    const path: { index: number; lat: number; lon: number }[] = [];
    if (home && (home.x !== 0 || home.y !== 0)) path.push({ index: -1, lat: home.x, lon: home.y });
    items.forEach((it, index) => isPositional(it) && path.push({ index, lat: it.x, lon: it.y }));
    const sel = new Set(selected);
    const hov = new Set(hovered);
    const legs: { leg: LonLat[]; selected: boolean }[] = [];
    for (let k = 0; k + 1 < path.length; k++) {
      const end = path[k + 1].index;
      if (sel.has(end) || hov.has(end)) legs.push({ leg: [[path[k].lon, path[k].lat], [path[k + 1].lon, path[k + 1].lat]], selected: sel.has(end) });
    }
    (this.map.getSource(`${this.opts.id}-lit`) as GeoJSONSource | undefined)?.setData({
      type: "FeatureCollection",
      features: legs.map(({ leg, selected: on }) => ({
        type: "Feature",
        properties: { selected: on },
        geometry: { type: "MultiLineString", coordinates: splitAntimeridian(greatCirclePath(leg)) },
      })),
    });
  }

  /** The legs a lock holds: a locked distance, bearing or climb angle on the leg's end (the
   *  table's column meanings). Only rebuilt when they change. */
  private updateLockedLegs(path: { index: number; lat: number; lon: number }[], home: MissionItem | null, items: MissionItem[]) {
    const locksAt = (index: number) => locksOf((index === -1 ? home : items[index]) as { locks?: [] } | null);
    const legs: LonLat[][] = [];
    for (let k = 0; k + 1 < path.length; k++) {
      const a = path[k];
      const b = path[k + 1];
      const lb = locksAt(b.index);
      if (lb.includes("dist") || lb.includes("bearing") || lb.includes("aoc")) legs.push([[a.lon, a.lat], [b.lon, b.lat]]);
    }
    const key = JSON.stringify(legs);
    if (key === this.lockedKey) return;
    this.lockedKey = key;
    (this.map.getSource(`${this.opts.id}-locked`) as GeoJSONSource | undefined)?.setData({
      type: "FeatureCollection",
      features: legs.map((leg) => ({
        type: "Feature",
        properties: {},
        geometry: { type: "MultiLineString", coordinates: splitAntimeridian(greatCirclePath(leg)) },
      })),
    });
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
    el.className = `wp-insert ${this.opts.editable ? "" : "inactive"}`;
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
    el.className = `${className} ${this.opts.editable ? "" : "inactive"}`;
    const marker = new Marker({ element: el, draggable: this.opts.editable }).setLngLat([0, 0]).addTo(this.map);
    const idx = () => Number(el.dataset.index);
    el.addEventListener("click", (e) => {
      e.stopPropagation();
      this.opts.onSelect?.(idx(), e.ctrlKey || e.metaKey);
    });
    el.addEventListener("contextmenu", (e) => {
      e.preventDefault();
      e.stopPropagation();
      this.opts.onContextMenu?.(idx(), e.clientX, e.clientY);
    });
    // Drag handlers are always attached; they only fire while the marker is draggable.
    {
      const report = (phase: "start" | "move" | "end") => {
        const p = marker.getLngLat();
        this.opts.onDrag?.(idx(), p.lat, p.lng, phase);
        // The marker shows where the point is, not the cursor: the PLAN map solves drags, so a
        // locked waypoint (or one its locks hold in place) stays put, and one that reached the
        // limit of its locks waits there. Every marker stays draggable, so pressing on a locked
        // one never pans the map. (The redraw above already ran: stores notify synchronously.)
        if (phase === "start") return;
        const i = idx();
        const it = i === -1 ? this.lastHome : this.lastItems[i];
        if (it) marker.setLngLat([it.y, it.x]);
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
    this.unsubParams();
    this.unsubFamily();
    this.jumpMarkers.forEach((m) => m.remove());
    this.jumpMarkers = [];
    if (this.map.getLayer(`${this.opts.id}-radii-dir`)) this.map.removeLayer(`${this.opts.id}-radii-dir`);
    for (const id of [`${this.opts.id}-path`, `${this.opts.id}-locked`, `${this.opts.id}-lit`, `${this.opts.id}-radii`, `${this.opts.id}-jumps`]) {
      if (this.map.getLayer(id)) this.map.removeLayer(id);
      if (this.map.getSource(id)) this.map.removeSource(id);
    }
  }
}
