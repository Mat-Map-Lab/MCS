// Draws a mission on a MapLibre map: numbered markers + path line. Used read-only on the DATA
// map and editable (draggable markers) on the PLAN map. Markers are reused between updates so
// dragging and redrawing stay smooth with hundreds of waypoints.
import { t } from "@lingui/core/macro";
import { type GeoJSONSource, type LngLat, type Map as MlMap, Marker, MercatorCoordinate } from "maplibre-gl";
import { onStyleReady } from "./styleReady";
import { CASING, CASING_OPACITY, CASING_PX, DASHES, JUMP_DASHES } from "./missionColors";
import type { MissionItem } from "../../core/types";
import { autopilotParamValue, paramStore, singleParamStore } from "../../vehicle/paramStore";
import { subscribeSetting } from "../../core/settings";
import { COPTER, PLANE, type Family, catalogStore, isPositional } from "../../mission/catalog";
import { type PathPoint, missionPath } from "../../mission/geo";
import { type LonLat, alongLine, splitAntimeridian } from "../../mission/greatCircle";
import { type JumpLine, missionJumps } from "../../mission/jumps";
import { type LockAttr, currentFamily, firstSeq, isPinned, locksOf } from "../../mission/planStore";
import { type RadiusCircle, circleRing, missionRadii } from "../../mission/radii";
import { SPLINE_WAYPOINT, type Pt, curvesKey, pathCurves, splineStopNote, splineStops } from "../../mission/spline";
import { extraLines, legPoints } from "../../mission/extraLines";
import { drawnLegs } from "../../mission/tangents";
import { type Visit, flownVisits, loiterArc, loiterPaths } from "../../mission/terrainLegs";
import { addLoiterChevrons } from "./loiterChevrons";
import { type Reveal, revealNearMouse } from "./insertReveal";
import { type Emphasis, type LayerGroup, groupClass } from "./layerGroups";

/** Acceptance-radius circles; loiter circles use the path color. */
const ACCEPT_COLOR = "#7fd0ff";
/** DO_JUMP lines and their labels. */
const JUMP_COLOR = "#ff9f43";
/** The orange lines' width, pixels. */
const JUMP_PX = 2;
/** A waypoint's own locks, for its marker's badge and hover text. A leg's locks (distance,
 *  bearing, climb angle) are shown on the leg: the locked-leg band, and its right-click menu. */
const POINT_LOCKS: Partial<Record<LockAttr, string>> = {
  get pos() {
    return t({ message: "position", context: "a waypoint's locked attribute" });
  },
  get alt() {
    return t({ message: "altitude", context: "a waypoint's locked attribute" });
  },
};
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
  /** The group its markers belong to (layerGroups.ts), for hiding them by group. */
  group?: LayerGroup;
  /** Click on a marker; `add`: Ctrl was held (add it to the selection, or take it out), `range`: Shift was held (select the run from the last clicked one). */
  onSelect?: (index: number, add: boolean, range: boolean) => void;
  /** Drag of item `index` (-1 = home). */
  onDrag?: (index: number, lat: number, lon: number, phase: "start" | "move" | "end") => void;
  /** A drag ended without its "end": the marker was removed under it (its item deleted, or the
   *  overlay removed). */
  onDragCancel?: () => void;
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
const LOITER_TURNS = 18;
const MIN_LEG_PX = 48;
/** How near (px) to a leg's line a right-click counts as on the leg. */
const LEG_HIT_PX = 6;

/** The survey a PLAN mission row belongs to (planStore's `survey`), if any. */
const surveyOf = (it: MissionItem | undefined) => (it as { survey?: number } | undefined)?.survey;
/** A row the editor makes (a survey's, a tangent entry's waypoint): no marker of its own. */
const madeRow = (it: MissionItem) => surveyOf(it) !== undefined || !!(it as { entryPoint?: boolean }).entryPoint;
/** Item `i` is a survey row after the first of its block. */
const insideSurvey = (items: readonly MissionItem[], i: number) => {
  const g = surveyOf(items[i]);
  return g !== undefined && i > 0 && surveyOf(items[i - 1]) === g;
};

/** A leg's line on the map (legPoints, split at the antimeridian). */
function legLine(a: Pt, b: Pt, curve?: readonly Pt[] | null): LonLat[][] {
  return splitAntimeridian(legPoints(a, b, curve));
}

export class MissionOverlay {
  /** Stops a pending first draw: an overlay removed before the style loaded must never draw
   *  afterwards (the map outlives its modes: MapView.tsx). */
  private cancelReady: () => void = () => {};
  private slots: Slot[] = [];
  private home: Slot | null = null;
  /** The waypoint (or home) marker being dragged, if any. */
  private dragged: Marker | null = null;
  private inserts: (Slot & { a: [number, number]; b: [number, number] })[] = [];
  private ready = false;
  private pathKey = "";
  /** The path's legs as drawn: a loiter with an exit tangent left at its tangent point (drawnLegs). */
  private legs: { a: PathPoint; b: PathPoint }[] = [];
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
  /** The rally points a RETURN_TO_LAUNCH may go to (setRally); null: the vehicle's aren't read yet. */
  private rally: readonly MissionItem[] | null = [];
  /** The leg back after a RETURN_TO_LAUNCH, as the ground check flies it (its item's index). */
  private rtl: { index: number; line: LonLat[][] } | null = null;
  /** Each DO_JUMP's line as drawn (its index). */
  private jumpLines = new Map<number, LonLat[][]>();
  /** The last walk (flown) and what it was worked out from. */
  private walk: Visit[] = [];
  private walkKey = "";
  private walkParams: string[] = [];
  private onZoom = () => this.updateInsertVisibility();
  /** Puts the ⊕s near the mouse on the map (editable maps only). */
  private reveal: Reveal | null = null;
  /** Redraw the radius circles when parameters (WP_RADIUS, WP_LOITER_RAD) arrive or change. */
  private unsubParams = paramStore.subscribe(() => this.radiiChanged());
  /** ...also when read one by one (a vehicle whose full list wasn't read). */
  private unsubSingles = singleParamStore.subscribe(() => this.radiiChanged());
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

  constructor(
    private map: MlMap,
    private opts: MissionOverlayOptions,
  ) {
    if (opts.onInsert) {
      map.on("zoom", this.onZoom);
      this.reveal = revealNearMouse(map, () => this.inserts.map((s) => s.marker));
    }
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
        // Under the path: its dark outline (missionColors.ts CASING), so it reads on any imagery;
        // dashed with it, so a dashed path's gaps stay clear. Its id starts as the path's, so the
        // layer switch (dataLayers.ts) hides it too.
        map.addLayer({
          id: `${src}-casing`,
          type: "line",
          source: src,
          paint: { "line-color": CASING, "line-width": 2.5 + CASING_PX, "line-opacity": CASING_OPACITY },
          layout: { "line-join": "round", "line-cap": "round" },
        });
        map.addLayer({
          id: src,
          type: "line",
          source: src,
          paint: { "line-color": opts.lineColor ?? "#ffe14d", "line-width": 2.5, "line-opacity": 0.9 },
          layout: { "line-join": "round", "line-cap": "round" },
        });
      }
      // DO_JUMP and RTL lines, above the path so they show where they run along it: a
      // dash in the mission's color, one in orange, a gap (missionColors.ts JUMP_DASHES), on a
      // dark outline. Their ids start as this one's, so the layer switch hides them all.
      const jumps = `${opts.id}-jumps`;
      if (!map.getSource(jumps)) {
        map.addSource(jumps, { type: "geojson", data: { type: "FeatureCollection", features: [] } });
        const [a, b, gap] = JUMP_DASHES;
        const w = JUMP_PX;
        const cw = JUMP_PX + CASING_PX;
        const line = (id: string, color: string, width: number, dashes: number[], opacity: number) =>
          map.addLayer({
            id,
            type: "line",
            source: jumps,
            paint: { "line-color": color, "line-width": width, "line-dasharray": dashes, "line-opacity": opacity },
          });
        // A dasharray counts line widths: the outline's scaled to the same lengths in pixels.
        line(`${jumps}-casing`, CASING, cw, [((a + b) * w) / cw, (gap * w) / cw], CASING_OPACITY);
        line(`${jumps}-color`, opts.lineColor ?? "#ffe14d", w, [a, b + gap], 0.95);
        line(jumps, JUMP_COLOR, w, [0, a, b, gap], 0.95);
      }
      this.ready = true;
      if (this.emphasis !== "normal") this.setEmphasis(this.emphasis);
      this.pending?.();
      this.pending = null;
    };
    this.cancelReady = onStyleReady(map, init);
  }

  private emphasis: Emphasis = "normal";
  /** How strongly the path is drawn (layerGroups.ts: the vehicle's and the plan's together). */
  setEmphasis(e: Emphasis) {
    this.emphasis = e;
    const path = `${this.opts.id}-path`;
    // Not on a map already removed (getLayer is undefined then; setLayoutProperty would throw):
    // a whole-UI remount (a language change) removes the map before listGroups' cleanup resets
    // the emphasis, and a throw in a cleanup takes down the whole UI.
    if (!this.ready || !this.map.getLayer(path)) return;
    // Loud: wider. Quiet: dashed (missionColors.ts DASHES), the outline with it: its dashes the same
    // in pixels (a dasharray counts line widths), square ends, so the gaps are clear and the dark
    // is on the sides only.
    const width = e === "loud" ? 3.5 : 2.5;
    const casing = `${path}-casing`;
    const quiet = e === "quiet";
    this.map.setPaintProperty(path, "line-width", width);
    this.map.setPaintProperty(casing, "line-width", width + CASING_PX);
    this.map.setPaintProperty(path, "line-dasharray", quiet ? DASHES : (null as never));
    const scaled = DASHES.map((d) => (d * width) / (width + CASING_PX));
    this.map.setPaintProperty(casing, "line-dasharray", quiet ? scaled : (null as never));
    for (const id of [path, casing]) this.map.setLayoutProperty(id, "line-cap", quiet ? "butt" : "round");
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
    this.reveal?.refresh(); // inactive ⊕s off the map
    if (this.ready) {
      this.map.setPaintProperty(`${this.opts.id}-path`, "line-opacity", editable ? 0.9 : 0.45);
      this.map.setPaintProperty(`${this.opts.id}-path-casing`, "line-opacity", editable ? CASING_OPACITY : CASING_OPACITY / 2);
    }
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
    // A copter's spline legs as the curves it flies (spline.ts: the ground check's too), kept
    // until what shapes them changes (spline.curvesKey).
    const family = currentFamily();
    const copter = family === COPTER;
    this.legs = drawnLegs(path, items, family, missionRadii(items, family, paramValue));
    // The legs' starts too: an exit tangent moves with its loiter's radius.
    const pathKey = JSON.stringify([curvesKey(path, items, copter), this.legs.map(({ a }) => [a.lat, a.lon])]);
    if (pathKey !== this.pathKey) {
      this.pathKey = pathKey;
      this.curves = pathCurves(path, items, copter);
      this.stops = splineStops(path, items, copter);
      (this.map.getSource(`${this.opts.id}-path`) as GeoJSONSource | undefined)?.setData({
        type: "FeatureCollection",
        features: this.legs.map(({ a, b }) => ({
          type: "Feature",
          properties: { end: b.index },
          geometry: { type: "MultiLineString", coordinates: legLine(a, b, this.curves.get(b.index)) },
        })),
      });
    }
    this.updateExtras(home, items);
    this.updateLockedLegs(home, items);

    // Item markers (positional items only), reusing marker objects by position in the list. A
    // survey's waypoints (PLAN: one row in the table) have none: its path is drawn, and its area
    // is edited in Survey mode; nor does a loiter's tangent entry waypoint, which follows its loiter.
    const shown = items.map((it, index) => ({ it, index })).filter(({ it }) => isPositional(it) && !madeRow(it));
    while (this.slots.length > shown.length) this.dropMarker(this.slots.pop()!.marker);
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
      const locked = locks.map((l) => POINT_LOCKS[l]).join(", ");
      const notes = [...(locks.length ? [t`Locked: ${locked}`] : []), ...(this.stops.has(index) ? [splineStopNote()] : [])];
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
      this.dropMarker(this.home.marker);
      this.home = null;
    }

    // No ⊕ inside a survey (its rows are made from its settings): only into it, and out of it.
    if (this.opts.onInsert) this.updateInserts(this.curves, (end) => insideSurvey(items, end));
  }

  /** A parameter arrived or changed: the circles, and the legs that leave one on its tangent. */
  private radiiChanged() {
    if (!this.lastUpdate) return this.updateExtras(this.lastHome, this.lastItems);
    const [home, items] = this.lastUpdate;
    const family = currentFamily();
    // Only the whole path again when a leg moves: parameters arrive by the hundred.
    const legs = drawnLegs(missionPath(home, items), items, family, missionRadii(items, family, paramValue));
    if (JSON.stringify(legs) !== JSON.stringify(this.legs)) this.update(...this.lastUpdate);
    else this.updateExtras(this.lastHome, this.lastItems);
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
    const visits = this.flown(home, items, family, circles, jumps);
    // A loiter flown less than once round (a racetrack's half turns): only the part flown.
    const loiters = loiterPaths(items, family, circles);
    const arcs = new Map(
      circles.flatMap((c) => {
        const l = c.kind === "loiter" ? loiters.get(c.index) : undefined;
        const arc = l && loiterArc(l, visits);
        return arc ? [[c.index, arc] as const] : [];
      }),
    );
    // DO_JUMP lines, the leg back after a RETURN_TO_LAUNCH (extraLines.ts).
    const extra = extraLines(home, items, family, circles, jumps, visits, seq0, this.rally !== null);
    const { jumpPts, rtl } = extra;
    // The lines drawn, not their inputs: a change that reshapes one (a hold, a neighbor) redraws it.
    // And whether the vehicle's rally points are read (the RTL label's note), the line the same.
    const key = JSON.stringify([circles, [...arcs], jumps, seq0, [...jumpPts], rtl, this.rally === null]);
    if (key === this.extrasKey) return;
    this.extrasKey = key;
    this.jumpLines = new Map([...jumpPts].map(([i, pts]) => [i, splitAntimeridian(pts)]));
    this.rtl = rtl ? { index: rtl.index, line: splitAntimeridian(rtl.pts) } : null;
    (this.map.getSource(`${this.opts.id}-radii`) as GeoJSONSource | undefined)?.setData({
      type: "FeatureCollection",
      features: circles.map((c) => ({
        type: "Feature",
        properties: { kind: c.kind, fromParam: c.fromParam, assumed: !!c.assumed, index: c.index, ...(c.direction ? { direction: c.direction } : {}) },
        geometry: { type: "LineString", coordinates: (c.kind === "loiter" && arcs.get(c.index)) || circleRing(c.lat, c.lon, c.radius, c.direction) },
      })),
    });

    // DO_JUMP lines and the RTL leg share the dashed orange layer.
    const lines = extra.lines.map((l) => ({ index: l.index, line: splitAntimeridian(l.pts) }));
    (this.map.getSource(`${this.opts.id}-jumps`) as GeoJSONSource | undefined)?.setData({
      type: "FeatureCollection",
      features: lines.map((l) => ({
        type: "Feature",
        properties: { index: l.index },
        geometry: { type: "MultiLineString", coordinates: l.line },
      })),
    });

    // A label at the middle of each line, an arrowhead near its end; along the line drawn
    // (continuous longitudes, so across the antimeridian too).
    this.jumpMarkers.forEach((m) => m.remove());
    this.jumpMarkers = [];
    // A line with no length (a jump back to the waypoint it is at): the label above that point.
    const annotate = (pts: readonly LonLat[], text: string, title: string) => {
      const mid = alongLine(pts, 0.5);
      const label = document.createElement("div");
      label.className = `jump-label${groupClass(this.opts.group)}`;
      label.textContent = text;
      label.title = title;
      this.jumpMarkers.push(new Marker({ element: label, offset: mid ? [0, 0] : [0, -22] }).setLngLat(mid?.at ?? pts[0]).addTo(this.map));
      const tip = alongLine(pts, 0.8);
      if (!tip) return;
      const arrow = document.createElement("div");
      arrow.className = `jump-arrow${groupClass(this.opts.group)}`;
      arrow.textContent = "▲";
      this.jumpMarkers.push(new Marker({ element: arrow, rotation: tip.heading, rotationAlignment: "map" }).setLngLat(tip.at).addTo(this.map));
    };
    for (const l of extra.labels) annotate(l.pts, l.text, l.title);
    if (this.lastLit) this.lightLegs(...this.lastLit);
  }

  /** The mission as flown (terrainLegs.flownVisits), for the RETURN_TO_LAUNCH leg and jumps to a
   *  copter's spline waypoints, and the part of its circle a plane's LOITER_TURNS flies; only when there is one. Kept until its inputs change: the DATA map
   *  calls update on every telemetry snapshot. */
  private flown(home: MissionItem | null, items: MissionItem[], family: Family, circles: RadiusCircle[], jumps: JumpLine[]): Visit[] {
    const needed =
      items.some((it) => it.command === RTL) ||
      (family === COPTER && jumps.some((j) => items[j.toIndex]?.command === SPLINE_WAYPOINT)) ||
      (family === PLANE && items.some((it) => it.command === LOITER_TURNS));
    if (!needed) return [];
    const params = this.walkParams.map((n) => paramValue(n) ?? null);
    // The jumps too: their targets resolve with the catalog and the first sequence number.
    // And whether the catalog is in: before it, every item with a place counts as positional.
    const catalog = catalogStore.get() !== null;
    const rally = this.rally ?? [];
    const key = JSON.stringify([home, items, family, circles, jumps, catalog, rally, this.walkParams, params]);
    if (key === this.walkKey) return this.walk;
    // The parameters it reads, so a change to one of them walks it again.
    const read = new Set<string>();
    const param = (n: string) => {
      read.add(n);
      return paramValue(n);
    };
    this.walk = flownVisits(home, items, jumps, loiterPaths(items, family, circles), { family, param, rally });
    this.walkParams = [...read];
    this.walkKey = JSON.stringify([home, items, family, circles, jumps, catalog, rally, this.walkParams, this.walkParams.map((n) => paramValue(n) ?? null)]);
    return this.walk;
  }

  /** The rally points a RETURN_TO_LAUNCH may go to: the PLAN's, or the vehicle's on the DATA map. */
  setRally(rally: readonly MissionItem[] | null) {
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
      [
        [at.x - LEG_HIT_PX, at.y - LEG_HIT_PX],
        [at.x + LEG_HIT_PX, at.y + LEG_HIT_PX],
      ],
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
    const leg = this.legs.find(({ b }) => b.index === end);
    if (!leg) return Infinity;
    const line = legPoints(leg.a, leg.b, this.curves.get(end)).map((c) => this.map.project(c));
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
    const curves = this.curves;
    const sel = new Set(selected);
    const hov = new Set(hovered);
    const legs: { line: LonLat[][]; selected: boolean }[] = [];
    for (const { a, b } of this.legs) {
      const end = b.index;
      if (sel.has(end) || hov.has(end)) legs.push({ line: legLine(a, b, curves.get(end)), selected: sel.has(end) });
    }
    for (const [index, line] of this.jumpLines) if (sel.has(index) || hov.has(index)) legs.push({ line, selected: sel.has(index) });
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
  private updateLockedLegs(home: MissionItem | null, items: MissionItem[]) {
    const locksAt = (index: number) => locksOf((index === -1 ? home : items[index]) as { locks?: [] } | null);
    const legs: LonLat[][][] = [];
    for (const { a, b } of this.legs) {
      const lb = locksAt(b.index);
      if (lb.includes("dist") || lb.includes("bearing") || lb.includes("aoc")) legs.push(legLine(a, b));
    }
    const key = JSON.stringify(legs);
    if (key === this.lockedKey) return;
    this.lockedKey = key;
    (this.map.getSource(`${this.opts.id}-locked`) as GeoJSONSource | undefined)?.setData({
      type: "FeatureCollection",
      features: legs.map((leg) => ({
        type: "Feature",
        properties: {},
        geometry: { type: "MultiLineString", coordinates: leg },
      })),
    });
  }

  /** One ⊕ per leg of the path, at the leg's midpoint (on the drawn great circle). */
  private updateInserts(curves: ReadonlyMap<number, Pt[]>, skip: (end: number) => boolean) {
    const legs = this.legs.filter(({ b }) => !skip(b.index));
    while (this.inserts.length > legs.length) this.inserts.pop()!.marker.remove();
    legs.forEach(({ a: p, b: q }, k) => {
      let slot = this.inserts[k];
      if (!slot) {
        slot = { ...this.makeInsertMarker(), a: [0, 0], b: [0, 0] };
        this.inserts.push(slot);
      }
      slot.el.dataset.index = String(q.index);
      const before = q.index + 1;
      slot.el.title = t`Insert a waypoint before ${before} (click, or drag to place)`;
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
    this.reveal?.refresh(); // new or moved ⊕s: on the map if near the mouse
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
    el.className = `wp-insert ${this.opts.editable ? "" : "inactive"}${groupClass(this.opts.group)}`;
    el.textContent = "+";
    // Off the map until the mouse comes near (revealNearMouse puts it on).
    const marker = new Marker({ element: el, draggable: true }).setLngLat([0, 0]);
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
    el.className = `${className} ${this.opts.editable ? "" : "inactive"}${groupClass(this.opts.group)}`;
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
      marker.on("dragstart", () => {
        this.dragged = marker;
        report(marker.getLngLat(), "start");
      });
      marker.on("drag", () => {
        target = marker.getLngLat(); // where MapLibre just put it: the cursor
        showPoint();
        if (!frame)
          frame = requestAnimationFrame(() => {
            frame = 0;
            if (target) report(target, "move");
            target = null;
          });
      });
      marker.on("dragend", () => {
        if (this.dragged === marker) this.dragged = null;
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

  /** Removes a waypoint marker; one being dragged ends its drag (MapLibre sends no `dragend` for a
   *  marker removed mid-drag). */
  private dropMarker(marker: Marker) {
    if (this.dragged === marker) {
      this.dragged = null;
      this.opts.onDragCancel?.();
    }
    marker.remove();
  }

  remove() {
    this.cancelReady();
    this.ready = false; // a late update() only queues, never draws
    this.pending = null;
    this.slots.forEach((s) => this.dropMarker(s.marker));
    this.slots = [];
    if (this.home) this.dropMarker(this.home.marker);
    this.home = null;
    this.inserts.forEach((s) => s.marker.remove());
    this.inserts = [];
    this.map.off("zoom", this.onZoom);
    this.reveal?.stop();
    this.unsubParams();
    this.unsubSingles();
    this.unsubFamily();
    this.jumpMarkers.forEach((m) => m.remove());
    this.jumpMarkers = [];
    if (this.map.getLayer(`${this.opts.id}-radii-dir`)) this.map.removeLayer(`${this.opts.id}-radii-dir`);
    if (this.map.getLayer(`${this.opts.id}-path-casing`)) this.map.removeLayer(`${this.opts.id}-path-casing`);
    for (const id of [
      `${this.opts.id}-path`,
      `${this.opts.id}-locked`,
      `${this.opts.id}-lit`,
      `${this.opts.id}-radii`,
      `${this.opts.id}-jumps-casing`,
      `${this.opts.id}-jumps-color`,
      `${this.opts.id}-jumps`,
    ]) {
      if (this.map.getLayer(id)) this.map.removeLayer(id);
      if (this.map.getSource(id)) this.map.removeSource(id);
    }
  }
}
