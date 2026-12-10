// Draws a mission on a MapLibre map: numbered markers + path line. Used read-only on the DATA
// map and editable (draggable markers) on the PLAN map. Markers are reused between updates so
// dragging and redrawing stay smooth with hundreds of waypoints.
import { type GeoJSONSource, type LngLat, type Map as MlMap, Marker, MercatorCoordinate } from "maplibre-gl";
import { onStyleReady } from "./styleReady";
import type { MissionItem } from "../../core/types";
import { autopilotParamValue, paramStore, singleParamStore } from "../../vehicle/paramStore";
import { subscribeSetting } from "../../core/settings";
import { COPTER, isPositional } from "../../mission/catalog";
import { bearingDeg, missionPath } from "../../mission/geo";
import { type LonLat, greatCirclePath, splitAntimeridian } from "../../mission/greatCircle";
import { missionJumps } from "../../mission/jumps";
import { type LockAttr, currentFamily, firstSeq, isPinned, locksOf } from "../../mission/planStore";
import { circleRing, missionRadii } from "../../mission/radii";
import { SPLINE_STOP_NOTE, type Pt, curveLonLat, jumpCurve, pathCurves, splineStops } from "../../mission/spline";
import { missionTangents } from "../../mission/tangents";
import { flownVisits, loiterPaths } from "../../mission/terrainLegs";
import { addLoiterChevrons } from "./loiterChevrons";

/** Acceptance-radius circles; loiter circles use the path color. */
const ACCEPT_COLOR = "#7fd0ff";
/** DO_JUMP lines and their labels. */
const JUMP_COLOR = "#ff9f43";
/** A waypoint's own locks, for its marker's badge and hover text. A leg's locks (distance,
 *  bearing, climb angle) are shown on the leg: the locked-leg band, and its right-click menu. */
const POINT_LOCKS: Partial<Record<LockAttr, string>> = { pos: "position", alt: "altitude" };
/** Legs with a locked distance, bearing or climb angle (PLAN: mission/constraints.ts). */
const LOCK_COLOR = "#c084fc";

/** The vehicle's parameter value, used where an item's radius is 0 (mission/fallbacks.ts). */
const paramValue = autopilotParamValue;

export interface MissionOverlayOptions {
  /** Unique prefix for this overlay's map sources/layers. */
  id: string;
  editable: boolean;
  showHome: boolean;
  lineColor?: string;
  /** Click on a marker; `add`: Ctrl was held (add it to the selection, or take it out), `range`: Shift was held (select the run from the last clicked one). */
  onSelect?: (index: number, add: boolean, range: boolean) => void;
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
/** MAV_CMD_NAV_RETURN_TO_LAUNCH. */
const RTL = 20;
const MIN_LEG_PX = 48;
/** How near (px) to a leg's line a right-click counts as on the leg. */
const LEG_HIT_PX = 6;

/** A leg's points: along its spline curve, if it has one, else a great circle; longitudes
 *  continuous across the antimeridian. */
function legPoints(a: Pt, b: Pt, curve?: readonly Pt[] | null): LonLat[] {
  return curve ? curveLonLat(curve) : greatCirclePath([[a.lon, a.lat], [b.lon, b.lat]]);
}
/** A leg's line on the map (legPoints, split at the antimeridian). */
function legLine(a: Pt, b: Pt, curve?: readonly Pt[] | null): LonLat[][] {
  return splitAntimeridian(legPoints(a, b, curve));
}

export class MissionOverlay {
  private slots: Slot[] = [];
  private home: Slot | null = null;
  private inserts: (Slot & { a: [number, number]; b: [number, number] })[] = [];
  private ready = false;
  private pathKey = "";
  /** The path's spline curves (spline.ts), worked out when the path changes. */
  private curves: ReadonlyMap<number, Pt[]> = new Map();
  /** Where a copter's spline path stops for a frame change (splineStops): a hover note. */
  private stops: ReadonlySet<number> = new Set();
  private pending: (() => void) | null = null;
  private extrasKey = "";
  private lockedKey = "";
  private lastHome: MissionItem | null = null;
  private jumpMarkers: Marker[] = [];
  private lastItems: MissionItem[] = [];
  /** The rally points a RETURN_TO_LAUNCH may go to (setRally). */
  private rally: readonly MissionItem[] = [];
  /** The leg back after a RETURN_TO_LAUNCH, as the ground check flies it (its item's index). */
  private rtl: { index: number; line: LonLat[][] } | null = null;
  private onZoom = () => this.updateInsertVisibility();
  /** Redraw the radius circles when parameters (WP_RADIUS, WP_LOITER_RAD) arrive or change. */
  private unsubParams = paramStore.subscribe(() => this.updateExtras(this.lastHome, this.lastItems));
  /** ...also when read one by one (a vehicle whose full list wasn't read). */
  private unsubSingles = singleParamStore.subscribe(() => this.updateExtras(this.lastHome, this.lastItems));
  /** ...and when the plan's vehicle type changes (which columns a command has depends on it, and
   *  whether its spline waypoints are curves): the path and its highlights too. */
  private unsubFamily = subscribeSetting("plan.family", () => {
    if (!this.lastUpdate) return this.updateExtras(this.lastHome, this.lastItems);
    this.update(...this.lastUpdate);
    this.lightLegs(...this.lastLit);
  });
  /** The last update's and lightLegs' arguments (to redraw on a family change). */
  private lastUpdate: Parameters<MissionOverlay["update"]> | null = null;
  private lastLit: Parameters<MissionOverlay["lightLegs"]> = [[], []];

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
            // Fainter when the radius is the autopilot's parameter rather than set on the item, and
            // fainter still when that parameter isn't read yet (its default, assumed).
            "line-opacity": ["case", ["get", "assumed"], 0.3, ["get", "fromParam"], 0.5, 0.9],
          },
        });
      }
      // Chevrons on loiter circles: which way they are flown.
      addLoiterChevrons(map, {
        id: `${radii}-dir`,
        source: radii,
        color: opts.lineColor ?? "#ffe14d",
        filter: ["has", "direction"],
        opacity: ["case", ["get", "assumed"], 0.35, ["get", "fromParam"], 0.55, 0.95],
      });
      // Legs lit from the waypoint table (PLAN): a wide band, in the accent color for the
      // selection's legs and the muted text color for those under the mouse.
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
    this.lastUpdate = [home, items, selected, current];
    if (!this.ready) {
      this.pending = () => this.update(home, items, selected, current);
      return;
    }
    // Path line: great circles, as a straight Mercator line is not the shortest way on long legs.
    // One feature per leg, tagged with the item it goes to (`end`), so legAt can tell which leg
    // is under the mouse. Only rebuilt when the path changes (the DATA map calls this on every
    // telemetry snapshot).
    const path = missionPath(home, items);
    // A copter's spline legs as the curves it flies (spline.ts: the ground check's too). The key
    // holds what shapes them: each point's command, delay and Terrain frame, and the family.
    const copter = currentFamily() === COPTER;
    const pathKey =
      `${copter}|` +
      path
        .map((p) => {
          const it = p.index >= 0 ? items[p.index] : null;
          return `${p.index}:${p.lon},${p.lat}${copter && it ? `:${it.command}:${it.param1 > 0}:${it.frame}` : ""}`;
        })
        .join(";");
    if (pathKey !== this.pathKey) {
      this.pathKey = pathKey;
      this.curves = pathCurves(path, items, copter);
      this.stops = splineStops(path, items, copter);
      (this.map.getSource(`${this.opts.id}-path`) as GeoJSONSource | undefined)?.setData({
        type: "FeatureCollection",
        features: path.slice(1).map((b, k) => ({
          type: "Feature",
          properties: { end: b.index },
          geometry: { type: "MultiLineString", coordinates: legLine(path[k], b, this.curves.get(b.index)) },
        })),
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
      // The waypoint's own locks (PLAN): a badge; a locked position stays put when dragged (see
      // makeMarker).
      const locks = locksOf(it as { locks?: [] }).filter((l) => l in POINT_LOCKS);
      const pinned = isPinned(it as { locks?: [] });
      slot.el.classList.toggle("locked", locks.length > 0);
      slot.el.classList.toggle("pinned", pinned);
      const notes = [...(locks.length ? [`Locked: ${locks.map((l) => POINT_LOCKS[l]).join(", ")}`] : []), ...(this.stops.has(index) ? [SPLINE_STOP_NOTE] : [])];
      slot.el.title = notes.join("\n");
      slot.el.classList.toggle("has-note", this.stops.has(index));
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

    if (this.opts.onInsert) this.updateInserts(path, this.curves);
  }

  /** Dashed extras: a circle for each item's loiter / acceptance radius, and a line from where
   *  each DO_JUMP runs to its target, labeled with the target and repeat count. Only rebuilt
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
    // The leg back after a RETURN_TO_LAUNCH: to home or the rally point the vehicle picks, from
    // where the walk is when it runs (terrainLegs.flownVisits, as the ground check flies it).
    const rtlVisit = items.some((it) => it.command === RTL)
      ? flownVisits(home, items, jumps, loiterPaths(items, family, circles), { family, param: paramValue, rally: this.rally }).find((v) => v.rtl)
      : undefined;
    const rtl = rtlVisit ? { index: rtlVisit.to, a: { lat: rtlVisit.a.lat, lon: rtlVisit.a.lon }, b: { lat: rtlVisit.b.lat, lon: rtlVisit.b.lon }, rally: rtlVisit.rally } : null;
    const key = JSON.stringify([circles, jumps, tangents, seq0, rtl]);
    if (key === this.extrasKey) return;
    this.extrasKey = key;
    (this.map.getSource(`${this.opts.id}-radii`) as GeoJSONSource | undefined)?.setData({
      type: "FeatureCollection",
      features: circles.map((c) => ({
        type: "Feature",
        properties: { kind: c.kind, fromParam: c.fromParam, assumed: !!c.assumed, index: c.index, ...(c.direction ? { direction: c.direction } : {}) },
        geometry: { type: "LineString", coordinates: circleRing(c.lat, c.lon, c.radius, c.direction) },
      })),
    });

    // DO_JUMP lines and loiter exit-tangent lines share the dashed orange layer.
    // A jump to a copter's spline waypoint: along the curve flown (spline.jumpCurve, as checked).
    const path = missionPath(home, items);
    const jumpCurves = new Map(jumps.map((j) => [j.index, jumpCurve(path, items, j, family === COPTER)]));
    const lines = [
      ...jumps.map((j) => ({ index: j.index, line: legLine(j.from, j.to, jumpCurves.get(j.index)) })),
      ...tangents.map((t) => ({ index: t.index, line: splitAntimeridian(greatCirclePath([t.from, t.to])) })),
      ...(rtl ? [{ index: rtl.index, line: legLine(rtl.a, rtl.b) }] : []),
    ];
    this.rtl = rtl ? { index: rtl.index, line: legLine(rtl.a, rtl.b) } : null;
    (this.map.getSource(`${this.opts.id}-jumps`) as GeoJSONSource | undefined)?.setData({
      type: "FeatureCollection",
      features: lines.map((l) => ({
        type: "Feature",
        properties: { index: l.index },
        geometry: { type: "MultiLineString", coordinates: l.line },
      })),
    });

    // Label at the middle of each jump line, and an arrowhead near the target end.
    this.jumpMarkers.forEach((m) => m.remove());
    this.jumpMarkers = [];
    for (const j of jumps) {
      const curve = jumpCurve(path, items, j, family === COPTER);
      const pts = curve ? curveLonLat(curve) : null;
      // Along the line drawn: its curve's points, else straight.
      const at = (f: number): [number, number] =>
        pts ? pts[Math.round(f * (pts.length - 1))] : [j.from.lon + (j.to.lon - j.from.lon) * f, j.from.lat + (j.to.lat - j.from.lat) * f];
      const heading = (f: number) => {
        if (!pts) return bearingDeg(j.from.lat, j.from.lon, j.to.lat, j.to.lon);
        const k = Math.min(pts.length - 2, Math.round(f * (pts.length - 1)));
        return bearingDeg(pts[k][1], pts[k][0], pts[k + 1][1], pts[k + 1][0]);
      };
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
        new Marker({ element: arrow, rotation: heading(0.8), rotationAlignment: "map" })
          .setLngLat(at(0.8))
          .addTo(this.map),
      );
    }

    // The RETURN_TO_LAUNCH leg: labeled with where it goes, an arrowhead near that end.
    if (rtl && (rtl.a.lat !== rtl.b.lat || rtl.a.lon !== rtl.b.lon)) {
      const row = rtl.index + 1;
      const label = document.createElement("div");
      label.className = "jump-label";
      label.textContent = `${row} ↪ ${rtl.rally === undefined ? "H" : `R${rtl.rally + 1}`}`;
      label.title = `RETURN_TO_LAUNCH (item ${row}): back to ${rtl.rally === undefined ? "home" : `rally point ${rtl.rally + 1}`}`;
      const at = (f: number): [number, number] => [rtl.a.lon + (rtl.b.lon - rtl.a.lon) * f, rtl.a.lat + (rtl.b.lat - rtl.a.lat) * f];
      const arrow = document.createElement("div");
      arrow.className = "jump-arrow";
      arrow.textContent = "▲";
      this.jumpMarkers.push(
        new Marker({ element: label }).setLngLat(at(0.5)).addTo(this.map),
        new Marker({ element: arrow, rotation: bearingDeg(rtl.a.lat, rtl.a.lon, rtl.b.lat, rtl.b.lon), rotationAlignment: "map" })
          .setLngLat(at(0.8))
          .addTo(this.map),
      );
    }
  }

  /** The rally points a RETURN_TO_LAUNCH may go to: the PLAN's, or the vehicle's on the DATA map. */
  setRally(rally: readonly MissionItem[]) {
    if (rally === this.rally) return;
    this.rally = rally;
    this.updateExtras(this.lastHome, this.lastItems);
  }

  /** The leg under screen point `at` (map container pixels), as the index of the item it goes
   *  to; null if none is within a few pixels (the nearest one when several are). */
  legAt(at: { x: number; y: number }): number | null {
    if (!this.ready) return null;
    const layer = `${this.opts.id}-path`;
    const hits = this.map.queryRenderedFeatures(
      [[at.x - LEG_HIT_PX, at.y - LEG_HIT_PX], [at.x + LEG_HIT_PX, at.y + LEG_HIT_PX]],
      { layers: [layer] },
    );
    let best: number | null = null;
    let bestD = Infinity;
    for (const f of hits) {
      const end = Number(f.properties?.end);
      if (!Number.isInteger(end)) continue;
      const d = this.pxToLeg(at, end);
      if (d < bestD) {
        bestD = d;
        best = end;
      }
    }
    return best;
  }

  /** Screen distance (px) from `at` to the drawn leg that goes to item `end`. */
  private pxToLeg(at: { x: number; y: number }, end: number): number {
    const path = missionPath(this.lastHome, this.lastItems);
    const curves = this.curves;
    const k = path.findIndex((p) => p.index === end);
    if (k < 1) return Infinity;
    const curve = curves.get(end);
    const line = legPoints(path[k - 1], path[k], curve).map((c) => this.map.project(c));
    let d = Infinity;
    for (let i = 0; i + 1 < line.length; i++) {
      const a = line[i];
      const b = line[i + 1];
      const dx = b.x - a.x;
      const dy = b.y - a.y;
      const len2 = dx * dx + dy * dy;
      const t = len2 ? Math.max(0, Math.min(1, ((at.x - a.x) * dx + (at.y - a.y) * dy) / len2)) : 0;
      d = Math.min(d, Math.hypot(at.x - (a.x + t * dx), at.y - (a.y + t * dy)));
    }
    return d;
  }

  /** Light the legs that go to these items (indices), from the previous point on the path: the
   *  selection's in the accent color, those under the mouse muted. A DO_JUMP's index lights its
   *  jump line (its leg, as the table and the Mission Graph check it). */
  lightLegs(selected: readonly number[], hovered: readonly number[] = []) {
    this.lastLit = [selected, hovered];
    const items = this.lastItems;
    const home = this.lastHome;
    const path = missionPath(home, items);
    const curves = this.curves;
    const sel = new Set(selected);
    const hov = new Set(hovered);
    const legs: { line: LonLat[][]; selected: boolean }[] = [];
    for (let k = 0; k + 1 < path.length; k++) {
      const end = path[k + 1].index;
      if (sel.has(end) || hov.has(end)) legs.push({ line: legLine(path[k], path[k + 1], curves.get(end)), selected: sel.has(end) });
    }
    if (selected.length || hovered.length)
      for (const j of missionJumps(home, items, currentFamily(), firstSeq()))
        if (sel.has(j.index) || hov.has(j.index))
          legs.push({ line: legLine(j.from, j.to, jumpCurve(path, items, j, currentFamily() === COPTER)), selected: sel.has(j.index) });
    if (this.rtl && (sel.has(this.rtl.index) || hov.has(this.rtl.index))) legs.push({ line: this.rtl.line, selected: sel.has(this.rtl.index) });
    (this.map.getSource(`${this.opts.id}-lit`) as GeoJSONSource | undefined)?.setData({
      type: "FeatureCollection",
      features: legs.map(({ line, selected: on }) => ({
        type: "Feature",
        properties: { selected: on },
        geometry: { type: "MultiLineString", coordinates: line },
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
  private updateInserts(path: { index: number; lat: number; lon: number }[], curves: ReadonlyMap<number, Pt[]>) {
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
      const curve = curves.get(q.index);
      const leg = legPoints(p, q, curve);
      slot.a = leg[0];
      slot.b = leg[leg.length - 1]; // longitude continuous with a, also across the antimeridian
      // Middle of the drawn line (a spline's too); between two points, halfway in Web Mercator.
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
      this.opts.onSelect?.(idx(), e.ctrlKey || e.metaKey, e.shiftKey);
    });
    el.addEventListener("contextmenu", (e) => {
      e.preventDefault();
      e.stopPropagation();
      this.opts.onContextMenu?.(idx(), e.clientX, e.clientY);
    });
    // Drag handlers are always attached; they only fire while the marker is draggable.
    {
      // The marker shows where the point is, not the cursor: the PLAN map solves drags, so a
      // locked waypoint (or one its locks hold in place) stays put, and one that reached the
      // limit of its locks waits there. Every marker stays draggable, so pressing on a locked
      // one never pans the map.
      const showPoint = () => {
        const i = idx();
        const it = i === -1 ? this.lastHome : this.lastItems[i];
        if (it) marker.setLngLat([it.y, it.x]);
      };
      const report = (p: LngLat, phase: "start" | "move" | "end") => {
        this.opts.onDrag?.(idx(), p.lat, p.lng, phase);
        // (The redraw already ran: stores notify synchronously.)
        if (phase !== "start") showPoint();
      };
      // One solve per frame, however fast the mouse reports (the solver can take a few ms on a
      // long locked chain): the latest cursor position wins.
      let frame = 0;
      let target: LngLat | null = null;
      marker.on("dragstart", () => report(marker.getLngLat(), "start"));
      marker.on("drag", () => {
        target = marker.getLngLat(); // where MapLibre just put it: the cursor
        showPoint();
        if (!frame) frame = requestAnimationFrame(() => {
          frame = 0;
          if (target) report(target, "move");
          target = null;
        });
      });
      marker.on("dragend", () => {
        // Solves where it was let go, including a move still waiting for its frame.
        cancelAnimationFrame(frame);
        frame = 0;
        const p = target ?? marker.getLngLat();
        target = null;
        report(p, "end");
      });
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
    this.unsubSingles();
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
