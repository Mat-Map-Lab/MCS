// The Map panel's 3D view (issue #154; its 3D button, MapView.tsx): the terrain within its radius of the vehicle (terrainRadius.ts, SETTINGS > General), easing into a flat plane
// at its edge (Rust's Terrain3d tiles, terrain3d.ts), colored on a hypsometric scale from the lowest to the highest ground in that
// circle or covered with the map type chosen as on the 2D maps, with the vehicle, its trail, the
// mission path and the KML overlays at their altitudes (scene3d.ts, kml3d.ts). Cameras: Orbit (the
// user's, around the vehicle or a picked point: orbit.ts), Chase (behind and above the vehicle)
// and Cockpit (with the HUD drawn over it, lined up with the view). Telemetry is smoothed
// (map/motion.ts). Waypoint markers, numbered as on the 2D maps, can be turned off (waypoints3d.ts),
// and so can the ground check's (CFIT) marks, the same as the 2D maps' (groundMarks3d.ts).
// With no vehicle the view is around the plan's home (or the last one used) and shows the plan
// being edited (planView.ts), with the Orbit camera.
// In Plan mode (`editing`) the view shows the plan and edits it with the 2D map's own tools
// (plan/planTools.tsx: Home, Waypoint, the fence shapes, Box / Lasso…) and right-click menu
// (plan/PlanMenu.tsx): a click on the terrain adds, a click on a leg selects its waypoints, Fit
// shows the whole plan. A marker drags over the ground at its altitude, Shift+drag changes its
// altitude, Ctrl+click adds it to the selection (Delete, undo: the planning shortcuts); rally
// points the same, and ground stations (GCS: Shift+drag sets the antenna's height).
// Flying (neither), a right-click offers the 2D Flight Map's menu (map/FlightMenu.tsx: Fly To Here,
// measure, Jump to…) at the ground clicked, and Fly To Here's target is pinned on the ground.
// In Review mode (`review`) it shows the open log instead: its tracks at their altitudes as
// logged, and its vehicle at the moment playing (else the one clicked, else the start), drawn at
// the moment pointed at; along a track the pointer points at its moment, a click keeps it, a
// right-click offers Play from here and Add bookmark here (logReview/BookmarkMenu.tsx); the log's
// bookmarks are numbered marks (right-click: Remove), and the Bookmark tool bookmarks a click.
// Synthetic Vision (issue #204) is the same view as a HUD's background (hud/HudPanel.tsx): Cockpit with the HUD only.
import { t } from "@lingui/core/macro";
import { Trans } from "@lingui/react/macro";
import { type ComponentType, type ReactNode, useEffect, useMemo, useRef, useState } from "react";
import { AttributionControl, LngLat, Map as MlMap } from "maplibre-gl";
import { ensureMaplibreCss } from "../map/maplibreSetup";
import { rightDragGuard } from "../map/rightDrag";
import { missionRgba } from "../map/missionColors";
import type { LayerGroup } from "../map/layerGroups";
import { api } from "../../core/api";
import { dataDirStore } from "../../core/dataDir";
import { getSetting, subscribeSetting } from "../../core/settings";
import { WEB } from "../../core/platform";
import { useStore } from "../../core/store";
import { themeStore } from "../../core/theme";
import { datasetsFor, terrainStore } from "../../core/terrainSource";
import { linkStore, selectedSysidStore, snapshotStore, vehicleStore } from "../../core/telemetry";
import type { Home, LosResult, LosStatus, MissionItem, ReviewSummary, TerrainRange, VehicleState } from "../../core/types";
import { ALT_FRAMES, type Family, PLANE, catalogStore, isPositional, setField } from "../../mission/catalog";
import { sameList } from "../map/listLayers";
import { ListsLegend } from "../map/ListsLegend";
import { extraLines } from "../../mission/extraLines";
import { JumpMarks3d, jumpLines3d } from "./jumpMarks3d";
import "../map/mapView.css";
import type { ListsLegendState } from "../map/listGroups";
import { vehicleListStore, vehicleMissionStore } from "../../mission/vehicleMission";
import { useFallbackValues } from "../../mission/fallbacks";
import { useGroundCheck } from "../../mission/groundCheck";
import { missionJumps } from "../../mission/jumps";
import {
  type RowKey,
  beginPointDrag,
  checkpoint,
  currentFamily,
  fenceStore,
  isCircle,
  docStore,
  rallyStore,
  updateItem,
  dragPoint,
  editPoint,
  endPointDrag,
  firstSeq,
  graphCursorStore,
  planModeStore,
  pointDragStepTaken,
  planStore,
  pointDragStore,
  select,
  selectedUids,
  setPlanMode,
  toggleSelect,
  usePlanFamily,
  type PlanItem,
} from "../../mission/planStore";
import { wrapLon } from "../../mission/greatCircle";
import { surveyHandles } from "../../mission/survey";
import {
  dragHandle,
  dropHandle,
  getSurvey,
  placeSurveyCenter,
  selectSurvey,
  shownSurveys,
  surveyDraftStore,
  surveyDrawingStore,
  surveyPickStore,
  surveySelStore,
} from "../../mission/surveyStore";
import { fenceShapes } from "../../mission/fence";
import { routeLegs, routePoints, routeProfile } from "../../mission/profile";
import { missionRadii } from "../../mission/radii";
import { ALT_SLOPE_MIN_DEFAULT, flownVisits, groundAt, loiterPaths, useGroundLookup } from "../../mission/terrainLegs";
import { flownLegs, flownPath, legNear } from "./flownPath";
import { HudCanvas } from "../hud/HudCanvas";
import { openHudDetail } from "../hud/HudPanel";
import { HUD_FIELD_OF_VIEW } from "../hud/hudWidgets";
import { noPosition } from "../hud/drawHud";
import { usePanelKey, usePanelSetting } from "../instances";
import { MAP_TYPE_KEY, addCursorSlot, addViewSlot, followTileChanges, useMapTypeSync } from "../map/baseMap";
import { IconCenter, IconFit, IconChase, IconCockpit, IconHud, IconOrbit, LayerToggle, LayersSection, MapControls, ViewButton } from "../map/MapControls";
import { syncLoopLayers } from "../map/loopOverlay";
import { syncTerrainOverlay } from "../map/terrainOverlay";
import { CursorWrap } from "../map/dragWrap";
import { MAP_TYPES, allLayers, buildStyle } from "../map/mapTypes";
import { trackStyleReady } from "../map/styleReady";
import { TRACK_LENGTH_KEY, trackStore } from "../map/track";
import { ClearTrackMenuItem, ClearTrackTool, TrackLengthOption } from "../map/TrackControls";
import { WindIndicator } from "../map/WindIndicator";
import { KmlLayers, rgba } from "./kml3d";
import {
  ALL_LEVELS,
  LEVELS_KEY,
  MESSAGES_KEY,
  MISSION_KEY,
  cursorStore,
  docStore as logDocStore,
  hoverMoment,
  keptMoment,
  latestAt,
  showMoment,
} from "../../logReview/reviewStore";
import { MessageTip, messageDots, tipLines } from "../../logReview/messageDots";
import { useSetting } from "../../core/settings";
import { bookmarkHere, playheadAt } from "../../logReview/timeline";
import { mainPath, passesNear, pathColor, poseAt } from "../../logReview/logGeometry";
import { AreaSelect, pointInPolygon } from "../map/areaSelect";
import { FlightMenu, type FlightMenuAt } from "../map/FlightMenu";
import { type FlyToPoint, FlyToAltDialog } from "../map/FlyTo";
import { GuidedTargetOverlay } from "../map/guidedOverlay";
import { JumpToDialog, JumpToMenuItem } from "../map/JumpTo";
import { MeasureTool } from "../map/measure";
import { MeasureMenuItems } from "../map/MeasureMenuItems";
import { PlanMenu, type PlanMenuAt } from "../plan/PlanMenu";
import { PlanToolbar, SelectionChips, planPoints, selectInside, selectLeg, usePlanTools } from "../plan/planTools";
import { SIM_START_LAYER, SimStartMenuItem, useSimStartFlag, useSimStartLayer } from "../sim/simStart";
import { BookmarkTool } from "../../logReview/BookmarkTool";
import { LogLayerSections, useLogLayers } from "../../logReview/logLayers";
import { lightLatest, missionHitEl, missionHits } from "../../logReview/missionHits";
import { bookmarkMarkEl, useBookmarkMarks } from "../../logReview/bookmarkMarks";
import { BookmarkMenu, type BookmarkMenuAt } from "../../logReview/BookmarkMenu";
import { useLineColors } from "../tuning/LivePlot";
import { Fence3d, noVehicle } from "./fence3d";
import { Surveys3d, surveyUnder } from "./surveys3d";
import { Motion, type Pose, TargetBearing } from "../map/motion";
import { type CursorPos, CursorReadout } from "../map/CursorReadout";
import { MAP_KEYS } from "../map/mapModes";
import { fittedTo } from "../../logReview/logShown";
import { type ViewLink, distOfZoom, firstFixOf, followOf, lastTurn, seenGround, setFollowOf, zoomOfDist } from "./viewLink";
import { HOME_GLIDE_MS, Orbit, type Pivot, fitView, orbitCamera } from "./orbit";
import { useExpectedPath } from "./expectedPath";
import { PLAN_EDIT_MS, PLAN_MS, planPlace, usePlanShown } from "./planView";
import { EXPECTED_CSS, type Point3, Scene3d, TRAIL_CSS } from "./scene3d";
import { LAYER_3D, TerrainFollower, distM, reliefRamp, retryWhile } from "./terrain3d";
import { contourInterval } from "./terrainGrid";
import { type TerrainView, formatRadius, getTerrainRadius, subscribeTerrainRadius, useTerrainRadius } from "./terrainRadius";
import { decimalsFor, formatQ, getUnits, unit, useUnits } from "../../core/units";
import { playbackRate, tlogStore } from "../../core/tlog";
import { VehicleFeed } from "./vehicleFeed";
import { type Mark, WaypointMarks } from "./waypoints3d";
import { GroundMarks3d, groundPoints } from "./groundMarks3d";
import {
  LOS_CSS,
  OVERLAP_CSS,
  LOS_RGBA,
  JOIN_GAP_S,
  type LiveLos,
  MIN_OVERLAP_S,
  overlaps,
  overlapUnknownShare,
  unknownShare,
  TAKEOFF_S,
  antennaOf,
  homePosition,
  losLines,
  LOS_LABEL,
  losReportStore,
  obstructions,
  statusesAt,
  UNKNOWN_CSS,
  radioOf,
  severalChecked,
  obstructedTime,
  vehicleCruise,
} from "./antennaLos";
import { AntennaLosSection } from "./AntennaLosSection";
import { gcsStore } from "../../mission/gcs";
import { getRunway, heldPoints, moveRunwayEnd, runwayDrawingStore, runwaySelStore } from "../../mission/runways";
import { RUNWAY_DIMS_KEY } from "../../mission/runwayDims";
import { runwayEndLabels } from "../../mission/runwayNames";
import { RunwayLayers, runwayFeatures } from "../map/runwayOverlay";
import { gcsPickStore, placePicked, stationsOf, updateGcsPoint } from "../../mission/gcsEdit";

export type CameraMode = "orbit" | "chase" | "cockpit";
const CAMERAS: { id: CameraMode; label: string; title: string; icon: ComponentType }[] = [
  {
    id: "orbit",
    get label() {
      return t({ message: "Orbit", context: "3D map camera" });
    },
    title: "",
    icon: IconOrbit,
  },
  {
    id: "chase",
    get label() {
      return t({ message: "Chase", context: "3D map camera" });
    },
    get title() {
      return t`Chase: behind and above the vehicle`;
    },
    icon: IconChase,
  },
  {
    id: "cockpit",
    get label() {
      return t({ message: "Cockpit", context: "3D map camera" });
    },
    get title() {
      return t`Cockpit: from the vehicle, looking ahead`;
    },
    icon: IconCockpit,
  },
];
export const EXAGGERATIONS = [1, 1.5, 2, 3, 5];

/** What covers the terrain: elevation colors, or the map type chosen as on the 2D maps. */
export type Ground = "elevation" | "map";
const CHASE_BACK_M = 150;
const CHASE_UP_M = 45;
/** Cockpit: how far ahead the camera aims (see where it is used); its near plane is then ~1 m out. */
const COCKPIT_LOOK_M = 50;
/** The Orbit camera keeps at least this high above the ground under it (scene meters). */
const ORBIT_CLEAR_M = 25;
/** A double-click is on the terrain when the point found under it projects back this close. */
const PICK_PX = 3;
/** A press that moves less than this (CSS px) before it is let go is a click, not a drag. */
const CLICK_PX = 5;
/** Shift+drag: meters of altitude per pixel when the view gives no scale (looking straight down). */
const ALT_M_PER_PX = 1;

/** Editing: how near the pointer a leg is picked, CSS px (the 2D map: missionOverlay LEG_HIT_PX). */
const LEG_HIT_PX = 6;
/** Jump to: a position is looked at from at most this far, m. */
const JUMP_DIST_M = 1500;

/** A fence circle's radius, m. */
const radiusOf = (it: MissionItem | undefined) => (it ? (fenceShapes([it]).circles[0]?.radius ?? 0) : 0);

/** What a handle on the ground edits (areaShown): a fence item (by its index in the fence list) or
 *  a survey area's corner (a circle's center or edge: surveyHandles), or a runway's end (0: the
 *  landing threshold). */
type AreaHandle = { kind: "fence"; index: number } | { kind: "survey"; id: number; i: number } | { kind: "runway"; id: number; end: 0 | 1 };

/** What a marker drag does (dragMarker): moves the point over the ground at its altitude, or with
 *  Shift its altitude (`lift`: false for none). `first`: the drag's first change (its undo step). */
interface MarkerDrag {
  /** Where it is now: lon, lat. */
  now(): [number, number] | null;
  /** Its altitude, m AMSL as drawn: the height it moves at. */
  alt: number;
  /** True: the point moved (false: refused, a locked position). */
  move(lat: number, lon: number, first: boolean): boolean;
  /** Its own altitude value now (a waypoint's z, an antenna's height). */
  liftBase(): number;
  /** That value set (false: refused, nothing changed). */
  lift: ((value: number, first: boolean) => boolean) | false;
  /** The tip shown beside it while Shift+dragged, from its own altitude value. */
  liftText(value: number): string;
  end(): void;
}

/** A marker dragged (from its pointerdown `e`) over the map (`box`: its container's rect), as `d`
 *  says; the function returned ends it early (as letting go). Shift is read on every move: pressing or letting it go mid-drag switches between moving
 *  over the ground and changing the altitude, each from where the point is then. */
function dragMarker(e: PointerEvent, box: DOMRect, scene: Scene3d, d: MarkerDrag, tip: (t: { x: number; y: number; text: string } | null) => void): () => void {
  let alt = d.alt;
  let mode: "move" | "lift" | null = null;
  let off: [number, number] = [0, 0];
  let from = { y: 0, value: 0, alt: 0, pxPerM: 1 / ALT_M_PER_PX };
  let changed = false;
  const showLift = (x: number, y: number, value: number) => tip({ x: x - box.left, y: y - box.top, text: d.liftText(value) });
  const begin = (lift: boolean, x: number, y: number) => {
    mode = lift ? "lift" : "move";
    const ll = d.now();
    const at = ll ? (scene.toScreen?.([ll[0], ll[1], alt]) ?? null) : null;
    if (lift) {
      // Pixels per meter of altitude where the marker is.
      const up = ll ? (scene.toScreen?.([ll[0], ll[1], alt + 10]) ?? null) : null;
      from = { y, value: d.liftBase(), alt, pxPerM: at && up && at[1] - up[1] > 0.5 ? (at[1] - up[1]) / 10 : 1 / ALT_M_PER_PX };
      showLift(x, y, from.value);
    } else {
      // The pointer's offset from the marker's center, kept while it moves over the ground.
      off = at ? [x - box.left - at[0], y - box.top - at[1]] : [0, 0];
      tip(null);
    }
  };
  const canLift = d.lift !== false;
  begin(e.shiftKey && canLift, e.clientX, e.clientY);
  const win = (e.target as HTMLElement).ownerDocument.defaultView ?? window;
  const move = (ev: PointerEvent) => {
    const lift = ev.shiftKey && canLift;
    if (mode !== (lift ? "lift" : "move")) begin(lift, ev.clientX, ev.clientY);
    if (lift && d.lift) {
      const dz = Math.round((from.y - ev.clientY) / from.pxPerM);
      if (d.lift(from.value + dz, !changed)) {
        changed = true;
        alt = from.alt + dz;
      }
      return showLift(ev.clientX, ev.clientY, from.value + dz);
    }
    const to = scene.toAltitude?.(ev.clientX - box.left - off[0], ev.clientY - box.top - off[1], alt);
    if (!to) return;
    if (d.move(to[1], wrapLon(to[0]), !changed)) changed = true;
  };
  let done = false;
  const up = () => {
    if (done) return;
    done = true;
    win.removeEventListener("pointermove", move);
    win.removeEventListener("pointerup", up);
    win.removeEventListener("pointercancel", up);
    d.end();
    tip(null);
  };
  win.addEventListener("pointermove", move);
  win.addEventListener("pointerup", up);
  win.addEventListener("pointercancel", up);
  return up;
}

/** A marker pressed while editing: selects it as a table row click does (Ctrl: adds to the
 *  selection or takes it out; true: that was all) and shows its list. */
function pressRow(kind: "mission" | "rally" | "fence", uid: number, e: PointerEvent): boolean {
  if (planModeStore.get() !== kind) setPlanMode(kind);
  if (e.ctrlKey || e.metaKey) {
    toggleSelect(uid, kind);
    return true;
  }
  if (!selectedUids(docStore(kind).get()).includes(uid)) select(uid, kind);
  return false;
}
/** Antenna LOS: how near the pointer a point of the checked path is hovered, CSS px. */
const HOVER_PX = 12;
/** Antenna LOS: how often the line to the vehicle is checked again, ms. */
const LIVE_LOS_MS = 1000;
/** Antenna LOS of a plan being edited: checked once it has been left alone this long, ms. */
const PLAN_LOS_MS = 400;
/** With no vehicle the picture only changes when something in it does: redrawn this often, ms, and
 *  at once when the camera moves. */
const IDLE_DRAW_MS = 250;
/** A home moved farther than this is another place: the camera jumps there instead of gliding. */
const GLIDE_MAX_M = 30_000;
/** The hover text of an obstructed stretch's badge: `time` to fly it at `speed`, null with no cruise
 *  speed known; `several`: more than one ground station checked. */
function obstructedTitle(several: boolean, blocked: boolean, length: string, time: string | null, speed: string): string {
  if (time !== null) {
    if (blocked)
      return several
        ? t`No ground station sees the vehicle clearly: Terrain blocks the line of sight for ${length} of the path: about ${time} at ${speed}`
        : t`Terrain blocks the line of sight for ${length} of the path: about ${time} at ${speed}`;
    return several
      ? t`No ground station sees the vehicle clearly: The Fresnel zone is obstructed for ${length} of the path: about ${time} at ${speed}`
      : t`The Fresnel zone is obstructed for ${length} of the path: about ${time} at ${speed}`;
  }
  if (blocked)
    return several
      ? t`No ground station sees the vehicle clearly: Terrain blocks the line of sight for ${length} of the path (no cruise speed known for a time)`
      : t`Terrain blocks the line of sight for ${length} of the path (no cruise speed known for a time)`;
  return several
    ? t`No ground station sees the vehicle clearly: The Fresnel zone is obstructed for ${length} of the path (no cruise speed known for a time)`
    : t`The Fresnel zone is obstructed for ${length} of the path (no cruise speed known for a time)`;
}
const orbitHelp = () =>
  t`Orbit: Drag: turn · Right-drag or Shift-drag: move · Wheel: zoom · Double-click: orbit that point · Home: back to the vehicle (with none: to home)`;
const expectedHelp = () =>
  t`An estimate of what the aircraft will fly of the mission, from its parameters: airspeed, turns (L1 navigation, bank limit), climbs and descents (TECS). Hypothetical performance, not a prediction to rely on: still air, and an aircraft that achieves what its parameters ask for. Climbs in steep turns may take a little longer than shown. Don't use it to judge terrain or obstacle clearance.`;
const GROUND_BEYOND = "#4a4a48";
const SKY = { "sky-color": "#3d7fd6", "horizon-color": "#cfe3f7", "fog-color": "#cfe3f7", "sky-horizon-blend": 0.6, "atmosphere-blend": 0 };

const D2R = Math.PI / 180;

function skyFor(fog: boolean) {
  return { ...SKY, "fog-ground-blend": fog ? 0.6 : 1, "horizon-fog-blend": fog ? 0.8 : 0 };
}

/** Mission points with their altitudes, m AMSL (terrain frames from the terrain the maps use), and
 *  their markers' labels: H for home, else the item number as in the table; `path`: the mission's
 *  line. A point whose height isn't known yet is left out, not drawn at a guessed height, and the
 *  line has a gap there (it doesn't join its neighbors directly): a terrain-frame point whose
 *  ground is unknown (`unknown`: ask again), or one above home while no home is known (the
 *  mission's, else the vehicle's: `vehicleHomeAlt`, m AMSL). `partial`: some point was left out. */
export async function missionPoints(
  home: MissionItem | null,
  items: MissionItem[],
  vehicleHomeAlt: number | null = null,
): Promise<{ marks: Mark[]; path: Point3[][]; unknown: boolean; partial: boolean }> {
  // A mission home of 0, 0 isn't set (as for the line: `route`).
  const homeAlt = home && (home.x !== 0 || home.y !== 0) ? home.z : vehicleHomeAlt;
  const pos = items.map((it, index) => ({ it, index })).filter(({ it }) => isPositional(it) && (it.x !== 0 || it.y !== 0));
  const terrainIdx = pos.map(({ it }, i) => (it.frame === 10 || it.frame === 11 ? i : -1)).filter((i) => i >= 0);
  const ground = terrainIdx.length
    ? await api.terrainElevations(
        terrainIdx.map((i) => [pos[i].it.x, pos[i].it.y]),
        "maps",
      )
    : [];
  const marks: Mark[] = [];
  const path: Point3[][] = [[]];
  const add = (m: Mark) => {
    marks.push(m);
    path[path.length - 1].push(m.p);
  };
  const gap = () => {
    if (path[path.length - 1].length) path.push([]);
  };
  let unknown = false;
  let partial = false;
  if (home && (home.x !== 0 || home.y !== 0)) add({ p: [home.y, home.x, home.z], label: "H", index: -1 });
  pos.forEach(({ it, index }, i) => {
    let alt: number | null = it.z;
    if (it.frame === 3 || it.frame === 6) alt = homeAlt === null ? null : homeAlt + it.z;
    const t = terrainIdx.indexOf(i);
    if (t >= 0) {
      const g = ground[t] ?? null;
      if (g === null) unknown = true;
      alt = g === null ? null : g + it.z;
    }
    if (alt === null) {
      partial = true;
      gap();
    } else add({ p: [it.y, it.x, alt], label: String(index + 1), index, uid: (it as Partial<PlanItem>).uid });
  });
  return { marks, path: path.filter((l) => l.length), unknown, partial };
}

/** Draws the mission's points with `draw` (false: nowhere to draw, stop), again whenever a
 *  ground height was unknown, until all are known or the returned stop is called. */
export function followMission(
  home: MissionItem | null,
  items: MissionItem[],
  vehicleHomeAlt: number | null,
  draw: (points: { marks: Mark[]; path: Point3[][]; partial: boolean }) => boolean,
): () => void {
  return retryWhile(async (live) => {
    const points = await missionPoints(home, items, vehicleHomeAlt);
    if (!live() || !draw(points)) return false;
    return points.unknown;
  });
}

/** The order of a view's followLatest calls: the last started, the last drawn. */
export interface DrawOrder {
  started: number;
  drawn: number;
}

/** As followMission, for points that change faster than their ground is looked up (a drag: the
 *  plan changes every frame, and with many waypoints the lookup takes longer): the stop returned
 *  doesn't drop an answer on its way, it still draws unless a newer one (by `order`) has; else
 *  each change would drop the one before and the markers stay where they were until the drag
 *  stops. Only the latest looks again for ground that wasn't known. */
export function followLatest(
  order: DrawOrder,
  home: MissionItem | null,
  items: MissionItem[],
  vehicleHomeAlt: number | null,
  draw: (points: { marks: Mark[]; path: Point3[][]; partial: boolean }) => boolean,
): () => void {
  const seq = ++order.started;
  let latest = true;
  // The task ignores `live`: stopping only cancels the looks not yet started.
  const stop = retryWhile(async () => {
    const points = await missionPoints(home, items, vehicleHomeAlt);
    if (seq < order.drawn || !draw(points)) return false;
    order.drawn = seq;
    return latest && points.unknown;
  });
  return () => {
    latest = false;
    stop();
  };
}

/** Elevation colors: the relief on, every map layer and overlay (Terrain, a radar loop) off. A map:
 *  the relief off (useMapTypeSync shows the chosen type's layers and overlay), lighter shading
 *  over the imagery. */
function applyGround(map: MlMap, ground: Ground) {
  if (map.getLayer("relief")) map.setLayoutProperty("relief", "visibility", ground === "elevation" ? "visible" : "none");
  if (map.getLayer("shade")) map.setPaintProperty("shade", "hillshade-exaggeration", ground === "elevation" ? 0.4 : 0.15);
  if (ground === "elevation") {
    for (const name of allLayers()) if (map.getLayer(name)) map.setLayoutProperty(name, "visibility", "none");
    syncTerrainOverlay(map, null);
    syncLoopLayers(map, null, [], undefined);
  }
}

/** The terrain point under a screen point (m AMSL, as Orbit's pivot), or null where the view
 *  shows none (the sky, or where no terrain tile has loaded). MapLibre's unproject falls back to
 *  sea level where its ray misses the terrain; such a point projects back elsewhere on screen,
 *  while one on the terrain (sea-level ground too) projects back to the point clicked. */
function pickGround(map: MlMap, x: number, y: number): Pivot | null {
  const ex = map.getTerrain()?.exaggeration;
  if (!ex) return null; // no terrain yet
  const at = map.unproject([x, y]);
  // No terrain tile with its heights under the point (none loaded there yet): MapLibre's
  // fallback, a plane at sea level, isn't ground the view shows.
  if (map.terrain?.coverage.sample(at) === undefined) return null;
  const ground = map.queryTerrainElevation(at);
  if (ground === null) return null;
  const back = map.project(at);
  if (Math.hypot(back.x - x, back.y - y) > PICK_PX) return null;
  return [at.lng, at.lat, ground / ex];
}

type Setting<T> = [T, (v: T) => void];
/** A 3D view's own settings (per panel copy): the 3D Flight Map and Synthetic Vision keep theirs
 *  apart. Keys are written out in full (profile.test.ts finds them in the code). */
interface View3dSettings {
  exag: Setting<number>;
  fog: Setting<boolean>;
  ground: Setting<Ground>;
  /** Numbered markers at the waypoints, each on a stalk to the ground. */
  showMarks: Setting<boolean>;
  /** What else the Layers panel hides: "mission" (its line), "trail", "kml". */
  hidden: Setting<string[]>;
  /** This copy's map type (when the ground is a map); a new copy starts with the Flight Map's. */
  typeKey: string;
  /** This view's overlay (Terrain, a radar loop…): the 3D Flight Map and Synthetic Vision each
   *  have their own, not the 2D maps' shared one; starts with none. */
  overlayKey: string;
  /** Expected path shown (the 3D Flight Map's; Synthetic Vision has none). */
  expectedPath?: Setting<boolean>;
  /** Antenna LOS shown (the 3D Flight Map's; Synthetic Vision has none). Its antenna and radio
   *  are one setting for every copy (ANTENNA_LOS_KEY). */
  antennaLos?: Setting<boolean>;
  /** Whose terrain radius it shows (SETTINGS > General, terrainRadius.ts): one for every copy. */
  terrainView: TerrainView;
}

/** A compact attribution starts open, and MapLibre folds it only when the map is dragged (never,
 *  here): fold it once, as soon as it has text; its ⓘ button opens it again. */
function foldAttribution(map: MlMap) {
  const fold = () => {
    const el = map.getContainer().querySelector(".maplibregl-ctrl-attrib.maplibregl-compact");
    if (!el) return;
    el.classList.remove("maplibregl-compact-show");
    map.off("data", fold);
    map.off("terrain", fold);
  };
  // After MapLibre's own listeners (added first), which fill in the text and make it compact.
  map.on("data", fold);
  map.on("terrain", fold);
}

/** A Map tab in 3D (MapView.tsx's 3D button): its settings are the tab's (map3d.*, per copy) and
 *  its map type the tab's 2D one (`typeKey`). `tools` and `view` come first in its Tools and View
 *  buttons (Edit plan, the 3D button); `hostPanel`: the tab, for the HUD's detail panels. */
/** Review: the log's vehicle (on its main track) at the moment playing, else the one kept (clicked),
 *  else its start; `pointed`: at the moment pointed at, if any. Null: no log, or no positions. */
/** The point of `path` nearest lon, lat: there, at its altitude (null: no path). */
function onPath(path: Point3[][], lon: number, lat: number): Point3 | null {
  let best: Point3 | null = null;
  let bestD = Infinity;
  for (const line of path)
    for (const p of line) {
      const d = (p[0] - lon) ** 2 + (p[1] - lat) ** 2;
      if (d < bestD) [best, bestD] = [p, d];
    }
  return best && [lon, lat, best[2]];
}

/** A group's waypoint markers, in its color (mapView.css .lg-plan, .lg-vehicle). A survey's
 *  waypoints have none, as on the 2D map: its path is drawn, and its area is edited by its handles. */
function groupMarks(marks: Mark[], group: LayerGroup, items: readonly MissionItem[] = []): Mark[] {
  return marks.map((m) => ({
    ...m,
    hidden: (items[m.index] as { survey?: number } | undefined)?.survey !== undefined,
    cls: `${m.index < 0 ? "wp-marker home" : "wp-marker"} lg-${group}`,
  }));
}

/** A mission's route (its legs, loiter circles and jumps). Home: the mission's, else the vehicle's. */
function missionRoute(
  mission: { home: MissionItem | null; items: MissionItem[] } | null,
  vehicleHome: Home | null,
  family: Family,
  fallbacks: ReturnType<typeof useFallbackValues>,
  rally: MissionItem[] | null,
) {
  if (!mission) return null;
  const mh = mission.home && (mission.home.x !== 0 || mission.home.y !== 0) ? mission.home : null;
  const home: MissionItem | null =
    mh ??
    (vehicleHome
      ? { command: 16, frame: 0, param1: 0, param2: 0, param3: 0, param4: 0, x: vehicleHome.lat, y: vehicleHome.lon, z: vehicleHome.alt, autocontinue: true }
      : null);
  const param = (n: string) => fallbacks.get(n);
  const circles = missionRadii(mission.items, family, param);
  const loiters = loiterPaths(mission.items, family, circles);
  const jumps = missionJumps(home, mission.items, family, firstSeq());
  const legs = routeLegs(home, mission.items, jumps, loiters, { family, param, rally: rally ?? [] });
  return legs.length ? { legs, loiters, circles, items: mission.items, home, jumps, rally: rally ?? [] } : null;
}

/** A route's dashed orange lines (DO_JUMPs, loiter exits, the return after a RETURN_TO_LAUNCH),
 *  as the 2D maps draw them (mission/extraLines.ts). `rallyRead`: its rally points are known. */
function routeExtras(route: ReturnType<typeof missionRoute>, family: Family, fallbacks: ReturnType<typeof useFallbackValues>, rallyRead: boolean) {
  if (!route) return null;
  const param = (n: string) => fallbacks.get(n);
  const visits = flownVisits(route.home, route.items, route.jumps, route.loiters, { family, param, rally: route.rally });
  return extraLines(route.home, route.items, family, route.circles, route.jumps, visits, firstSeq(), rallyRead);
}

/** A route's line as flown (flownPath.ts); `partial`: parts left out, their ground not known. */
function routeFlown(route: ReturnType<typeof missionRoute>, slopeMin: number | null, fallbacks: ReturnType<typeof useFallbackValues>) {
  if (!route) return null;
  const profile = routeProfile(route.legs, route.legs[0].a.alt, groundAt, slopeMin);
  return {
    profile,
    path: flownPath(profile, route.items, route.loiters, (n) => fallbacks.get(n)),
    partial: profile.points.some((p) => p.alt === null),
  };
}

function reviewPose(summary: ReviewSummary | null, pointed: boolean): Pose | null {
  const p = mainPath(summary);
  if (!p?.time.length) return null;
  const at = playheadAt() ?? keptMoment() ?? p.time[0];
  return poseAt(p, pointed ? (cursorStore.get() ?? at) : at);
}

export function Map3dView({
  typeKey,
  tools,
  view,
  hostPanel,
  onEditPlan,
  link,
  editing = false,
  review = false,
}: {
  typeKey: string;
  /** The tab's 2D map: both look at the same place. */
  link: ViewLink;
  tools?: ReactNode;
  view?: ReactNode;
  hostPanel: string;
  /** Flying: switches the tab to Plan mode (the menu's Edit plan). */
  onEditPlan?: () => void;
  /** The tab is in Plan mode: the plan is shown and its waypoints edited here. */
  editing?: boolean;
  /** The tab is in Review mode: the open log's tracks, and its vehicle at the moment pointed at
   *  or playing, in place of the vehicle's and the plan's. */
  review?: boolean;
}) {
  const [camera, setCamera] = usePanelSetting<CameraMode>("map3d.camera", "chase");
  /** Cockpit: the HUD drawn over the view. */
  const [showHud, setShowHud] = usePanelSetting<boolean>("map3d.hud", true);
  const settings: View3dSettings = {
    exag: usePanelSetting<number>("map3d.exaggeration", 3),
    fog: usePanelSetting<boolean>("map3d.fog", false),
    ground: usePanelSetting<Ground>("map3d.ground", "elevation"),
    showMarks: usePanelSetting<boolean>("map3d.waypoints", true),
    hidden: usePanelSetting<string[]>("map3d.hidden", []),
    typeKey,
    overlayKey: usePanelKey("map3d.overlay"),
    expectedPath: usePanelSetting<boolean>("map3d.expectedPath", false),
    antennaLos: usePanelSetting<boolean>("map3d.antennaLos", false),
    terrainView: "map3d",
  };
  // Review: no mission of its own to check.
  if (review) {
    settings.expectedPath = undefined;
    settings.antennaLos = undefined;
  }
  return (
    <View3d
      settings={settings}
      camera={camera}
      setCamera={setCamera}
      showHud={showHud}
      setShowHud={setShowHud}
      extraTools={tools}
      extraView={view}
      hostPanel={hostPanel}
      onEditPlan={onEditPlan}
      link={link}
      editing={editing}
      review={review}
    />
  );
}

/** The layers of the terrain itself (the Layers panel's Terrain section), in every mode. */
const TERRAIN_LAYERS = ["grid", "contours"];
const NO_TRACK = ["trail"];
const NO_ITEMS: MissionItem[] = [];

/** Synthetic Vision (issue #204): the 3D terrain from the cockpit with the HUD over it, a HUD panel's
 *  background (hud/hudBackground.ts), apart from the Map's 3D view: no cameras, one Layers button where the Tools are (no
 *  Clear track), its own settings, the flight track off at first, the attribution folded into its
 *  ⓘ button (still there: a flight display without the clutter). */
export function SyntheticVision({ hostPanel, mainHud }: { hostPanel: string; mainHud: boolean }) {
  const settings: View3dSettings = {
    exag: usePanelSetting<number>("synthVision.exaggeration", 1),
    fog: usePanelSetting<boolean>("synthVision.fog", false),
    ground: usePanelSetting<Ground>("synthVision.ground", "elevation"),
    showMarks: usePanelSetting<boolean>("synthVision.waypoints", true),
    hidden: usePanelSetting<string[]>("synthVision.hidden", NO_TRACK),
    typeKey: usePanelKey("synthVision.type"),
    overlayKey: usePanelKey("synthVision.overlay"),
    terrainView: "synthVision",
  };
  return <View3d settings={settings} camera="cockpit" showHud synthetic hostPanel={hostPanel} mainHud={mainHud} />;
}

/** How often the ground under the pointer is looked up (each reads the drawn terrain back). */
const READOUT_MS = 100;
/** The 2D maps' position and ground height under the mouse, on the terrain. On its own, so a moving
 *  mouse doesn't render the whole view. Over the sky it shows dashes. */
function GroundReadout({ map, decimals }: { map: MlMap | null; decimals: number }) {
  const [pos, setPos] = useState<CursorPos | null>(null);
  useEffect(() => {
    if (!map) return;
    const el = map.getCanvasContainer();
    let at: [number, number] = [0, 0];
    let timer = 0;
    const read = () => {
      timer = 0;
      const ground = pickGround(map, ...at);
      setPos(ground && { lat: ground[1], lon: wrapLon(ground[0]), zoom: map.getZoom() });
    };
    const onMove = (e: PointerEvent) => {
      if (e.buttons) return; // turning the view
      const r = el.getBoundingClientRect();
      at = [e.clientX - r.left, e.clientY - r.top];
      timer ||= window.setTimeout(read, READOUT_MS);
    };
    el.addEventListener("pointermove", onMove);
    return () => {
      window.clearTimeout(timer);
      el.removeEventListener("pointermove", onMove);
    };
  }, [map]);
  return <CursorReadout map={map} pos={pos} decimals={decimals} />;
}

function View3d({
  settings,
  camera,
  setCamera,
  showHud,
  setShowHud,
  synthetic = false,
  extraTools,
  extraView,
  hostPanel,
  mainHud = false,
  onEditPlan,
  link,
  editing = false,
  review = false,
}: {
  settings: View3dSettings;
  camera: CameraMode;
  setCamera?: (c: CameraMode) => void;
  showHud: boolean;
  setShowHud?: (on: boolean) => void;
  /** Synthetic Vision: the camera is fixed (no View buttons), Layers sits where the Tools are. */
  synthetic?: boolean;
  extraTools?: ReactNode;
  extraView?: ReactNode;
  hostPanel: string;
  /** Its HUD is the first HUD panel's (HudCanvas `main`). */
  mainHud?: boolean;
  onEditPlan?: () => void;
  link?: ViewLink;
  editing?: boolean;
  review?: boolean;
}) {
  const box = useRef<HTMLDivElement>(null);
  const {
    exag: [exag, setExag],
    fog: [fog, setFog],
    ground: [ground, setGround],
    showMarks: [marksSetting, setShowMarks],
    hidden: [hiddenList, setHiddenList],
    typeKey,
    overlayKey,
    terrainView,
  } = settings;
  const terrainRadius = useTerrainRadius(terrainView);
  const expectedSetting = settings.expectedPath;
  const losSetting = settings.antennaLos;
  const losShown = losSetting?.[0] ?? false;
  /** The plan's ground stations and radio (PLAN > GCS). */
  const gcs = useStore(gcsStore);
  /** Pick on map (PLAN > GCS, Survey): the next click on the terrain places that ground station
   *  or a survey's center (the Synthetic Vision view has no Antenna LOS: it doesn't pick). */
  const gcsPicking = useStore(gcsPickStore) !== null;
  const surveyPicking = useStore(surveyPickStore) !== null;
  const picking = (gcsPicking || surveyPicking) && !synthetic;
  const pickRef = useRef<((lat: number, lon: number) => void) | null>(null);
  pickRef.current = picking ? (gcsPicking ? placePicked : placeSurveyCenter) : null;
  /** The antennas' markers (as the stations are listed), placed every frame. */
  const antennaEls = useRef<(HTMLDivElement | null)[]>([]);
  /** The obstructed stretches' time labels (Antenna LOS), then the overlaps' and the loiters' too
   *  tight to fly (Expected path), placed every frame. */
  const losLabelEls = useRef<(HTMLDivElement | null)[]>([]);
  // Review: the Log Map's layers, the 2D map's own setting (logLayers.tsx); the terrain's (grid,
  // contours) stay this view's.
  const logLayers = useLogLayers();
  const showMarks = review ? logLayers.shown("waypoints") : marksSetting;
  const hidden = new Set(review ? [...hiddenList.filter((id) => TERRAIN_LAYERS.includes(id)), ...logLayers.hidden] : hiddenList);
  const showLayer = (id: string, on: boolean) => setHiddenList(on ? hiddenList.filter((x) => x !== id) : [...hiddenList.filter((x) => x !== id), id]);
  const kmlRef = useRef<KmlLayers | null>(null);
  const fenceRef = useRef<Fence3d | null>(null);
  const marksBox = useRef<HTMLDivElement>(null);
  /** The other mission's markers (otherPath, scene3d.ts): over the mission's. */
  const otherMarksBox = useRef<HTMLDivElement>(null);
  const otherMarksRef = useRef<WaypointMarks | null>(null);
  /** The labels and arrowheads of the missions' orange lines (jumpMarks3d.ts). */
  const jumpBox = useRef<HTMLDivElement>(null);
  /** The Mission Graph's crosshair on the plan's line, as on the 2D map (graphCursorStore). */
  const cursorRef = useRef<HTMLDivElement>(null);
  const jumpMarksRef = useRef<JumpMarks3d | null>(null);
  const marksRef = useRef<WaypointMarks | null>(null);
  /** The rally points' markers (the plan's or the vehicle's), and while editing the ground
   *  stations' (scene pins). */
  const rallyBox = useRef<HTMLDivElement>(null);
  const rallyMarksRef = useRef<WaypointMarks | null>(null);
  const gcsBox = useRef<HTMLDivElement>(null);
  const gcsMarksRef = useRef<WaypointMarks | null>(null);
  /** While editing: handles on the ground for the fence's corners, circles and return point and
   *  the survey areas' corners (areaShown), and the survey areas draped on the terrain. */
  const areaBox = useRef<HTMLDivElement>(null);
  const areaMarksRef = useRef<WaypointMarks | null>(null);
  const surveysRef = useRef<Surveys3d | null>(null);
  /** While editing: the plan's runways and their approaches, draped on the terrain. */
  const runwaysRef = useRef<RunwayLayers | null>(null);
  /** The ground check's marks (CFIT: groundMarks3d.ts). */
  const groundBox = useRef<HTMLDivElement>(null);
  const groundMarksRef = useRef<GroundMarks3d | null>(null);
  const [mapInstance, setMapInstance] = useState<MlMap | null>(null);
  const [range, setRange] = useState<TerrainRange | null>(null);
  const [hasPose, setHasPose] = useState(false);
  /** The view is around home: there is no vehicle position to show. */
  const [atHome, setAtHome] = useState(false);
  /** Home has no vehicle to follow or sit in: Orbit, the camera chosen kept for the vehicle. */
  const shownCamera = atHome ? "orbit" : camera;
  /** Orbit turns around the vehicle (not a point the user picked). */
  const [following, setFollowing] = useState(true);
  const orbitRef = useRef<Orbit | null>(null);
  /** The style has loaded: settings can be applied to the map. */
  const [ready, setReady] = useState(false);
  const mapRef = useRef<MlMap | null>(null);
  const sceneRef = useRef<Scene3d | null>(null);
  const cameraRef = useRef(camera);
  /** The smoothed pose the camera was last placed at (the Cockpit HUD draws at it). */
  const poseRef = useRef<Pose | null>(null);
  cameraRef.current = shownCamera;

  const vm = useStore(vehicleMissionStore);
  const selected = useStore(selectedSysidStore);
  /** Bumped when the vehicle or link followed changes (VehicleFeed's reset). */
  const [vehicleEpoch, setVehicleEpoch] = useState(0);
  /** The vehicle state VehicleFeed last accepted (null: none from this vehicle and link yet). */
  const fedVehicle = useRef<VehicleState | null>(null);
  const playback = useStore(linkStore).playback;
  /** No vehicle, or editing: the plan (null: the vehicle's lists are shown). Editing, it follows
   *  a drag closely. */
  const plan = usePlanShown(!review && (editing || (!synthetic && selected === null && !playback)), editing ? PLAN_EDIT_MS : PLAN_MS);
  /** Editing: the plan's tools, as on the 2D map. */
  const tools = usePlanTools(box, editing);
  const { areaTool, setAreaTool } = tools;
  /** Editing: a click on the view (CSS px from the map's corner; `add`: Ctrl), or null. */
  const clickRef = useRef<((x: number, y: number, add: boolean) => void) | null>(null);
  /** Measure distance (right-click menu); its state decides the menu items. */
  const measureRef = useRef<MeasureTool | null>(null);
  const [measuring, setMeasuring] = useState({ measuring: false, shown: false });
  const areaSelectRef = useRef<AreaSelect | null>(null);
  /** The tab's Flight mode: the 2D Flight Map's right-click menu and Fly To Here's target. */
  const flying = !synthetic && !review && !editing;
  const [flightMenu, setFlightMenu] = useState<FlightMenuAt | null>(null);
  /** "Fly To Here Alt": the point the altitude window is asking about. */
  const [askAlt, setAskAlt] = useState<FlyToPoint | null>(null);
  /** The terrain and this view's layers are on the map. */
  const [layersOn, setLayersOn] = useState(false);
  const stopGuidedRef = useRef<(() => void) | null>(null);
  /** Takes the tools off the map (before the map itself goes). */
  const stopEditRef = useRef<(() => void) | null>(null);
  const [menu, setMenu] = useState<PlanMenuAt | null>(null);
  const [jumpOpen, setJumpOpen] = useState(false);
  /** The Orbit camera sent somewhere: the whole plan, or a position (false: the terrain doesn't
   *  reach there). */
  const viewRef = useRef<{ fit(): boolean; jump(lat: number, lon: number): boolean } | null>(null);
  const fenceState = useStore(fenceStore);
  const planned = useStore(planStore).surveys;
  const surveyDraft = useStore(surveyDraftStore);
  const planSurveys = useMemo(() => planned && shownSurveys(planned, surveyDraft), [planned, surveyDraft]);
  const surveySel = useStore(surveySelStore);
  const { runways: planRunways, items: planItems } = useStore(planStore);
  const runwayDrawing = useStore(runwayDrawingStore);
  const [runwayDims] = useSetting(RUNWAY_DIMS_KEY, false);
  /** A marker being dragged: its altitude, shown beside it. */
  const [dragTip, setDragTip] = useState<{ x: number; y: number; text: string } | null>(null);
  const planning = plan !== null;
  // Review: the open log's tracks shown (each can be hidden, in the Layers panel), at their altitudes.
  const { summary: logSummary } = useStore(logDocStore);
  const lineColors = useLineColors();
  const logTracks = useMemo(() => {
    if (!review) return [];
    const paths = logSummary?.paths ?? [];
    return paths
      .map((p, i) => ({ p, css: pathColor(paths, i, lineColors) }))
      .map(({ p, css }) => ({ p, css, lines: [p.lon.map((lon, i): Point3 => [lon, p.lat[i], p.alt[i]])], color: rgba(css) }));
  }, [review, logSummary, lineColors]);
  const logShown = logTracks.filter(({ p }) => !hidden.has(`log:${p.name}`));
  const reviewRef = useRef<{ summary: ReviewSummary | null; shown: typeof logShown } | null>(null);
  reviewRef.current = review ? { summary: logSummary, shown: logShown } : null;
  /** Review: the right-click menu (Add bookmark here). */
  const [logMenu, setLogMenu] = useState<BookmarkMenuAt | null>(null);
  /** Review: the Bookmark tool is down (a click on a track or a message dot bookmarks its moment). */
  const [marking, setMarking] = useState(false);
  const markingRef = useRef(marking);
  markingRef.current = marking;
  // (Shown while the Bookmark tool is down, whatever the layer says: what it adds is seen.)
  const logMarks = useBookmarkMarks(review && (logLayers.shown("bookmarks") || marking));
  const logMarksKey = logMarks.map((b) => `${b.n}@${b.time}`).join();
  // Review: the log's mission (as the vehicle stored or was sent it) and messages, shown as on the
  // Log Graph and the 2D Log Map (the same settings).
  const [logMissionOn] = useSetting(MISSION_KEY, true);
  const [logMessagesOn] = useSetting(MESSAGES_KEY, true);
  const [logLevels] = useSetting(LEVELS_KEY, ALL_LEVELS);
  const themeColors = useStore(themeStore).colors;
  const logDots = useMemo(
    () => (review && logMessagesOn ? messageDots(logSummary, logLevels, themeColors) : []),
    [review, logMessagesOn, logSummary, logLevels, themeColors],
  );
  const logEventsOn = review && logMissionOn && logLayers.shown("events");
  const logHits = useMemo(() => (logEventsOn ? missionHits(logSummary) : []), [logEventsOn, logSummary]);
  const logDotsBox = useRef<HTMLDivElement>(null);
  const [dotTip, setDotTip] = useState<{ x: number; y: number; w: number; h: number; lines: ReturnType<typeof tipLines> } | null>(null);
  const mission = review ? (logMissionOn ? (logSummary?.missionPlan ?? null) : null) : plan ? plan.mission : vm && vm.sysid === selected ? vm.mission : null;
  /** Whose mission is drawn: the plan's (cyan) or the vehicle's, or the log's as the vehicle had it
   *  (yellow), as on the 2D maps (panels/map/missionColors.ts). */
  const missionGroup: LayerGroup = !review && plan ? "plan" : "vehicle";
  const missionCss = `var(--mission-${missionGroup})`;

  // The simulator's start: its flag, as on the tab's 2D map.
  const simLayer = editing ? MAP_KEYS.planHidden : MAP_KEYS.flightHidden;
  const [startShown, showStart] = useSimStartLayer(simLayer);
  const flyingRef = useRef(flying);
  flyingRef.current = flying;
  /** The terrain is around where the view is, far from the vehicle or home. */
  const [away, setAway] = useState(false);

  // The map, the vehicle's motion and the per-frame camera.
  useEffect(() => {
    if (!box.current) return;
    ensureMaplibreCss(box.current.ownerDocument);
    // Every map type's tile layers (hidden until chosen, as on the 2D maps), then the terrain's
    // relief and shading, KML draped on the ground, and the 3D scene on top.
    const style = buildStyle(getSetting(typeKey, getSetting(MAP_TYPE_KEY, MAP_TYPES[0].id)), dataDirStore.get().tileKey);
    for (const l of style.layers) if (l.type === "raster") l.layout = { ...l.layout, visibility: "none" };
    // Imagery to each source's own deepest level, as on the 2D maps: MapLibre's terrain tiles go to
    // level 22 (overscaling the DEM), each drawn into its own texture, so a cap here (it was 15)
    // left close-up ground blurred. Far ground still loads coarse levels.
    style.layers[0] = { id: "background", type: "background", paint: { "background-color": GROUND_BEYOND } };
    style.sky = skyFor(false);
    const map = new MlMap({
      container: box.current,
      maxPitch: 180,
      maxZoom: 24, // Cockpit aims 50 m ahead: zoom ~22-23 on a tall panel
      attributionControl: false, // added below, bottom-left as on the 2D maps
      center: [-87.6, 41.86],
      zoom: 12,
      style,
    });
    map.addControl(new AttributionControl({ compact: synthetic }), "bottom-left");
    if (synthetic) foldAttribution(map);
    if (!synthetic) addCursorSlot(map);
    addViewSlot(map); // top right, as on the 2D maps: the cameras and Layers (MapControls)
    trackStyleReady(map);
    const stopTiles = followTileChanges(map);
    map.setCenterClampedToGround(false);
    for (const h of [map.dragPan, map.dragRotate, map.scrollZoom, map.touchZoomRotate, map.touchPitch, map.keyboard, map.doubleClickZoom, map.boxZoom])
      h.disable();
    // Not map.isStyleLoaded() in the frame loop: it is also false while tiles download, which froze
    // the camera (zooming crawled with map imagery on) until they had all come.
    let styleLoaded = false;
    map.once("load", () => {
      styleLoaded = true;
      setReady(true);
    });
    mapRef.current = map;
    setMapInstance(map);
    const scene = new Scene3d();
    sceneRef.current = scene;
    const marks = new WaypointMarks(marksBox.current!);
    marksRef.current = marks;
    const cursorEl = cursorRef.current!;
    scene.onCursor = (xy) => {
      cursorEl.style.display = xy ? "" : "none";
      if (xy) cursorEl.style.transform = `translate(${xy[0].toFixed(1)}px, ${xy[1].toFixed(1)}px) translate(-50%, -50%)`;
    };
    const jumpMarks = new JumpMarks3d(jumpBox.current!);
    jumpMarksRef.current = jumpMarks;
    scene.onJumpPoints = (xy) => jumpMarks.place(xy);
    const otherMarks = new WaypointMarks(otherMarksBox.current!);
    otherMarksRef.current = otherMarks;
    scene.onOtherMarks = (xy) => otherMarks.place(xy, null);
    const rallyMarks = new WaypointMarks(rallyBox.current!);
    rallyMarksRef.current = rallyMarks;
    const gcsMarks = new WaypointMarks(gcsBox.current!);
    gcsMarksRef.current = gcsMarks;
    const areaMarks = new WaypointMarks(areaBox.current!);
    areaMarksRef.current = areaMarks;
    const surveys = new Surveys3d(map);
    surveysRef.current = surveys;
    const runwayLayers = new RunwayLayers(map, "runways3d");
    runwaysRef.current = runwayLayers;
    scene.showMarks = showMarksRef.current;
    const groundMarks = new GroundMarks3d(groundBox.current!);
    groundMarksRef.current = groundMarks;
    scene.onGroundMarks = (xy) => groundMarks.place(xy);
    /** The antenna markers' boxes on screen this frame (x center, bottom, width, height). */
    let antennaBoxes: [number, number, number, number][] = [];
    scene.onAntennas = (xy) => {
      antennaBoxes = [];
      xy.forEach((p, i) => {
        const a = antennaEls.current[i];
        if (!a) return;
        a.style.display = p ? "" : "none";
        if (!p) return;
        a.style.transform = `translate(${p[0].toFixed(1)}px, ${p[1].toFixed(1)}px) translate(-50%, -100%)`;
        antennaBoxes.push([p[0], p[1], a.offsetWidth, a.offsetHeight]);
      });
    };
    scene.onLosLabels = (xy) => {
      xy.forEach((p, i) => {
        const el = losLabelEls.current[i];
        if (!el) return;
        el.style.display = p ? "" : "none";
        if (!p) return;
        // Above its point (its bottom 0.3 of its height over it); lifted over an antenna's marker it
        // would cover (a stretch next to the antenna: the path near the ground at home).
        const [w, h] = [el.offsetWidth, el.offsetHeight];
        let y = p[1];
        for (const [ax, ab, aw, ah] of antennaBoxes) {
          const [top, bottom] = [y - 1.3 * h, y - 0.3 * h];
          if (Math.abs(p[0] - ax) < (w + aw) / 2 && top < ab && bottom > ab - ah) y = ab - ah - 3 + 0.3 * h;
        }
        el.style.transform = `translate(${p[0].toFixed(1)}px, ${y.toFixed(1)}px) translate(-50%, -130%)`;
      });
    };
    scene.onMarks = (xy) => {
      // The item the vehicle is flying to, while armed (as on the 2D maps; PX4 counts from 0, ArduPilot's 0 is home).
      const v = vehicleStore.get();
      marks.place(xy, v?.armed ? (v.firmware === "Px4" ? v.currentWp : v.currentWp - 1) : null);
    };
    let motion = new Motion();
    /** Toward the vehicle's target, as on the 2D Flight Map. */
    let bearing = new TargetBearing();
    // Cockpit uses the HUD's field of view so its pitch ladder sits on the terrain's horizon.
    const defaultFov = map.getVerticalFieldOfView();
    let fovMode: CameraMode | null = null;
    const orbit = new Orbit();
    orbitRef.current = orbit;
    const syncFollowing = () => setFollowing(orbit.following);
    /** The user moved the view: Follow (the 2D map's too, flying) as it is now. */
    const userMoved = () => {
      syncFollowing();
      if (link && flyingRef.current) setFollowOf(link, orbit.following);
    };
    /** The pivot whose height is the ground's under it (followGround). */
    let onGround: Pivot | null = null;
    /** The view's height, px (once it is gone, its element has none). */
    let viewH = box.current.clientHeight;
    // Where the 2D map is, unless both are at the vehicle (viewLink.ts).
    if (link) {
      const v = vehicleStore.get();
      const newLog = review && logDocStore.get().summary !== null && fittedTo.get(link.map) !== logDocStore.get().id;
      const atVehicle = newLog || (flying && followOf(link) && !!v && !noPosition(v));
      link.map.stop(); // a drag's glide doesn't go on unseen
      const c = link.map.getCenter();
      const turn = lastTurn.get(link.map);
      if (!atVehicle) onGround = [wrapLon(c.lng), c.lat, planPlace().alt];
      orbit.place({
        fixed: onGround,
        dist: distOfZoom(link.map.getZoom(), c.lat, viewH, defaultFov),
        bearing: turn?.bearing ?? (atVehicle ? undefined : link.map.getBearing()),
        pitch: turn?.pitch,
      });
      // The other cameras sit at the vehicle: not where the 2D map was.
      if (!atVehicle && cameraRef.current !== "orbit") {
        cameraRef.current = "orbit";
        setCamera?.("orbit");
      }
      syncFollowing();
    }
    const opened = { fixed: orbit.fixed, dist: orbit.goalDist };
    /** Back in 2D: the map where this view looked, at its scale; as it was if nothing moved. */
    const giveBack = () => {
      if (!link?.alive()) return;
      lastTurn.set(link.map, { bearing: orbit.bearing, pitch: orbit.pitch });
      const orbits = cameraRef.current === "orbit";
      if (!orbits && lastPose && flyingRef.current) setFollowOf(link, true);
      const at = orbits ? orbitPivot() : vehiclePivot();
      if (!at) return;
      const moved = !orbits || orbit.fixed === null || orbit.fixed !== opened.fixed;
      const zoomed = orbits && orbit.goalDist !== opened.dist;
      if (!moved && !zoomed) return;
      const zoom = zoomed ? zoomOfDist(orbit.goalDist, at[1], viewH, defaultFov) : link.map.getZoom();
      let center: [number, number] = [at[0], at[1]];
      // Moved by hand: the ground seen in the middle (the pivot keeps its height as it moves over hills).
      if (orbits && orbit.fixed) {
        const ex = map.getTerrain()?.exaggeration ?? 1;
        const pivot: Pivot = [at[0], at[1], at[2] * ex];
        const seen = seenGround(orbitCamera(pivot, orbit.bearing, orbit.pitch, orbit.goalDist), pivot, (lon, lat) => {
          const ground = groundThere(lon, lat);
          return ground === null ? null : ground * ex;
        });
        if (seen) center = [wrapLon(seen[0]), seen[1]];
      }
      link.map.jumpTo({ center, zoom });
    };
    const kml = new KmlLayers(map, scene);
    kmlRef.current = kml;
    const fence = new Fence3d(map, !synthetic);
    fenceRef.current = fence;
    fence.setShown(!hiddenRef.current.has("fence") && !reviewRef.current);
    let lastGeneration: number | null = null;
    const terrain = new TerrainFollower(map, {
      exaggeration: () => exagRef.current, // as chosen when the terrain goes on (the first position)
      radius: () => getTerrainRadius(terrainView), // then followed below
      ramp: (r) => (r.min !== null && r.max !== null ? reliefRamp(r.min, r.max) : null),
      onRange: (r) => {
        setRange(r);
        // Terrain arrived: KML ground heights that were missing may be there now.
        if (lastGeneration !== null && r.generation !== lastGeneration) kml.refresh();
        lastGeneration = r.generation;
      },
      onAdded: () => {
        applyGround(map, groundRef.current);
        terrain.setGrid(!hiddenRef.current.has("grid"));
        fence.add();
        surveys.add();
        runwayLayers.add();
        kml.add();
        map.addLayer(scene);
        setLayersOn(true);
      },
    });
    terrainRef.current = terrain;

    /** The vehicle followed (its trail is its flight track: the Flight Map's, at its altitudes). */
    let sysid: number | null = null;
    let trailOf = "";
    const syncTrail = () => {
      const key = `${sysid}#${trackStore.version()}`;
      if (key === trailOf) return;
      trailOf = key;
      scene.trail = sysid === null ? [] : trackStore.points3d(sysid);
    };
    /** How fast the log time runs while one plays (the smoothing carries the vehicle on at that
     *  pace: at 50× it moves 50 times as far between two samples); 0 paused, 1 live. */
    const syncRate = () => motion.setRate(playbackRate(), performance.now());
    /** Another vehicle or link, or none (disconnected, or a log restarting at a seek): the old one
     *  is no longer drawn, and a new one only once its own position comes. Its trail stays (the
     *  flight track knows what of it a seek keeps). */
    const reset = () => {
      motion = new Motion();
      bearing = new TargetBearing();
      syncRate();
      scene.pose = null;
      setHasPose(false);
      fedVehicle.current = null;
      setVehicleEpoch((n) => n + 1);
      // The frame loop draws nothing without a pose: redraw now, or the last frame (the old
      // vehicle and trail) stays on the canvas.
      map.triggerRepaint();
    };
    const feed = new VehicleFeed();
    const onVehicle = () => {
      const v = feed.next(vehicleStore.get(), linkStore.get().link, snapshotStore.get(), reset);
      if (!v) return;
      fedVehicle.current = v;
      const now = performance.now();
      motion.update(v, now);
      bearing.update(v, motion.at(now), now);
      sysid = v.sysid;
      syncTrail();
    };
    const unsub = vehicleStore.subscribe(onVehicle);
    // Clear track (on either map) and a shorter track length show at once, even paused.
    const redrawTrail = () => {
      syncTrail();
      map.triggerRepaint();
    };
    const unsubClear = trackStore.onClear(redrawTrail);
    const unsubLength = subscribeSetting(TRACK_LENGTH_KEY, redrawTrail);
    const unsubLink = linkStore.subscribe(onVehicle);
    // A seek back trims the track, Clear track empties it: drawn as it is now.
    const firstFix = link ? firstFixOf(link) : null;
    const unsubTrack = snapshotStore.subscribe(() => {
      syncTrail();
      if (flyingRef.current) firstFix?.snapshot(snapshotStore.get().vehicles.length);
    });
    const unsubRate = tlogStore.subscribe(syncRate);
    onVehicle();

    // Orbit's own input: MapLibre's handlers turn around its center at sea level, far below the
    // terrain, so they stay off in every camera.
    const el = map.getCanvasContainer();
    const orbiting = () => cameraRef.current === "orbit";
    let drag: { x: number; y: number; t: number; pan: boolean } | null = null;
    // At the map's edge the cursor jumps to the opposite edge, as on the 2D maps, so a drag never
    // runs out of room.
    const cursorWrap = WEB ? null : new CursorWrap(el.ownerDocument.defaultView ?? window);
    /** The press began while measuring: a double-click that ends it doesn't move the view. */
    let measured = false;
    const onDown = (e: PointerEvent) => {
      measured = measureRef.current?.measuring ?? false;
      const pick = pickRef.current;
      if (pick && e.button === 0) {
        const r = el.getBoundingClientRect();
        const at = pickGround(map, e.clientX - r.left, e.clientY - r.top);
        // Off the terrain (the sky): still picking.
        if (at) pick(at[1], at[0]);
        return;
      }
      if (!orbiting() || (e.button !== 0 && e.button !== 2)) return;
      el.focus({ preventScroll: true });
      // Box / Lasso draws with the left button (AreaSelect).
      if (e.button === 0 && tools.live.current.areaTool) return;
      el.setPointerCapture(e.pointerId);
      drag = { x: e.clientX, y: e.clientY, t: performance.now(), pan: e.button === 2 || e.shiftKey };
      cursorWrap?.reset();
      orbit.grab();
    };
    const onMove = (e: PointerEvent) => {
      if (!drag) return;
      const now = performance.now();
      // The map's container: the canvas container has no size of its own.
      const r = map.getContainer().getBoundingClientRect();
      const jump = cursorWrap?.move(e.clientX - r.left, e.clientY - r.top, r.width, r.height, { x: drag.x - r.left, y: drag.y - r.top });
      if (jump) drag = { ...drag, x: drag.x + jump.dx, y: drag.y + jump.dy };
      const [dx, dy] = [e.clientX - drag.x, e.clientY - drag.y];
      if (drag.pan) {
        const cur = orbitPivot();
        // The map's container: the canvas container has no height of its own.
        if (cur) orbit.pan(dx, dy, map.getContainer().clientHeight, map.getVerticalFieldOfView(), cur);
        userMoved();
      } else orbit.rotate(dx, dy, now - drag.t);
      drag = { ...drag, x: e.clientX, y: e.clientY, t: now };
    };
    const onUp = (e: PointerEvent) => {
      if (!drag) return;
      if (el.hasPointerCapture(e.pointerId)) el.releasePointerCapture(e.pointerId);
      if (!drag.pan) orbit.release(performance.now() - drag.t);
      drag = null;
      cursorWrap?.reset();
    };
    const onWheel = (e: WheelEvent) => {
      if (!orbiting()) return;
      e.preventDefault();
      orbit.zoom(e.deltaY * (e.deltaMode === 1 ? 0.05 : 0.0015));
    };
    const onDbl = (e: MouseEvent) => {
      if (!orbiting() || measured || tools.live.current.areaTool) return;
      e.preventDefault();
      const r = el.getBoundingClientRect();
      const ground = pickGround(map, e.clientX - r.left, e.clientY - r.top);
      // Off the terrain (the sky): back to the vehicle.
      orbit.moveTo(ground, performance.now());
      userMoved();
    };
    const onKey = (e: KeyboardEvent) => {
      if (!orbiting()) return;
      const turn: Record<string, [number, number]> = { ArrowLeft: [-30, 0], ArrowRight: [30, 0], ArrowUp: [0, -20], ArrowDown: [0, 20] };
      if (turn[e.key]) orbit.rotate(...turn[e.key], 1000);
      else if (e.key === "+" || e.key === "=") orbit.zoom(-0.25);
      else if (e.key === "-") orbit.zoom(0.25);
      else if (e.key === "Home") {
        orbit.moveTo(null, performance.now());
        userMoved();
      } else return;
      e.preventDefault();
      orbit.stop();
    };
    const noMenu = (e: Event) => orbiting() && e.preventDefault();
    // Editing: a click (not a drag); not one that measures or selects.
    let press: { x: number; y: number } | null = null;
    const onPress = (e: PointerEvent) => {
      const free = !pickRef.current && !measureRef.current?.measuring && !tools.live.current.areaTool;
      press = e.button === 0 && free && clickRef.current ? { x: e.clientX, y: e.clientY } : null;
    };
    const onRelease = (e: PointerEvent) => {
      const p = press;
      press = null;
      if (!p || Math.hypot(e.clientX - p.x, e.clientY - p.y) > CLICK_PX) return;
      const r = el.getBoundingClientRect();
      clickRef.current?.(e.clientX - r.left, e.clientY - r.top, e.ctrlKey || e.metaKey);
    };
    el.addEventListener("pointerdown", onPress);
    el.addEventListener("pointerup", onRelease);
    el.addEventListener("pointerdown", onDown);
    el.addEventListener("pointermove", onMove);
    el.addEventListener("pointerup", onUp);
    el.addEventListener("pointercancel", onUp);
    el.addEventListener("wheel", onWheel, { passive: false });
    el.addEventListener("dblclick", onDbl);
    el.addEventListener("keydown", onKey);
    el.addEventListener("contextmenu", noMenu);
    el.tabIndex = 0;

    let lastPose: Pose | null = null;
    /** Where the vehicle is, as Orbit's pivot (m AMSL: Orbit applies the exaggeration). */
    const vehiclePivot = (): Pivot | null => (lastPose ? [lastPose.lon, lastPose.lat, lastPose.alt] : null);
    /** The home the view is around (null: it is at the vehicle, or nothing is shown yet). */
    let home: ReturnType<typeof planPlace> | null = null;
    /** The ground there as drawn, m AMSL. Only from a tile that is there (else null): MapLibre
     *  answers sea level where none has loaded. */
    const groundThere = (lon: number, lat: number): number | null => {
      const ex = map.getTerrain()?.exaggeration;
      const ll = new LngLat(lon, lat);
      const ground = ex && map.terrain?.coverage.sample(ll) !== undefined ? map.queryTerrainElevation(ll) : null;
      return ground !== null && ex ? ground / ex : null;
    };
    /** Home, on the ground as drawn: the plan's home altitude follows a moved home only once
     *  its ground is looked up. */
    const homePivot = (): Pivot | null => home && [home.lon, home.lat, groundThere(home.lon, home.lat) ?? home.alt];
    const orbitPivot = () => orbit.fixed ?? vehiclePivot() ?? homePivot();
    viewRef.current = {
      fit() {
        const level = orbitPivot()?.[2] ?? 0; // for ground not loaded
        const flat = planPoints(true).map(([lon, lat]): Pivot => [lon, lat, groundThere(lon, lat) ?? level]);
        // The mission and rally points where they are drawn, not the ground far below.
        const drawn = [...scene.mission, ...scene.missionPath.flat(), ...scene.pins.flatMap((p): Point3[] => (p.alt === null ? [] : [[p.lon, p.lat, p.alt]]))];
        const { clientWidth, clientHeight } = map.getContainer();
        const to = fitView([...flat, ...drawn], defaultFov, clientWidth / Math.max(clientHeight, 1), map.getTerrain()?.exaggeration ?? 1);
        if (!to) return false;
        orbit.frame(to.pivot, to.dist, performance.now());
        userMoved();
        return true;
      },
      jump(lat, lon) {
        const from = orbitPivot();
        if (!from) return false;
        const to: Pivot = [lon, lat, groundThere(lon, lat) ?? from[2]];
        const dist = Math.min(orbit.dist, JUMP_DIST_M);
        // Far away: at once, not a glide over ground that isn't loaded.
        if (distM([lat, lon], [from[1], from[0]]) > getTerrainRadius(terrainView)) orbit.place({ fixed: to, dist });
        else orbit.frame(to, dist, performance.now());
        onGround = to;
        firstFix?.cancel(); // nor the vehicle's first position, when it gets one
        userMoved();
        return true;
      },
    };
    const orbitFrame = (dt: number, now: number, at: Pivot | null, ex: number) => {
      const o = orbit.step(dt, now, at, ex);
      if (!o) return null;
      const { pivot, camera: cam } = o;
      const ground = map.queryTerrainElevation([cam[0], cam[1]]);
      return { pivot, cam, alt: ground !== null ? Math.max(cam[2], ground + ORBIT_CLEAR_M) : cam[2] };
    };
    const look = ({ pivot, cam, alt }: NonNullable<ReturnType<typeof orbitFrame>>) =>
      map.jumpTo({ ...map.calculateCameraOptionsFromTo(new LngLat(cam[0], cam[1]), alt, new LngLat(pivot[0], pivot[1]), pivot[2]), roll: 0 });
    let lastLook = "";
    let lastDraw = 0;
    /** The terrain around the vehicle or home (`at`), or around the point looked at (`fixed`) when
     *  that is far from it: the 2D map was there, or the user went there. */
    const followGround = (at: { lat: number; lon: number }, fixed: Pivot | null) => {
      const far = fixed !== null && distM([fixed[1], fixed[0]], [at.lat, at.lon]) > getTerrainRadius(terrainView) / 2;
      if (far) terrain.follow(fixed[1], fixed[0]);
      else terrain.follow(at.lat, at.lon);
      setAway(far);
      // A place taken over from the 2D map, or jumped to: on its ground, once that has loaded.
      if (fixed && fixed === onGround) fixed[2] = groundThere(fixed[0], fixed[1]) ?? fixed[2];
    };
    /** A frame with no vehicle position: the terrain, the plan and the camera around home. */
    const homeFrame = (dt: number, now: number) => {
      // The vehicle shown a moment ago is between two positions (another one was selected, a log
      // seeks): stay there.
      if (!home && lastPose && !noVehicle()) return;
      // Home being dragged (here or on another map): the view stays where it is, else it would move
      // under the pointer and push home further on; it goes to the new home once let go.
      const to = home && pointDragStore.get() ? home : planPlace();
      if (!home) {
        setAtHome(true);
        lastPose = null;
        lastLook = "";
      } else if (orbit.following && (to.lat !== home.lat || to.lon !== home.lon)) {
        // Not far: a slow glide to the new home (also while following it: a jump there jars).
        if (distM([to.lat, to.lon], [home.lat, home.lon]) < GLIDE_MAX_M) orbit.moveTo(null, now, HOME_GLIDE_MS);
        else orbit.recenter();
        syncFollowing();
      }
      home = to;
      followGround(home, orbit.fixed);
      const at = homePivot()!;
      scene.place = at;
      if (fovMode === "cockpit") map.setVerticalFieldOfView(defaultFov);
      fovMode = "orbit";
      const o = orbitFrame(dt, now, at, map.getTerrain()?.exaggeration ?? 1);
      if (!o) return;
      // Only a camera that moved (to about a centimeter) is a new picture.
      const key = [...o.pivot.slice(0, 2), ...o.cam.slice(0, 2)].map((v) => v.toFixed(7)).join() + o.alt.toFixed(2) + o.pivot[2].toFixed(2);
      if (key !== lastLook) look(o);
      if (key !== lastLook || now - lastDraw > IDLE_DRAW_MS) {
        lastDraw = now;
        map.triggerRepaint();
      }
      lastLook = key;
    };

    let raf = 0;
    let lastFrame = performance.now();
    const frame = () => {
      raf = requestAnimationFrame(frame);
      const now = performance.now();
      const dt = now - lastFrame;
      lastFrame = now;
      // Behind another tab or on another screen: nothing to load or draw (one hidden copy cost as much
      // as the one shown). It goes on from where the vehicle is once shown.
      if (!styleLoaded || !map.getContainer().clientWidth) return;
      viewH = map.getContainer().clientHeight;
      // Review: the log's vehicle at the moment pointed at, else playing, else its start.
      // Review: the camera at the log's moment playing, else kept, else its start; the vehicle at
      // the moment pointed at (the camera stays put while the pointer runs along the track).
      const review = reviewRef.current;
      const pose: Pose | null = review ? reviewPose(review.summary, false) : motion.at(now);
      scene.pose = review ? (reviewPose(review.summary, true) ?? pose) : pose;
      poseRef.current = pose;
      if (!pose) {
        if (!synthetic) homeFrame(dt, now);
        return;
      }
      lastPose = pose;
      if (home) {
        home = null;
        scene.place = null;
        setAtHome(false);
        // A vehicle: the view goes to it while following (else it stays where the user looks).
        if (link && flyingRef.current && followOf(link)) {
          orbit.recenter();
          syncFollowing();
        }
      }
      // The vehicle's first position, or a log just opened: there, once, as the 2D maps.
      const logId = logDocStore.get().id;
      const newLog = review !== null && link && fittedTo.get(link.map) !== logId;
      if (newLog) fittedTo.set(link.map, logId);
      if (newLog || (flyingRef.current && firstFix?.pending && firstFix.take())) {
        orbit.recenter();
        syncFollowing();
      }
      setHasPose(true);
      followGround(pose, cameraRef.current === "orbit" ? orbit.fixed : null);
      const ex = map.getTerrain()?.exaggeration ?? 1;
      const mode = cameraRef.current;
      if (mode !== fovMode && (mode === "cockpit" || fovMode === "cockpit" || fovMode === null)) {
        map.setVerticalFieldOfView(mode === "cockpit" ? HUD_FIELD_OF_VIEW : defaultFov);
      }
      fovMode = mode;
      scene.showVehicle = mode !== "cockpit";
      scene.vehicleClass = vehicleStore.get()?.vehicleClass ?? "plane";
      // A log's vehicle (Review) has no lines, as on the 2D Log Map.
      const fed = review ? null : fedVehicle.current;
      scene.navHeading = fed !== null && !hiddenRef.current.has("heading");
      scene.navTarget = fed?.armed && fed.wpDist > 0 && !hiddenRef.current.has("bearing") ? bearing.at(pose, now) : null;
      if (mode === "chase") {
        const back = CHASE_BACK_M / 111_320;
        const from: [number, number] = [pose.lon - (back * Math.sin(pose.yaw * D2R)) / Math.cos(pose.lat * D2R), pose.lat - back * Math.cos(pose.yaw * D2R)];
        // roll 0: level again after Cockpit's banked view (jumpTo keeps a roll it isn't given).
        map.jumpTo({
          ...map.calculateCameraOptionsFromTo(new LngLat(from[0], from[1]), pose.alt * ex + CHASE_UP_M, new LngLat(pose.lon, pose.lat), pose.alt * ex),
          roll: 0,
        });
      } else if (mode === "cockpit") {
        // Aimed at a point just ahead, not at the ground or the horizon: MapLibre's near clipping
        // plane is a fixed fraction of the distance to that point, and it raises the camera until
        // the plane clears the terrain (a point 10 km out, as when looking level, lifted it ~70 m).
        const th = pose.pitch * D2R;
        const ahead = (COCKPIT_LOOK_M * Math.cos(th)) / 111_320;
        const to = new LngLat(pose.lon + (ahead * Math.sin(pose.yaw * D2R)) / Math.cos(pose.lat * D2R), pose.lat + ahead * Math.cos(pose.yaw * D2R));
        const opts = map.calculateCameraOptionsFromTo(new LngLat(pose.lon, pose.lat), pose.alt * ex, to, pose.alt * ex + COCKPIT_LOOK_M * Math.sin(th));
        map.jumpTo({ ...opts, roll: pose.roll });
      } else {
        orbit.start(pose.yaw);
        const o = orbitFrame(dt, now, vehiclePivot(), ex);
        if (o) look(o);
      }
      map.triggerRepaint();
    };
    raf = requestAnimationFrame(frame);
    // resize() clears the canvas; the observer runs after this frame's draw and before the browser
    // paints, so without redraw() every frame of a drag showed the cleared canvas. As on the 2D maps.
    const ro = new ResizeObserver(() => map.resize().redraw());
    ro.observe(box.current);

    return () => {
      cancelAnimationFrame(raf);
      giveBack();
      stopEditRef.current?.();
      stopGuidedRef.current?.();
      setLayersOn(false);
      viewRef.current = null;
      terrain.dispose();
      terrainRef.current = null;
      kml.dispose();
      fence.dispose();
      fenceRef.current = null;
      marks.dispose();
      marksRef.current = null;
      rallyMarks.dispose();
      rallyMarksRef.current = null;
      gcsMarks.dispose();
      gcsMarksRef.current = null;
      areaMarks.dispose();
      areaMarksRef.current = null;
      surveysRef.current = null;
      runwaysRef.current = null;
      groundMarks.dispose();
      groundMarksRef.current = null;
      stopTiles();
      unsub();
      unsubLink();
      unsubTrack();
      unsubRate();
      unsubClear();
      unsubLength();
      ro.disconnect();
      el.removeEventListener("pointerdown", onDown);
      el.removeEventListener("pointerdown", onPress);
      el.removeEventListener("pointerup", onRelease);
      el.removeEventListener("pointermove", onMove);
      el.removeEventListener("pointerup", onUp);
      el.removeEventListener("pointercancel", onUp);
      el.removeEventListener("wheel", onWheel);
      el.removeEventListener("dblclick", onDbl);
      el.removeEventListener("keydown", onKey);
      el.removeEventListener("contextmenu", noMenu);
      orbitRef.current = null;
      map.remove();
      mapRef.current = null;
      sceneRef.current = null;
      kmlRef.current = null;
      setMapInstance(null);
    };
  }, []);

  const exagRef = useRef(exag);
  exagRef.current = exag;
  const groundRef = useRef(ground);
  groundRef.current = ground;
  const showMarksRef = useRef(showMarks);
  showMarksRef.current = showMarks;
  useEffect(() => {
    if (sceneRef.current) sceneRef.current.showMarks = showMarks;
  }, [showMarks]);
  const hiddenKey = [...hidden].join(",");
  const hiddenRef = useRef(hidden);
  hiddenRef.current = hidden;
  const terrainRef = useRef<TerrainFollower | null>(null);
  // Contour lines: a round interval in the altitude unit for the ground around the vehicle.
  const units = useUnits();
  const altUnit = unit("alt", units);
  const interval = range?.min != null && range.max != null ? contourInterval(range.min, range.max, altUnit.factor) : null;
  const showContours = !WEB && !hidden.has("contours");
  const showGrid = !hidden.has("grid");
  useEffect(() => terrainRef.current?.setContours(showContours, interval), [showContours, interval, mapInstance]);
  useEffect(() => terrainRef.current?.setGrid(showGrid), [showGrid, mapInstance]);
  // The radius chosen on SETTINGS > General: the terrain reaches that far at once.
  useEffect(() => {
    const sync = () => terrainRef.current?.setRadius(getTerrainRadius(terrainView));
    sync();
    return subscribeTerrainRadius(terrainView, sync);
  }, [terrainView, mapInstance]);
  useEffect(() => {
    const scene = sceneRef.current;
    if (!scene) return;
    scene.showMission = !hidden.has("mission");
    // Review: the log's tracks, not the vehicle's (a log playing is the vehicle) nor its fence.
    scene.showTrail = !hidden.has("trail") && !review;
    kmlRef.current?.setShown(!hidden.has("kml"));
    fenceRef.current?.setShown(!hidden.has("fence") && !review);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [hiddenKey, mapInstance, ready, review]);
  // Review: the log's tracks drawn (the same arrays while unchanged: kept on the graphics card).
  const logLinesKey = logShown.map(({ p }) => p.name).join() + logTracks.length;
  useEffect(() => {
    const scene = sceneRef.current;
    if (!scene) return;
    scene.logPaths = logShown.map(({ lines, color }) => ({ lines, color }));
    mapRef.current?.triggerRepaint();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [logLinesKey, logTracks, mapInstance]);
  // Review: the message dots, placed every frame where the vehicle was at each. Pointing at one
  // lists the messages there and points at its moment; a click keeps it; a right-click offers Add
  // bookmark here. The latest one at the moment pointed at is ringed (as on the 2D map).
  useEffect(() => {
    const scene = sceneRef.current;
    const box = logDotsBox.current;
    if (!scene || !box) return;
    const doc = box.ownerDocument;
    let placed: ([number, number] | null)[] = [];
    const els = logDots.map((d, i) => {
      const el = doc.createElement("div");
      el.className = "log-dot-3d";
      el.style.color = d.color;
      el.style.display = "none";
      el.addEventListener("mouseenter", () => {
        const at = placed[i];
        if (!at) return;
        // Every dot drawn under this one (overlapping on screen).
        const under = logDots.filter((_, j) => {
          const p = placed[j];
          return p && Math.hypot(p[0] - at[0], p[1] - at[1]) <= 6;
        });
        const lines = tipLines(under);
        if (lines.length) hoverMoment(lines[0].time);
        setDotTip({ x: at[0], y: at[1], w: box.clientWidth, h: box.clientHeight, lines });
      });
      el.addEventListener("mouseleave", () => {
        setDotTip(null);
        hoverMoment(null);
      });
      el.addEventListener("click", () => {
        showMoment(d.time);
        if (markingRef.current) bookmarkHere(d.time);
      });
      el.addEventListener("contextmenu", (e) => {
        e.preventDefault();
        e.stopPropagation();
        setLogMenu({ x: e.clientX, y: e.clientY, passes: [d.time] });
      });
      box.appendChild(el);
      return el;
    });
    scene.logDots = logDots.map((d): Point3 => [d.lon, d.lat, d.alt]);
    scene.onLogDots = (xy) => {
      placed = xy;
      els.forEach((el, i) => {
        const at = xy[i];
        el.style.display = at ? "" : "none";
        if (at) el.style.transform = `translate(${at[0].toFixed(1)}px, ${at[1].toFixed(1)}px) translate(-50%, -50%)`;
      });
    };
    const times = logDots.map((d) => d.time);
    let ringed = -1;
    const follow = () => {
      const i = latestAt(times, cursorStore.get());
      if (i === ringed) return;
      els[ringed]?.classList.remove("now");
      els[i]?.classList.add("now");
      ringed = i;
    };
    follow();
    const unsub = cursorStore.subscribe(follow);
    mapRef.current?.triggerRepaint();
    return () => {
      unsub();
      scene.logDots = [];
      scene.onLogDots = null;
      els.forEach((el) => el.remove());
      setDotTip(null);
    };
  }, [logDots, mapInstance]);
  // Review: the log's bookmarks, a numbered mark each where the vehicle was, placed every frame.
  useEffect(() => {
    const scene = sceneRef.current;
    const box = logDotsBox.current;
    if (!scene || !box) return;
    const els = logMarks.map((b) => {
      const el = bookmarkMarkEl(box.ownerDocument, b, setLogMenu);
      el.classList.add("log-bookmark-3d");
      el.style.display = "none";
      box.appendChild(el);
      return el;
    });
    scene.logMarks = logMarks.map((b): Point3 => [b.lon, b.lat, b.alt]);
    scene.onLogMarks = (xy) =>
      els.forEach((el, i) => {
        const at = xy[i];
        el.style.display = at ? "" : "none";
        if (at) el.style.transform = `translate(${at[0].toFixed(1)}px, ${at[1].toFixed(1)}px) translate(-50%, calc(-100% - 6px))`;
      });
    mapRef.current?.triggerRepaint();
    return () => {
      scene.logMarks = [];
      scene.onLogMarks = null;
      els.forEach((el) => el.remove());
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [logMarksKey, mapInstance]);
  // Review: where each mission item started or was reached, as on the 2D Log Map (a flag off its
  // point, clear of the waypoint's own marker), placed every frame.
  useEffect(() => {
    const scene = sceneRef.current;
    const box = logDotsBox.current;
    if (!scene || !box) return;
    const placed = logHits.filter((h) => h.alt !== null);
    const els = placed.map((h) => {
      const el = missionHitEl(box.ownerDocument, h, setLogMenu);
      el.classList.add("log-wp-hit-3d");
      el.style.display = "none";
      box.appendChild(el);
      return el;
    });
    scene.logHits = placed.map((h): Point3 => [h.lon, h.lat, h.alt!]);
    scene.onLogHits = (xy) =>
      els.forEach((el, i) => {
        const at = xy[i];
        el.style.display = at ? "" : "none";
        if (at) el.style.transform = `translate(${(at[0] + 6).toFixed(1)}px, ${(at[1] - 6).toFixed(1)}px) translate(0, -100%)`;
      });
    const stop = lightLatest(
      placed.map((h) => h.time),
      (i) => els[i],
    );
    mapRef.current?.triggerRepaint();
    return () => {
      stop();
      scene.logHits = [];
      scene.onLogHits = null;
      els.forEach((el) => el.remove());
    };
  }, [logHits, mapInstance]);
  // The Bookmark tool's crosshair over the view.
  useEffect(() => {
    const c = mapRef.current?.getCanvas();
    if (!marking || !c) return;
    c.classList.add("bookmarking");
    return () => c.classList.remove("bookmarking");
  }, [marking, mapInstance]);
  // Bookmark tool put down when the map leaves Review mode.
  useEffect(() => {
    if (!review) setMarking(false);
  }, [review]);
  // Review: as on the 2D Log Map, the pointer along a track points at its moment everywhere, a
  // click keeps it there, a right-click offers Add bookmark here (each pass, where it loops).
  useEffect(() => {
    const map = mapRef.current;
    if (!review || !map) return;
    const el = map.getCanvasContainer();
    /** The shown tracks' points on screen (CSS pixels from the canvas corner; NaN: off it). */
    const onScreen = () => {
      const toScreen = sceneRef.current?.toScreen;
      if (!toScreen) return [];
      return (reviewRef.current?.shown ?? []).map(({ p }) => {
        const x: number[] = [];
        const y: number[] = [];
        for (let i = 0; i < p.time.length; i++) {
          const q = toScreen([p.lon[i], p.lat[i], p.alt[i]]);
          x.push(q ? q[0] : NaN);
          y.push(q ? q[1] : NaN);
        }
        return { x, y, time: p.time };
      });
    };
    /** The moment of the nearest track point within HOVER_PX of (x, y), or null. */
    const nearest = (x: number, y: number) => {
      let best: { d: number; t: number } | null = null;
      for (const tr of onScreen())
        for (let i = 0; i < tr.time.length; i++) {
          const d = Math.hypot(tr.x[i] - x, tr.y[i] - y);
          if (d <= HOVER_PX && (!best || d < best.d)) best = { d, t: tr.time[i] };
        }
      return best?.t ?? null;
    };
    const local = (e: MouseEvent) => {
      const r = el.getBoundingClientRect();
      return { x: e.clientX - r.left, y: e.clientY - r.top };
    };
    let onTrack = false;
    let raf = 0;
    let at: { x: number; y: number } | null = null;
    const find = () => {
      raf = 0;
      if (!at) return;
      const t = nearest(at.x, at.y);
      if (t !== null) hoverMoment(t);
      else if (onTrack) hoverMoment(null);
      onTrack = t !== null;
      el.style.cursor = onTrack ? "pointer" : "";
    };
    let press: { x: number; y: number; button: number } | null = null;
    const onDown = (e: PointerEvent) => {
      press = { x: e.clientX, y: e.clientY, button: e.button };
    };
    const onMove = (e: PointerEvent) => {
      // Not while the view is dragged round.
      if (e.buttons) return;
      at = local(e);
      if (!raf) raf = requestAnimationFrame(find);
    };
    const onUp = (e: PointerEvent) => {
      const p = press;
      press = null;
      if (!p || p.button !== 0 || e.button !== 0 || Math.hypot(e.clientX - p.x, e.clientY - p.y) > CLICK_PX) return;
      const { x, y } = local(e);
      const t = nearest(x, y);
      if (t === null) return;
      showMoment(t);
      if (!markingRef.current) return;
      // The Bookmark tool: that moment; where the track passes more than once, which pass.
      const passes = passesNear(onScreen(), { x, y }, HOVER_PX);
      if (passes.length > 1) setLogMenu({ x: e.clientX, y: e.clientY, passes, pick: true });
      else bookmarkHere(passes[0] ?? t);
    };
    const onLeave = () => {
      at = null;
      if (onTrack) hoverMoment(null);
      onTrack = false;
      el.style.cursor = "";
    };
    // A right-drag turned the view: no menu when it is let go.
    const rightDrag = rightDragGuard(el);
    const onMenu = (e: MouseEvent) => {
      e.preventDefault();
      if (rightDrag.dragged(e)) return;
      setLogMenu({ x: e.clientX, y: e.clientY, passes: passesNear(onScreen(), local(e), HOVER_PX) });
    };
    el.addEventListener("pointerdown", onDown);
    el.addEventListener("pointermove", onMove);
    el.addEventListener("pointerup", onUp);
    el.addEventListener("pointerleave", onLeave);
    el.addEventListener("contextmenu", onMenu);
    return () => {
      cancelAnimationFrame(raf);
      el.removeEventListener("pointerdown", onDown);
      el.removeEventListener("pointermove", onMove);
      el.removeEventListener("pointerup", onUp);
      el.removeEventListener("pointerleave", onLeave);
      el.removeEventListener("contextmenu", onMenu);
      rightDrag.dispose();
      if (onTrack) hoverMoment(null);
      el.style.cursor = "";
    };
  }, [review, mapInstance]);
  // The map type's layers follow the setting as on the 2D maps (only while the ground is a map).
  useMapTypeSync(ground === "map" ? mapInstance : null, typeKey, overlayKey);
  useEffect(() => {
    if (ready && mapRef.current) applyGround(mapRef.current, ground);
  }, [ground, ready]);
  useEffect(() => {
    const map = mapRef.current;
    if (ready && map?.getSource(LAYER_3D)) map.setTerrain({ source: LAYER_3D, exaggeration: exag });
  }, [exag, ready]);
  useEffect(() => {
    if (ready) mapRef.current?.setSky(skyFor(fog));
  }, [fog, ready]);
  // The vehicle's home: the height of points above home when the mission has none, and where
  // the Antenna LOS antenna stands by default. Kept while unchanged (no render per telemetry).
  const [vehicleHome, setVehicleHome] = useState<Home | null>(null);
  useEffect(() => {
    const read = () => {
      const h = vehicleStore.get()?.home ?? null;
      setVehicleHome((was) => (was === h || (was && h && was.lat === h.lat && was.lon === h.lon && was.alt === h.alt) ? was : h));
    };
    read();
    return vehicleStore.subscribe(read);
  }, []);
  const vehicleHomeAlt = vehicleHome?.alt ?? null;
  // The mission's points: again for another data folder, a home, terrain that arrived (the
  // range's generation), and while ground under terrain-frame points is unknown (retryDelay).
  const tileKey = useStore(dataDirStore).tileKey;
  const generation = range?.generation;
  /** The line straight between the mission's points: while the route as flown can't be drawn
   *  (no home). */
  const [straight, setStraight] = useState<{ path: Point3[][]; partial: boolean }>({ path: [], partial: false });
  const missionOrder = useRef<DrawOrder>({ started: 0, drawn: 0 });
  /** The mission's points at their altitudes (the markers'): where its orange lines run. */
  const [missionPts, setMissionPts] = useState<Point3[]>([]);
  useEffect(
    () =>
      followLatest(missionOrder.current, mission?.home ?? null, mission?.items ?? [], vehicleHomeAlt, ({ marks, path, partial }) => {
        if (!sceneRef.current) return false;
        sceneRef.current.mission = marks.map((m) => m.p);
        setMissionPts(sceneRef.current.mission);
        sceneRef.current.missionColor = missionRgba(missionGroup);
        // Each group's markers in its color (mapView.css .lg-plan, .lg-vehicle).
        marksRef.current?.set(groupMarks(marks, missionGroup, mission?.items));
        setStraight({ path, partial });
        return true;
      }),
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [mission, tileKey, vehicleHomeAlt, generation, missionGroup],
  );

  // Editing: the markers take the pointer. A press selects (Ctrl: adds to the selection or takes
  // out), a drag moves the point over the ground at its altitude (a waypoint's locked legs pull
  // their neighbors, as on the 2D map), Shift+drag changes its altitude; one undo step each.
  useEffect(() => {
    const [marks, rallyMarks, gcsMarks, map] = [marksRef.current, rallyMarksRef.current, gcsMarksRef.current, mapRef.current];
    if (!marks || !rallyMarks || !gcsMarks || !map || !editing) return;
    const ex = () => map.getTerrain()?.exaggeration ?? 1;
    // The drag under way: ended with editing (Done pressed mid-drag, the tab closed).
    let dragging: (() => void) | null = null;
    const go = (e: PointerEvent, d: MarkerDrag) => {
      const scene = sceneRef.current;
      dragging?.();
      if (scene) dragging = dragMarker(e, map.getContainer().getBoundingClientRect(), scene, d, setDragTip);
    };
    // The point's own altitude in its own frame, as the table shows it (not the height drawn).
    const altText = (frameOf: () => number | undefined) => (v: number) => {
      const alt = formatQ("alt", v, 0, getUnits());
      const frameId = frameOf();
      if (frameId === undefined) return alt;
      const altFrame = ALT_FRAMES.find((f) => f.id === frameId)?.label ?? t`Frame ${frameId}`;
      return t`${alt} (${altFrame})`;
    };
    const missionMenu = (mark: Mark, e: MouseEvent) => {
      const s = planStore.get();
      const index = mark.index < 0 ? -1 : s.items.findIndex((x) => x.uid === mark.uid);
      const it = index < 0 ? (mark.index < 0 ? s.home : null) : s.items[index];
      if (!it) return;
      // A survey's waypoint is made from the survey's settings: no item of its own to edit.
      const own = index < 0 || s.items[index].survey === undefined;
      setMenu({ x: e.clientX, y: e.clientY, lat: it.x, lon: it.y, index: own ? index : null, kind: own ? "mission" : null });
    };
    marks.setEditable((mark, e) => {
      if (e.button !== 0) return;
      e.preventDefault();
      // By its row id: the list may have changed since the markers were drawn (a row deleted).
      const key: RowKey | undefined = mark.index < 0 ? "home" : planStore.get().items.some((x) => x.uid === mark.uid) ? mark.uid : undefined;
      if (key === undefined) return;
      if (key === "home") {
        if (planModeStore.get() !== "mission") setPlanMode("mission");
      } else if (pressRow("mission", key, e)) return;
      beginPointDrag();
      const at = (): MissionItem | undefined => (key === "home" ? (planStore.get().home ?? undefined) : planStore.get().items.find((x) => x.uid === key));
      go(e, {
        now: () => {
          const it = at();
          return it ? [it.y, it.x] : null;
        },
        alt: mark.p[2],
        // Later moves: the step is taken (by the first, or an altitude change before them).
        move: (lat, lon, first) => {
          if (!first) pointDragStepTaken();
          const before = planStore.get();
          dragPoint(key, lat, lon);
          return planStore.get() !== before;
        },
        liftBase: () => at()?.z ?? 0,
        // Home's altitude follows the ground.
        lift: key === "home" ? false : (v, first) => editPoint(key, { alt: v }, first),
        liftText: altText(() => at()?.frame),
        end: endPointDrag,
      });
    }, missionMenu);
    const listMenu = (kind: "fence" | "rally", index: number, e: MouseEvent) => {
      const it = docStore(kind).get().items[index];
      if (it) setMenu({ x: e.clientX, y: e.clientY, lat: it.x, lon: it.y, index, kind });
    };
    rallyMarks.setEditable(
      (mark, e) => {
        const uid = rallyStore.get().items.some((x) => x.uid === mark.uid) ? mark.uid : undefined;
        if (e.button !== 0 || uid === undefined) return;
        e.preventDefault();
        if (pressRow("rally", uid, e)) return;
        const at = () => rallyStore.get().items.find((x) => x.uid === uid);
        const step = (first: boolean) => first && checkpoint("rally");
        go(e, {
          now: () => {
            const it = at();
            return it ? [it.y, it.x] : null;
          },
          alt: mark.p[2],
          move: (lat, lon, first) => {
            step(first);
            updateItem(uid, (it) => ({ ...it, x: lat, y: lon }), false, "rally");
            return true;
          },
          liftBase: () => at()?.z ?? 0,
          lift: (v, first) => {
            step(first);
            updateItem(uid, (it) => ({ ...it, z: v }), false, "rally");
            return true;
          },
          liftText: altText(() => at()?.frame),
          end: () => {},
        });
      },
      (mark, e) =>
        listMenu(
          "rally",
          rallyStore.get().items.findIndex((x) => x.uid === mark.uid),
          e,
        ),
    );
    gcsMarks.setEditable((mark, e) => {
      const at = () => gcsStore.get().points.find((p) => p.id === mark.index);
      const p = at();
      if (e.button !== 0 || !p) return;
      e.preventDefault();
      if (planModeStore.get() !== "gcs") setPlanMode("gcs");
      const ground = map.queryTerrainElevation([p.lon, p.lat]);
      go(e, {
        now: () => {
          const q = at();
          return q ? [q.lon, q.lat] : null;
        },
        // The antenna's top: where it is drawn.
        alt: (ground ?? 0) / ex() + p.height,
        move: (lat, lon) => {
          updateGcsPoint(p.id, { lat, lon });
          return true;
        },
        liftBase: () => at()?.height ?? 0,
        lift: (v) => {
          updateGcsPoint(p.id, { height: Math.max(0, v) });
          return v >= 0;
        },
        liftText: (v) => {
          const height = formatQ("alt", Math.max(0, v), 0, getUnits());
          return t`Antenna ${height} above the ground`;
        },
        end: () => {},
      });
    });
    const areaMarks = areaMarksRef.current;
    /** The ground's height there as drawn, m AMSL: a handle moves at it. */
    const groundAt = (lon: number, lat: number) => (map.queryTerrainElevation([lon, lat]) ?? 0) / ex();
    areaMarks?.setEditable(
      (mark, e) => {
        const src = areaRef.current[mark.index]?.src;
        if (e.button !== 0 || !src) return;
        e.preventDefault();
        if (src.kind === "survey") {
          selectSurvey(src.id);
          if (planModeStore.get() !== "survey") setPlanMode("survey");
          const handle = () => {
            const v = getSurvey(src.id);
            return v && surveyHandles(shownSurveys([v])[0])[src.i];
          };
          const corner = handle();
          if (!corner) return;
          return go(e, {
            now: () => {
              const c = handle();
              return c ? [c[1], c[0]] : null;
            },
            alt: groundAt(corner[1], corner[0]),
            // One undo step (the survey's rows in the mission are made again as it moves).
            move: (lat, lon, first) => {
              if (first) checkpoint("mission");
              dragHandle(src.id, src.i, lat, lon);
              return true;
            },
            liftBase: () => 0,
            lift: false,
            liftText: () => "",
            end: dropHandle,
          });
        }
        if (src.kind === "runway") {
          if (planModeStore.get() !== "runway") setPlanMode("runway");
          runwaySelStore.set(src.id);
          const end = (): [number, number] | null => {
            const r = getRunway(src.id);
            return r ? (src.end === 0 ? [r.lon, r.lat] : [r.endLon, r.endLat]) : null;
          };
          const at = end();
          if (!at) return;
          // One undo step; the waypoints held on its approach go along.
          beginPointDrag();
          return go(e, {
            now: end,
            alt: groundAt(at[0], at[1]),
            move: (lat, lon) => moveRunwayEnd(src.id, src.end, lat, lon, true),
            liftBase: () => 0,
            lift: false,
            liftText: () => "",
            end: endPointDrag,
          });
        }
        const uid = fenceStore.get().items[src.index]?.uid;
        if (uid === undefined || pressRow("fence", uid, e)) return;
        const at = () => fenceStore.get().items.find((x) => x.uid === uid);
        const it = at();
        if (!it) return;
        const step = (first: boolean) => first && checkpoint("fence");
        go(e, {
          now: () => {
            const q = at();
            return q ? [q.y, q.x] : null;
          },
          alt: groundAt(it.y, it.x),
          move: (lat, lon, first) => {
            step(first);
            updateItem(uid, (q) => ({ ...q, x: lat, y: lon }), false, "fence");
            return true;
          },
          // A circle: Shift+drag sets its radius (through the column mapping, as every parameter edit).
          liftBase: () => radiusOf(at()),
          lift: isCircle(it)
            ? (v, first) => {
                if (!(v > 0)) return false;
                step(first);
                updateItem(uid, (q) => setField(q, "radius", v, currentFamily()), false, "fence");
                return true;
              }
            : false,
          liftText: (v) => {
            const radius = formatQ("dist", Math.max(0, v), 0, getUnits());
            return t`Radius ${radius}`;
          },
          end: () => {},
        });
      },
      (mark, e) => {
        const src = areaRef.current[mark.index]?.src;
        if (!src) return;
        if (src.kind === "fence") return listMenu("fence", src.index, e);
        if (src.kind === "runway") {
          const r = getRunway(src.id);
          const [lat, lon] = r ? (src.end === 0 ? [r.lat, r.lon] : [r.endLat, r.endLon]) : [0, 0];
          runwaySelStore.set(src.id);
          if (r) setMenu({ x: e.clientX, y: e.clientY, lat, lon, index: null, kind: null, runway: r.id });
          return;
        }
        const v = getSurvey(src.id);
        const c = v && surveyHandles(v)[src.i];
        if (c) setMenu({ x: e.clientX, y: e.clientY, lat: c[0], lon: c[1], index: null, kind: null, corner: { survey: src.id, i: src.i } });
      },
    );
    return () => {
      dragging?.();
      marks.setEditable(null);
      rallyMarks.setEditable(null);
      gcsMarks.setEditable(null);
      areaMarks?.setEditable(null);
    };
  }, [editing, mapInstance]);
  // Measuring and the right-click menu, as on the 2D maps; editing, also clicks on the view and
  // Box / Lasso.
  useEffect(() => {
    const map = mapRef.current;
    if ((!editing && !flying) || !map) return;
    const el = map.getCanvasContainer();
    const root = map.getContainer();
    const local = (e: MouseEvent): [number, number] => {
      const r = el.getBoundingClientRect();
      return [e.clientX - r.left, e.clientY - r.top];
    };
    const legAt = (x: number, y: number) => {
      const toScreen = sceneRef.current?.toScreen;
      return toScreen && !hiddenRef.current.has("mission") ? legNear(legsRef.current, toScreen, x, y, LEG_HIT_PX) : null;
    };
    /** A click there picks a leg: no tool but the waypoint's, nothing being drawn. */
    const picksLegs = () => {
      const { tool, areaTool, drawing } = tools.live.current;
      return (
        (tool === null || tool === "waypoint") &&
        !areaTool &&
        drawing === null &&
        surveyDrawingStore.get() === null &&
        runwayDrawingStore.get() === null &&
        !measure.measuring &&
        !pickRef.current
      );
    };
    const measure = new MeasureTool(map, "view3d", { onGround: ({ x, y }) => pickGround(map, x, y) !== null, under: sceneRef.current?.id });
    measureRef.current = measure;
    const unsubMeasure = measure.state.subscribe(() => setMeasuring(measure.state.get()));
    let area: AreaSelect | null = null;
    if (editing) {
      clickRef.current = (x, y, add) => {
        const leg = picksLegs() ? legAt(x, y) : null;
        if (leg) return selectLeg(leg.end, add);
        const at = pickGround(map, x, y);
        if (!at) return; // the sky
        const [lat, lon] = [at[1], wrapLon(at[0])];
        tools.click(lat, lon, () => surveyUnder(planStore.get().surveys ?? [], surveySelStore.get(), lat, lon), false);
      };
      area = new AreaSelect(map, {
        tool: () => tools.live.current.areaTool,
        shiftBox: false,
        enabled: () => !measure.measuring && !pickRef.current,
        onSelect: (outline, add) => {
          if (!outline.length) {
            if (!add) selectInside({}, false); // a click with the tool: clear the selection
            return;
          }
          // What is seen inside it: the markers as drawn.
          const hit = (p: [number, number]) => pointInPolygon(p, outline);
          const uidsOf = (m: WaypointMarks | null) => (showMarksRef.current ? (m?.inside(hit) ?? []).flatMap((x) => x.uid ?? []) : []);
          const items = fenceStore.get().items;
          const fence = (areaMarksRef.current?.inside(hit) ?? []).flatMap((m) => {
            const src = areaRef.current[m.index]?.src;
            return src?.kind === "fence" ? (items[src.index]?.uid ?? []) : [];
          });
          selectInside({ mission: uidsOf(marksRef.current), rally: uidsOf(rallyMarksRef.current), fence }, add);
        },
      });
      area.setTool(tools.live.current.areaTool);
      areaSelectRef.current = area;
    }
    // A right-drag moved the view: no menu when it is let go.
    const rightDrag = rightDragGuard(el);
    const onMenu = (e: MouseEvent) => {
      e.preventDefault();
      if (rightDrag.dragged(e)) return;
      // On a pin or a measurement's label: not the ground behind it.
      if ((e.target as HTMLElement | null)?.closest?.(".maplibregl-marker")) return;
      const [x, y] = local(e);
      if (!editing) {
        const ground = pickGround(map, x, y);
        if (ground) setFlightMenu({ x: e.clientX, y: e.clientY, lat: ground[1], lon: wrapLon(ground[0]) });
        return;
      }
      const leg = legAt(x, y);
      // On a leg: that point of it, not the ground seen behind.
      const at = leg?.at ?? pickGround(map, x, y);
      if (!at) return;
      const where = { x: e.clientX, y: e.clientY, lat: at[1], lon: wrapLon(at[0]), index: null };
      setMenu(leg ? { ...where, kind: "mission", leg: leg.end } : { ...where, kind: null });
    };
    // A leg is clickable: the pointer instead of the map's grab hand (styles.css .over-leg).
    let raf = 0;
    let at: [number, number] | null = null;
    const hover = () => {
      raf = 0;
      root.classList.toggle("over-leg", at !== null && picksLegs() && legAt(...at) !== null);
    };
    const onMove = (e: PointerEvent) => {
      if (e.buttons) return;
      at = local(e);
      raf ||= requestAnimationFrame(hover);
    };
    const onLeave = () => {
      at = null;
      raf ||= requestAnimationFrame(hover);
    };
    el.addEventListener("contextmenu", onMenu);
    if (editing) {
      el.addEventListener("pointermove", onMove);
      el.addEventListener("pointerleave", onLeave);
    }
    const stop = () => {
      if (stopEditRef.current !== stop) return;
      stopEditRef.current = null;
      cancelAnimationFrame(raf);
      root.classList.remove("over-leg");
      el.removeEventListener("contextmenu", onMenu);
      el.removeEventListener("pointermove", onMove);
      el.removeEventListener("pointerleave", onLeave);
      rightDrag.dispose();
      area?.remove();
      areaSelectRef.current = null;
      unsubMeasure();
      measure.remove();
      measureRef.current = null;
      clickRef.current = null;
      setMeasuring({ measuring: false, shown: false });
      setMenu(null);
      setFlightMenu(null);
      setAskAlt(null);
      setJumpOpen(false);
    };
    stopEditRef.current = stop;
    return stop;
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [editing, flying, mapInstance]);
  useSimStartFlag(mapInstance, layersOn && !synthetic && !review && startShown, (lat, lon) => {
    // Only while there is no vehicle, and not where the flag is in view already.
    const map = mapRef.current;
    if (!map || hasPose) return;
    const p = sceneRef.current?.toScreen?.([lon, lat, (map.queryTerrainElevation([lon, lat]) ?? 0) / (map.getTerrain()?.exaggeration ?? 1)]);
    const { clientWidth: w, clientHeight: h } = map.getContainer();
    if (!p || p[0] < 0 || p[1] < 0 || p[0] > w || p[1] > h) viewRef.current?.jump(lat, lon);
  });
  // Flying: where Fly To Here sent each vehicle, a pin and its loiter circle on the ground.
  useEffect(() => {
    const map = mapRef.current;
    if (!flying || !layersOn || !map) return;
    const guided = new GuidedTargetOverlay(map, sceneRef.current?.id);
    const stop = () => {
      if (stopGuidedRef.current !== stop) return;
      stopGuidedRef.current = null;
      guided.remove();
    };
    stopGuidedRef.current = stop;
    return stop;
  }, [flying, layersOn, mapInstance]);
  useEffect(() => areaSelectRef.current?.setTool(areaTool), [areaTool]);
  // Pick on map (PLAN > GCS) takes the clicks: the tools that do are put down (a measurement stays).
  useEffect(() => {
    if (!picking) return;
    measureRef.current?.finish();
    setAreaTool(null);
  }, [picking, setAreaTool]);
  // Editing: the selected waypoints and rally points highlighted, as in the table.
  useEffect(() => {
    const lists: [WaypointMarks | null, typeof planStore][] = [
      [marksRef.current, planStore],
      [rallyMarksRef.current, rallyStore],
    ];
    const unsubs = lists.map(([marks, store]) => {
      if (!marks) return () => {};
      if (!editing) {
        marks.setSelected(new Set());
        return () => {};
      }
      const sync = () => {
        const s = store.get();
        const sel = new Set(selectedUids(s));
        marks.setSelected(new Set(s.items.flatMap((it, i) => (sel.has(it.uid) ? [i] : []))));
      };
      sync();
      return store.subscribe(sync);
    });
    return () => unsubs.forEach((u) => u());
  }, [editing, mapInstance]);
  // The route as flown (as the Mission Graph draws it: flownPath.ts): loiter circles at their
  // altitude, each leg and circle once, a LOITER_TO_ALT's turns. Home: the mission's, else the
  // vehicle's. Ground under terrain-frame legs as the mission checks look it up (one cache).
  const { family } = usePlanFamily();
  const fallbacks = useFallbackValues(family);
  const catalog = useStore(catalogStore);
  const rallyList = useStore(vehicleListStore("rally"));
  const rally = review ? null : plan ? plan.rally : rallyList && rallyList.sysid === selected ? rallyList.mission.items : null;
  // The rally points (the plan's, or the vehicle's) at their altitudes, and while editing the
  // ground stations on their antennas: the scene's pins, with their markers.
  const [rallyShown, setRallyShown] = useState<Mark[]>([]);
  const rallyOrder = useRef<DrawOrder>({ started: 0, drawn: 0 });
  useEffect(
    () =>
      followLatest(rallyOrder.current, mission?.home ?? null, rally ?? [], vehicleHomeAlt, ({ marks }) => {
        if (!sceneRef.current) return false;
        setRallyShown(marks.filter((m) => m.index >= 0).map((m) => ({ ...m, label: `R${m.index + 1}`, cls: "rally-marker" })));
        return true;
      }),
    [mission?.home, rally, tileKey, vehicleHomeAlt, generation, mapInstance],
  );
  const gcsShown = useMemo(
    (): Mark[] =>
      editing
        ? gcs.points.map((p) => ({
            p: [p.lon, p.lat, p.height],
            label: p.name,
            index: p.id,
            cls: `gcs-plan-marker${p.enabled ? "" : " off"}`,
            color: p.color,
            bottom: true,
          }))
        : [],
    [editing, gcs.points],
  );
  // Editing: the fence and the survey areas, with a handle on the ground for each corner, circle
  // and the return point; the selected highlighted (the fence's as in the table, the selected
  // survey's corners).
  const areaShown = useMemo(() => {
    const out: { mark: Mark; src: AreaHandle }[] = [];
    if (!editing) return out;
    const push = (lon: number, lat: number, label: string, cls: string, src: AreaHandle) =>
      out.push({ mark: { p: [lon, lat, 0], label, index: out.length, cls }, src });
    const shapes = fenceShapes(fenceState.items);
    for (const poly of shapes.polygons)
      for (const v of poly.vertices) push(v.lon, v.lat, "", `fence-vertex${poly.inclusion ? "" : " excl"}`, { kind: "fence", index: v.index });
    for (const c of shapes.circles) push(c.lon, c.lat, "", `fence-center${c.inclusion ? "" : " excl"}`, { kind: "fence", index: c.index });
    if (shapes.returnPoint) push(shapes.returnPoint.lon, shapes.returnPoint.lat, "R", "fence-return", { kind: "fence", index: shapes.returnPoint.index });
    for (const v of planSurveys ?? [])
      surveyHandles(v).forEach(([lat, lon], i) =>
        push(lon, lat, "", !v.circle ? "survey-corner" : i === 0 ? "survey-corner survey-center" : "survey-corner survey-radius", {
          kind: "survey",
          id: v.id,
          i,
        }),
      );
    for (const r of planRunways ?? []) {
      const [near, far] = runwayEndLabels(r);
      const cls = (label: string) => `runway-end${label ? " tagged" : ""}`;
      push(r.lon, r.lat, near, cls(near), { kind: "runway", id: r.id, end: 0 });
      push(r.endLon, r.endLat, far, cls(far), { kind: "runway", id: r.id, end: 1 });
    }
    return out;
  }, [editing, fenceState.items, planSurveys, planRunways]);
  const areaRef = useRef(areaShown);
  areaRef.current = areaShown;
  useEffect(() => {
    const sel = new Set(selectedUids(fenceState));
    const items = fenceState.items;
    areaMarksRef.current?.setSelected(
      new Set(
        areaShown.flatMap(({ mark, src }) =>
          (src.kind === "fence" ? sel.has(items[src.index]?.uid) : src.kind === "survey" && src.id === surveySel) ? [mark.index] : [],
        ),
      ),
    );
  }, [areaShown, fenceState, surveySel, mapInstance]);
  useEffect(() => {
    fenceRef.current?.setEditing(editing);
    surveysRef.current?.set(editing ? (planSurveys ?? []) : [], surveySel);
  }, [editing, planSurveys, surveySel, mapInstance, ready]);
  useEffect(() => {
    const held = (id: number) => heldPoints(id, planItems);
    runwaysRef.current?.set(runwayFeatures(editing ? (planRunways ?? []) : [], held, editing ? runwayDrawing : null, runwayDims));
  }, [editing, planRunways, planItems, runwayDrawing, runwayDims, units, mapInstance, ready]);
  useEffect(() => {
    const scene = sceneRef.current;
    if (!scene) return;
    const [n, m] = [rallyShown.length, rallyShown.length + gcsShown.length];
    rallyMarksRef.current?.set(rallyShown);
    gcsMarksRef.current?.set(gcsShown);
    areaMarksRef.current?.set(areaShown.map((a) => a.mark));
    scene.pins = [
      ...rallyShown.map(({ p }) => ({ lon: p[0], lat: p[1], alt: p[2], above: 0 })),
      ...gcsShown.map(({ p }) => ({ lon: p[0], lat: p[1], alt: null, above: p[2] })),
      ...areaShown.map(({ mark: { p } }) => ({ lon: p[0], lat: p[1], alt: null, above: 0 })),
    ];
    scene.onPins = (xy) => {
      rallyMarksRef.current?.place(xy.slice(0, n), null);
      gcsMarksRef.current?.place(xy.slice(n, m), null);
      areaMarksRef.current?.place(xy.slice(m), null);
    };
    mapRef.current?.triggerRepaint();
  }, [rallyShown, gcsShown, areaShown, mapInstance]);

  // The mission against the ground (CFIT), as the 2D maps and the mission table mark it: the same
  // hook, so they always say the same. The mission shown (the plan with no vehicle), its rally
  // points (the vehicle's null until read: its RETURN_TO_LAUNCH marks say so).
  const missionItems = mission?.items ?? NO_ITEMS;
  const { marks: groundMarks } = useGroundCheck(mission?.home ?? null, missionItems, family, firstSeq(), mission !== null, rally);
  const showGround = !hidden.has("groundCheck");
  useEffect(() => {
    const points = showGround ? groundPoints(groundMarks, missionItems, (i) => String(i + 1)) : [];
    groundMarksRef.current?.set(points);
    if (!sceneRef.current) return;
    sceneRef.current.groundMarks = points.map((p) => [p.lon, p.lat, p.above]);
    mapRef.current?.triggerRepaint();
  }, [groundMarks, missionItems, showGround, mapInstance]);
  const route = useMemo(
    () => missionRoute(mission, vehicleHome, family, fallbacks, rally),
    // `catalog`: the columns missionRadii reads.
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [mission, family, fallbacks, rally, catalog, vehicleHome],
  );
  /** The other mission, when it differs from the one drawn (as on the 2D maps,
   *  panels/map/listGroups.ts): with the plan shown, the vehicle's (yellow); with the vehicle's
   *  shown (flying), the plan, dashed (cyan). */
  const flightPlan = usePlanShown(!review && !plan && !synthetic && vm !== null && vm.sysid === selected, PLAN_MS);
  const vehicleRally = rallyList && rallyList.sysid === selected ? rallyList.mission.items : null;
  const other = review
    ? null
    : plan
      ? vm && vm.sysid === selected && vm.mission.items.length && !sameList(plan.mission.items, vm.mission.items)
        ? { mission: vm.mission, rally: vehicleRally, group: "vehicle" as const }
        : null
      : flightPlan && flightPlan.mission.items.length && mission && !sameList(flightPlan.mission.items, mission.items)
        ? { mission: flightPlan.mission, rally: flightPlan.rally, group: "plan" as const }
        : null;
  const otherRoute = useMemo(
    () => (other ? missionRoute(other.mission, vehicleHome, family, fallbacks, other.rally) : null),
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [other?.mission, other?.rally, family, fallbacks, catalog, vehicleHome],
  );
  const routePts = useMemo(() => [...(route ? routePoints(route.legs) : []), ...(otherRoute ? routePoints(otherRoute.legs) : [])], [route, otherRoute]);
  const groundVersion = useGroundLookup(routePts);
  const slopeMin = family === PLANE ? (fallbacks.get("ALT_SLOPE_MIN") ?? ALT_SLOPE_MIN_DEFAULT) : null;
  const flown = useMemo(
    () => routeFlown(route, slopeMin, fallbacks),
    // `groundVersion`: more of the ground is known.
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [route, slopeMin, groundVersion],
  );
  /** Editing: the plan's legs as drawn, for a click on one. */
  const legsRef = useRef<ReturnType<typeof flownLegs>>([]);
  legsRef.current = useMemo(() => (editing && route && flown ? flownLegs(flown.profile, route.loiters) : []), [editing, route, flown]);
  const otherFlown = useMemo(
    () => routeFlown(otherRoute, slopeMin, fallbacks),
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [otherRoute, slopeMin, groundVersion],
  );
  const otherGroup = other?.group ?? null;
  const otherOrder = useRef<DrawOrder>({ started: 0, drawn: 0 });
  const [otherPts, setOtherPts] = useState<Point3[]>([]);
  // The missions' dashed orange lines, their labels and arrowheads, as on the 2D maps.
  const extras = useMemo(() => routeExtras(route, family, fallbacks, rally !== null), [route, family, fallbacks, rally]);
  const otherExtras = useMemo(() => routeExtras(otherRoute, family, fallbacks, other?.rally != null), [otherRoute, family, fallbacks, other?.rally]);
  useEffect(() => {
    const scene = sceneRef.current;
    if (!scene) return;
    const parts = [
      ...(extras ? [{ ...jumpLines3d(extras, missionPts, missionGroup), color: missionRgba(missionGroup) }] : []),
      ...(otherExtras && otherGroup ? [{ ...jumpLines3d(otherExtras, otherPts, otherGroup), color: missionRgba(otherGroup) }] : []),
    ];
    scene.jumpLines = parts.map((p) => ({ lines: p.lines, color: p.color }));
    scene.jumpPoints = parts.flatMap((p) => p.points);
    jumpMarksRef.current?.set(parts.flatMap((p) => p.marks));
    mapRef.current?.triggerRepaint();
  }, [extras, otherExtras, missionPts, otherPts, missionGroup, otherGroup, mapInstance]);
  useEffect(
    () =>
      followLatest(otherOrder.current, other?.mission.home ?? null, other?.mission.items ?? [], vehicleHomeAlt, ({ marks }) => {
        if (!sceneRef.current) return false;
        sceneRef.current.otherMission = other ? marks.map((m) => m.p) : [];
        setOtherPts(sceneRef.current.otherMission);
        otherMarksRef.current?.set(other ? groupMarks(marks, other.group, other.mission.items) : []);
        mapRef.current?.triggerRepaint();
        return true;
      }),
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [other?.mission, otherGroup, tileKey, vehicleHomeAlt, generation, mapInstance],
  );
  /** The legend, as on the 2D maps (ListsLegend.tsx): which line is on the vehicle, which the plan. */
  const compared = !review && plan ? (vm && vm.sysid === selected ? vm.mission : null) : flightPlan?.mission;
  const listsLegend: ListsLegendState = {
    vehicle: !review && (missionGroup === "vehicle" ? mission !== null : otherGroup === "vehicle"),
    plan: missionGroup === "plan" || otherGroup === "plan",
    both: other !== null,
    note:
      other !== null
        ? t`Plan differs from vehicle`
        : !review && mission && compared && mission.items.length && compared.items.length
          ? t`Plan matches vehicle`
          : null,
  };
  useEffect(() => {
    if (!sceneRef.current) return;
    sceneRef.current.otherPath = otherFlown?.path ?? [];
    sceneRef.current.otherColor = missionRgba(otherGroup ?? "vehicle");
    sceneRef.current.otherDashed = otherGroup === "plan";
    mapRef.current?.triggerRepaint();
  }, [otherFlown, otherGroup, mapInstance]);
  /** The mission's line as drawn (Antenna LOS checks it); `pathPartial`: parts of it are left out,
   *  their altitude not known (a Terrain-frame leg over unknown ground). */
  const { path: missionPath, partial: pathPartial } = flown ?? straight;
  // The Mission Graph's crosshair (it graphs the plan): on the plan's line drawn here, at the
  // altitude of its nearest point.
  const planPath = missionGroup === "plan" ? missionPath : otherGroup === "plan" ? (otherFlown?.path ?? null) : null;
  useEffect(() => {
    const show = () => {
      const scene = sceneRef.current;
      if (!scene) return;
      const c = graphCursorStore.get();
      scene.cursor = c && planPath ? onPath(planPath, c.lon, c.lat) : null;
      mapRef.current?.triggerRepaint();
    };
    show();
    return graphCursorStore.subscribe(show);
  }, [planPath, mapInstance]);
  useEffect(() => {
    if (!sceneRef.current) return;
    sceneRef.current.missionPath = missionPath;
    mapRef.current?.triggerRepaint();
  }, [missionPath, mapInstance]);

  // What the aircraft is expected to fly of it, from its parameters (expectedPath.ts); Antenna LOS
  // still checks the mission's own line.
  const expected = useExpectedPath(expectedSetting?.[0] ?? false, family, selected, route);
  useEffect(() => {
    if (!sceneRef.current) return;
    sceneRef.current.expectedPath = expected.lines;
    mapRef.current?.triggerRepaint();
  }, [expected.lines, mapInstance]);

  // Antenna LOS: the plan's ground stations with a known position (none while off: home's while
  // home isn't known) and the radio (PLAN > GCS).
  const losHome = homePosition(vehicleHome, mission?.home);
  const stations = useMemo(
    () => (losShown ? stationsOf(gcs, losHome) : []),
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [losShown, gcs, losHome?.lat, losHome?.lon],
  );
  const antennas = stations.map(antennaOf);
  const radio = radioOf(gcs);
  const antennaKey = antennas.length ? JSON.stringify(antennas) : "";
  const radioKey = JSON.stringify(radio);
  const [losError, setLosError] = useState<string | null>(null);
  /** The path's check from each station, as `stations` lists them. */
  const [losResult, setLosResult] = useState<LosResult[] | null>(null);
  /** Several stations' checks count: handover windows (Overlap) are found. */
  const several = losResult ? severalChecked(losResult) : false;
  /** The speed the obstructed stretches are timed at (m/s): the plan's, else the vehicle's
   *  cruise airspeed; null while neither is known (lengths are shown instead). */
  const planeCruise = vehicleCruise((n) => fallbacks.get(n));
  const cruise = gcs.cruise ?? planeCruise;
  // Obstructed stretches closer than 5 s of flight are one stretch (the gap counted in its time):
  // a spiral that dips behind a ridge on every turn reads as one outage. Recomputed when the
  // cruise speed changes, without checking the path again. One from the takeoff under 2 s is left
  // out (on the ground beside the antenna).
  const obstructed = useMemo(
    () => (losResult ? obstructions(losResult, cruise ? JOIN_GAP_S * cruise : 0, cruise ? TAKEOFF_S * cruise : 0) : []),
    [losResult, cruise],
  );
  /** With several ground stations: the stretches two or more see clearly (the windows to hand
   *  the link over in), those under 2 s of flight left out (where the coverage only touches). */
  const overlapped = useMemo(() => (losResult ? overlaps(losResult, cruise ? MIN_OVERLAP_S * cruise : 0) : []), [losResult, cruise]);
  /** The share of the path whose terrain isn't known yet (null: not checked yet). */
  const losUnknown = useMemo(() => (losResult ? unknownShare(losResult) : null), [losResult]);
  const overlapUnknown = useMemo(() => (losResult ? overlapUnknownShare(losResult) : null), [losResult]);
  // The overlap's color is the theme's, read when the lines are made: made again when it changes.
  const theme = useStore(themeStore);
  useEffect(() => {
    if (!sceneRef.current) return;
    sceneRef.current.los = losResult ? losLines(losResult, cruise ? MIN_OVERLAP_S * cruise : 0) : [];
    mapRef.current?.triggerRepaint();
  }, [losResult, mapInstance, cruise, theme]);
  // Hovering the checked path: each station's line of sight there. The line between two samples
  // nearest the pointer as the last frame drew it, within HOVER_PX (samples can be farther apart
  // on screen than that, close up), and its sample nearer the pointer; looked for once per frame
  // at most, and again when the check or the stations change under a still pointer.
  const [losHover, setLosHover] = useState<{ x: number; y: number; rows: { name: string; color: string; status: LosStatus | null }[] } | null>(null);
  const hoverData = useRef({ losResult, stations });
  hoverData.current = { losResult, stations };
  const rehover = useRef<(() => void) | null>(null);
  useEffect(() => rehover.current?.(), [losResult, stations]);
  useEffect(() => {
    const map = mapRef.current;
    if (!map || !losShown) return setLosHover(null);
    const el = map.getCanvasContainer();
    let raf = 0;
    let at: { x: number; y: number } | null = null;
    const unhover = () => {
      setLosHover(null);
      if (sceneRef.current?.hover) {
        sceneRef.current.hover = null;
        map.triggerRepaint();
      }
    };
    const find = () => {
      raf = 0;
      const { losResult: rs, stations: sts } = hoverData.current;
      const toScreen = sceneRef.current?.toScreen;
      if (!at || !rs?.length || !toScreen) return unhover();
      const total = rs[0].paths.reduce((n, p) => n + p.length, 0);
      // At most ~20,000 points looked at: a long path's samples are a few meters apart.
      const step = Math.max(1, Math.ceil(total / 20000));
      let best: { d: number; k: number; i: number } | null = null;
      const near = (d: number, k: number, i: number) => {
        if (d <= HOVER_PX && (!best || d < best.d)) best = { d, k, i };
      };
      const { x, y } = at;
      rs[0].paths.forEach((path, k) => {
        let prev: { xy: [number, number]; i: number } | null = null;
        for (let n = 0; n < path.length; n += step) {
          // The last sample too, so the path's end is a line like the rest.
          const i = n + step >= path.length ? path.length - 1 : n;
          const xy = toScreen([path[i].lon, path[i].lat, path[i].alt]);
          if (!xy) {
            prev = null;
            continue;
          }
          if (!prev) near(Math.hypot(xy[0] - x, xy[1] - y), k, i);
          else {
            // The nearest point of the line from the sample before: its sample nearer it.
            const [ax, ay] = prev.xy;
            const dx = xy[0] - ax;
            const dy = xy[1] - ay;
            const len2 = dx * dx + dy * dy;
            const t = len2 ? Math.min(1, Math.max(0, ((x - ax) * dx + (y - ay) * dy) / len2)) : 0;
            near(Math.hypot(ax + t * dx - x, ay + t * dy - y), k, t < 0.5 ? prev.i : i);
          }
          prev = { xy, i };
          if (i === path.length - 1) break;
        }
      });
      if (!best) return unhover();
      const { k, i } = best;
      const st = statusesAt(rs, k, i);
      // A line from each antenna to the point, in the color of its line of sight there.
      const p = rs[0].paths[k][i];
      if (sceneRef.current) {
        sceneRef.current.hover = { at: [p.lon, p.lat, p.alt], colors: st.map((x) => (x ? LOS_RGBA[x] : null)) };
        map.triggerRepaint();
      }
      setLosHover({ x: at.x, y: at.y, rows: sts.map((s, j) => ({ name: s.name, color: s.color, status: st[j] ?? null })) });
    };
    const onMove = (e: PointerEvent) => {
      // Not while the camera is dragged.
      if (e.buttons) {
        at = null;
        return unhover();
      }
      const r = map.getContainer().getBoundingClientRect();
      at = { x: e.clientX - r.left, y: e.clientY - r.top };
      if (!raf) raf = requestAnimationFrame(find);
    };
    const onLeave = () => {
      at = null;
      unhover();
    };
    rehover.current = () => {
      if (at && !raf) raf = requestAnimationFrame(find);
    };
    el.addEventListener("pointermove", onMove);
    el.addEventListener("pointerleave", onLeave);
    return () => {
      cancelAnimationFrame(raf);
      rehover.current = null;
      el.removeEventListener("pointermove", onMove);
      el.removeEventListener("pointerleave", onLeave);
      unhover();
    };
  }, [losShown, mapInstance]);
  useEffect(() => {
    if (!sceneRef.current) return;
    // The labels' order: the obstructed stretches', then the overlaps', then the loiters' too tight
    // to fly (as drawn below).
    sceneRef.current.losLabels = [...[...obstructed, ...overlapped].map((o) => o.mid), ...expected.tight.map((t) => t.at)];
    mapRef.current?.triggerRepaint();
  }, [obstructed, overlapped, expected.tight, mapInstance]);
  /** The line to the vehicle now from each ground station. */
  const [liveLos, setLiveLos] = useState<(LiveLos | null)[]>([]);
  // The mission path checked again only for another path (by value: followMission hands a new
  // array each time terrain arrives), antenna, radio, data folder (tileKey) or terrain source
  // (terrainKey: the datasets the maps read), while some terrain is downloading, and
  // when terrain arrives while some of it wasn't known (losRecheck). A check reads the ground
  // along hundreds of thousands of points: never per frame or per tile. The antenna's marker at its top.
  const pathKey = useMemo(() => JSON.stringify(missionPath), [missionPath]);
  const terrainKey = datasetsFor(useStore(terrainStore), "maps").join();
  const losRecheck = useRef<(() => void) | null>(null);
  useEffect(() => {
    const scene = sceneRef.current;
    const clear = () => {
      if (!sceneRef.current) return;
      setLosResult(null);
      sceneRef.current.antennas = [];
      sceneRef.current.rayColors = [];
      mapRef.current?.triggerRepaint();
    };
    setLosError(null);
    if (!scene || !antennas.length) return clear();
    const paths = missionPath.map((l) => l.map(([lon, lat, alt]): [number, number, number] => [lat, lon, alt]));
    let incomplete = false;
    let stop = () => {};
    const run = () => {
      stop();
      stop = retryWhile(async (live) => {
        try {
          const rs = await Promise.all(antennas.map((a) => api.antennaLos(a, radio, paths)));
          if (!live() || !sceneRef.current) return false;
          const done = (x: LosResult) => x.antennaGround !== null && !x.paths.some((p) => p.some((s) => s.status === "unknown"));
          incomplete = !rs.every(done);
          setLosError(null); // an earlier check's
          setLosResult(rs);
          // By index, as the stations are listed: null while one's ground isn't known.
          sceneRef.current.antennas = rs.map((x, i): Point3 | null =>
            x.antennaGround === null ? null : [antennas[i].lon, antennas[i].lat, x.antennaGround + antennas[i].height],
          );
          mapRef.current?.triggerRepaint();
          return rs.some((x) => x.pending || x.antennaGround === null);
        } catch (e) {
          if (live()) setLosError(String(e));
          return false;
        }
      });
    };
    const timer = planning ? window.setTimeout(run, PLAN_LOS_MS) : 0;
    if (!planning) run();
    losRecheck.current = () => {
      if (incomplete) run();
    };
    return () => {
      window.clearTimeout(timer);
      losRecheck.current = null;
      stop();
      clear();
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [antennaKey, radioKey, pathKey, mapInstance, tileKey, terrainKey]);
  useEffect(() => losRecheck.current?.(), [generation]);
  // The line to the vehicle, checked every LIVE_LOS_MS at its latest position; started over for
  // another vehicle or link (vehicleEpoch) and only from telemetry VehicleFeed accepted, so an
  // answer about the old one is never shown.
  useEffect(() => {
    setLiveLos([]);
    if (!antennas.length) return;
    let busy = false;
    let live = true;
    const check = async () => {
      const v = fedVehicle.current;
      if (busy) return;
      if (!v?.hasPosition) {
        setLiveLos([]);
        if (sceneRef.current) sceneRef.current.rayColors = [];
        return;
      }
      busy = true;
      try {
        const rs = await Promise.all(antennas.map((a) => api.antennaLos(a, radio, [[[v.lat, v.lon, v.altMsl]]])));
        if (!live) return;
        const now = rs.map((r): LiveLos | null => {
          const s = r.paths[0]?.[0];
          return s ? { status: s.status, clearance: s.clearance } : null;
        });
        setLiveLos(now);
        if (sceneRef.current) sceneRef.current.rayColors = now.map((s) => (!s || s.status === "unknown" ? null : LOS_RGBA[s.status]));
      } catch {
        // The path's check says why (losError). Not left showing an old answer.
        if (!live) return;
        setLiveLos([]);
        if (sceneRef.current) sceneRef.current.rayColors = [];
      } finally {
        busy = false;
      }
    };
    void check();
    const timer = window.setInterval(() => void check(), LIVE_LOS_MS);
    return () => {
      live = false;
      window.clearInterval(timer);
      if (sceneRef.current) sceneRef.current.rayColors = [];
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [antennaKey, radioKey, vehicleEpoch]);
  // What this map found, for PLAN > GCS (losReportStore): while Antenna LOS is on here; taken back
  // when it is turned off or the map closes.
  const reportOwner = useRef({}).current;
  useEffect(() => {
    if (!losShown) {
      if (losReportStore.get()?.owner === reportOwner) losReportStore.set(null);
      return;
    }
    losReportStore.set({
      owner: reportOwner,
      report: {
        stations: stations.map(({ key, name, color }) => ({ key, name, color })),
        error: stations.length ? losError : t`No ground station to check from: home isn't known yet and none is placed`,
        obstructed,
        overlapped,
        unknown: losUnknown,
        overlapUnknown,
        partial: pathPartial,
        live: liveLos,
        vehicleCruise: planeCruise,
      },
    });
  }, [losShown, stations, losError, obstructed, overlapped, losUnknown, overlapUnknown, pathPartial, liveLos, planeCruise, reportOwner]);
  useEffect(
    () => () => {
      if (losReportStore.get()?.owner === reportOwner) losReportStore.set(null);
    },
    [reportOwner],
  );
  // Pick on map: Esc cancels; the cursor is a crosshair meanwhile.
  useEffect(() => {
    const map = mapRef.current;
    if (!picking || !map) return;
    const el = map.getCanvasContainer();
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
  }, [picking, mapInstance]);

  // Synthetic Vision's HUD says it itself (NO VEHICLE, LINK LOST, NO POSITION).
  const unknownPct = range ? Math.round((1 - range.known) * 100) : 0;
  const radius = formatRadius(terrainRadius);
  const note = review
    ? !logSummary
      ? t`No log open: LOG in the top bar opens one`
      : !logTracks.length
        ? t`No positions in this log`
        : range?.downloading
          ? t`Terrain downloading…`
          : null
    : picking
      ? gcsPicking
        ? t`Click the terrain to place the ground station (MISSION > GCS) · Esc cancels`
        : t`Click the terrain to place the survey's center (MISSION > Survey) · Esc cancels`
      : !hasPose && !planning
        ? synthetic
          ? null
          : t`Waiting for the vehicle's position`
        : range?.downloading
          ? t`Terrain downloading…`
          : range && range.known < 1
            ? away
              ? t`No terrain for ${unknownPct}% of the ${radius} around here`
              : atHome
                ? t`No terrain for ${unknownPct}% of the ${radius} around home`
                : t`No terrain for ${unknownPct}% of the ${radius} around the vehicle`
            : planning && !hasPose
              ? homePosition(null, mission?.home)
                ? editing || away
                  ? null
                  : t`No vehicle: showing the plan`
                : editing
                  ? t`No home in the plan yet: set it with the Home tool`
                  : t`No vehicle and no home in the plan: set home on the Mission Map`
              : null;
  /** Synthetic Vision with no vehicle, or its position lost (the terrain would be gray, or where the
   *  vehicle last was): its HUD falls back to a plain one, so an attitude indicator stays in view
   *  without switching tabs. Read every frame. */
  const noScene = () => {
    const v = vehicleStore.get();
    return !poseRef.current || !v || noPosition(v);
  };

  const contourStep = interval !== null ? `${(interval * altUnit.factor).toFixed(decimalsFor("alt", 0, units))} ${altUnit.label}` : null;
  /** A stretch's length as its badge shows it: the time to fly it, else its length. */
  const stretch = (length: number) => (cruise ? `~${obstructedTime(length / cruise)}` : formatQ("dist", length, 0, units));

  /** Fit, Jump to: seen with the Orbit camera. */
  const toOrbit = () => {
    if (shownCamera !== "orbit") setCamera?.("orbit");
  };
  const jumpTo = ({ lat, lon }: { lat: number; lon: number }) => {
    if (viewRef.current?.jump(lat, lon)) toOrbit();
  };

  return (
    <div className="map-panel">
      <div ref={box} className="map-canvas" />
      <div ref={jumpBox} style={{ position: "absolute", inset: 0, overflow: "hidden", pointerEvents: "none" }} />
      <div style={{ position: "absolute", inset: 0, overflow: "hidden", pointerEvents: "none" }}>
        <div ref={cursorRef} className="graph-cursor-marker lg-plan" style={{ position: "absolute", left: 0, top: 0, display: "none" }} />
      </div>
      {/* Both missions drawn: only the plan's markers keep their numbers, over the vehicle's dots
          (mapView.css .lists-both-mission, as on the 2D maps). */}
      <div className={otherGroup ? "lists-both-mission" : undefined} style={{ display: "contents" }}>
        <div ref={marksBox} style={{ position: "absolute", inset: 0, overflow: "hidden", pointerEvents: "none", display: showMarks ? undefined : "none" }} />
        <div
          ref={otherMarksBox}
          style={{ position: "absolute", inset: 0, overflow: "hidden", pointerEvents: "none", display: showMarks ? undefined : "none" }}
        />
      </div>
      <div ref={rallyBox} style={{ position: "absolute", inset: 0, overflow: "hidden", pointerEvents: "none", display: showMarks ? undefined : "none" }} />
      <div ref={areaBox} style={{ position: "absolute", inset: 0, overflow: "hidden", pointerEvents: "none" }} />
      <div ref={gcsBox} style={{ position: "absolute", inset: 0, overflow: "hidden", pointerEvents: "none" }} />
      {/* Over the waypoint markers (a mark at a waypoint is a badge on its corner); each mark takes the
          pointer for its hover text. */}
      <div ref={groundBox} style={{ position: "absolute", inset: 0, overflow: "hidden", pointerEvents: "none" }} />
      <div ref={logDotsBox} style={{ position: "absolute", inset: 0, overflow: "hidden", pointerEvents: "none" }} />
      {dotTip && <MessageTip {...dotTip} />}
      {stations.length > 0 && (
        <div style={{ position: "absolute", inset: 0, overflow: "hidden", pointerEvents: "none" }}>
          {stations.map((st, i) => {
            // Home's ground station is home's own marker: no tag of its own over it. Editing, the
            // ground stations have their own markers (gcsShown).
            if (st.key === "home" || editing) {
              antennaEls.current[i] = null;
              return null;
            }
            const name = st.name;
            return (
              <div
                key={String(st.key)}
                ref={(el) => {
                  antennaEls.current[i] = el;
                }}
                className="wp-marker gcs-marker"
                style={{ position: "absolute", left: 0, top: 0, display: "none", borderColor: st.color }}
                title={t`${name}: a ground station's antenna (Antenna LOS; MISSION > GCS)`}
              >
                {st.name}
              </div>
            );
          })}
          {obstructed.map((o, i) => {
            const length = formatQ("dist", o.length, 0, units);
            const time = cruise ? obstructedTime(o.length / cruise) : null;
            const speed = cruise ? formatQ("speed", cruise, 0, units) : "";
            const amount = stretch(o.length);
            return (
              <div
                key={i}
                ref={(el) => {
                  losLabelEls.current[i] = el;
                }}
                className="wp-marker los-time"
                style={{ position: "absolute", left: 0, top: 0, display: "none", borderColor: LOS_CSS[o.status] }}
                title={obstructedTitle(several, o.status === "blocked", length, time, speed)}
              >
                {o.status === "blocked" ? <Trans>Blocked {amount}</Trans> : <Trans>Fresnel {amount}</Trans>}
              </div>
            );
          })}
          {overlapped.map((o, i) => {
            const length = formatQ("dist", o.length, 0, units);
            const time = cruise ? obstructedTime(o.length / cruise) : null;
            const speed = cruise ? formatQ("speed", cruise, 0, units) : "";
            const amount = stretch(o.length);
            return (
              <div
                key={`overlap${i}`}
                ref={(el) => {
                  losLabelEls.current[obstructed.length + i] = el;
                }}
                className="wp-marker los-time"
                style={{ position: "absolute", left: 0, top: 0, display: "none", borderColor: OVERLAP_CSS }}
                title={
                  time !== null
                    ? t`Two or more ground stations see the vehicle clearly for ${length} of the path: about ${time} at ${speed} to hand the link over`
                    : t`Two or more ground stations see the vehicle clearly for ${length} of the path (no cruise speed known for a time)`
                }
              >
                <Trans>Overlap {amount}</Trans>
              </div>
            );
          })}
        </div>
      )}
      {expected.tight.length > 0 && (
        <div style={{ position: "absolute", inset: 0, overflow: "hidden", pointerEvents: "none" }}>
          {expected.tight.map((tight, i) => {
            const item = tight.index + 1;
            const radius = formatQ("short", tight.radius, 0, units);
            const least = formatQ("short", tight.least, 0, units);
            const speed = formatQ("speed", tight.speed, 0, units);
            const bank = tight.bank.toFixed(0);
            return (
              <div
                key={tight.index}
                ref={(el) => {
                  losLabelEls.current[obstructed.length + overlapped.length + i] = el;
                }}
                className="wp-marker los-time"
                style={{ position: "absolute", left: 0, top: 0, display: "none", borderColor: LOS_CSS.blocked }}
                title={t`Item ${item}: a ${radius} circle is tighter than this aircraft turns: about ${least} at ${speed} and its ${bank}° bank limit, in still air. It may keep circling beside it and never go on with the mission, whatever the expected path shows after it.`}
              >
                <Trans>Too tight: min ~{least}</Trans>
              </div>
            );
          })}
        </div>
      )}
      {dragTip && (
        <div className="los-hover" style={{ left: dragTip.x + 14, top: dragTip.y + 14 }} role="status">
          {dragTip.text}
        </div>
      )}
      {losHover && (
        <div className="los-hover" style={{ left: losHover.x + 14, top: losHover.y + 14 }} role="tooltip">
          <div className="los-hover-title">
            {(() => {
              const seen = losHover.rows.filter((r) => r.status === "clear").map((r) => r.name);
              const names = seen.join(", ");
              return seen.length ? t`In line of sight: ${names}` : t`No ground station in clear line of sight`;
            })()}
          </div>
          {losHover.rows.map((r, i) => (
            <div key={i} className="los-hover-row">
              <span className="los-hover-name" style={{ borderColor: r.color }}>
                {r.name}
              </span>
              <span className="layer-swatch" style={{ background: !r.status || r.status === "unknown" ? UNKNOWN_CSS : LOS_CSS[r.status] }} />
              {r.status ? LOS_LABEL[r.status] : t`Not checked`}
            </div>
          ))}
        </div>
      )}
      {/* Synthetic Vision: always; without a position it falls back to a plain HUD (noScene). */}
      {shownCamera === "cockpit" && showHud && (hasPose || synthetic) && (
        <HudCanvas
          overlay
          main={mainHud}
          attitude={() => poseRef.current}
          positionNeeded={synthetic}
          noScene={synthetic ? noScene : undefined}
          onWidgetClick={(id) => openHudDetail(id, box.current, hostPanel)}
        />
      )}
      <MapControls
        map={mapInstance}
        typeKey={typeKey}
        overlayKey={overlayKey}
        baseMap={ground === "map"}
        tools={
          synthetic ? undefined : (
            <>
              {extraTools}
              {review && logSummary && <BookmarkTool active={marking} onClick={() => setMarking(!marking)} />}
              {editing && <PlanToolbar tools={tools} threeD />}
              {!review && <ClearTrackTool />}
            </>
          )
        }
        layersInTools={synthetic}
        besideView={!synthetic && <WindIndicator turnWith={mapInstance} />}
        toolsClass={synthetic ? "map-tools-mini" : editing ? tools.toolsClass : undefined}
        view={
          !synthetic &&
          setCamera &&
          setShowHud && (
            <>
              {extraView}
              {CAMERAS.map((c) => {
                const title = c.title;
                return (
                  <ViewButton
                    key={c.id}
                    label={c.label}
                    title={c.id === "orbit" ? orbitHelp() : atHome ? t`${title} (needs a vehicle's position)` : title}
                    icon={<c.icon />}
                    active={shownCamera === c.id}
                    disabled={atHome && c.id !== "orbit"}
                    onClick={() => setCamera(c.id)}
                  />
                );
              })}
              <ViewButton
                label={atHome ? t`Orbit home` : t`Orbit the vehicle`}
                title={
                  atHome
                    ? following
                      ? t`Orbiting home`
                      : t`Orbit home again (Home)`
                    : shownCamera !== "orbit"
                      ? t`Orbit the vehicle again (Orbit camera)`
                      : following
                        ? t`Orbiting the vehicle`
                        : t`Orbit the vehicle again (Home)`
                }
                icon={<IconCenter />}
                disabled={shownCamera !== "orbit" || following}
                onClick={() => {
                  orbitRef.current?.moveTo(null, performance.now());
                  setFollowing(true);
                  if (link && flying) setFollowOf(link, true);
                }}
              />
              {editing && (
                <ViewButton
                  label={t({ message: "Fit", context: "map button: zoom to fit" })}
                  icon={<IconFit />}
                  onClick={() => viewRef.current?.fit() && toOrbit()}
                  title={t`Fit: zoom to show the whole plan (mission, geofence, rally points, survey areas, runways, ground stations)`}
                />
              )}
              <ViewButton
                label={t`HUD`}
                title={shownCamera === "cockpit" ? t`Draw the HUD over the cockpit view` : t`The HUD over the view (Cockpit camera)`}
                icon={<IconHud />}
                active={shownCamera === "cockpit" && showHud}
                disabled={shownCamera !== "cockpit"}
                onClick={() => setShowHud(!showHud)}
              />
            </>
          )
        }
        layersTop={
          <LayersSection title={t({ message: "Terrain", context: "map layers section" })}>
            <div className="layers-fields">
              <span className="layers-field-label">
                <Trans context="3D map: what covers the terrain">Ground</Trans>
              </span>
              <select
                value={ground}
                onChange={(e) => setGround(e.target.value as Ground)}
                aria-label={t({ message: "Ground", context: "3D map: what covers the terrain" })}
                title={t`What covers the terrain: colors by elevation, or a map (the base maps of the 2D maps)`}
              >
                <option value="elevation">{t`Elevation colors`}</option>
                <option value="map">{t({ message: "Map", context: "3D map: terrain covered by the base map" })}</option>
              </select>
              <span className="layers-field-label">
                <Trans>Exaggeration</Trans>
              </span>
              <select
                value={exag}
                onChange={(e) => setExag(Number(e.target.value))}
                aria-label={t`Exaggeration`}
                title={t`How much taller the terrain is drawn than it is`}
              >
                {EXAGGERATIONS.map((x) => (
                  <option key={x} value={x}>
                    {x}×
                  </option>
                ))}
              </select>
            </div>
            <LayerToggle label={t`Fog`} checked={fog} onChange={setFog} title={t`Haze toward the horizon`} />
            <LayerToggle
              label={t({ message: "Grid", context: "map layer: lines on the ground" })}
              swatch="#ffffff"
              checked={showGrid}
              onChange={(on) => showLayer("grid", on)}
              title={t`Lines on the ground every 200 m (each 1 km one bolder), to show its height and slope where it is featureless`}
            />
            {!WEB && (
              <LayerToggle
                label={contourStep !== null ? t`Contours (${contourStep})` : t`Contours`}
                swatch="rgb(48,32,18)"
                checked={showContours}
                onChange={(on) => showLayer("contours", on)}
                title={t`Lines of equal ground height, each 5th one bolder; the interval follows the ground around the vehicle`}
              />
            )}
          </LayersSection>
        }
        layers={
          review ? (
            <LogLayerSections layers={logLayers} />
          ) : (
            <LayersSection title={t`On this map`}>
              <LayerToggle
                label={t({ message: "Mission", context: "map layer: mission path" })}
                swatch={missionCss}
                checked={!hidden.has("mission")}
                onChange={(on) => showLayer("mission", on)}
                title={
                  synthetic
                    ? t`The selected vehicle's mission path, at its altitudes`
                    : t`The selected vehicle's mission path, at its altitudes (with no vehicle: the plan's)`
                }
              />
              <LayerToggle
                label={t`Waypoints`}
                checked={showMarks}
                onChange={setShowMarks}
                title={t`Numbered markers at the waypoints, each on a line down to the ground`}
              />
              <LayerToggle
                label={t`Terrain warnings`}
                checked={showGround}
                onChange={(on) => showLayer("groundCheck", on)}
                title={t`The mission's ground check, as on the 2D maps and in the mission table: a yellow ! on the path where a leg or loiter circle comes within the terrain caution distance of the ground (SYSTEM > Settings > Mission planning), a red ! where it goes into it. Point at one for why.`}
              />
              <LayerToggle
                label={t({ message: "Fence", context: "map layer: geofence" })}
                swatch="#3ddc84"
                checked={!hidden.has("fence")}
                onChange={(on) => showLayer("fence", on)}
                title={
                  synthetic
                    ? t`The selected vehicle's geofence on the ground: inclusion areas green, exclusion areas red`
                    : t`The selected vehicle's geofence on the ground (with no vehicle: the plan's): inclusion areas green, exclusion areas red`
                }
              />
              <LayerToggle
                label={t({ message: "Track", context: "map layer: the vehicle's flown track" })}
                swatch={TRAIL_CSS}
                checked={!hidden.has("trail")}
                onChange={(on) => showLayer("trail", on)}
                title={synthetic ? t`Where the vehicle has flown` : t`Where the vehicle has flown (Clear track empties it)`}
                option={<TrackLengthOption />}
              />
              {!synthetic && (
                <>
                  <LayerToggle
                    label={t({ message: "Heading", context: "map layer: heading line" })}
                    swatch="var(--nav-heading)"
                    checked={!hidden.has("heading")}
                    onChange={(on) => showLayer("heading", on)}
                    title={t`A line ahead of the vehicle along its heading`}
                  />
                  <LayerToggle
                    label={t`Target bearing`}
                    swatch="var(--nav-target)"
                    checked={!hidden.has("bearing")}
                    onChange={(on) => showLayer("bearing", on)}
                    title={t`A line toward the waypoint the vehicle is flying to, while it is armed`}
                  />
                  <LayerToggle label={SIM_START_LAYER.label} checked={startShown} onChange={showStart} title={SIM_START_LAYER.title} />
                </>
              )}
              <LayerToggle
                label={t`Overlays`}
                checked={!hidden.has("kml")}
                onChange={(on) => showLayer("kml", on)}
                title={t`The overlay files (MISSION > Overlay), on the ground and at altitude`}
              />
              {expectedSetting && (
                <LayerToggle
                  label={t`Expected path`}
                  swatch={EXPECTED_CSS}
                  checked={expectedSetting[0] && expected.off === null}
                  disabled={expected.off !== null}
                  onChange={expectedSetting[1]}
                  title={expected.off === null ? expectedHelp() : `${expected.off} ${expectedHelp()}`}
                />
              )}
              {losSetting && <AntennaLosSection shown={losShown} setShown={losSetting[1]} noStation={stations.length === 0} error={losError} />}
            </LayersSection>
          )
        }
      >
        {editing && <SelectionChips />}
        {!synthetic && !hidden.has("mission") && <ListsLegend state={listsLegend} planSolid={otherGroup === "vehicle"} />}
        {note && <div className="map-status">{note}</div>}
        {logMenu && mapInstance && <BookmarkMenu at={logMenu} container={mapInstance.getContainer()} onClose={() => setLogMenu(null)} />}
      </MapControls>
      {!synthetic && !review && <GroundReadout map={mapInstance} decimals={editing ? 7 : 6} />}
      {menu && editing && (
        <PlanMenu menu={menu} tools={tools} container={box.current} onClose={() => setMenu(null)}>
          <MeasureMenuItems tool={measureRef.current} state={measuring} lat={menu.lat} lon={menu.lon} done={() => setMenu(null)} />
          <JumpToMenuItem onOpen={() => setJumpOpen(true)} done={() => setMenu(null)} />
          <SimStartMenuItem lat={menu.lat} lon={menu.lon} layer={MAP_KEYS.planHidden} done={() => setMenu(null)} />
          <ClearTrackMenuItem done={() => setMenu(null)} />
        </PlanMenu>
      )}
      {flightMenu && flying && (
        <FlightMenu
          menu={flightMenu}
          container={box.current}
          measure={measureRef.current}
          measuring={measuring}
          onAskAlt={setAskAlt}
          onJump={() => setJumpOpen(true)}
          onEditPlan={onEditPlan}
          onClose={() => setFlightMenu(null)}
        />
      )}
      {askAlt && <FlyToAltDialog point={askAlt} doc={box.current?.ownerDocument ?? document} onClose={() => setAskAlt(null)} />}
      {jumpOpen && (
        <JumpToDialog
          doc={box.current?.ownerDocument ?? document}
          onJump={jumpTo}
          onClose={() => setJumpOpen(false)}
          returnFocus={() => mapRef.current?.getCanvasContainer()}
        />
      )}
    </div>
  );
}
