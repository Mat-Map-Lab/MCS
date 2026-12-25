// The tools that edit the plan on a map, the same on the 2D map (PlanMode.tsx) and the 3D view
// (map3d/Map3dPanel.tsx): the Tools column's buttons (Add, Survey, Fence, Select; a runway is one of Add's), what a click with each
// does, the area being drawn, and the selection across lists. Each map only says where a click
// landed and which points an outline holds. The right-click menu is PlanMenu.tsx.
import { plural, t } from "@lingui/core/macro";
import { Trans } from "@lingui/react/macro";
import { type ReactNode, type RefObject, useEffect, useRef, useState } from "react";
import { PHONE } from "../../core/platform";
import { getSetting, useSetting } from "../../core/settings";
import { useStore, useThrottledStore } from "../../core/store";
import type { MissionKind } from "../../core/types";
import { fenceShapes } from "../../mission/fence";
import { missionPath } from "../../mission/geo";
import { addGcsPoint } from "../../mission/gcsEdit";
import { gcsStore } from "../../mission/gcs";
import { greatCirclePath, unwrapLon } from "../../mission/greatCircle";
import { overlayStore, shapePoints } from "../../mission/overlays";
import {
  type PlanMode,
  addCircle,
  addItem,
  addVertex,
  fenceStore,
  isInclusion,
  newPolygonId,
  newRallyPoint,
  newWaypoint,
  placeHome,
  planModeStore,
  planStore,
  rallyStore,
  select,
  selectAcross,
  selectMany,
  selectedCounts,
  selectedUids,
  setPlanMode,
  setReturnPoint,
} from "../../mission/planStore";
import { circleRing } from "../../mission/radii";
import { getRunways, runwayClick, runwayDrawingStore } from "../../mission/runways";
import { surveyHandles } from "../../mission/survey";
import { addCorner, getSurvey, getSurveys, newCircleSurvey, newLineSurvey, newSurvey, selectSurvey, surveyDrawingStore } from "../../mission/surveyStore";
import type { AreaTool } from "../map/areaSelect";
import {
  IconAntenna,
  IconBox,
  IconCircle,
  IconHome,
  IconLasso,
  IconMore,
  IconPolygon,
  IconRally,
  IconReturn,
  IconRunway,
  IconSurvey,
  IconSurveyCircle,
  IconSurveyLine,
  IconWaypoint,
  ToolButton,
} from "../map/MapControls";

/** What a click on the map adds with a fence tool. */
export type FenceTool = "polyIn" | "polyOut" | "circleIn" | "circleOut" | "return";
/** The add tool picked (setting plan.tool; null: none, a click adds nothing). */
export type AddTool = "home" | "waypoint" | "rally" | SurveyTool | "gcs" | "runway" | FenceTool;
export type SurveyTool = "survey" | "surveyCircle" | "surveyLine";
const isSurveyTool = (t: AddTool | null): t is SurveyTool => t === "survey" || t === "surveyCircle" || t === "surveyLine";
const FENCE_TOOL_IDS: readonly string[] = ["polyIn", "polyOut", "circleIn", "circleOut", "return"];
const isFenceTool = (t: AddTool | null): t is FenceTool => t !== null && FENCE_TOOL_IDS.includes(t);
/** The list a tool adds to, shown in the Mission panel when it is picked. */
const toolMode = (t: AddTool): PlanMode =>
  t === "waypoint" || t === "home" ? "mission" : t === "rally" ? "rally" : isSurveyTool(t) ? "survey" : t === "gcs" || t === "runway" ? t : "fence";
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
export const kindName = (k: MissionKind): string =>
  k === "mission"
    ? t({ message: "Waypoints", context: "selection chip: the mission's items" })
    : k === "fence"
      ? t({ message: "Fence", context: "selection chip: the fence's items" })
      : t({ message: "Rally", context: "selection chip: the rally points" });
export const MISSION_KINDS: MissionKind[] = ["mission", "fence", "rally"];
const FENCE_TOOLS: { id: FenceTool; label: string; icon: ReactNode; title: string; title3d: string }[] = [
  {
    id: "polyIn",
    get label() {
      return t({ message: "Inclusion", context: "fence tool: inclusion polygon" });
    },
    icon: <IconPolygon />,
    get title() {
      return t`Polygon the vehicle must stay inside: click the map for each corner, then Finish (or Esc)`;
    },
    get title3d() {
      return t`Polygon the vehicle must stay inside: click the terrain for each corner, then Finish (or Esc)`;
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
    get title3d() {
      return t`Polygon the vehicle must stay out of: click the terrain for each corner, then Finish (or Esc)`;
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
    get title3d() {
      return t`Circle the vehicle must stay inside: click the center (radius from the Circle radius default; Shift+drag its center to change it)`;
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
    get title3d() {
      return t`Circle the vehicle must stay out of: click the center (Shift+drag it to change the radius)`;
    },
  },
  {
    id: "return",
    get label() {
      return t({ message: "Return", context: "fence tool: the fence return point" });
    },
    icon: <IconReturn />,
    // https://ardupilot.org/plane/docs/parameters.html#fence-action (RTL and AUTOLAND don't use it),
    // #fence-ret-rally (1: the nearest rally point instead).
    get title() {
      return t`Fence return point: click to place or move it. ArduPlane flies here after a breach only if FENCE_ACTION is 6 or 7 (Guided) and FENCE_RET_RALLY is 0`;
    },
    get title3d() {
      return t`Fence return point: click to place or move it. ArduPlane flies here after a breach only if FENCE_ACTION is 6 or 7 (Guided) and FENCE_RET_RALLY is 0`;
    },
  },
];

/** The tools that add to the mission, the rally points and the survey areas. */
const ADD_TOOLS: { id: AddTool; label: string; icon: ReactNode; title: string; title3d: string }[] = [
  {
    id: "home",
    get label() {
      return t({ message: "Home", context: "map tool: the plan's home" });
    },
    icon: <IconHome />,
    get title() {
      return t`Home tool: a click on the map puts the plan's home there, on the ground`;
    },
    get title3d() {
      return t`Home: click the terrain to put the plan's home there, on the ground (drag it to move it)`;
    },
  },
  {
    id: "waypoint",
    get label() {
      return t({ message: "Waypoint", context: "map tool" });
    },
    icon: <IconWaypoint />,
    get title() {
      return t`Waypoint tool: a click on the map adds a waypoint at the end of the mission`;
    },
    get title3d() {
      return t`Waypoint: click the terrain to add one after the selected (drag a marker to move it over the ground, Shift+drag to change its altitude)`;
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
    get title3d() {
      return t`Rally point: click the terrain to add one (drag it to move it, Shift+drag to change its altitude)`;
    },
  },
  {
    id: "survey",
    get label() {
      return t({ message: "Survey polygon", context: "map tool" });
    },
    icon: <IconSurvey />,
    get title() {
      return t`Survey polygon: click the map for each corner, then Finish; a click on an area selects it`;
    },
    get title3d() {
      return t`Survey polygon: click the terrain for each corner, then Finish (or Esc); drag a corner to change it`;
    },
  },
  {
    id: "surveyCircle",
    get label() {
      return t({ message: "Survey circle", context: "map tool" });
    },
    icon: <IconSurveyCircle />,
    get title() {
      return t`Survey circle: click its center, then drag its edge or type the radius; a click on an area selects it`;
    },
    get title3d() {
      return t`Survey circle: click its center on the terrain, then drag its edge or type the radius`;
    },
  },
  {
    id: "surveyLine",
    get label() {
      return t({ message: "Survey line", context: "map tool" });
    },
    icon: <IconSurveyLine />,
    get title() {
      return t`Survey line: click the map along a road, river or shore, then Finish; a click on an area selects it`;
    },
    get title3d() {
      return t`Survey line: click the terrain along a road, river or shore, then Finish (or Esc); drag a point to change it`;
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
    get title3d() {
      return t`GCS: click the terrain to place a ground station for Antenna LOS (drag it to move it, Shift+drag to change its antenna's height)`;
    },
  },
  {
    id: "runway",
    get label() {
      return t({ message: "RWY", context: "map tool: draw a runway, abbreviated" });
    },
    icon: <IconRunway />,
    get title() {
      return t`Runway tool: click the landing threshold, then the far end; waypoints can then be held on its approach`;
    },
    get title3d() {
      return t`Runway: click the landing threshold on the terrain, then the far end; waypoints can then be held on its approach`;
    },
  },
];

/** The map drives the table: shows list `m` in the Mission panel. */
export const showList = (m: PlanMode) => {
  if (planModeStore.get() !== m) setPlanMode(m);
};

/** The points inside a box or lasso, of each list: selected (`add`: added to the selection), and
 *  the table shows the list with the most selected. */
export function selectInside(uids: Partial<Record<MissionKind, number[]>>, add: boolean) {
  selectAcross(uids, add);
  const counts = selectedCounts();
  const most = MISSION_KINDS.reduce((a, b) => (counts[b] > counts[a] ? b : a));
  if (counts[most] > 0) showList(most);
}

/** A click on the leg to item `end`: selects its two waypoints (home isn't a row to select), as in
 *  the table; `add`: added to the selection. */
export function selectLeg(end: number, add: boolean) {
  const s = planStore.get();
  const path = missionPath(s.home, s.items);
  const k = path.findIndex((p) => p.index === end);
  const ends = path
    .slice(Math.max(0, k - 1), k + 1)
    .filter((p) => p.index >= 0)
    .map((p) => s.items[p.index].uid);
  selectMany(ends, add, "mission");
  showList("mission");
}

/** What Fit shows, as [lon, lat]: mission, geofence, rally points, survey areas, runways and ground
 *  stations (the overlay files if there is none of those). `onGround`: without the mission and rally
 *  points, which the 3D view shows at their altitudes. */
export function planPoints(onGround = false): [number, number][] {
  const out: [number, number][] = [];
  const add = (lon: number, lat: number) => out.push([lon, lat]);
  const s = planStore.get();
  const pts = missionPath(s.home, s.items);
  if (pts.length && !onGround) greatCirclePath(pts.map((p) => [p.lon, p.lat])).forEach(([lon, lat]) => add(lon, lat));
  const f = fenceShapes(fenceStore.get().items);
  f.polygons.forEach((p) => p.vertices.forEach((v) => add(v.lon, v.lat)));
  f.circles.forEach((c) => circleRing(c.lat, c.lon, c.radius, "cw", 16).forEach(([lon, lat]) => add(lon, lat)));
  if (f.returnPoint) add(f.returnPoint.lon, f.returnPoint.lat);
  const rally = rallyStore.get().items;
  if (!onGround) rally.forEach((it) => add(it.y, it.x));
  // Every area's longitudes continuous with the first corner's (areas across 180° stay small).
  const ref = getSurveys().find((v) => v.area.length)?.area[0][1] ?? 0;
  getSurveys().forEach((v) => v.area.forEach(([lat, lon]) => add(unwrapLon(ref, lon), lat)));
  if (!onGround && gcsStore.get().home && s.home && (s.home.x !== 0 || s.home.y !== 0)) add(s.home.y, s.home.x);
  gcsStore.get().points.forEach((p) => add(p.lon, p.lat));
  for (const r of getRunways()) {
    add(r.lon, r.lat);
    add(unwrapLon(r.lon, r.endLon), r.endLat);
  }
  if (!out.length && !pts.length && !rally.length)
    overlayStore
      .get()
      .filter((o) => o.visible)
      .forEach((o) => shapePoints(o.shapes).forEach(([lat, lon]) => add(lon, lat)));
  return out;
}

/** The plan tools' state on one map. `el`: an element in its window (a pop-out has its own keys);
 *  `active`: the map edits the plan (false: nothing is touched). */
export function usePlanTools(el: RefObject<HTMLElement | null>, active = true) {
  const [firstTool] = useState(legacyTool);
  const [tool, setTool] = useSetting<AddTool | null>("plan.tool", firstTool);
  /** The fence polygon new clicks add corners to (null = the next click starts a new one). */
  const [drawing, setDrawingState] = useState<number | null>(null);
  const fence = useStore(fenceStore);
  const drawingCorners = drawing === null ? 0 : fence.items.filter((i) => i.poly === drawing).length;
  /** Box / Lasso select tool (not remembered: with one picked, a click on the map adds nothing). */
  const [areaTool, setAreaTool] = useState<AreaTool | null>(null);
  // The web planner on a phone: the tools bar shows one row (Click adds); the select tools open
  // with "More" (folded away to keep the map clear).
  const [toolsOpen, setToolsOpen] = useState(false);
  /** The survey new clicks add corners to (shared with the Survey editor's "Add corners"). */
  const surveyDrawing = useStore(surveyDrawingStore);
  /** The runway being drawn has its threshold: the next click puts its far end. */
  const runwayDrawing = useStore(runwayDrawingStore) !== null;
  const surveys = useThrottledStore(planStore, 100).surveys;
  const surveyDrawn = surveys?.find((v) => v.id === surveyDrawing);
  const surveyCorners = surveyDrawn ? surveyHandles(surveyDrawn).length : 0;
  // Event handlers registered once read the latest values through this.
  const live = useRef({ tool, drawing, areaTool });
  live.current = { tool, drawing, areaTool };
  const setDrawing = (p: number | null) => {
    live.current.drawing = p; // a second click may come before the next render
    setDrawingState(p);
  };

  // A polygon being drawn ends when the tool changes, or it disappears (undo, delete); a survey
  // area or line when another add tool is picked.
  useEffect(() => {
    if (!active) return;
    setDrawing(null);
    const drawn = getSurvey(surveyDrawingStore.get());
    if (tool !== null && !(drawn && tool === (drawn.line ? "surveyLine" : "survey"))) surveyDrawingStore.set(null);
    if (tool !== null && tool !== "runway") runwayDrawingStore.set(null);
  }, [tool, active]);
  // One thing is drawn at a time: an area started ends a half-drawn runway.
  useEffect(() => {
    if (active && (drawing !== null || surveyDrawing !== null)) runwayDrawingStore.set(null);
  }, [drawing, surveyDrawing, active]);
  useEffect(() => {
    if (drawing !== null && drawingCorners === 0) setDrawing(null);
  }, [drawing, drawingCorners]);
  // The map stopped editing: nothing stays picked up or half drawn.
  useEffect(() => {
    if (active) return;
    setAreaTool(null);
    setDrawing(null);
    runwayDrawingStore.set(null);
  }, [active]);
  // Esc puts Box / Lasso down.
  useEffect(() => {
    if (areaTool === null) return;
    const win = el.current?.ownerDocument.defaultView ?? window;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") setAreaTool(null);
    };
    win.addEventListener("keydown", onKey);
    return () => win.removeEventListener("keydown", onKey);
  }, [areaTool, el]);
  // Esc drops a runway with only its threshold.
  useEffect(() => {
    if (!active || !runwayDrawing) return;
    const win = el.current?.ownerDocument.defaultView ?? window;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") runwayDrawingStore.set(null);
    };
    win.addEventListener("keydown", onKey);
    return () => win.removeEventListener("keydown", onKey);
  }, [runwayDrawing, active, el]);
  // Esc / Enter finish the polygon (fence) or the survey area.
  useEffect(() => {
    if (!active || (drawing === null && surveyDrawing === null)) return;
    const win = el.current?.ownerDocument.defaultView ?? window;
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Escape" && e.key !== "Enter") return;
      setDrawing(null);
      surveyDrawingStore.set(null);
    };
    win.addEventListener("keydown", onKey);
    return () => win.removeEventListener("keydown", onKey);
  }, [drawing, surveyDrawing, active, el]);

  /** Pick up an add tool, or put it down (null). Picking one puts Box / Lasso down and shows its
   *  list in the Mission panel. */
  const pickAddTool = (a: AddTool | null) => {
    setTool(a);
    if (a === null) return;
    setAreaTool(null);
    setPlanMode(toolMode(a));
  };

  /** A click with a fence tool (default: the one picked). */
  const fenceClick = (lat: number, lon: number, ft: FenceTool = isFenceTool(live.current.tool) ? live.current.tool : "polyIn") => {
    if (ft === "polyIn" || ft === "polyOut") {
      // While a polygon is being drawn, a click adds a corner to it and keeps its kind: one
      // started (or reopened) from the right-click menu may differ from the toolbar tool. The
      // tool only decides the kind of a new polygon.
      let poly = live.current.drawing;
      const current = poly === null ? undefined : fenceStore.get().items.find((i) => i.poly === poly);
      const inclusion = current ? isInclusion(current) : ft === "polyIn";
      if (poly === null || !current) {
        poly = newPolygonId();
        setDrawing(poly);
      }
      addVertex(lat, lon, poly, inclusion);
    } else if (ft === "circleIn" || ft === "circleOut") {
      addCircle(lat, lon, getSetting("plan.defaultFenceRadius", 100), ft === "circleIn");
    } else setReturnPoint(lat, lon);
  };

  /** A click on the map (not on a marker or a leg). `surveyAt`: the survey area there, if any;
   *  `atEnd`: a waypoint goes at the end of the mission, else after the selected one. */
  const click = (lat: number, lon: number, surveyAt: () => number | null, atEnd: boolean) => {
    const a = live.current.tool;
    // A runway with its threshold set: its far end, whatever the tool (it may be from the right-click menu).
    if (runwayDrawingStore.get() !== null) {
      showList("runway");
      runwayClick(lat, lon);
      // Drawn: the tool is put down, so the next click doesn't start another runway.
      if (a === "runway" && runwayDrawingStore.get() === null) {
        live.current.tool = null; // a click may come before the next render
        setTool(null);
      }
      return;
    }
    // An area being drawn takes the clicks until Finish: a survey's (asked for: whatever the
    // tool) or, with a survey tool, a new one is started.
    const surveyId = surveyDrawingStore.get();
    if (surveyId !== null || isSurveyTool(a)) {
      if (surveyId !== null && getSurvey(surveyId)) return addCorner(surveyId, lat, lon);
      const under = surveyAt();
      if (under !== null) return selectSurvey(under);
      if (!isSurveyTool(a)) return;
      showList("survey");
      if (a === "surveyCircle") newCircleSurvey(lat, lon);
      else surveyDrawingStore.set(a === "surveyLine" ? newLineSurvey([[lat, lon]]) : newSurvey([[lat, lon]]));
      return;
    }
    // So does a fence polygon (one started from the right-click menu too, whatever the tool).
    if (live.current.drawing !== null) {
      showList("fence");
      return fenceClick(lat, lon);
    }
    // With no tool or the waypoint's, a click on a survey area selects it.
    const under = a === null || a === "waypoint" ? surveyAt() : null;
    if (under !== null) {
      selectSurvey(under);
      return showList("survey");
    }
    if (a === null) return;
    showList(toolMode(a));
    if (a === "home") placeHome(lat, lon);
    else if (a === "gcs") addGcsPoint(lat, lon);
    else if (a === "runway") runwayClick(lat, lon);
    else if (a === "waypoint") addItem(newWaypoint(lat, lon), atEnd, "mission");
    else if (a === "rally") addItem(newRallyPoint(lat, lon), true, "rally");
    else fenceClick(lat, lon, a);
  };

  return {
    tool,
    drawing,
    drawingCorners,
    setDrawing,
    surveyDrawing,
    /** The survey being drawn goes along a line: it has points, not corners. */
    surveyLine: !!surveyDrawn?.line,
    surveyCorners,
    runwayDrawing,
    areaTool,
    setAreaTool,
    toolsOpen,
    setToolsOpen,
    /** The Tools column's class (MapControls toolsClass). */
    toolsClass: `plan-tools${PHONE && !toolsOpen ? " collapsed" : ""}`,
    live,
    pickAddTool,
    fenceClick,
    click,
  };
}
export type PlanTools = ReturnType<typeof usePlanTools>;

/** The box beside the Tools column while an area is drawn, level with its tools: how many corners it
 *  has (`line`: the line's points), and Finish. Beside, not in the column: no tool moves. */
function DrawingStatus({ corners, line = false, title, onFinish }: { corners: number; line?: boolean; title: string; onFinish: () => void }) {
  return (
    <div className="tool-context">
      {line
        ? corners < 2
          ? plural(corners, { one: "# point (needs 2+)", other: "# points (needs 2+)" })
          : plural(corners, { one: "# point", other: "# points" })
        : corners < 3
          ? plural(corners, { one: "# corner (needs 3+)", other: "# corners (needs 3+)" })
          : plural(corners, { one: "# corner", other: "# corners" })}
      <button onClick={onFinish} title={title}>
        <Trans context="button: finish drawing an area">Finish</Trans>
      </button>
    </div>
  );
}

/** The Tools column's plan tools: every tool at once, in groups; the add tool picked (setting
 *  plan.tool) adds on a left-click. Box or Lasso picked up takes the click instead, so then none
 *  shows on. `threeD`: the 3D view's hints. */
export function PlanToolbar({ tools, threeD = false }: { tools: PlanTools; threeD?: boolean }) {
  const { tool, areaTool, setAreaTool, drawing, surveyDrawing, toolsOpen, setToolsOpen, pickAddTool } = tools;
  const addButton = (a: (typeof ADD_TOOLS)[number]) => {
    const on = tool === a.id && !areaTool;
    return (
      <ToolButton
        key={a.id}
        icon={a.icon}
        label={a.label}
        className={isSurveyTool(a.id) ? "survey" : undefined}
        active={on}
        title={`${threeD ? a.title3d : a.title}. ${t`Click again to put it down.`}`}
        onClick={() => pickAddTool(on ? null : a.id)}
      />
    );
  };
  return (
    <>
      <div className="tool-section">
        <div className="tool-group add-tools" role="group" aria-label={t({ message: "Add", context: "group of map tools that add items" })}>
          {ADD_TOOLS.filter((a) => !isSurveyTool(a.id)).map(addButton)}
        </div>
        {tools.runwayDrawing && (
          <div className="tool-context">
            <Trans comment="Drawing a runway: its landing threshold is set">Click the runway's far end</Trans>
            <button onClick={() => runwayDrawingStore.set(null)} title={t`Drop this runway (Esc)`}>
              <Trans>Cancel</Trans>
            </button>
          </div>
        )}
      </div>
      <div className="tool-section">
        <div className="tool-group survey-tools" role="group" aria-label={t({ message: "Survey", context: "plan mode tab: survey areas" })}>
          {ADD_TOOLS.filter((a) => isSurveyTool(a.id)).map(addButton)}
        </div>
        {surveyDrawing !== null && (
          <DrawingStatus
            corners={tools.surveyCorners}
            line={tools.surveyLine}
            title={
              tools.surveyLine
                ? t`Finish this survey line (Esc); drag its points to change it`
                : t`Finish this survey area (Esc); drag its corners to change it`
            }
            onFinish={() => surveyDrawingStore.set(null)}
          />
        )}
      </div>
      <div className="tool-section">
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
                title={`${threeD ? ft.title3d : ft.title}. ${t`Click again to put the tool down.`}`}
                onClick={() => pickAddTool(on ? null : ft.id)}
              />
            );
          })}
        </div>
        {drawing !== null && (
          <DrawingStatus
            corners={tools.drawingCorners}
            title={t`Finish this polygon (Esc); the next click starts a new one`}
            onFinish={() => tools.setDrawing(null)}
          />
        )}
      </div>
      <div className="tool-group area-tools" role="group" aria-label={t`Select on the map`}>
        <ToolButton
          icon={<IconBox />}
          label={t({ message: "Box", context: "map tool: box select" })}
          active={areaTool === "box"}
          onClick={() => setAreaTool(areaTool === "box" ? null : "box")}
          title={
            threeD
              ? t`Box select: drag a rectangle to select the points seen inside it, of every list shown (hold Ctrl to add to the selection). Right-drag still moves the view. Esc puts the tool down.`
              : t`Box select: drag a rectangle to select the points inside it, of every list shown (hold Ctrl to add to the selection). Shift+drag does this without picking the tool. Esc puts the tool down.`
          }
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
  );
}

/** Under the tools, while items of more than one list are selected (Box / Lasso, Ctrl+click):
 *  how many of each; a chip shows its list in the Mission panel, its ✕ takes that list out of the
 *  selection. */
export function SelectionChips() {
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
