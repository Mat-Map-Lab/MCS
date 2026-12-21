// PLAN map. Shows the mission, the geofence and the rally points together; only the list picked
// with the Mission / Fence / Rally switch is editable (the others are drawn faded and clicks go
// through them). Mission: click adds a waypoint. Fence: pick a shape in the toolbar, then click
// (a polygon gets a corner per click until Finish / Esc); drag corners, circle centers and radius
// handles; ⊕ on an edge inserts a corner. Rally: click adds a rally point. Right-click for menus.
// Mission: click a leg to select its two waypoints (Ctrl: add them), as in the table; right-click
// a waypoint or a leg to lock / unlock what the table's padlocks do.
// Selecting (shared with the Mission panel's table): click a marker, Ctrl+click adds / removes one, and
// the Box / Lasso tools (or Shift+drag for a box) select every point inside what is drawn.
import { type ReactNode, useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { LngLatBounds, type Map as MlMap, type MapMouseEvent, Marker } from "maplibre-gl";
import { PHONE } from "../../core/platform";
import { getSetting, useSetting } from "../../core/settings";
import { useStore, useThrottledStore } from "../../core/store";
import { vehicleStore } from "../../core/telemetry";
import { playbackRate, tlogStore } from "../../core/tlog";
import type { MissionItem, MissionKind } from "../../core/types";
import { isPositional, setField } from "../../mission/catalog";
import { fenceShapes } from "../../mission/fence";
import { missionPath, nextLegs } from "../../mission/geo";
import { greatCirclePath, unwrapLon, wrapLon } from "../../mission/greatCircle";
import {
  CMD,
  type LockAttr,
  type PlanMode,
  editsNoList,
  type RowKey,
  addCircle,
  addItem,
  addVertex,
  beginPointDrag,
  checkpoint,
  dragPoint,
  endPointDrag,
  currentFamily,
  docStore,
  fenceStore,
  hasAltitude,
  insertItem,
  isCircle,
  isInclusion,
  isVertex,
  legTouchesSurvey,
  locksOf,
  newPolygonId,
  newRallyPoint,
  newWaypoint,
  planFitStore,
  planModeStore,
  firstSeq,
  graphCursorStore,
  litLegsStore,
  planStore,
  rallyStore,
  removeItem,
  removeItems,
  removePolygon,
  select,
  selectRange,
  selectMany,
  selectedUids,
  setFenceType,
  placeHome,
  setLock,
  setPolygonInclusion,
  setReturnPoint,
  toggleSelect,
  updateItem,
  usePlanFamily,
  usePlanMode,
} from "../../mission/planStore";
import { useGroundCheck } from "../../mission/groundCheck";
import { GroundMarkers } from "../map/groundMarks";
import { circleRing } from "../../mission/radii";
import { createBaseMap, useMapTypeSync } from "../map/baseMap";
import {
  DataLayerToggles,
  IconBox,
  IconCircle,
  IconFit,
  IconLasso,
  IconMore,
  IconPolygon,
  IconAntenna,
  IconRally,
  IconReturn,
  IconSurvey,
  IconWaypoint,
  LayersSection,
  MapControls,
  ToolButton,
  ViewButton,
  useDataLayers,
} from "../map/MapControls";
import type { DataLayer } from "../map/dataLayers";
import { FenceOverlay, RallyOverlay } from "../map/fenceOverlay";
import { PluginOverlay } from "../map/pluginOverlay";
import { MissionOverlay } from "../map/missionOverlay";
import { OverlayLayer } from "../map/overlayLayer";
import { MeasureTool } from "../map/measure";
import { MeasureMenuItems } from "../map/MeasureMenuItems";
import { useMenuDismiss } from "../map/useMenuDismiss";
import { overlayStore, overlayZoomStore, shapePoints } from "../../mission/overlays";
import { gcsStore } from "../../mission/gcs";
import { addGcsPoint, gcsPickStore, placePicked, updateGcsPoint } from "../../mission/gcsEdit";
import { GcsOverlay } from "../map/gcsOverlay";
import type { LatLonPair } from "../../mission/survey";
import {
  addCorner,
  getSurvey,
  getSurveys,
  inMission,
  moveCorner,
  newSurvey,
  pathOf,
  removeCorner,
  selectSurvey,
  surveyDrawingStore,
  surveySelStore,
} from "../../mission/surveyStore";
import { SurveyOverlay } from "../map/surveyOverlay";
import { vehicleSvg } from "../map/vehicleIcon";
import { Motion } from "../map/motion";
import { type CursorPos, CursorReadout } from "../map/CursorReadout";
import { JumpToDialog, JumpToMenuItem, jumpMap } from "../map/JumpTo";
import { type AreaTool, AreaSelect, type Pt, pointInPolygon } from "../map/areaSelect";

interface Menu {
  x: number;
  y: number;
  lat: number;
  lon: number;
  /** Item index under the cursor (-1 = home), or null for empty map. */
  index: number | null;
  /** Which list the item under the cursor belongs to. */
  /** Which list the item under the cursor belongs to; null in Overlay mode (only measuring). */
  kind: MissionKind | null;
  /** Mission: the leg under the cursor, as the index of the item it goes to (its locks are on
   *  that item's row, as in the table). */
  leg?: number;
  /** Survey mode: the survey corner right-clicked. */
  corner?: { survey: number; i: number };
}

/** What a click on the map adds in Fence mode. */
type FenceTool = "polyIn" | "polyOut" | "circleIn" | "circleOut" | "return";
const FENCE_TOOLS: { id: FenceTool; label: string; icon: ReactNode; title: string }[] = [
  {
    id: "polyIn",
    label: "Inclusion",
    icon: <IconPolygon />,
    title: "Polygon the vehicle must stay inside: click the map for each corner, then Finish (or Esc)",
  },
  {
    id: "polyOut",
    label: "Exclusion",
    icon: <IconPolygon crossed />,
    title: "Polygon the vehicle must stay out of: click the map for each corner, then Finish (or Esc)",
  },
  {
    id: "circleIn",
    label: "Incl. circle",
    icon: <IconCircle />,
    title: "Circle the vehicle must stay inside: click the center (radius from the Circle radius default; drag its handle to change)",
  },
  { id: "circleOut", label: "Excl. circle", icon: <IconCircle crossed />, title: "Circle the vehicle must stay out of: click the center" },
  { id: "return", label: "Return", icon: <IconReturn />, title: "Fence return point (ArduPlane flies here after a breach): click to place / move it" },
];

/** What the PLAN map draws that its Layers panel can hide (dataLayers.ts); the list being edited
 *  is always drawn. */
const PLAN_LAYERS: DataLayer[] = [
  { id: "mission", label: "Mission", layers: ["plan-radii", "plan-lit", "plan-locked", "plan-path", "plan-jumps"] },
  { id: "fence", label: "Geofence", layers: ["planfence-"] },
  { id: "rally", label: "Rally points" },
  { id: "survey", label: "Survey areas", layers: ["plan-survey-"] },
  { id: "kml", label: "Overlays", layers: ["kml-overlays-"], title: "The overlay files (Overlay)" },
  { id: "gcs", label: "Ground stations", title: "The plan's ground stations for Antenna LOS (GCS); home's is home" },
  { id: "plugins", label: "Plugin drawings", layers: ["plugin-overlay-"], title: "What plugins with the map permission draw (SETTINGS > Plugins)" },
];
/** The data layers each PLAN mode edits (a survey makes mission items). */
const EDITED_LAYERS: Record<PlanMode, string[]> = {
  mission: ["mission"],
  fence: ["fence"],
  rally: ["rally"],
  survey: ["survey", "mission"],
  overlay: ["kml"],
  gcs: ["gcs"],
};
const EDITED_NOTE = "Being edited: pick another list (Mission, Fence, Rally…) to hide it";

export function PlanMapPanel() {
  const containerRef = useRef<HTMLDivElement>(null);
  const mapRef = useRef<MlMap | null>(null);
  const [map, setMap] = useState<MlMap | null>(null);
  const mode = usePlanMode();
  const [clickAdds, setClickAdds] = useSetting("plan.clickAdds", true);
  const [fenceTool, setFenceTool] = useSetting<FenceTool>("plan.fenceTool", "polyIn");
  /** The fence polygon new clicks add corners to (null = the next click starts a new one). */
  const [drawing, setDrawing] = useState<number | null>(null);
  const fence = useStore(fenceStore);
  const drawingCorners = drawing === null ? 0 : fence.items.filter((i) => i.poly === drawing).length;
  /** Box / Lasso select tool (not remembered: with one picked, a click on the map adds nothing). */
  const [areaTool, setAreaTool] = useState<AreaTool | null>(null);
  // The web planner on a phone: the tools bar shows one row (Click adds); the select tools open
  // with "More" (folded away to keep the map clear).
  const [toolsOpen, setToolsOpen] = useState(false);
  const layers = useDataLayers(map, PLAN_LAYERS, "plan.hidden", EDITED_LAYERS[mode]);
  // Home is a ground station too: shown while they are edited, the mission hidden or not.
  useEffect(() => {
    if (!map) return;
    const el = map.getContainer();
    el.classList.toggle("editing-gcs", mode === "gcs");
    return () => el.classList.remove("editing-gcs");
  }, [map, mode]);
  const areaRef = useRef<AreaSelect | null>(null);
  // Event handlers registered once read the latest values through refs.
  const live = useRef({ clickAdds, fenceTool, drawing, areaTool });
  live.current = { clickAdds, fenceTool, drawing, areaTool };
  /** Pick up an add tool (Fence: which shape; undefined: this mode's one) or put it down (null).
   *  Picking one puts Box / Lasso down. */
  const pickAddTool = (tool: FenceTool | null | undefined) => {
    if (tool === null) return setClickAdds(false);
    if (tool) setFenceTool(tool);
    setAreaTool(null);
    setClickAdds(true);
  };
  const [menu, setMenu] = useState<Menu | null>(null);
  /** The "Jump to" window is open (right-click menu). */
  const [jumpOpen, setJumpOpen] = useState(false);
  const [cursor, setCursor] = useState<CursorPos | null>(null);
  // Measure distance (right-click menu); its state decides the menu items.
  const measureRef = useRef<MeasureTool | null>(null);
  const [measuring, setMeasuring] = useState({ measuring: false, shown: false });
  useMapTypeSync(map);

  /** The survey new clicks add corners to (Survey mode; shared with the Survey editor's "Add corners"). */
  const surveyDrawing = useStore(surveyDrawingStore);
  // A polygon being drawn ends when the tool or mode changes, or it disappears (undo, delete).
  useEffect(() => setDrawing(null), [fenceTool, mode]);
  useEffect(() => {
    if (mode !== "survey") surveyDrawingStore.set(null);
  }, [mode]);
  useEffect(() => {
    if (drawing !== null && drawingCorners === 0) setDrawing(null);
  }, [drawing, drawingCorners]);
  useMenuDismiss(menu !== null, () => setMenu(null), containerRef);

  // The mission against the ground (as the mission table marks it): a "!" at each leg's or loiter
  // circle's lowest point too close to the ground or into it; click selects the waypoint.
  const missionPlan = useThrottledStore(planStore, 100);
  /** Corners of the survey area being drawn (from the throttled snapshot, like the rest of this panel). */
  const surveyDrawingCorners = missionPlan.surveys?.find((v) => v.id === surveyDrawing)?.area.length ?? 0;
  const { family } = usePlanFamily();
  const rallyPlan = useThrottledStore(rallyStore, 100);
  const { marks: groundMarks } = useGroundCheck(missionPlan.home, missionPlan.items, family, firstSeq(), true, rallyPlan.items);
  const groundMarkers = useRef<GroundMarkers | null>(null);
  useEffect(() => {
    if (!map) return;
    // The waypoint the mark was drawn for; nothing if it has been deleted since.
    const g = new GroundMarkers(map, (uid) => {
      if (planStore.get().items.some((it) => it.uid === uid)) select(uid, "mission");
    });
    groundMarkers.current = g;
    // Clicks on them select a waypoint: only while the mission is being edited.
    const onMode = () => g.setActive(planModeStore.get() === "mission");
    onMode();
    const unsub = planModeStore.subscribe(onMode);
    return () => {
      unsub();
      g.remove();
      groundMarkers.current = null;
    };
  }, [map]);
  useEffect(() => groundMarkers.current?.set(groundMarks, missionPlan.items, (i) => String(i + 1)), [groundMarks, missionPlan.items, map]);

  // The select tools: crosshair cursor while one is picked; off in Overlay and GCS mode; Esc puts it down.
  useEffect(() => areaRef.current?.setTool(areaTool), [areaTool]);
  useEffect(() => {
    if (editsNoList(mode)) setAreaTool(null);
  }, [mode]);
  // Pick on map (PLAN > GCS): the next click places the ground station; a crosshair meanwhile, Esc
  // cancels. The tools that take clicks are put down first (a measurement drawn stays), so the
  // click reaches the pick.
  const gcsPicking = useStore(gcsPickStore);
  useEffect(() => {
    const m = mapRef.current;
    if (gcsPicking === null || !m) return;
    measureRef.current?.finish();
    setAreaTool(null);
    const el = m.getCanvasContainer();
    el.style.cursor = "crosshair";
    const win = el.ownerDocument.defaultView ?? window;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") gcsPickStore.set(null);
    };
    win.addEventListener("keydown", onKey);
    return () => {
      el.style.cursor = "";
      win.removeEventListener("keydown", onKey);
    };
  }, [gcsPicking, map]);
  useEffect(() => {
    if (areaTool === null) return;
    const win = containerRef.current?.ownerDocument.defaultView ?? window;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") setAreaTool(null);
    };
    win.addEventListener("keydown", onKey);
    return () => win.removeEventListener("keydown", onKey);
  }, [areaTool]);

  // Esc / Enter finish the polygon (fence) or the survey area.
  useEffect(() => {
    if (drawing === null && surveyDrawing === null) return;
    const win = containerRef.current?.ownerDocument.defaultView ?? window;
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Escape" && e.key !== "Enter") return;
      setDrawing(null);
      surveyDrawingStore.set(null);
    };
    win.addEventListener("keydown", onKey);
    return () => win.removeEventListener("keydown", onKey);
  }, [drawing, surveyDrawing]);

  useEffect(() => {
    const m = createBaseMap(containerRef.current!, "plan.view");
    mapRef.current = m;
    setMap(m);
    // KML overlays first, so they are drawn under the mission, fence and rally points.
    const overlayLayer = new OverlayLayer(m);
    const measure = new MeasureTool(m, "plan");
    measureRef.current = measure;
    const unsubMeasure = measure.state.subscribe(() => setMeasuring(measure.state.get()));
    const editing = (k: MissionKind) => planModeStore.get() === k;
    const uidIn = (k: MissionKind, index: number) => docStore(k).get().items[index]?.uid;
    /** A marker clicked: select it, with Ctrl add it to the selection (or take it out), with
     *  Shift select the run from the last clicked one (Ctrl+Shift: add the run), like the table. */
    const pick = (k: MissionKind, index: number, add: boolean, range: boolean) => {
      const uid = uidIn(k, index);
      if (uid === undefined) return;
      if (range) selectRange(uid, add, k);
      else if (add) toggleSelect(uid, k);
      else select(uid, k);
    };

    // ---- mission
    const overlay = new MissionOverlay(m, {
      id: "plan",
      editable: editing("mission"),
      showHome: true,
      onSelect: (index, add, range) => pick("mission", index, add, range),
      onDrag: (index, lat, lon, phase) => {
        if (phase === "start") return beginPointDrag(); // one undo step per drag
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
      editable: editing("fence"),
      onSelect: (index, add, range) => pick("fence", index, add, range),
      onDrag: (index, lat, lon, phase) => {
        if (phase === "start") return checkpoint("fence");
        const uid = uidIn("fence", index);
        if (uid !== undefined) updateItem(uid, (it) => ({ ...it, x: lat, y: lon }), false, "fence");
      },
      onRadius: (index, radius, phase) => {
        if (phase === "start") return checkpoint("fence");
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
      editable: editing("rally"),
      onSelect: (index, add, range) => pick("rally", index, add, range),
      onDrag: (index, lat, lon, phase) => {
        if (phase === "start") return checkpoint("rally");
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
      editable: planModeStore.get() === "survey",
      onDrag: (id, i, lat, lon, phase) => {
        if (phase === "start") return checkpoint("mission");
        moveCorner(id, i, lat, wrapLon(lon), { record: false });
      },
      onInsert: (id, after, lat, lon) => {
        setMenu(null);
        addCorner(id, lat, wrapLon(lon), after);
      },
      onContextMenu: (id, i, x, y) => {
        const c = getSurvey(id)?.area[i];
        if (c) setMenu({ x, y, lat: c[0], lon: c[1], index: null, kind: null, corner: { survey: id, i } });
      },
    });
    const redrawSurveys = () => {
      const s = planStore.get();
      const surveys = s.surveys ?? [];
      // Previews: surveys not in the mission (one in it is drawn as the mission's path).
      const paths = new Map<number, LatLonPair[]>();
      for (const v of surveys) if (!inMission(v.id, s.items)) paths.set(v.id, pathOf(v, s).points);
      surveyOverlay.update(surveys, surveySelStore.get(), paths);
    };

    // ---- ground stations (Antenna LOS): dragged in GCS mode.
    const gcsOverlay = new GcsOverlay(m, { editable: planModeStore.get() === "gcs", onMove: (id, lat, lon) => updateGcsPoint(id, { lat, lon }) });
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

    // ---- box / lasso select: the points of the list being edited inside the outline drawn.
    const area = new AreaSelect(m, {
      tool: () => live.current.areaTool,
      enabled: () => !editsNoList(planModeStore.get()) && planModeStore.get() !== "survey" && !measure.measuring && gcsPickStore.get() === null,
      onSelect: (outline, add) => {
        const kind = planModeStore.get();
        if (editsNoList(kind) || kind === "survey") return;
        if (!outline.length) {
          if (!add) select(null, kind); // a click with the tool: clear the selection
          return;
        }
        // Each point's copies one world left and right too, as the map repeats.
        const inside = (lat: number, lon: number) =>
          [-360, 0, 360].some((w) => {
            const p = m.project([lon + w, lat]);
            return pointInPolygon([p.x, p.y] as Pt, outline);
          });
        // As the markers are drawn: mission items with a place, fence / rally points not at 0,0.
        const shown = (it: MissionItem) => (kind === "mission" ? isPositional(it) : it.x !== 0 || it.y !== 0);
        const uids = docStore(kind)
          .get()
          .items.filter((it) => shown(it) && inside(it.x, it.y))
          .map((it) => it.uid);
        selectMany(uids, add, kind);
      },
    });
    areaRef.current = area;
    const onMode = () => {
      overlay.setEditable(editing("mission"));
      fenceOverlay.setEditable(editing("fence"));
      rallyOverlay.setEditable(editing("rally"));
      surveyOverlay.setEditable(planModeStore.get() === "survey");
      gcsOverlay.setEditable(planModeStore.get() === "gcs");
      redrawFence();
      redrawSurveys();
    };
    redrawMission();
    redrawFence();
    redrawRally();
    redrawSurveys();
    redrawGcs();
    // The Mission Graph's crosshair, as a point on the route.
    const cursorEl = document.createElement("div");
    cursorEl.className = "graph-cursor-marker";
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
      surveySelStore.subscribe(redrawSurveys),
      litLegsStore.subscribe(() => overlay.lightLegs(litLegsStore.get().selected, litLegsStore.get().hovered)),
      fenceStore.subscribe(redrawFence),
      rallyStore.subscribe(redrawRally),
      gcsStore.subscribe(redrawGcs),
      planModeStore.subscribe(onMode),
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
    /** The mission leg a click or hover is on (Mission mode, not measuring), or null. */
    const legUnder = (e: MapMouseEvent) =>
      planModeStore.get() === "mission" && !measure.measuring && !live.current.areaTool && !onMarker(e) ? overlay.legAt(e.point) : null;
    m.on("click", (e: MapMouseEvent) => {
      setMenu(null);
      // While measuring, clicks add measure points (MeasureTool), not waypoints.
      if (onMarker(e) || measure.measuring) return;
      // Pick on map (PLAN > GCS): the ground station goes here, whatever the tool (a leg too).
      if (gcsPickStore.get() !== null) return placePicked(e.lngLat.lat, wrapLon(e.lngLat.lng));
      // A click on a leg selects its two waypoints (home isn't a row to select), as in the table.
      const leg = legUnder(e);
      if (leg !== null) {
        const s = planStore.get();
        const path = missionPath(s.home, s.items);
        const k = path.findIndex((p) => p.index === leg);
        const ends = path
          .slice(Math.max(0, k - 1), k + 1)
          .filter((p) => p.index >= 0)
          .map((p) => s.items[p.index].uid);
        selectMany(ends, e.originalEvent.ctrlKey || e.originalEvent.metaKey, "mission");
        return;
      }
      const lat = e.lngLat.lat;
      const lon = wrapLon(e.lngLat.lng);
      const kind = planModeStore.get();
      // Survey: a click adds a corner to the area being drawn (asked for: even with Click adds
      // off), selects the survey clicked, or starts a new one.
      if (kind === "survey") return surveyClick(lat, lon, surveyOverlay.surveyAt(e.point));
      if (!live.current.clickAdds) return;
      if (kind === "overlay") return; // overlays are reference lines: nothing to add
      if (kind === "gcs") return void addGcsPoint(lat, lon);
      if (kind === "mission") addItem(newWaypoint(lat, lon), true, "mission");
      else if (kind === "rally") addItem(newRallyPoint(lat, lon), true, "rally");
      else fenceClick(lat, lon);
    });
    m.on("contextmenu", (e: MapMouseEvent) => {
      e.preventDefault();
      const kind = planModeStore.get();
      if (onMarker(e)) return;
      const leg = kind === "mission" ? overlay.legAt(e.point) : null;
      setMenu({
        x: e.originalEvent.clientX,
        y: e.originalEvent.clientY,
        lat: e.lngLat.lat,
        lon: wrapLon(e.lngLat.lng),
        index: null,
        kind: editsNoList(kind) || kind === "survey" ? null : kind,
        ...(leg !== null ? { leg } : {}),
      });
    });
    m.on("mousemove", (e: MapMouseEvent) => {
      setCursor({ lat: e.lngLat.lat, lon: wrapLon(e.lngLat.lng), zoom: m.getZoom() });
      // A leg is clickable: the pointer instead of the map's grab hand (see .over-leg).
      m.getContainer().classList.toggle("over-leg", legUnder(e) !== null);
    });
    m.on("mouseout", () => m.getContainer().classList.remove("over-leg"));
    m.on("movestart", () => setMenu(null));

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
        const el = document.createElement("div");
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
      cursorMarker.remove();
      unsubVehicle();
      unsubRate();
      cancelAnimationFrame(raf);
      overlay.remove(); // ends a drag in progress (onDragCancel)
      fenceOverlay.remove();
      overlayLayer.remove();
      unsubMeasure();
      measure.remove();
      measureRef.current = null;
      rallyOverlay.remove();
      surveyOverlay.remove();
      pluginOverlay.remove();
      gcsOverlay.remove();
      area.remove();
      areaRef.current = null;
      m.remove();
      mapRef.current = null;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  /** A click in Fence mode, with the current tool. */
  function fenceClick(lat: number, lon: number, tool: FenceTool = live.current.fenceTool) {
    if (tool === "polyIn" || tool === "polyOut") {
      // While a polygon is being drawn, a click adds a corner to it and keeps its kind: one
      // started (or reopened) from the right-click menu may differ from the toolbar tool. The
      // tool only decides the kind of a new polygon.
      let poly = live.current.drawing;
      const current = poly === null ? undefined : fenceStore.get().items.find((i) => i.poly === poly);
      const inclusion = current ? isInclusion(current) : tool === "polyIn";
      if (poly === null || !current) {
        poly = newPolygonId();
        setDrawing(poly);
        live.current.drawing = poly;
      }
      addVertex(lat, lon, poly, inclusion);
    } else if (tool === "circleIn" || tool === "circleOut") {
      addCircle(lat, lon, getSetting("plan.defaultFenceRadius", 100), tool === "circleIn");
    } else setReturnPoint(lat, lon);
  }

  /** A click in Survey mode: a corner for the area being drawn; else select the survey clicked;
   *  else (Click adds) start a new survey there. */
  function surveyClick(lat: number, lon: number, under: number | null) {
    const drawingId = surveyDrawingStore.get();
    if (drawingId !== null && getSurvey(drawingId)) return addCorner(drawingId, lat, lon);
    if (under !== null) return selectSurvey(under);
    if (!live.current.clickAdds) return;
    surveyDrawingStore.set(newSurvey([[lat, lon]]));
  }

  /** Zoom to what is being edited (or everything planned, if that list is empty). */
  const fitPlan = () => {
    const b = new LngLatBounds();
    const add = (lon: number, lat: number) => b.extend([lon, lat]);
    const addKind = (k: PlanMode) => {
      if (k === "survey") {
        // Every area's longitudes continuous with the first corner's (areas across 180° stay small).
        const ref = getSurveys().find((v) => v.area.length)?.area[0][1] ?? 0;
        getSurveys().forEach((v) => v.area.forEach(([lat, lon]) => add(unwrapLon(ref, lon), lat)));
        return;
      }
      if (k === "gcs") {
        const s = planStore.get();
        if (gcsStore.get().home && s.home && (s.home.x !== 0 || s.home.y !== 0)) add(s.home.y, s.home.x);
        gcsStore.get().points.forEach((p) => add(p.lon, p.lat));
        return;
      }
      if (k === "overlay") {
        overlayStore
          .get()
          .filter((o) => o.visible)
          .forEach((o) => shapePoints(o.shapes).forEach(([lat, lon]) => add(lon, lat)));
        return;
      }
      if (k === "mission") {
        const s = planStore.get();
        const pts = missionPath(s.home, s.items);
        if (pts.length) greatCirclePath(pts.map((p) => [p.lon, p.lat])).forEach(([lon, lat]) => add(lon, lat));
      } else if (k === "fence") {
        const f = fenceShapes(fenceStore.get().items);
        f.polygons.forEach((p) => p.vertices.forEach((v) => add(v.lon, v.lat)));
        f.circles.forEach((c) => circleRing(c.lat, c.lon, c.radius, "cw", 16).forEach(([lon, lat]) => add(lon, lat)));
        if (f.returnPoint) add(f.returnPoint.lon, f.returnPoint.lat);
      } else rallyStore.get().items.forEach((it) => add(it.y, it.x));
    };
    // From the store, not the render's `mode`: also called from the map effect's subscription.
    addKind(planModeStore.get());
    if (b.isEmpty()) (["mission", "fence", "rally"] as MissionKind[]).forEach(addKind);
    if (b.isEmpty() || !mapRef.current) return;
    mapRef.current.fitBounds(b, { padding: 60, maxZoom: 17, duration: 300 });
  };

  const menuAction = (fn: () => void) => {
    fn();
    setMenu(null);
  };
  const menuItem = menu && menu.kind && menu.index !== null && menu.index >= 0 ? docStore(menu.kind).get().items[menu.index] : undefined;
  /** The selected items of the list the menu is for (offered for deletion when 2 or more). */
  const menuSel = menu?.kind ? selectedUids(docStore(menu.kind).get()) : [];
  const otherCircle = (c: number) => (c === CMD.CIRCLE_IN ? CMD.CIRCLE_OUT : CMD.CIRCLE_IN);

  /** A lock toggle for the menu, as the table's padlock: on a selected row it locks / unlocks
   *  every selected row. Shows ✓ when the clicked row has it locked. */
  const lockToggle = (index: number, attr: LockAttr, label: string, disabled?: string) => {
    const s = planStore.get();
    const it = s.items[index];
    if (!it) return null;
    const on = locksOf(it).includes(attr);
    const sel = selectedUids(s);
    const rows: RowKey[] = sel.length > 1 && sel.includes(it.uid) ? sel : [it.uid];
    return (
      <button key={attr} disabled={!!disabled} title={disabled} onClick={() => menuAction(() => setLock(rows, attr, !on))}>
        <span className="menu-check">{on ? "✓" : ""}</span>
        Lock {label}
        {rows.length > 1 ? ` (${rows.length} selected)` : ""}
      </button>
    );
  };
  /** The leg menu.leg's two ends ("3 → 4", H = home) and why its climb angle can't be locked
   *  (altitude frames that can't be compared, a leg that follows the ground), if it can't. */
  const menuLeg = (() => {
    if (menu?.kind !== "mission" || menu.leg === undefined) return null;
    const s = planStore.get();
    // A survey's legs, and those into and out of it, are made from its settings: nothing to lock.
    if (legTouchesSurvey(s.items, menu.leg)) return null;
    const path = missionPath(s.home, s.items);
    const k = path.findIndex((p) => p.index === menu.leg);
    if (k < 1) return null;
    const from = path[k - 1].index;
    const legs = nextLegs(s.home, s.items);
    const leg = from === -1 ? legs.home : legs.items[from];
    return {
      name: `${from === -1 ? "H" : from + 1} → ${menu.leg + 1}`,
      end: menu.leg,
      noAoc: leg?.terrain
        ? "This leg follows the ground (a Terrain end): its climb angle can't be locked"
        : leg?.aoc == null
          ? "Can't compare these altitude frames"
          : undefined,
    };
  })();
  return (
    <div className="map-panel">
      <div ref={containerRef} className="map-canvas" />
      <MapControls
        map={map}
        toolsClass={PHONE && !toolsOpen ? "collapsed" : ""}
        tools={
          <>
            {/* The add tool: on, a left-click on the map adds one (the setting plan.clickAdds). Box or
                Lasso picked up takes the click instead, so then it isn't shown on. In Fence mode the
                shapes are the add tools. */}
            {(mode === "mission" || mode === "rally" || mode === "survey" || mode === "gcs") && (
              <ToolButton
                icon={mode === "mission" ? <IconWaypoint /> : mode === "rally" ? <IconRally /> : mode === "gcs" ? <IconAntenna /> : <IconSurvey />}
                label={mode === "mission" ? "Waypoint" : mode === "rally" ? "Rally point" : mode === "gcs" ? "GCS" : "Survey area"}
                active={clickAdds && !areaTool}
                onClick={() => pickAddTool(clickAdds && !areaTool ? null : undefined)}
                title={`${mode === "mission" ? "Waypoint tool: a click on the map adds a waypoint at the end of the mission" : mode === "rally" ? "Rally point tool: a click on the map adds a rally point" : mode === "gcs" ? "Ground station tool: a click on the map adds another crew's ground station (Antenna LOS); drag one to move it" : "Survey area tool: click the map for each corner, then Finish; a click on an area selects it"}. Click again to put it down.`}
              />
            )}
            {mode === "survey" && surveyDrawing !== null && (
              <span className="drawing-status">
                {surveyDrawingCorners} corner{surveyDrawingCorners === 1 ? "" : "s"}
                {surveyDrawingCorners < 3 && " (needs 3+)"}
                <button onClick={() => surveyDrawingStore.set(null)} title="Finish this survey area (Esc); drag its corners to change it">
                  Finish
                </button>
              </span>
            )}
            {mode === "fence" && (
              <div className="fence-tools" role="radiogroup" aria-label="Fence shape">
                {FENCE_TOOLS.map((t) => {
                  const on = clickAdds && !areaTool && fenceTool === t.id;
                  return (
                    <ToolButton
                      key={t.id}
                      icon={t.icon}
                      label={t.label}
                      active={on}
                      className={t.id.endsWith("Out") ? "excl" : t.id === "return" ? "" : "incl"}
                      title={`${t.title}. Click again to put the tool down.`}
                      onClick={() => pickAddTool(on ? null : t.id)}
                    />
                  );
                })}
              </div>
            )}
            {mode === "fence" && drawing !== null && (
              <span className="drawing-status">
                {drawingCorners} corner{drawingCorners === 1 ? "" : "s"}
                {drawingCorners < 3 && " (needs 3+)"}
                <button onClick={() => setDrawing(null)} title="Finish this polygon (Esc); the next click starts a new one">
                  Finish
                </button>
              </span>
            )}
            {!editsNoList(mode) && mode !== "survey" && (
              <div className="area-tools" role="group" aria-label="Select on the map">
                <ToolButton
                  icon={<IconBox />}
                  label="Box"
                  active={areaTool === "box"}
                  onClick={() => setAreaTool(areaTool === "box" ? null : "box")}
                  title="Box select: drag a rectangle to select the points inside it (hold Ctrl to add to the selection). Shift+drag does this without picking the tool. Esc puts the tool down."
                />
                <ToolButton
                  icon={<IconLasso />}
                  label="Lasso"
                  active={areaTool === "lasso"}
                  onClick={() => setAreaTool(areaTool === "lasso" ? null : "lasso")}
                  title="Lasso select: draw a loop around the points to select (hold Ctrl to add to the selection). Esc puts the tool down."
                />
              </div>
            )}
            {PHONE && !editsNoList(mode) && mode !== "survey" && (
              <ToolButton
                icon={<IconMore />}
                label={toolsOpen ? "Less" : "More"}
                active={toolsOpen}
                className="tools-toggle"
                onClick={() => {
                  // Less hides Box and Lasso: one left picked up would act with no button to put it down.
                  if (toolsOpen) setAreaTool(null);
                  setToolsOpen(!toolsOpen);
                }}
                title={toolsOpen ? "Hide the select tools" : "Box and Lasso select"}
              />
            )}
          </>
        }
        view={
          <ViewButton
            label="Fit"
            icon={<IconFit />}
            onClick={fitPlan}
            title={`Fit: zoom to show the whole ${mode === "rally" ? "set of rally points" : mode === "survey" ? "set of survey areas" : mode === "gcs" ? "set of ground stations" : mode}`}
          />
        }
        layers={
          <LayersSection title="On this map">
            <DataLayerToggles
              defs={PLAN_LAYERS}
              hidden={layers.hidden}
              onToggle={layers.toggle}
              locked={Object.fromEntries(EDITED_LAYERS[mode].map((id) => [id, EDITED_NOTE]))}
            />
          </LayersSection>
        }
      />
      <CursorReadout map={map} pos={cursor} decimals={7} />
      {/* On the page body: this panel lives in a transformed dockview layer, which would shift a
          position: fixed menu (and a popped-out map has its own document). */}
      {menu &&
        createPortal(
          <div className="context-menu" style={{ left: menu.x, top: menu.y }}>
            {/* ---- empty map */}
            {menu.index === null && menu.kind === "mission" && (
              <>
                <button onClick={() => menuAction(() => addItem(newWaypoint(menu.lat, menu.lon), true, "mission"))}>Add waypoint here</button>
                <button onClick={() => menuAction(() => addItem(newWaypoint(menu.lat, menu.lon), false, "mission"))}>Insert waypoint after selected</button>
              </>
            )}
            {menu.index === null && menu.kind === "fence" && (
              <>
                {drawing !== null && (
                  <>
                    <button onClick={() => menuAction(() => fenceClick(menu.lat, menu.lon))}>Add corner here</button>
                    <button onClick={() => menuAction(() => setDrawing(null))}>Finish polygon</button>
                    <hr />
                  </>
                )}
                <button
                  onClick={() =>
                    menuAction(() => {
                      setDrawing(null);
                      live.current.drawing = null;
                      fenceClick(menu.lat, menu.lon, "polyIn");
                    })
                  }
                >
                  Start inclusion polygon here
                </button>
                <button
                  onClick={() =>
                    menuAction(() => {
                      setDrawing(null);
                      live.current.drawing = null;
                      fenceClick(menu.lat, menu.lon, "polyOut");
                    })
                  }
                >
                  Start exclusion polygon here
                </button>
                <button onClick={() => menuAction(() => fenceClick(menu.lat, menu.lon, "circleIn"))}>Inclusion circle here</button>
                <button onClick={() => menuAction(() => fenceClick(menu.lat, menu.lon, "circleOut"))}>Exclusion circle here</button>
                <button onClick={() => menuAction(() => setReturnPoint(menu.lat, menu.lon))}>Set return point here</button>
              </>
            )}
            {/* ---- Survey mode: a corner, or the empty map */}
            {mode === "survey" &&
              menu.corner &&
              (() => {
                const v = getSurvey(menu.corner.survey);
                const c = menu.corner;
                return (
                  v && (
                    <>
                      <div className="menu-coords">
                        {v.name}, corner {c.i + 1}
                      </div>
                      <button
                        disabled={v.area.length <= 3}
                        title={v.area.length <= 3 ? "An area needs at least 3 corners" : undefined}
                        onClick={() => menuAction(() => removeCorner(c.survey, c.i))}
                      >
                        Delete this corner
                      </button>
                      <button
                        onClick={() =>
                          menuAction(() => {
                            selectSurvey(c.survey);
                            surveyDrawingStore.set(c.survey);
                          })
                        }
                      >
                        Add corners to this area
                      </button>
                      <hr />
                    </>
                  )
                );
              })()}
            {mode === "survey" && !menu.corner && (
              <>
                {surveyDrawing !== null && (
                  <>
                    <button onClick={() => menuAction(() => addCorner(surveyDrawing, menu.lat, menu.lon))}>Add corner here</button>
                    <button onClick={() => menuAction(() => surveyDrawingStore.set(null))}>Finish area</button>
                    <hr />
                  </>
                )}
                <button onClick={() => menuAction(() => surveyDrawingStore.set(newSurvey([[menu.lat, menu.lon]])))}>Start a survey area here</button>
              </>
            )}
            {menu.index === null && menu.kind === "rally" && (
              <button onClick={() => menuAction(() => addItem(newRallyPoint(menu.lat, menu.lon), true, "rally"))}>Add rally point here</button>
            )}
            {menu.index === null && !menu.corner && <button onClick={() => menuAction(() => placeHome(menu.lat, menu.lon))}>Set home here</button>}
            <MeasureMenuItems tool={measureRef.current} state={measuring} lat={menu.lat} lon={menu.lon} done={() => setMenu(null)} />
            <JumpToMenuItem onOpen={() => setJumpOpen(true)} done={() => setMenu(null)} />

            {/* ---- on a mission leg: its locks (the row of the waypoint it goes to) */}
            {menuLeg && (
              <>
                <hr />
                <div className="menu-coords">Leg {menuLeg.name}</div>
                {lockToggle(menuLeg.end, "dist", "distance")}
                {lockToggle(menuLeg.end, "bearing", "bearing")}
                {lockToggle(menuLeg.end, "aoc", "climb angle", menuLeg.noAoc)}
              </>
            )}

            {/* ---- on an item */}
            {menu.kind === "mission" && menuItem && (
              <>
                <hr />
                <div className="menu-coords">Waypoint {menu.index! + 1}</div>
                {lockToggle(menu.index!, "pos", "position")}
                {hasAltitude(menuItem) && lockToggle(menu.index!, "alt", "altitude")}
                <hr />
              </>
            )}
            {menu.kind === "mission" && menu.index !== null && menu.index >= 0 && (
              <button onClick={() => menuAction(() => menuItem && removeItem(menuItem.uid, "mission"))}>Delete item {menu.index + 1}</button>
            )}
            {menu.kind === "fence" && menuItem && isVertex(menuItem) && (
              <>
                <button onClick={() => menuAction(() => removeItem(menuItem.uid, "fence"))}>Delete this corner</button>
                <button onClick={() => menuAction(() => removePolygon(menuItem.uid))}>Delete polygon</button>
                <button onClick={() => menuAction(() => setPolygonInclusion(menuItem.uid, !isInclusion(menuItem)))}>
                  Make it an {isInclusion(menuItem) ? "exclusion" : "inclusion"} polygon
                </button>
                <button
                  onClick={() =>
                    menuAction(() => {
                      setDrawing(menuItem.poly ?? null);
                      live.current.drawing = menuItem.poly ?? null;
                    })
                  }
                >
                  Add corners to this polygon
                </button>
              </>
            )}
            {menu.kind === "fence" && menuItem && isCircle(menuItem) && (
              <>
                <button onClick={() => menuAction(() => removeItem(menuItem.uid, "fence"))}>Delete circle</button>
                <button
                  onClick={() =>
                    // Both circle types keep their radius in P1 (see mission_commands.rs).
                    menuAction(() => setFenceType(menuItem.uid, otherCircle(menuItem.command), (it, command) => ({ ...it, command, param2: 0 })))
                  }
                >
                  Make it an {isInclusion(menuItem) ? "exclusion" : "inclusion"} circle
                </button>
              </>
            )}
            {menu.kind === "fence" && menuItem && menuItem.command === CMD.RETURN && (
              <button onClick={() => menuAction(() => removeItem(menuItem.uid, "fence"))}>Delete return point</button>
            )}
            {menu.kind === "rally" && menuItem && (
              <button onClick={() => menuAction(() => removeItem(menuItem.uid, "rally"))}>Delete rally point R{menu.index! + 1}</button>
            )}

            {menu.kind && menuSel.length > 1 && (
              <button onClick={() => menuAction(() => menu.kind && removeItems(menuSel, menu.kind))}>Delete the {menuSel.length} selected</button>
            )}
          </div>,
          containerRef.current?.ownerDocument.body ?? document.body,
        )}
      {jumpOpen && (
        <JumpToDialog
          doc={containerRef.current?.ownerDocument ?? document}
          onJump={(t) => mapRef.current && jumpMap(mapRef.current, t)}
          onClose={() => setJumpOpen(false)}
          returnFocus={() => mapRef.current?.getCanvas()}
        />
      )}
    </div>
  );
}
