// The map's Plan mode (panels/map/MapView.tsx; the Planner Map is a map locked to it). Everything
// it adds to the map is taken off again when the map leaves Plan mode.
// Every list is editable at once, whatever the Mission panel shows: every tool is in the Tools
// column (Add: waypoint, rally point, survey area; Fence: the shapes and the return point; Select:
// Box, Lasso). The map drives the table: picking a tool, or selecting or dragging an item, shows
// that list in the Mission panel (planModeStore); its switch still works by hand.
// Waypoint tool: click adds a waypoint. Fence shapes: click (a polygon gets a corner per click
// until Finish / Esc); drag corners, circle centers and radius handles; ⊕ on an edge inserts a
// corner. Rally: click adds a rally point. Survey: click each corner, then Finish. Right-click for
// menus. Click a leg to select its two waypoints (Ctrl: add them), as in the table; right-click a
// waypoint or a leg to lock / unlock what the table's padlocks do.
// Selecting (shared with the Mission panel's table): click a marker, Ctrl+click adds / removes one
// (of any list), and the Box / Lasso tools (or Shift+drag for a box) select every point inside what
// is drawn, of every list; chips under the tools say what is selected of each and drop a list from
// it. Delete removes all of it.
import { plural, t } from "@lingui/core/macro";
import { Trans } from "@lingui/react/macro";
import { type ReactNode, useEffect, useRef, useState } from "react";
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
  removeAllSelected,
  removeItems,
  removePolygon,
  select,
  selectAcross,
  selectRange,
  selectMany,
  selectedCounts,
  selectedUids,
  setFenceType,
  setPlanMode,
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
import type { ModeChrome } from "../map/MapView";
import type { Emphasis } from "../map/layerGroups";
import { LIST_LAYER_IDS, PLAN_RENAME, listLayers } from "../map/listLayers";
import { VIEW_IDS, useListGroups } from "../map/listGroups";
import { ListsLegend } from "../map/ListsLegend";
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
  IconSurveyCircle,
  IconSurveyLine,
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
import { ContextMenu, MenuItem } from "../../shell/ContextMenu";
import { missionColor } from "../map/missionColors";
import { rightDragGuard } from "../map/rightDrag";
import { overlayStore, overlayZoomStore, shapePoints } from "../../mission/overlays";
import { gcsStore } from "../../mission/gcs";
import { addGcsPoint, gcsPickStore, placePicked, updateGcsPoint } from "../../mission/gcsEdit";
import { GcsOverlay } from "../map/gcsOverlay";
import { type LatLonPair, surveyHandles } from "../../mission/survey";
import {
  addCorner,
  getSurvey,
  getSurveys,
  inMission,
  dragHandle,
  dropHandle,
  minCorners,
  newCircleSurvey,
  newLineSurvey,
  newSurvey,
  pathOf,
  placeSurveyCenter,
  removeCorner,
  selectSurvey,
  shownSurveys,
  surveyDraftStore,
  surveyDrawingStore,
  surveyPickStore,
  surveySelStore,
} from "../../mission/surveyStore";
import { SurveyOverlay } from "../map/surveyOverlay";
import { vehicleSvg } from "../map/vehicleIcon";
import { Motion } from "../map/motion";
import { type CursorPos, CursorReadout } from "../map/CursorReadout";
import { SIM_START_LAYER, SimStartMenuItem, useSimStartFlag } from "../sim/simStart";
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

/** What a click on the map adds with a fence tool. */
type FenceTool = "polyIn" | "polyOut" | "circleIn" | "circleOut" | "return";
/** The add tool picked (setting plan.tool; null: none, a click adds nothing). */
type AddTool = "waypoint" | "rally" | "survey" | "surveyCircle" | "surveyLine" | "gcs" | FenceTool;
const FENCE_TOOL_IDS: readonly string[] = ["polyIn", "polyOut", "circleIn", "circleOut", "return"];
const isFenceTool = (t: AddTool | null): t is FenceTool => t !== null && FENCE_TOOL_IDS.includes(t);
/** The list a tool adds to, shown in the Mission panel when it is picked. */
const toolMode = (t: AddTool): PlanMode =>
  t === "waypoint"
    ? "mission"
    : t === "rally"
      ? "rally"
      : t === "survey" || t === "surveyCircle" || t === "surveyLine"
        ? "survey"
        : t === "gcs"
          ? "gcs"
          : "fence";
/** The tool before every tool was on the map (settings plan.clickAdds, plan.fenceTool, read once):
 *  the one the list shown then had, if Click adds was on. */
const OLD_CLICK_ADDS = "plan.clickAdds";
const OLD_FENCE_TOOL = "plan.fenceTool";
function legacyTool(): AddTool | null {
  if (!getSetting(OLD_CLICK_ADDS, true)) return null;
  const m = planModeStore.get();
  if (m === "fence") return getSetting<FenceTool>(OLD_FENCE_TOOL, "polyIn");
  return m === "rally" ? "rally" : m === "survey" ? "survey" : m === "gcs" ? "gcs" : "waypoint";
}
/** A list's name on the selection chips and the Delete menu item. */
const kindName = (k: MissionKind): string =>
  k === "mission"
    ? t({ message: "Waypoints", context: "selection chip: the mission's items" })
    : k === "fence"
      ? t({ message: "Fence", context: "selection chip: the fence's items" })
      : t({ message: "Rally", context: "selection chip: the rally points" });
const MISSION_KINDS: MissionKind[] = ["mission", "fence", "rally"];
const FENCE_TOOLS: { id: FenceTool; label: string; icon: ReactNode; title: string }[] = [
  {
    id: "polyIn",
    get label() {
      return t({ message: "Inclusion", context: "fence tool: inclusion polygon" });
    },
    icon: <IconPolygon />,
    get title() {
      return t`Polygon the vehicle must stay inside: click the map for each corner, then Finish (or Esc)`;
    },
  },
  {
    id: "polyOut",
    get label() {
      return t({ message: "Exclusion", context: "fence tool: exclusion polygon" });
    },
    icon: <IconPolygon crossed />,
    get title() {
      return t`Polygon the vehicle must stay out of: click the map for each corner, then Finish (or Esc)`;
    },
  },
  {
    id: "circleIn",
    get label() {
      return t({ message: "Incl. circle", context: "fence tool: inclusion circle, abbreviated" });
    },
    icon: <IconCircle />,
    get title() {
      return t`Circle the vehicle must stay inside: click the center (radius from the Circle radius default; drag its handle to change)`;
    },
  },
  {
    id: "circleOut",
    get label() {
      return t({ message: "Excl. circle", context: "fence tool: exclusion circle, abbreviated" });
    },
    icon: <IconCircle crossed />,
    get title() {
      return t`Circle the vehicle must stay out of: click the center`;
    },
  },
  {
    id: "return",
    get label() {
      return t({ message: "Return", context: "fence tool: the fence return point" });
    },
    icon: <IconReturn />,
    get title() {
      return t`Fence return point (ArduPlane flies here after a breach): click to place / move it`;
    },
  },
];

/** The tools that add to the mission, the rally points and the survey areas. */
const ADD_TOOLS: { id: AddTool; label: string; icon: ReactNode; title: string; cls?: string }[] = [
  {
    id: "waypoint",
    get label() {
      return t({ message: "Waypoint", context: "map tool" });
    },
    icon: <IconWaypoint />,
    get title() {
      return t`Waypoint tool: a click on the map adds a waypoint at the end of the mission`;
    },
  },
  {
    id: "rally",
    get label() {
      return t({ message: "Rally point", context: "map tool" });
    },
    icon: <IconRally />,
    get title() {
      return t`Rally point tool: a click on the map adds a rally point`;
    },
  },
  {
    id: "survey",
    get label() {
      return t({ message: "Survey polygon", context: "map tool" });
    },
    icon: <IconSurvey />,
    cls: "survey",
    get title() {
      return t`Survey polygon: click the map for each corner, then Finish; a click on an area selects it`;
    },
  },
  {
    id: "surveyCircle",
    get label() {
      return t({ message: "Survey circle", context: "map tool" });
    },
    icon: <IconSurveyCircle />,
    cls: "survey",
    get title() {
      return t`Survey circle: click its center, then drag its edge or type the radius; a click on an area selects it`;
    },
  },
  {
    id: "surveyLine",
    get label() {
      return t({ message: "Survey line", context: "map tool" });
    },
    icon: <IconSurveyLine />,
    cls: "survey",
    get title() {
      return t`Survey line: click the map along a road, river or shore, then Finish; a click on an area selects it`;
    },
  },
  {
    id: "gcs",
    get label() {
      return t({ message: "GCS", context: "map tool: ground station" });
    },
    icon: <IconAntenna />,
    get title() {
      return t`Ground station tool: a click on the map adds another crew's ground station (Antenna LOS); drag one to move it`;
    },
  },
];

/** Under the tools, while items of more than one list are selected (Box / Lasso, Ctrl+click):
 *  how many of each; a chip shows its list in the Mission panel, its ✕ takes that list out of the
 *  selection. */
function SelectionChips() {
  const counts = {
    mission: selectedUids(useStore(planStore)).length,
    fence: selectedUids(useStore(fenceStore)).length,
    rally: selectedUids(useStore(rallyStore)).length,
  };
  const kinds = (Object.keys(counts) as MissionKind[]).filter((k) => counts[k] > 0);
  if (kinds.length < 2) return null;
  return (
    <div className="selection-chips" role="group" aria-label={t({ message: "Selected", context: "the items selected on the map" })}>
      {kinds.map((k) => (
        <span key={k} className="selection-chip">
          <button
            type="button"
            title={
              k === "mission"
                ? t`Show the selected waypoints in the Mission panel`
                : k === "fence"
                  ? t`Show the selected fence items in the Mission panel`
                  : t`Show the selected rally points in the Mission panel`
            }
            onClick={() => setPlanMode(k)}
          >
            {kindName(k)} {counts[k]}
          </button>
          <button
            type="button"
            aria-label={
              k === "mission"
                ? t`Take the waypoints out of the selection`
                : k === "fence"
                  ? t`Take the fence items out of the selection`
                  : t`Take the rally points out of the selection`
            }
            title={t`Take these out of the selection`}
            onClick={() => select(null, k)}
          >
            ✕
          </button>
        </span>
      ))}
    </div>
  );
}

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
  const [firstTool] = useState(legacyTool);
  const [tool, setTool] = useSetting<AddTool | null>("plan.tool", firstTool);
  /** The fence polygon new clicks add corners to (null = the next click starts a new one). */
  const [drawing, setDrawing] = useState<number | null>(null);
  const fence = useStore(fenceStore);
  const drawingCorners = drawing === null ? 0 : fence.items.filter((i) => i.poly === drawing).length;
  /** Box / Lasso select tool (not remembered: with one picked, a click on the map adds nothing). */
  const [areaTool, setAreaTool] = useState<AreaTool | null>(null);
  // The web planner on a phone: the tools bar shows one row (Click adds); the select tools open
  // with "More" (folded away to keep the map clear).
  const [toolsOpen, setToolsOpen] = useState(false);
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
  const live = useRef({ tool, drawing, areaTool, hidden: drawnHidden });
  live.current = { tool, drawing, areaTool, hidden: drawnHidden };
  /** Pick up an add tool, or put it down (null). Picking one puts Box / Lasso down and shows its
   *  list in the Mission panel. */
  const pickAddTool = (t: AddTool | null) => {
    setTool(t);
    if (t === null) return;
    setAreaTool(null);
    setPlanMode(toolMode(t));
  };
  const [menu, setMenu] = useState<Menu | null>(null);
  /** The "Jump to" window is open (right-click menu). */
  const [jumpOpen, setJumpOpen] = useState(false);
  const [cursor, setCursor] = useState<CursorPos | null>(null);
  // Measure distance (right-click menu); its state decides the menu items.
  const measureRef = useRef<MeasureTool | null>(null);
  const [measuring, setMeasuring] = useState({ measuring: false, shown: false });

  /** The survey new clicks add corners to (shared with the Survey editor's "Add corners"). */
  const surveyDrawing = useStore(surveyDrawingStore);
  // A polygon being drawn ends when the tool changes, or it disappears (undo, delete); a survey
  // area when another add tool is picked.
  useEffect(() => {
    setDrawing(null);
    const drawn = getSurvey(surveyDrawingStore.get());
    if (tool !== null && !(drawn && tool === (drawn.line ? "surveyLine" : "survey"))) surveyDrawingStore.set(null);
  }, [tool]);
  useEffect(() => {
    if (drawing !== null && drawingCorners === 0) setDrawing(null);
  }, [drawing, drawingCorners]);

  // The mission against the ground (as the mission table marks it): a "!" at each leg's or loiter
  // circle's lowest point too close to the ground or into it; click selects the waypoint.
  const missionPlan = useThrottledStore(planStore, 100);
  /** Corners of the survey area being drawn (from the throttled snapshot, like the rest of this panel). */
  const surveyDrawn = missionPlan.surveys?.find((v) => v.id === surveyDrawing);
  const surveyDrawingCorners = surveyDrawn ? surveyHandles(surveyDrawn).length : 0;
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

  // The select tools: crosshair cursor while one is picked; Esc puts it down.
  useEffect(() => areaRef.current?.setTool(areaTool), [areaTool]);
  // Pick on map (PLAN > GCS, Survey): the next click places the ground station or a survey's center; a crosshair meanwhile, Esc
  // cancels. The tools that take clicks are put down first (a measurement drawn stays), so the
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
    const m = map;
    // The map's own events this mode listens to (unsubscribed when it leaves the mode).
    const subs: { unsubscribe(): void }[] = [];
    // KML overlays first, so they are drawn under the mission, fence and rally points.
    const overlayLayer = new OverlayLayer(m);
    const measure = new MeasureTool(m, "plan");
    measureRef.current = measure;
    const unsubMeasure = measure.state.subscribe(() => setMeasuring(measure.state.get()));
    /** The map drives the table: the list of what was just selected or dragged is shown there. */
    const show = (k: MissionKind) => {
      if (planModeStore.get() !== k) setPlanMode(k);
    };
    const uidIn = (k: MissionKind, index: number) => docStore(k).get().items[index]?.uid;
    /** A marker clicked: select it, with Ctrl add it to the selection (or take it out), with
     *  Shift select the run from the last clicked one (Ctrl+Shift: add the run), like the table. */
    const pick = (k: MissionKind, index: number, add: boolean, range: boolean) => {
      const uid = uidIn(k, index);
      if (uid === undefined) return;
      if (range) selectRange(uid, add, k);
      else if (add) toggleSelect(uid, k);
      else select(uid, k);
      show(k);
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
          show("mission");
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
          show("fence");
          return checkpoint("fence");
        }
        const uid = uidIn("fence", index);
        if (uid !== undefined) updateItem(uid, (it) => ({ ...it, x: lat, y: lon }), false, "fence");
      },
      onRadius: (index, radius, phase) => {
        if (phase === "start") {
          show("fence");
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
          show("rally");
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
      tool: () => live.current.areaTool,
      enabled: () => !measure.measuring && gcsPickStore.get() === null && surveyPickStore.get() === null,
      onSelect: (outline, add) => {
        if (!outline.length) {
          if (!add) selectAcross({}); // a click with the tool: clear the selection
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
        const hiddenNow = live.current.hidden;
        const uids: Partial<Record<MissionKind, number[]>> = {};
        for (const kind of ["mission", "fence", "rally"] as MissionKind[]) {
          if (hiddenNow.has(LIST_LAYER_IDS.plan[kind])) continue;
          const drawn = (it: MissionItem) => (kind === "mission" ? isPositional(it) : it.x !== 0 || it.y !== 0);
          uids[kind] = docStore(kind)
            .get()
            .items.filter((it) => drawn(it) && inside(it.x, it.y))
            .map((it) => it.uid);
        }
        selectAcross(uids, add);
        // The table shows the list with the most selected.
        const counts = selectedCounts();
        const most = (["mission", "fence", "rally"] as MissionKind[]).reduce((a, b) => (counts[b] > counts[a] ? b : a));
        if (counts[most] > 0) show(most);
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
      const t = live.current.tool;
      return (t === null || t === "waypoint") && !measure.measuring && !live.current.areaTool && !onMarker(e) ? overlay.legAt(e.point) : null;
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
        if (leg !== null) {
          const s = planStore.get();
          const path = missionPath(s.home, s.items);
          const k = path.findIndex((p) => p.index === leg);
          const ends = path
            .slice(Math.max(0, k - 1), k + 1)
            .filter((p) => p.index >= 0)
            .map((p) => s.items[p.index].uid);
          selectMany(ends, e.originalEvent.ctrlKey || e.originalEvent.metaKey, "mission");
          show("mission");
          return;
        }
        const lat = e.lngLat.lat;
        const lon = wrapLon(e.lngLat.lng);
        const t = live.current.tool;
        // An area being drawn takes the clicks until Finish: a survey's (asked for: whatever the
        // tool) or, with the survey tool, a new one is started.
        if (surveyDrawingStore.get() !== null || t === "survey" || t === "surveyCircle" || t === "surveyLine")
          return surveyClick(lat, lon, surveyOverlay.surveyAt(e.point));
        // So does a fence polygon (one started from the right-click menu too, whatever the tool).
        if (live.current.drawing !== null) {
          if (planModeStore.get() !== "fence") setPlanMode("fence");
          return fenceClick(lat, lon);
        }
        // With no tool or the waypoint's, a click on a survey area selects it.
        const under = t === null || t === "waypoint" ? surveyOverlay.surveyAt(e.point) : null;
        if (under !== null) {
          selectSurvey(under);
          if (planModeStore.get() !== "survey") setPlanMode("survey");
          return;
        }
        if (t === null) return;
        if (planModeStore.get() !== toolMode(t)) setPlanMode(toolMode(t));
        if (t === "gcs") return void addGcsPoint(lat, lon);
        if (t === "waypoint") addItem(newWaypoint(lat, lon), true, "mission");
        else if (t === "rally") addItem(newRallyPoint(lat, lon), true, "rally");
        else fenceClick(lat, lon, t);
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

  /** A click with a fence tool (default: the one picked). */
  function fenceClick(lat: number, lon: number, tool: FenceTool = isFenceTool(live.current.tool) ? live.current.tool : "polyIn") {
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

  /** A click for surveys: a corner for the area being drawn; else select the survey clicked;
   *  else (the survey tool) start a new survey there. */
  function surveyClick(lat: number, lon: number, under: number | null) {
    const drawingId = surveyDrawingStore.get();
    if (drawingId !== null && getSurvey(drawingId)) return addCorner(drawingId, lat, lon);
    if (under !== null) return selectSurvey(under);
    if (live.current.tool === "surveyCircle") return void newCircleSurvey(lat, lon);
    if (live.current.tool === "surveyLine") return surveyDrawingStore.set(newLineSurvey([[lat, lon]]));
    if (live.current.tool !== "survey") return;
    surveyDrawingStore.set(newSurvey([[lat, lon]]));
  }

  /** Zoom to the whole plan: mission, geofence, rally points, survey areas and ground stations (the overlay files
   *  if there is none of those). */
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
    (["mission", "fence", "rally", "survey", "gcs"] as PlanMode[]).forEach(addKind);
    if (b.isEmpty()) addKind("overlay");
    if (b.isEmpty() || !mapRef.current) return;
    mapRef.current.fitBounds(b, { padding: 60, maxZoom: 17, duration: 300 });
  };

  const menuAction = (fn: () => void) => {
    fn();
    setMenu(null);
  };
  /** A menu item that adds to a list: that list is then shown in the Mission panel. */
  const menuAdd = (m: PlanMode, fn: () => void) =>
    menuAction(() => {
      setPlanMode(m);
      fn();
    });
  const menuItem = menu && menu.kind && menu.index !== null && menu.index >= 0 ? docStore(menu.kind).get().items[menu.index] : undefined;
  /** The selected items of the list the menu is for (offered for deletion when 2 or more). */
  const menuSel = menu?.kind ? selectedUids(docStore(menu.kind).get()) : [];
  /** A selection across lists (Box / Lasso, Ctrl+click): how many in all, else 0. */
  const selCounts = selectedCounts();
  const mixedSel = MISSION_KINDS.filter((k) => selCounts[k] > 0).length > 1 ? MISSION_KINDS.reduce((n, k) => n + selCounts[k], 0) : 0;
  const mixedLists = MISSION_KINDS.filter((k) => selCounts[k] > 0)
    .map((k) => kindName(k))
    .join(t({ message: ", ", comment: "Separator between the items of a list" }));
  const selectedCount = menuSel.length;
  const itemNumber = (menu?.index ?? 0) + 1;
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
    const count = rows.length;
    return (
      <MenuItem
        key={attr}
        role="menuitemcheckbox"
        aria-checked={on}
        disabled={!!disabled}
        title={disabled}
        onClick={() => menuAction(() => setLock(rows, attr, !on))}
      >
        <span className="menu-check">{on ? "✓" : ""}</span>
        {rows.length > 1 ? t`${label} (${count} selected)` : label}
      </MenuItem>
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
        ? t`This leg follows the ground (a Terrain end): its climb angle can't be locked`
        : leg?.aoc == null
          ? t`Can't compare these altitude frames`
          : undefined,
    };
  })();
  const legName = menuLeg?.name ?? "";
  /** The lists being edited: always drawn (their switches show why). */
  const editedLocked = Object.fromEntries(EDITED_LAYERS[mode].map((id) => [id, editedNote()]));
  return (
    <>
      <MapControls
        map={map}
        typeKey={typeKey}
        toolsClass={`plan-tools${PHONE && !toolsOpen ? " collapsed" : ""}`}
        layersTop={chrome.layersTop}
        tools={
          <>
            {chrome.tools}
            {/* Every tool at once, in groups; the add tool picked (setting plan.tool) adds on a
                left-click. Box or Lasso picked up takes the click instead, so then none shows on. */}
            <div className="tool-group add-tools" role="group" aria-label={t({ message: "Add", context: "group of map tools that add items" })}>
              {ADD_TOOLS.map((a) => {
                const on = tool === a.id && !areaTool;
                return (
                  <ToolButton
                    key={a.id}
                    icon={a.icon}
                    label={a.label}
                    className={a.cls}
                    active={on}
                    title={`${a.title}. ${t`Click again to put it down.`}`}
                    onClick={() => pickAddTool(on ? null : a.id)}
                  />
                );
              })}
            </div>
            {surveyDrawing !== null && (
              <span className="drawing-status">
                {surveyDrawn?.line
                  ? surveyDrawingCorners < 2
                    ? plural(surveyDrawingCorners, { one: "# point (needs 2+)", other: "# points (needs 2+)" })
                    : plural(surveyDrawingCorners, { one: "# point", other: "# points" })
                  : surveyDrawingCorners < 3
                    ? plural(surveyDrawingCorners, { one: "# corner (needs 3+)", other: "# corners (needs 3+)" })
                    : plural(surveyDrawingCorners, { one: "# corner", other: "# corners" })}
                <button
                  onClick={() => surveyDrawingStore.set(null)}
                  title={
                    surveyDrawn?.line
                      ? t`Finish this survey line (Esc); drag its points to change it`
                      : t`Finish this survey area (Esc); drag its corners to change it`
                  }
                >
                  <Trans context="button: finish drawing an area">Finish</Trans>
                </button>
              </span>
            )}
            <div className="tool-group fence-tools" role="radiogroup" aria-label={t({ message: "Fence", context: "group of fence tools" })}>
              {FENCE_TOOLS.map((ft) => {
                const on = tool === ft.id && !areaTool;
                return (
                  <ToolButton
                    key={ft.id}
                    icon={ft.icon}
                    label={ft.label}
                    active={on}
                    className={ft.id.endsWith("Out") ? "excl" : ft.id === "return" ? "" : "incl"}
                    title={`${ft.title}. ${t`Click again to put the tool down.`}`}
                    onClick={() => pickAddTool(on ? null : ft.id)}
                  />
                );
              })}
            </div>
            {drawing !== null && (
              <span className="drawing-status">
                {drawingCorners < 3
                  ? plural(drawingCorners, { one: "# corner (needs 3+)", other: "# corners (needs 3+)" })
                  : plural(drawingCorners, { one: "# corner", other: "# corners" })}
                <button onClick={() => setDrawing(null)} title={t`Finish this polygon (Esc); the next click starts a new one`}>
                  <Trans context="button: finish drawing an area">Finish</Trans>
                </button>
              </span>
            )}
            <div className="tool-group area-tools" role="group" aria-label={t`Select on the map`}>
              <ToolButton
                icon={<IconBox />}
                label={t({ message: "Box", context: "map tool: box select" })}
                active={areaTool === "box"}
                onClick={() => setAreaTool(areaTool === "box" ? null : "box")}
                title={t`Box select: drag a rectangle to select the points inside it, of every list shown (hold Ctrl to add to the selection). Shift+drag does this without picking the tool. Esc puts the tool down.`}
              />
              <ToolButton
                icon={<IconLasso />}
                label={t({ message: "Lasso", context: "map tool: lasso select" })}
                active={areaTool === "lasso"}
                onClick={() => setAreaTool(areaTool === "lasso" ? null : "lasso")}
                title={t`Lasso select: draw a loop around the points to select, of every list shown (hold Ctrl to add to the selection). Esc puts the tool down.`}
              />
            </div>
            {PHONE && (
              <ToolButton
                icon={<IconMore />}
                label={toolsOpen ? t({ message: "Less", context: "button: show fewer tools" }) : t({ message: "More", context: "button: show more tools" })}
                active={toolsOpen}
                className="tools-toggle"
                onClick={() => {
                  // Less hides the fence and select tools: one left picked up would act with no
                  // button to put it down.
                  if (toolsOpen) {
                    setAreaTool(null);
                    if (isFenceTool(tool)) pickAddTool(null);
                  }
                  setToolsOpen(!toolsOpen);
                }}
                title={toolsOpen ? t`Hide the fence and select tools` : t`Fence shapes, Box and Lasso select`}
              />
            )}
          </>
        }
        view={
          <>
            {chrome.view}
            <ViewButton
              label={t({ message: "Fit", context: "map button: zoom to fit" })}
              icon={<IconFit />}
              onClick={fitPlan}
              title={t`Fit: zoom to show the whole plan (mission, geofence, rally points, survey areas, ground stations)`}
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
            </LayersSection>
          </>
        }
      >
        <SelectionChips />
        <ListsLegend state={lists} />
      </MapControls>
      <CursorReadout map={map} pos={cursor} decimals={7} />
      {menu && (
        <ContextMenu x={menu.x} y={menu.y} container={containerRef.current} onClose={() => setMenu(null)}>
          {/* ---- a survey corner */}
          {menu.corner &&
            (() => {
              const v = getSurvey(menu.corner.survey);
              const c = menu.corner;
              const corner = c.i + 1;
              const surveyName = v?.name ?? "";
              const last = !!v && surveyHandles(v).length <= minCorners(v);
              return (
                v && (
                  <>
                    <div className="menu-coords">{v.line ? t`${surveyName}, point ${corner}` : t`${surveyName}, corner ${corner}`}</div>
                    <MenuItem
                      disabled={last}
                      title={!last ? undefined : v.line ? t`A line needs at least 2 points` : t`An area needs at least 3 corners`}
                      onClick={() => menuAction(() => removeCorner(c.survey, c.i))}
                    >
                      {v.line ? <Trans>Delete this point</Trans> : <Trans>Delete this corner</Trans>}
                    </MenuItem>
                    <MenuItem
                      onClick={() =>
                        menuAdd("survey", () => {
                          selectSurvey(c.survey);
                          surveyDrawingStore.set(c.survey);
                        })
                      }
                    >
                      {v.line ? <Trans>Add points to this line</Trans> : <Trans>Add corners to this area</Trans>}
                    </MenuItem>
                    <hr />
                  </>
                )
              );
            })()}
          {/* ---- the map (or a leg): what every list can add here; an area being drawn first */}
          {menu.index === null && !menu.corner && (
            <>
              {drawing !== null && (
                <>
                  <MenuItem onClick={() => menuAdd("fence", () => fenceClick(menu.lat, menu.lon))}>
                    <Trans>Add corner here</Trans>
                  </MenuItem>
                  <MenuItem onClick={() => menuAction(() => setDrawing(null))}>
                    <Trans>Finish polygon</Trans>
                  </MenuItem>
                  <hr />
                </>
              )}
              {surveyDrawing !== null && (
                <>
                  <MenuItem onClick={() => menuAdd("survey", () => addCorner(surveyDrawing, menu.lat, menu.lon))}>
                    {surveyDrawn?.line ? <Trans>Add point here</Trans> : <Trans>Add corner here</Trans>}
                  </MenuItem>
                  <MenuItem onClick={() => menuAction(() => surveyDrawingStore.set(null))}>
                    {surveyDrawn?.line ? <Trans>Finish line</Trans> : <Trans>Finish area</Trans>}
                  </MenuItem>
                  <hr />
                </>
              )}
              <div className="menu-coords">
                <Trans context="menu heading: the mission">Mission</Trans>
              </div>
              <MenuItem onClick={() => menuAdd("mission", () => addItem(newWaypoint(menu.lat, menu.lon), true, "mission"))}>
                <Trans>Add waypoint here</Trans>
              </MenuItem>
              <MenuItem onClick={() => menuAdd("mission", () => addItem(newWaypoint(menu.lat, menu.lon), false, "mission"))}>
                <Trans>Insert waypoint after selected</Trans>
              </MenuItem>
              <MenuItem onClick={() => menuAction(() => placeHome(menu.lat, menu.lon))}>
                <Trans>Set home here</Trans>
              </MenuItem>
              <div className="menu-coords">
                <Trans>Geofence</Trans>
              </div>
              <MenuItem
                onClick={() =>
                  menuAdd("fence", () => {
                    setDrawing(null);
                    live.current.drawing = null;
                    fenceClick(menu.lat, menu.lon, "polyIn");
                  })
                }
              >
                <Trans>Start inclusion polygon here</Trans>
              </MenuItem>
              <MenuItem
                onClick={() =>
                  menuAdd("fence", () => {
                    setDrawing(null);
                    live.current.drawing = null;
                    fenceClick(menu.lat, menu.lon, "polyOut");
                  })
                }
              >
                <Trans>Start exclusion polygon here</Trans>
              </MenuItem>
              <MenuItem onClick={() => menuAdd("fence", () => fenceClick(menu.lat, menu.lon, "circleIn"))}>
                <Trans>Inclusion circle here</Trans>
              </MenuItem>
              <MenuItem onClick={() => menuAdd("fence", () => fenceClick(menu.lat, menu.lon, "circleOut"))}>
                <Trans>Exclusion circle here</Trans>
              </MenuItem>
              <MenuItem onClick={() => menuAdd("fence", () => setReturnPoint(menu.lat, menu.lon))}>
                <Trans>Set return point here</Trans>
              </MenuItem>
              <div className="menu-coords">
                <Trans>Rally points and surveys</Trans>
              </div>
              <MenuItem onClick={() => menuAdd("rally", () => addItem(newRallyPoint(menu.lat, menu.lon), true, "rally"))}>
                <Trans>Add rally point here</Trans>
              </MenuItem>
              <MenuItem onClick={() => menuAdd("survey", () => surveyDrawingStore.set(newSurvey([[menu.lat, menu.lon]])))}>
                <Trans>Start a survey area here</Trans>
              </MenuItem>
              <MenuItem onClick={() => menuAdd("survey", () => newCircleSurvey(menu.lat, menu.lon))}>
                <Trans>Survey circle here</Trans>
              </MenuItem>
              <MenuItem onClick={() => menuAdd("survey", () => surveyDrawingStore.set(newLineSurvey([[menu.lat, menu.lon]])))}>
                <Trans>Start a survey line here</Trans>
              </MenuItem>
              <hr />
            </>
          )}
          <MeasureMenuItems tool={measureRef.current} state={measuring} lat={menu.lat} lon={menu.lon} done={() => setMenu(null)} />
          <JumpToMenuItem onOpen={() => setJumpOpen(true)} done={() => setMenu(null)} />
          <SimStartMenuItem lat={menu.lat} lon={menu.lon} done={() => setMenu(null)} />

          {/* ---- on a mission leg: its locks (the row of the waypoint it goes to) */}
          {menuLeg && (
            <>
              <hr />
              <div className="menu-coords">{t`Leg ${legName}`}</div>
              {lockToggle(menuLeg.end, "dist", t`Lock distance`)}
              {lockToggle(menuLeg.end, "bearing", t`Lock bearing`)}
              {lockToggle(menuLeg.end, "aoc", t`Lock climb angle`, menuLeg.noAoc)}
            </>
          )}

          {/* ---- on an item */}
          {menu.kind === "mission" && menuItem && (
            <>
              <hr />
              <div className="menu-coords">{t`Waypoint ${itemNumber}`}</div>
              {lockToggle(menu.index!, "pos", t`Lock position`)}
              {hasAltitude(menuItem) && lockToggle(menu.index!, "alt", t`Lock altitude`)}
              <hr />
            </>
          )}
          {menu.kind === "mission" && menu.index !== null && menu.index >= 0 && (
            <MenuItem onClick={() => menuAction(() => menuItem && removeItem(menuItem.uid, "mission"))}>{t`Delete item ${itemNumber}`}</MenuItem>
          )}
          {menu.kind === "fence" && menuItem && isVertex(menuItem) && (
            <>
              <MenuItem onClick={() => menuAction(() => removeItem(menuItem.uid, "fence"))}>
                <Trans>Delete this corner</Trans>
              </MenuItem>
              <MenuItem onClick={() => menuAction(() => removePolygon(menuItem.uid))}>
                <Trans>Delete polygon</Trans>
              </MenuItem>
              <MenuItem onClick={() => menuAction(() => setPolygonInclusion(menuItem.uid, !isInclusion(menuItem)))}>
                {isInclusion(menuItem) ? t`Make it an exclusion polygon` : t`Make it an inclusion polygon`}
              </MenuItem>
              <MenuItem
                onClick={() =>
                  menuAction(() => {
                    setDrawing(menuItem.poly ?? null);
                    live.current.drawing = menuItem.poly ?? null;
                  })
                }
              >
                <Trans>Add corners to this polygon</Trans>
              </MenuItem>
            </>
          )}
          {menu.kind === "fence" && menuItem && isCircle(menuItem) && (
            <>
              <MenuItem onClick={() => menuAction(() => removeItem(menuItem.uid, "fence"))}>
                <Trans>Delete circle</Trans>
              </MenuItem>
              <MenuItem
                onClick={() =>
                  // Both circle types keep their radius in P1 (see mission_commands.rs).
                  menuAction(() => setFenceType(menuItem.uid, otherCircle(menuItem.command), (it, command) => ({ ...it, command, param2: 0 })))
                }
              >
                {isInclusion(menuItem) ? t`Make it an exclusion circle` : t`Make it an inclusion circle`}
              </MenuItem>
            </>
          )}
          {menu.kind === "fence" && menuItem && menuItem.command === CMD.RETURN && (
            <MenuItem onClick={() => menuAction(() => removeItem(menuItem.uid, "fence"))}>
              <Trans>Delete return point</Trans>
            </MenuItem>
          )}
          {menu.kind === "rally" && menuItem && (
            <MenuItem onClick={() => menuAction(() => removeItem(menuItem.uid, "rally"))}>{t`Delete rally point R${itemNumber}`}</MenuItem>
          )}

          {mixedSel ? (
            <MenuItem onClick={() => menuAction(removeAllSelected)} title={t`Every selected item, of every list (as Delete)`}>
              {t`Delete the ${mixedSel} selected (${mixedLists})`}
            </MenuItem>
          ) : (
            menu.kind &&
            menuSel.length > 1 && (
              <MenuItem onClick={() => menuAction(() => menu.kind && removeItems(menuSel, menu.kind))}>{t`Delete the ${selectedCount} selected`}</MenuItem>
            )
          )}
        </ContextMenu>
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
