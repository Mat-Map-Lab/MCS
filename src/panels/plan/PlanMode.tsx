// The map's Plan mode (panels/map/MapView.tsx; the Planner Map is a map locked to it). Everything
// it adds to the map is taken off again when the map leaves Plan mode.
// Every list is editable at once, whatever the Mission panel shows: every tool is in the Tools
// column (planTools.tsx, the same in the 3D view; Add: home, waypoint, rally point,
// ground station, runway; Survey: a polygon, a circle, along a line; Fence: the shapes and the return point; Select:
// Box, Lasso). The map drives the table: picking a tool, or selecting or dragging an item, shows
// that list in the Mission panel (planModeStore); its switch still works by hand.
// Home tool: click sets the plan's home. Waypoint tool: click adds a waypoint. Fence shapes: click (a polygon gets a corner per click
// until Finish / Esc); drag corners, circle centers and radius handles; ⊕ on an edge inserts a
// corner. Rally: click adds a rally point. Survey: click each corner (a line's points), then Finish, or a circle's center. Right-click for
// menus (PlanMenu.tsx). Click a leg to select its two waypoints (Ctrl: add them), as in the table; right-click a
// waypoint or a leg to lock / unlock what the table's padlocks do.
// Selecting (shared with the Mission panel's table): click a marker, Ctrl+click adds / removes one
// (of any list), and the Box / Lasso tools (or Shift+drag for a box) select every point inside what
// is drawn, of every list; chips under the tools say what is selected of each and drop a list from
// it. Delete removes all of it.
import { t } from "@lingui/core/macro";
import { useEffect, useRef, useState } from "react";
import { LngLatBounds, type Map as MlMap, type MapMouseEvent, Marker } from "maplibre-gl";
import { getSetting, subscribeSetting } from "../../core/settings";
import { subscribeUnits } from "../../core/units";
import { useStore, useThrottledStore } from "../../core/store";
import { vehicleStore } from "../../core/telemetry";
import { playbackRate, tlogStore } from "../../core/tlog";
import type { MissionItem, MissionKind } from "../../core/types";
import { isPositional, setField } from "../../mission/catalog";
import { wrapLon } from "../../mission/greatCircle";
import {
  type PlanMode,
  addVertex,
  beginPointDrag,
  checkpoint,
  dragPoint,
  endPointDrag,
  currentFamily,
  docStore,
  fenceStore,
  insertItem,
  isInclusion,
  newWaypoint,
  planFitStore,
  planModeStore,
  firstSeq,
  graphCursorStore,
  litLegsStore,
  planStore,
  rallyStore,
  select,
  selectRange,
  setPlanMode,
  toggleSelect,
  updateItem,
  usePlanFamily,
  usePlanMode,
} from "../../mission/planStore";
import { useGroundCheck } from "../../mission/groundCheck";
import { GroundMarkers } from "../map/groundMarks";
import { PlanMenu, type PlanMenuAt } from "./PlanMenu";
import { PlanToolbar, SelectionChips, planPoints, selectInside, selectLeg, showList, usePlanTools } from "./planTools";
import type { ModeChrome } from "../map/MapView";
import type { Emphasis } from "../map/layerGroups";
import { LIST_LAYER_IDS, PLAN_RENAME, listLayers } from "../map/listLayers";
import { VIEW_IDS, useListGroups } from "../map/listGroups";
import { ListsLegend } from "../map/ListsLegend";
import { DataLayerToggles, IconFit, LayersSection, MapControls, ViewButton, useDataLayers } from "../map/MapControls";
import type { DataLayer } from "../map/dataLayers";
import { ExpectedPathLayer, ExpectedPathSwitch } from "../map/ExpectedPathLayer";
import { FenceOverlay, RallyOverlay } from "../map/fenceOverlay";
import { PluginOverlay } from "../map/pluginOverlay";
import { MissionOverlay } from "../map/missionOverlay";
import { OverlayLayer } from "../map/overlayLayer";
import { MeasureTool } from "../map/measure";
import { MeasureMenuItems } from "../map/MeasureMenuItems";
import { missionColor } from "../map/missionColors";
import { rightDragGuard } from "../map/rightDrag";
import { overlayZoomStore } from "../../mission/overlays";
import { gcsStore } from "../../mission/gcs";
import { gcsPickStore, placePicked, updateGcsPoint } from "../../mission/gcsEdit";
import { GcsOverlay } from "../map/gcsOverlay";
import { RUNWAY_DIMS_KEY } from "../../mission/runwayDims";
import { RunwayOverlay } from "../map/runwayOverlay";
import { getRunway, getRunways, heldPoints, moveRunwayEnd, runwayDrawingStore, runwaySelStore } from "../../mission/runways";
import { type LatLonPair, surveyHandles } from "../../mission/survey";
import {
  addCorner,
  dragHandle,
  dropHandle,
  getSurvey,
  inMission,
  pathOf,
  placeSurveyCenter,
  selectSurvey,
  shownSurveys,
  surveyDraftStore,
  surveyPickStore,
  surveySelStore,
} from "../../mission/surveyStore";
import { SurveyOverlay } from "../map/surveyOverlay";
import { vehicleSvg } from "../map/vehicleIcon";
import { Motion } from "../map/motion";
import { type CursorPos, CursorReadout } from "../map/CursorReadout";
import { SIM_START_LAYER, SimStartMenuItem, useSimStartFlag } from "../sim/simStart";
import { JumpToDialog, JumpToMenuItem, jumpMap } from "../map/JumpTo";
import { AreaSelect, type Pt, pointInPolygon } from "../map/areaSelect";

/** What the PLAN map draws that its Layers panel can hide (dataLayers.ts); the list being edited
 *  is always drawn. */
const PLAN_LAYERS: DataLayer[] = [
  ...listLayers("plan", { mission: ["plan-radii", "plan-lit", "plan-locked", "plan-path", "plan-jumps"], fence: ["planfence-"] }, false),
  {
    id: "survey",
    get label() {
      return t`Survey areas`;
    },
    layers: ["plan-survey-"],
  },
  {
    id: "runway",
    get label() {
      return t`Runways`;
    },
    layers: ["plan-runway-"],
    get title() {
      return t`The plan's runways and their approaches (RWY)`;
    },
  },
  {
    id: "gcs",
    get label() {
      return t`Ground stations`;
    },
    get title() {
      return t`The plan's ground stations for Antenna LOS (GCS); home's is home`;
    },
  },
];
/** The vehicle's lists (listLayers.ts), off until switched on: to compare with the plan. */
const VEHICLE_LAYERS = listLayers("vehicle", { mission: [`${VIEW_IDS.vehicle.mission}-`], fence: [`${VIEW_IDS.vehicle.fence}-`] }, true);
const OTHER_LAYERS: DataLayer[] = [
  {
    id: "kml",
    get label() {
      return t({ message: "Overlays", context: "map layer: KML overlays" });
    },
    layers: ["kml-overlays-"],
    get title() {
      return t`The overlay files (Overlay)`;
    },
  },
  {
    id: "plugins",
    get label() {
      return t`Plugin drawings`;
    },
    layers: ["plugin-overlay-"],
    get title() {
      return t`What plugins with the map permission draw (SETTINGS > Plugins)`;
    },
  },
  SIM_START_LAYER,
];
/** Every layer of this mode, under one setting. */
const ALL_LAYERS = [...PLAN_LAYERS, ...VEHICLE_LAYERS, ...OTHER_LAYERS];
const P = LIST_LAYER_IDS.plan;
/** The data layers of the list the Mission panel shows (a survey makes mission items): always drawn. */
const EDITED_LAYERS: Record<PlanMode, string[]> = {
  mission: [P.mission],
  fence: [P.fence],
  rally: [P.rally],
  survey: ["survey", P.mission],
  runway: ["runway", P.mission],
  overlay: ["kml"],
  gcs: ["gcs"],
};
const editedNote = () => t`Shown in the Mission panel: show another list there (Mission, Fence, Rally…) to hide this one`;

/** Plan mode on `map`. `hiddenKey`: its hidden layers setting (per panel copy); `typeKey`: the
 *  map's type setting; `chrome`: what the map adds to its controls. */
export function PlanMode({ map, hiddenKey, typeKey, chrome }: { map: MlMap; hiddenKey: string; typeKey: string; chrome: ModeChrome }) {
  const containerRef = useRef<HTMLElement | null>(map.getContainer());
  containerRef.current = map.getContainer();
  const mapRef = useRef<MlMap | null>(map);
  mapRef.current = map;
  const mode = usePlanMode();
  const plan = usePlanTools(containerRef);
  const { areaTool, setAreaTool } = plan;
  const layers = useDataLayers(map, ALL_LAYERS, hiddenKey, EDITED_LAYERS[mode], PLAN_RENAME);
  // How strongly the plan's mission and fence are drawn: quiet beside the vehicle's (listGroups.ts).
  const emphasis = useRef<{ mission: Emphasis; fence: Emphasis }>({ mission: "normal", fence: "normal" });
  const planLines = useRef<{ mission: MissionOverlay; fence: FenceOverlay } | null>(null);
  // The vehicle's lists beside the plan, and the note comparing them.
  // (Those being edited are drawn whatever their switches say.)
  const drawnHidden = new Set([...layers.hidden].filter((id) => !EDITED_LAYERS[mode].includes(id)));
  const lists = useListGroups(map, "plan", drawnHidden, (kind, e) => {
    if (kind === "rally") return;
    emphasis.current[kind] = e;
    planLines.current?.[kind].setEmphasis(e);
  });
  // Home is a ground station too: shown while they are edited, the mission hidden or not.
  useEffect(() => {
    if (!map) return;
    const el = map.getContainer();
    el.classList.toggle("editing-gcs", mode === "gcs");
    return () => el.classList.remove("editing-gcs");
  }, [map, mode]);
  const areaRef = useRef<AreaSelect | null>(null);
  // Event handlers registered once read the latest values through refs.
  useSimStartFlag(map, !layers.hidden.has(SIM_START_LAYER.id));
  const hiddenNow = useRef(drawnHidden);
  hiddenNow.current = drawnHidden;
  const [menu, setMenu] = useState<PlanMenuAt | null>(null);
  /** The "Jump to" window is open (right-click menu). */
  const [jumpOpen, setJumpOpen] = useState(false);
  const [cursor, setCursor] = useState<CursorPos | null>(null);
  // Measure distance (right-click menu); its state decides the menu items.
  const measureRef = useRef<MeasureTool | null>(null);
  const [measuring, setMeasuring] = useState({ measuring: false, shown: false });

  // The mission against the ground (as the mission table marks it): a "!" at each leg's or loiter
  // circle's lowest point too close to the ground or into it; click selects the waypoint.
  const missionPlan = useThrottledStore(planStore, 100);
  const { family } = usePlanFamily();
  const rallyPlan = useThrottledStore(rallyStore, 100);
  const { marks: groundMarks } = useGroundCheck(missionPlan.home, missionPlan.items, family, firstSeq(), true, rallyPlan.items);
  const groundMarkers = useRef<GroundMarkers | null>(null);
  useEffect(() => {
    if (!map) return;
    // The waypoint the mark was drawn for; nothing if it has been deleted since.
    const g = new GroundMarkers(
      map,
      (uid) => {
        if (planStore.get().items.some((it) => it.uid === uid)) select(uid, "mission");
      },
      "plan",
    );
    groundMarkers.current = g;
    return () => {
      g.remove();
      groundMarkers.current = null;
    };
  }, [map]);
  useEffect(() => groundMarkers.current?.set(groundMarks, missionPlan.items, (i) => String(i + 1)), [groundMarks, missionPlan.items, map]);

  // The select tools: crosshair cursor while one is picked.
  useEffect(() => areaRef.current?.setTool(areaTool), [areaTool]);
  // Pick on map (PLAN > GCS, Survey): the next click places the ground station or a survey's
  // center; a crosshair meanwhile, Esc cancels. The tools that take clicks are put down first (a measurement drawn stays), so the
  // click reaches the pick.
  const gcsPicking = useStore(gcsPickStore);
  const surveyPicking = useStore(surveyPickStore);
  const picking = gcsPicking !== null || surveyPicking !== null;
  useEffect(() => {
    const m = mapRef.current;
    if (!picking || !m) return;
    measureRef.current?.finish();
    setAreaTool(null);
    const el = m.getCanvasContainer();
    el.style.cursor = "crosshair";
    const win = el.ownerDocument.defaultView ?? window;
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      gcsPickStore.set(null);
      surveyPickStore.set(null);
    };
    win.addEventListener("keydown", onKey);
    return () => {
      el.style.cursor = "";
      win.removeEventListener("keydown", onKey);
    };
  }, [picking, map]);
  useEffect(() => {
    const m = map;
    // The map's own events this mode listens to (unsubscribed when it leaves the mode).
    const subs: { unsubscribe(): void }[] = [];
    // KML overlays first, so they are drawn under the mission, fence and rally points.
    const overlayLayer = new OverlayLayer(m);
    const measure = new MeasureTool(m, "plan");
    measureRef.current = measure;
    const unsubMeasure = measure.state.subscribe(() => setMeasuring(measure.state.get()));
    const uidIn = (k: MissionKind, index: number) => docStore(k).get().items[index]?.uid;
    /** A marker clicked: select it, with Ctrl add it to the selection (or take it out), with
     *  Shift select the run from the last clicked one (Ctrl+Shift: add the run), like the table. */
    const pick = (k: MissionKind, index: number, add: boolean, range: boolean) => {
      const uid = uidIn(k, index);
      if (uid === undefined) return;
      if (range) selectRange(uid, add, k);
      else if (add) toggleSelect(uid, k);
      else select(uid, k);
      showList(k);
    };

    // ---- mission
    const overlay = new MissionOverlay(m, {
      id: "plan",
      group: "plan",
      lineColor: missionColor("plan"),
      editable: true,
      showHome: true,
      onSelect: (index, add, range) => pick("mission", index, add, range),
      onDrag: (index, lat, lon, phase) => {
        if (phase === "start") {
          showList("mission");
          return beginPointDrag(); // one undo step per drag
        }
        // Solved: waypoints joined to this one by locked legs follow it (mission/constraints.ts).
        const key = index === -1 ? "home" : uidIn("mission", index);
        if (key !== undefined) dragPoint(key, lat, lon);
        if (phase === "end") endPointDrag();
      },
      onDragCancel: endPointDrag,
      onContextMenu: (index, x, y) => {
        const s = planStore.get();
        const it = index === -1 ? s.home : s.items[index];
        if (it) setMenu({ x, y, lat: it.x, lon: it.y, index, kind: "mission" });
      },
      onInsert: (index, lat, lon) => {
        setMenu(null);
        const items = planStore.get().items;
        const next = items[index];
        // Previous waypoint on the leg (skipping non-positional items like DO_ commands).
        const prev = items.slice(0, index).reverse().find(isPositional);
        const wp = newWaypoint(lat, lon);
        if (next) {
          wp.frame = next.frame;
          wp.z = prev && prev.frame === next.frame ? (prev.z + next.z) / 2 : next.z;
        }
        insertItem(wp, index, "mission");
      },
    });

    // ---- fence
    const fenceOverlay = new FenceOverlay(m, {
      id: "planfence",
      group: "plan",
      editable: true,
      onSelect: (index, add, range) => pick("fence", index, add, range),
      onDrag: (index, lat, lon, phase) => {
        if (phase === "start") {
          showList("fence");
          return checkpoint("fence");
        }
        const uid = uidIn("fence", index);
        if (uid !== undefined) updateItem(uid, (it) => ({ ...it, x: lat, y: lon }), false, "fence");
      },
      onRadius: (index, radius, phase) => {
        if (phase === "start") {
          showList("fence");
          return checkpoint("fence");
        }
        const uid = uidIn("fence", index);
        // Through the column mapping, like every parameter edit (fence circle radius = P1).
        if (uid !== undefined) updateItem(uid, (it) => setField(it, "radius", radius, currentFamily()), false, "fence");
      },
      onInsert: (afterIndex, lat, lon) => {
        setMenu(null);
        const after = fenceStore.get().items[afterIndex];
        if (after?.poly !== undefined) addVertex(lat, lon, after.poly, isInclusion(after), after.uid);
      },
      onContextMenu: (index, x, y) => {
        const it = fenceStore.get().items[index];
        if (it) setMenu({ x, y, lat: it.x, lon: it.y, index, kind: "fence" });
      },
    });

    // ---- rally
    const rallyOverlay = new RallyOverlay(m, {
      editable: true,
      group: "plan",
      onSelect: (index, add, range) => pick("rally", index, add, range),
      onDrag: (index, lat, lon, phase) => {
        if (phase === "start") {
          showList("rally");
          return checkpoint("rally");
        }
        const uid = uidIn("rally", index);
        if (uid !== undefined) updateItem(uid, (it) => ({ ...it, x: lat, y: lon }), false, "rally");
      },
      onContextMenu: (index, x, y) => {
        const it = rallyStore.get().items[index];
        if (it) setMenu({ x, y, lat: it.x, lon: it.y, index, kind: "rally" });
      },
    });

    // ---- surveys: a corner drag is one undo step; a survey in the mission has its rows made again as it moves.
    const surveyOverlay = new SurveyOverlay(m, {
      id: "plan",
      editable: true,
      onDrag: (id, i, lat, lon, phase) => {
        if (phase === "start") {
          if (planModeStore.get() !== "survey") setPlanMode("survey");
          selectSurvey(id);
          return checkpoint("mission");
        }
        dragHandle(id, i, lat, wrapLon(lon));
        if (phase === "end") dropHandle();
      },
      onInsert: (id, after, lat, lon) => {
        setMenu(null);
        addCorner(id, lat, wrapLon(lon), after);
      },
      onContextMenu: (id, i, x, y) => {
        const v = getSurvey(id);
        const c = v && surveyHandles(v)[i];
        if (c) setMenu({ x, y, lat: c[0], lon: c[1], index: null, kind: null, corner: { survey: id, i } });
      },
    });
    const redrawSurveys = () => {
      const s = planStore.get();
      const draft = surveyDraftStore.get();
      const surveys = shownSurveys(s.surveys ?? [], draft);
      // Previews: surveys not in the mission (one in it is drawn as the mission's path), and one
      // dragged ahead of it.
      const paths = new Map<number, LatLonPair[]>();
      for (const v of surveys) if (v === draft || !inMission(v.id, s.items)) paths.set(v.id, pathOf(v, s).points);
      surveyOverlay.update(surveys, surveySelStore.get(), paths);
    };

    // ---- runways: an end dragged takes the waypoints held on the approach along, in one undo step.
    const runwayOverlay = new RunwayOverlay(m, "plan", {
      onDrag: (id, end, lat, lon, phase) => {
        if (phase === "start") {
          showList("runway");
          runwaySelStore.set(id);
          return beginPointDrag();
        }
        moveRunwayEnd(id, end, lat, lon, true);
        if (phase === "end") {
          endPointDrag();
          redrawRunways(); // the handle back on the end, where the locks stopped it
        }
      },
      onContextMenu: (id, end, x, y) => {
        const r = getRunway(id);
        runwaySelStore.set(id);
        if (r) setMenu({ x, y, lat: end === 0 ? r.lat : r.endLat, lon: end === 0 ? r.lon : r.endLon, index: null, kind: null, runway: id });
      },
    });
    const redrawRunways = () => {
      const { items } = planStore.get();
      runwayOverlay.update(getRunways(), (id) => heldPoints(id, items), runwayDrawingStore.get(), getSetting(RUNWAY_DIMS_KEY, false));
    };

    // ---- ground stations (Antenna LOS): dragged in GCS mode.
    const gcsOverlay = new GcsOverlay(m, { editable: true, onMove: (id, lat, lon) => updateGcsPoint(id, { lat, lon }) });
    const redrawGcs = () => gcsOverlay.update(gcsStore.get().points);

    // What plugins draw (SYSTEM > Plugins, the "map" permission).
    const pluginOverlay = new PluginOverlay(m);

    /** List positions of the selected items, for highlighting their markers. */
    const selIndexes = (k: MissionKind) => {
      const s = docStore(k).get();
      const sel = new Set(s.selection);
      return new Set(s.items.flatMap((x, i) => (sel.has(x.uid) ? [i] : [])));
    };
    const redrawMission = () => {
      overlay.update(planStore.get().home, planStore.get().items, selIndexes("mission"));
      overlay.lightLegs(litLegsStore.get().selected, litLegsStore.get().hovered); // as the waypoint table
    };
    const redrawFence = () => fenceOverlay.update(fenceStore.get().items, selIndexes("fence"));
    const redrawRally = () => {
      rallyOverlay.update(rallyStore.get().items, selIndexes("rally"));
      overlay.setRally(rallyStore.get().items);
    };

    // ---- box / lasso select: the points of every list inside the outline drawn.
    const area = new AreaSelect(m, {
      tool: () => plan.live.current.areaTool,
      enabled: () => !measure.measuring && gcsPickStore.get() === null && surveyPickStore.get() === null,
      onSelect: (outline, add) => {
        if (!outline.length) {
          if (!add) selectInside({}, false); // a click with the tool: clear the selection
          return;
        }
        // Each point's copies one world left and right too, as the map repeats.
        const inside = (lat: number, lon: number) =>
          [-360, 0, 360].some((w) => {
            const p = m.project([lon + w, lat]);
            return pointInPolygon([p.x, p.y] as Pt, outline);
          });
        // As the markers are drawn: mission items with a place, fence / rally points not at 0,0;
        // only lists whose layer is drawn (those being edited are, whatever their switch says).
        const uids: Partial<Record<MissionKind, number[]>> = {};
        for (const kind of ["mission", "fence", "rally"] as MissionKind[]) {
          if (hiddenNow.current.has(LIST_LAYER_IDS.plan[kind])) continue;
          const drawn = (it: MissionItem) => (kind === "mission" ? isPositional(it) : it.x !== 0 || it.y !== 0);
          uids[kind] = docStore(kind)
            .get()
            .items.filter((it) => drawn(it) && inside(it.x, it.y))
            .map((it) => it.uid);
        }
        selectInside(uids, add);
      },
    });
    areaRef.current = area;
    planLines.current = { mission: overlay, fence: fenceOverlay };
    overlay.setEmphasis(emphasis.current.mission);
    fenceOverlay.setEmphasis(emphasis.current.fence);
    redrawMission();
    redrawFence();
    redrawRally();
    redrawSurveys();
    redrawGcs();
    redrawRunways();
    // The Mission Graph's crosshair, as a point on the route.
    const cursorEl = m.getContainer().ownerDocument.createElement("div");
    cursorEl.className = "graph-cursor-marker lg-plan";
    const cursorMarker = new Marker({ element: cursorEl }).setLngLat([0, 0]);
    const showGraphCursor = () => {
      const p = graphCursorStore.get();
      if (p) cursorMarker.setLngLat([p.lon, p.lat]).addTo(m);
      else cursorMarker.remove();
    };
    showGraphCursor();
    const unsubs = [
      graphCursorStore.subscribe(showGraphCursor),
      planStore.subscribe(redrawMission),
      planStore.subscribe(redrawSurveys),
      planStore.subscribe(redrawRunways),
      runwayDrawingStore.subscribe(redrawRunways),
      subscribeSetting(RUNWAY_DIMS_KEY, redrawRunways),
      subscribeUnits(redrawRunways),
      surveySelStore.subscribe(redrawSurveys),
      surveyDraftStore.subscribe(redrawSurveys),
      litLegsStore.subscribe(() => overlay.lightLegs(litLegsStore.get().selected, litLegsStore.get().hovered)),
      fenceStore.subscribe(redrawFence),
      rallyStore.subscribe(redrawRally),
      gcsStore.subscribe(redrawGcs),
      planFitStore.subscribe(() => fitPlan()),
      overlayZoomStore.subscribe(() => {
        const z = overlayZoomStore.get();
        if (!z?.points.length) return;
        const b = new LngLatBounds();
        z.points.forEach(([lat, lon]) => b.extend([lon, lat]));
        m.fitBounds(b, { padding: 60, maxZoom: 17, duration: 300 });
      }),
    ];

    // Marker DOM events bubble into the map; clicks/drags on a marker must not add points.
    const onMarker = (e: MapMouseEvent) => (e.originalEvent.target as HTMLElement | null)?.closest?.(".maplibregl-marker") != null;
    /** The mission leg a click or hover is on (no tool but the waypoint's picked, not measuring),
     *  or null. */
    const legUnder = (e: MapMouseEvent) => {
      const { tool, areaTool } = plan.live.current;
      return (tool === null || tool === "waypoint") && runwayDrawingStore.get() === null && !measure.measuring && !areaTool && !onMarker(e)
        ? overlay.legAt(e.point)
        : null;
    };
    subs.push(
      m.on("click", (e: MapMouseEvent) => {
        setMenu(null);
        // While measuring, clicks add measure points (MeasureTool), not waypoints.
        if (onMarker(e) || measure.measuring) return;
        // Pick on map (PLAN > GCS): the ground station goes here, whatever the tool (a leg too).
        if (gcsPickStore.get() !== null) return placePicked(e.lngLat.lat, wrapLon(e.lngLat.lng));
        // So does a survey's center (PLAN > Survey).
        if (surveyPickStore.get() !== null) return placeSurveyCenter(e.lngLat.lat, wrapLon(e.lngLat.lng));
        // A click on a leg selects its two waypoints (home isn't a row to select), as in the table.
        const leg = legUnder(e);
        if (leg !== null) return selectLeg(leg, e.originalEvent.ctrlKey || e.originalEvent.metaKey);
        plan.click(e.lngLat.lat, wrapLon(e.lngLat.lng), () => surveyOverlay.surveyAt(e.point), true);
      }),
    );
    // A right-drag turned the map: no menu when it is let go.
    const rightDrag = rightDragGuard(m.getCanvasContainer());
    subs.push({ unsubscribe: rightDrag.dispose });
    subs.push(
      m.on("contextmenu", (e: MapMouseEvent) => {
        e.preventDefault();
        if (rightDrag.dragged(e.originalEvent)) return;
        if (onMarker(e)) return;
        const leg = overlay.legAt(e.point);
        setMenu({
          x: e.originalEvent.clientX,
          y: e.originalEvent.clientY,
          lat: e.lngLat.lat,
          lon: wrapLon(e.lngLat.lng),
          index: null,
          // On a leg: the mission's menu (its locks); else every list's "add here".
          kind: leg !== null ? "mission" : null,
          ...(leg !== null ? { leg } : {}),
        });
      }),
    );
    subs.push(
      m.on("mousemove", (e: MapMouseEvent) => {
        setCursor({ lat: e.lngLat.lat, lon: wrapLon(e.lngLat.lng), zoom: m.getZoom() });
        // A leg is clickable: the pointer instead of the map's grab hand (see .over-leg).
        m.getContainer().classList.toggle("over-leg", legUnder(e) !== null);
      }),
      m.on("mouseout", () => m.getContainer().classList.remove("over-leg")),
      m.on("movestart", () => setMenu(null)),
    );

    // Live vehicle position, as on Mission Planner's plan screen; moved every frame, smoothed
    // between telemetry messages as on the Flight Map (motion.ts).
    let vehicleMarker: Marker | null = null;
    let vehicleKey = "";
    let motion = new Motion();
    let motionSysid = -1;
    let shown = "";
    let raf = 0;
    const placeVehicle = () => {
      raf = vehicleMarker ? requestAnimationFrame(placeVehicle) : 0;
      const pose = motion.at(performance.now());
      if (!vehicleMarker || !pose) return;
      const at = `${pose.lon},${pose.lat},${pose.yaw}`;
      if (at === shown) return;
      shown = at;
      vehicleMarker.setLngLat([pose.lon, pose.lat]).setRotation(pose.yaw);
    };
    const unsubVehicle = vehicleStore.subscribe(() => {
      const v = vehicleStore.get();
      if (!v?.hasPosition) {
        vehicleMarker?.remove();
        vehicleMarker = null;
        return;
      }
      // Another vehicle selected: its own motion, not a fade from the last one's.
      if (v.sysid !== motionSysid) {
        motion = new Motion();
        motion.setRate(playbackRate(), performance.now());
        motionSysid = v.sysid;
      }
      motion.update(v, performance.now());
      if (!vehicleMarker || vehicleKey !== v.vehicleClass) {
        vehicleMarker?.remove();
        const el = m.getContainer().ownerDocument.createElement("div");
        el.className = "map-vehicle plan-vehicle";
        el.innerHTML = vehicleSvg(v.vehicleClass, "#ff2020");
        vehicleMarker = new Marker({ element: el, rotationAlignment: "map" }).setLngLat([v.lon, v.lat]).addTo(m);
        vehicleKey = v.vehicleClass;
        shown = "";
      }
      if (!raf) raf = requestAnimationFrame(placeVehicle);
    });
    // A log played fast carries the vehicle on at its pace; paused, it stays where drawn.
    const unsubRate = tlogStore.subscribe(() => motion.setRate(playbackRate(), performance.now()));

    return () => {
      unsubs.forEach((u) => u());
      subs.forEach((s) => s.unsubscribe());
      m.getContainer().classList.remove("over-leg");
      cursorMarker.remove();
      vehicleMarker?.remove();
      unsubVehicle();
      unsubRate();
      cancelAnimationFrame(raf);
      overlay.remove(); // ends a drag in progress (onDragCancel)
      runwayOverlay.remove();
      endPointDrag();
      fenceOverlay.remove();
      overlayLayer.remove();
      unsubMeasure();
      measure.remove();
      measureRef.current = null;
      rallyOverlay.remove();
      surveyDraftStore.set(null);
      surveyOverlay.remove();
      pluginOverlay.remove();
      gcsOverlay.remove();
      area.remove();
      areaRef.current = null;
      planLines.current = null;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [map]);

  /** Zoom to the whole plan: mission, geofence, rally points, survey areas and ground stations (the overlay files
   *  if there is none of those). */
  const fitPlan = () => {
    const b = new LngLatBounds();
    planPoints().forEach((p) => b.extend(p));
    if (b.isEmpty() || !mapRef.current) return;
    mapRef.current.fitBounds(b, { padding: 60, maxZoom: 17, duration: 300 });
  };

  /** The lists being edited: always drawn (their switches show why). */
  const editedLocked = Object.fromEntries(EDITED_LAYERS[mode].map((id) => [id, editedNote()]));
  return (
    <>
      <MapControls
        map={map}
        typeKey={typeKey}
        toolsClass={plan.toolsClass}
        layersTop={chrome.layersTop}
        tools={
          <>
            {chrome.tools}
            <PlanToolbar tools={plan} />
          </>
        }
        view={
          <>
            {chrome.view}
            <ViewButton
              label={t({ message: "Fit", context: "map button: zoom to fit" })}
              icon={<IconFit />}
              onClick={fitPlan}
              title={t`Fit: zoom to show the whole plan (mission, geofence, rally points, survey areas, runways, ground stations)`}
            />
          </>
        }
        layers={
          <>
            <LayersSection title={t({ message: "Plan", context: "map layers section: the plan's lists" })}>
              <DataLayerToggles defs={PLAN_LAYERS} hidden={layers.hidden} onToggle={layers.toggle} locked={editedLocked} />
            </LayersSection>
            <LayersSection title={t`On vehicle`}>
              <DataLayerToggles defs={VEHICLE_LAYERS} hidden={layers.hidden} onToggle={layers.toggle} />
            </LayersSection>
            <LayersSection title={t`On this map`}>
              <DataLayerToggles defs={OTHER_LAYERS} hidden={layers.hidden} onToggle={layers.toggle} locked={editedLocked} />
              <ExpectedPathSwitch />
            </LayersSection>
          </>
        }
      >
        <SelectionChips />
        <ListsLegend state={lists} />
      </MapControls>
      <ExpectedPathLayer map={map} mode="plan" />
      <CursorReadout map={map} pos={cursor} decimals={7} />
      {menu && (
        <PlanMenu menu={menu} tools={plan} container={containerRef.current} onClose={() => setMenu(null)}>
          <MeasureMenuItems tool={measureRef.current} state={measuring} lat={menu.lat} lon={menu.lon} done={() => setMenu(null)} />
          <JumpToMenuItem onOpen={() => setJumpOpen(true)} done={() => setMenu(null)} />
          <SimStartMenuItem lat={menu.lat} lon={menu.lon} layer={hiddenKey} done={() => setMenu(null)} />
        </PlanMenu>
      )}
      {jumpOpen && (
        <JumpToDialog
          doc={containerRef.current?.ownerDocument ?? document}
          onJump={(t) => mapRef.current && jumpMap(mapRef.current, t)}
          onClose={() => setJumpOpen(false)}
          returnFocus={() => mapRef.current?.getCanvas()}
        />
      )}
    </>
  );
}
