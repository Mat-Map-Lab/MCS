// 3D Flight Map (issue #154): the terrain within 30 km of the vehicle, easing into a flat plane
// at its edge (Rust's Terrain3d tiles, terrain3d.ts), colored on a hypsometric scale from the lowest to the highest ground in that
// circle or covered with the map type chosen as on the 2D maps, with the vehicle, its trail, the
// mission path and the KML overlays at their altitudes (scene3d.ts, kml3d.ts). Cameras: Orbit (the
// user's, around the vehicle or a picked point: orbit.ts), Chase (behind and above the vehicle)
// and Cockpit (with the HUD drawn over it, lined up with the view). Telemetry is smoothed
// (map/motion.ts). Waypoint markers, numbered as on the 2D maps, can be turned off (waypoints3d.ts).
// Synthetic Vision (issue #204) is the same view as a panel of its own: Cockpit with the HUD only.
import { type ComponentType, useEffect, useRef, useState } from "react";
import { AttributionControl, LngLat, Map as MlMap } from "maplibre-gl";
import { ensureMaplibreCss } from "../map/maplibreSetup";
import { api } from "../../core/api";
import { dataDirStore } from "../../core/dataDir";
import { getSetting, subscribeSetting } from "../../core/settings";
import { WEB } from "../../core/platform";
import { useStore } from "../../core/store";
import { linkStore, selectedSysidStore, snapshotStore, vehicleStore } from "../../core/telemetry";
import type { MissionItem, TerrainRange } from "../../core/types";
import { isPositional } from "../../mission/catalog";
import { vehicleMissionStore } from "../../mission/vehicleMission";
import { HudCanvas } from "../hud/HudCanvas";
import { openHudDetail } from "../hud/HudPanel";
import { HUD_FIELD_OF_VIEW } from "../hud/hudWidgets";
import { noPosition } from "../hud/drawHud";
import { usePanelKey, usePanelSetting } from "../instances";
import { MAP_TYPE_KEY, addViewSlot, followTileChanges, useMapTypeSync } from "../map/baseMap";
import { IconCenter, IconChase, IconCockpit, IconHud, IconOrbit, LayerToggle, LayersSection, MapControls, ViewButton } from "../map/MapControls";
import { syncLoopLayers } from "../map/loopOverlay";
import { syncTerrainOverlay } from "../map/terrainOverlay";
import { CursorWrap } from "../map/dragWrap";
import { MAP_TYPES, allLayers, buildStyle } from "../map/mapTypes";
import { trackStyleReady } from "../map/styleReady";
import { TRACK_LENGTH_KEY, trackStore } from "../map/track";
import { ClearTrackTool, TrackLengthOption } from "../map/TrackControls";
import { KmlLayers } from "./kml3d";
import { Fence3d } from "./fence3d";
import { Motion, type Pose } from "../map/motion";
import { Orbit, type Pivot } from "./orbit";
import { type Point3, Scene3d } from "./scene3d";
import { LAYER_3D, TerrainFollower, reliefRamp, retryWhile } from "./terrain3d";
import { contourInterval } from "./terrainGrid";
import { decimalsFor, unit, useUnits } from "../../core/units";
import { playbackRate, tlogStore } from "../../core/tlog";
import { VehicleFeed } from "./vehicleFeed";
import { type Mark, WaypointMarks } from "./waypoints3d";

export type CameraMode = "orbit" | "chase" | "cockpit";
const CAMERAS: { id: CameraMode; label: string; title: string; icon: ComponentType }[] = [
  { id: "orbit", label: "Orbit", title: "", icon: IconOrbit },
  { id: "chase", label: "Chase", title: "Chase: behind and above the vehicle", icon: IconChase },
  { id: "cockpit", label: "Cockpit", title: "Cockpit: from the vehicle, looking ahead", icon: IconCockpit },
];
export const EXAGGERATIONS = [1, 1.5, 2, 3, 5];

/** The deepest imagery level the 3D map loads (see where it is used). */
const IMAGERY_MAX_ZOOM = 15;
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
const ORBIT_HELP = "Drag: turn · Right-drag or Shift-drag: move · Wheel: zoom · Double-click: orbit that point · Home: back to the vehicle";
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
 *  mission's, else the vehicle's: `vehicleHomeAlt`, m AMSL). */
export async function missionPoints(
  home: MissionItem | null,
  items: MissionItem[],
  vehicleHomeAlt: number | null = null,
): Promise<{ marks: Mark[]; path: Point3[][]; unknown: boolean }> {
  const homeAlt = home ? home.z : vehicleHomeAlt;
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
    if (alt === null) gap();
    else add({ p: [it.y, it.x, alt], label: String(index + 1), index });
  });
  return { marks, path: path.filter((l) => l.length), unknown };
}

/** Draws the mission's points with `draw` (false: nowhere to draw, stop), again whenever a
 *  ground height was unknown, until all are known or the returned stop is called. */
export function followMission(
  home: MissionItem | null,
  items: MissionItem[],
  vehicleHomeAlt: number | null,
  draw: (points: { marks: Mark[]; path: Point3[][] }) => boolean,
): () => void {
  return retryWhile(async (live) => {
    const points = await missionPoints(home, items, vehicleHomeAlt);
    if (!live() || !draw(points)) return false;
    return points.unknown;
  });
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

export function Map3dPanel() {
  const [camera, setCamera] = usePanelSetting<CameraMode>("map3d.camera", "chase");
  /** Cockpit: the HUD drawn over the view. */
  const [showHud, setShowHud] = usePanelSetting<boolean>("map3d.hud", true);
  const settings: View3dSettings = {
    exag: usePanelSetting<number>("map3d.exaggeration", 3),
    fog: usePanelSetting<boolean>("map3d.fog", false),
    ground: usePanelSetting<Ground>("map3d.ground", "elevation"),
    showMarks: usePanelSetting<boolean>("map3d.waypoints", true),
    hidden: usePanelSetting<string[]>("map3d.hidden", []),
    typeKey: usePanelKey("map3d.type"),
  };
  return <View3d settings={settings} camera={camera} setCamera={setCamera} showHud={showHud} setShowHud={setShowHud} />;
}

const NO_TRACK = ["trail"];

/** Synthetic Vision (issue #204): the 3D terrain from the cockpit with the HUD over it, a panel of
 *  its own, apart from the 3D Flight Map: no cameras, one Layers button where the Tools are (no
 *  Clear track), its own settings, the flight track off at first, the attribution folded into its
 *  ⓘ button (still there: a flight display without the clutter). */
export function SyntheticVisionPanel() {
  const settings: View3dSettings = {
    exag: usePanelSetting<number>("synthVision.exaggeration", 1),
    fog: usePanelSetting<boolean>("synthVision.fog", false),
    ground: usePanelSetting<Ground>("synthVision.ground", "elevation"),
    showMarks: usePanelSetting<boolean>("synthVision.waypoints", true),
    hidden: usePanelSetting<string[]>("synthVision.hidden", NO_TRACK),
    typeKey: usePanelKey("synthVision.type"),
  };
  return <View3d settings={settings} camera="cockpit" showHud synthetic />;
}

function View3d({
  settings,
  camera,
  setCamera,
  showHud,
  setShowHud,
  synthetic = false,
}: {
  settings: View3dSettings;
  camera: CameraMode;
  setCamera?: (c: CameraMode) => void;
  showHud: boolean;
  setShowHud?: (on: boolean) => void;
  /** Synthetic Vision: the camera is fixed (no View buttons), Layers sits where the Tools are. */
  synthetic?: boolean;
}) {
  const box = useRef<HTMLDivElement>(null);
  const {
    exag: [exag, setExag],
    fog: [fog, setFog],
    ground: [ground, setGround],
    showMarks: [showMarks, setShowMarks],
    hidden: [hiddenList, setHiddenList],
    typeKey,
  } = settings;
  const hidden = new Set(hiddenList);
  const showLayer = (id: string, on: boolean) => setHiddenList(on ? hiddenList.filter((x) => x !== id) : [...hiddenList.filter((x) => x !== id), id]);
  const kmlRef = useRef<KmlLayers | null>(null);
  const fenceRef = useRef<Fence3d | null>(null);
  const marksBox = useRef<HTMLDivElement>(null);
  const marksRef = useRef<WaypointMarks | null>(null);
  const [mapInstance, setMapInstance] = useState<MlMap | null>(null);
  const [range, setRange] = useState<TerrainRange | null>(null);
  const [hasPose, setHasPose] = useState(false);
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
  cameraRef.current = camera;

  const vm = useStore(vehicleMissionStore);
  const selected = useStore(selectedSysidStore);
  const mission = vm && vm.sysid === selected ? vm.mission : null;

  // The map, the vehicle's motion and the per-frame camera.
  useEffect(() => {
    if (!box.current) return;
    ensureMaplibreCss(box.current.ownerDocument);
    // Every map type's tile layers (hidden until chosen, as on the 2D maps), then the terrain's
    // relief and shading, KML draped on the ground, and the 3D scene on top.
    const style = buildStyle(getSetting(typeKey, getSetting(MAP_TYPE_KEY, MAP_TYPES[0].id)), dataDirStore.get().tileKey);
    for (const l of style.layers) if (l.type === "raster") l.layout = { ...l.layout, visibility: "none" };
    // Imagery past IMAGERY_MAX_ZOOM adds nothing: each terrain tile is drawn into a 512 px texture,
    // which level-15 tiles already fill; deeper levels only cost downloads and draws.
    for (const src of Object.values(style.sources)) if (src.type === "raster") src.maxzoom = Math.min(src.maxzoom ?? 21, IMAGERY_MAX_ZOOM);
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
    addViewSlot(map); // top right, as on the 2D maps: the cameras and Layers (MapControls)
    trackStyleReady(map);
    const stopTiles = followTileChanges(map, IMAGERY_MAX_ZOOM);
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
    scene.showMarks = showMarksRef.current;
    scene.onMarks = (xy) => {
      // The item the vehicle is flying to, while armed (as on the 2D maps; PX4 counts from 0, ArduPilot's 0 is home).
      const v = vehicleStore.get();
      marks.place(xy, v?.armed ? (v.firmware === "Px4" ? v.currentWp : v.currentWp - 1) : null);
    };
    let motion = new Motion();
    // Cockpit uses the HUD's field of view so its pitch ladder sits on the terrain's horizon.
    const defaultFov = map.getVerticalFieldOfView();
    let fovMode: CameraMode | null = null;
    const orbit = new Orbit();
    orbitRef.current = orbit;
    const syncFollowing = () => setFollowing(orbit.following);
    const kml = new KmlLayers(map, scene);
    kmlRef.current = kml;
    const fence = new Fence3d(map);
    fenceRef.current = fence;
    fence.setShown(!hiddenRef.current.has("fence"));
    let lastGeneration: number | null = null;
    const terrain = new TerrainFollower(map, {
      exaggeration: () => exagRef.current, // as chosen when the terrain goes on (the first position)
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
        kml.add();
        map.addLayer(scene);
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
      syncRate();
      scene.pose = null;
      setHasPose(false);
      // The frame loop draws nothing without a pose: redraw now, or the last frame (the old
      // vehicle and trail) stays on the canvas.
      map.triggerRepaint();
    };
    const feed = new VehicleFeed();
    const onVehicle = () => {
      const v = feed.next(vehicleStore.get(), linkStore.get().link, snapshotStore.get(), reset);
      if (!v) return;
      const now = performance.now();
      motion.update(v, now);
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
    const unsubTrack = snapshotStore.subscribe(syncTrail);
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
    const onDown = (e: PointerEvent) => {
      if (!orbiting() || (e.button !== 0 && e.button !== 2)) return;
      el.focus({ preventScroll: true });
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
        syncFollowing();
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
      if (!orbiting()) return;
      e.preventDefault();
      const r = el.getBoundingClientRect();
      const ground = pickGround(map, e.clientX - r.left, e.clientY - r.top);
      // Off the terrain (the sky): back to the vehicle.
      orbit.moveTo(ground, performance.now());
      syncFollowing();
    };
    const onKey = (e: KeyboardEvent) => {
      if (!orbiting()) return;
      const turn: Record<string, [number, number]> = { ArrowLeft: [-30, 0], ArrowRight: [30, 0], ArrowUp: [0, -20], ArrowDown: [0, 20] };
      if (turn[e.key]) orbit.rotate(...turn[e.key], 1000);
      else if (e.key === "+" || e.key === "=") orbit.zoom(-0.25);
      else if (e.key === "-") orbit.zoom(0.25);
      else if (e.key === "Home") {
        orbit.moveTo(null, performance.now());
        syncFollowing();
      } else return;
      e.preventDefault();
      orbit.stop();
    };
    const noMenu = (e: Event) => orbiting() && e.preventDefault();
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
    const orbitPivot = () => orbit.fixed ?? vehiclePivot();

    let raf = 0;
    let lastFrame = performance.now();
    const frame = () => {
      raf = requestAnimationFrame(frame);
      const now = performance.now();
      const dt = now - lastFrame;
      lastFrame = now;
      if (!styleLoaded) return;
      const pose: Pose | null = motion.at(now);
      scene.pose = pose;
      lastPose = pose;
      poseRef.current = pose;
      if (!pose) return;
      setHasPose(true);
      terrain.follow(pose.lat, pose.lon);
      const ex = map.getTerrain()?.exaggeration ?? 1;
      const mode = cameraRef.current;
      if (mode !== fovMode && (mode === "cockpit" || fovMode === "cockpit" || fovMode === null)) {
        map.setVerticalFieldOfView(mode === "cockpit" ? HUD_FIELD_OF_VIEW : defaultFov);
      }
      fovMode = mode;
      scene.showVehicle = mode !== "cockpit";
      scene.vehicleClass = vehicleStore.get()?.vehicleClass ?? "plane";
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
        const o = orbit.step(dt, now, vehiclePivot(), ex);
        if (o) {
          const { pivot, camera: cam } = o;
          const ground = map.queryTerrainElevation([cam[0], cam[1]]);
          const camAlt = ground !== null ? Math.max(cam[2], ground + ORBIT_CLEAR_M) : cam[2];
          map.jumpTo({ ...map.calculateCameraOptionsFromTo(new LngLat(cam[0], cam[1]), camAlt, new LngLat(pivot[0], pivot[1]), pivot[2]), roll: 0 });
        }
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
      terrain.dispose();
      terrainRef.current = null;
      kml.dispose();
      fence.dispose();
      fenceRef.current = null;
      marks.dispose();
      marksRef.current = null;
      stopTiles();
      unsub();
      unsubLink();
      unsubTrack();
      unsubRate();
      unsubClear();
      unsubLength();
      ro.disconnect();
      el.removeEventListener("pointerdown", onDown);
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
  const hiddenKey = hiddenList.join(",");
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
  useEffect(() => {
    const scene = sceneRef.current;
    if (!scene) return;
    scene.showMission = !hidden.has("mission");
    scene.showTrail = !hidden.has("trail");
    kmlRef.current?.setShown(!hidden.has("kml"));
    fenceRef.current?.setShown(!hidden.has("fence"));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [hiddenKey, mapInstance, ready]);
  // The map type's layers follow the setting as on the 2D maps (only while the ground is a map).
  useMapTypeSync(ground === "map" ? mapInstance : null, typeKey);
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
  // The vehicle's home: the height of points above home when the mission has none.
  const [vehicleHomeAlt, setVehicleHomeAlt] = useState<number | null>(null);
  useEffect(() => {
    const read = () => setVehicleHomeAlt(vehicleStore.get()?.home?.alt ?? null);
    read();
    return vehicleStore.subscribe(read);
  }, []);
  // The mission's points: again for another data folder, a home, terrain that arrived (the
  // range's generation), and while ground under terrain-frame points is unknown (retryDelay).
  const tileKey = useStore(dataDirStore).tileKey;
  const generation = range?.generation;
  useEffect(
    () =>
      followMission(mission?.home ?? null, mission?.items ?? [], vehicleHomeAlt, ({ marks, path }) => {
        if (!sceneRef.current) return false;
        sceneRef.current.mission = marks.map((m) => m.p);
        sceneRef.current.missionPath = path;
        marksRef.current?.set(marks);
        return true;
      }),
    [mission, tileKey, vehicleHomeAlt, generation],
  );

  // Synthetic Vision's HUD says it itself (NO VEHICLE, LINK LOST, NO POSITION).
  const note = !hasPose
    ? synthetic
      ? null
      : "Waiting for the vehicle's position"
    : range?.downloading
      ? "Terrain downloading…"
      : range && range.known < 1
        ? `No terrain for ${Math.round((1 - range.known) * 100)}% of the 30 km around the vehicle`
        : null;
  /** Synthetic Vision with no vehicle, or its position lost (the terrain would be gray, or where the
   *  vehicle last was): its HUD falls back to a plain one, so an attitude indicator stays in view
   *  without switching tabs. Read every frame. */
  const noScene = () => {
    const v = vehicleStore.get();
    return !poseRef.current || !v || noPosition(v);
  };

  return (
    <div className="map-panel">
      <div ref={box} className="map-canvas" />
      <div ref={marksBox} style={{ position: "absolute", inset: 0, overflow: "hidden", pointerEvents: "none", display: showMarks ? undefined : "none" }} />
      {/* Synthetic Vision: always; without a position it falls back to a plain HUD (noScene). */}
      {camera === "cockpit" && showHud && (hasPose || synthetic) && (
        <HudCanvas
          overlay
          attitude={() => poseRef.current}
          positionNeeded={synthetic}
          noScene={synthetic ? noScene : undefined}
          onWidgetClick={(id) => openHudDetail(id, box.current, synthetic ? "synthVision" : "map3d")}
        />
      )}
      <MapControls
        map={mapInstance}
        typeKey={typeKey}
        baseMap={ground === "map"}
        tools={synthetic ? undefined : <ClearTrackTool />}
        layersInTools={synthetic}
        toolsClass={synthetic ? "map-tools-mini" : undefined}
        view={
          !synthetic &&
          setCamera &&
          setShowHud && (
            <>
              {CAMERAS.map((c) => (
                <ViewButton
                  key={c.id}
                  label={c.label}
                  title={c.id === "orbit" ? `Orbit: ${ORBIT_HELP}` : c.title}
                  icon={<c.icon />}
                  active={camera === c.id}
                  onClick={() => setCamera(c.id)}
                />
              ))}
              <ViewButton
                label="Orbit the vehicle"
                title={camera !== "orbit" ? "Orbit the vehicle again (Orbit camera)" : following ? "Orbiting the vehicle" : "Orbit the vehicle again (Home)"}
                icon={<IconCenter />}
                disabled={camera !== "orbit" || following}
                onClick={() => {
                  orbitRef.current?.moveTo(null, performance.now());
                  setFollowing(true);
                }}
              />
              <ViewButton
                label="HUD"
                title={camera === "cockpit" ? "Draw the HUD over the cockpit view" : "The HUD over the view (Cockpit camera)"}
                icon={<IconHud />}
                active={camera === "cockpit" && showHud}
                disabled={camera !== "cockpit"}
                onClick={() => setShowHud(!showHud)}
              />
            </>
          )
        }
        layersTop={
          <LayersSection title="Terrain">
            <div className="layers-fields">
              <span className="layers-field-label">Ground</span>
              <select
                value={ground}
                onChange={(e) => setGround(e.target.value as Ground)}
                aria-label="Ground"
                title="What covers the terrain: colors by elevation, or a map (the map types of the 2D maps)"
              >
                <option value="elevation">Elevation colors</option>
                <option value="map">Map</option>
              </select>
              <span className="layers-field-label">Exaggeration</span>
              <select
                value={exag}
                onChange={(e) => setExag(Number(e.target.value))}
                aria-label="Exaggeration"
                title="How much taller the terrain is drawn than it is"
              >
                {EXAGGERATIONS.map((x) => (
                  <option key={x} value={x}>
                    {x}×
                  </option>
                ))}
              </select>
            </div>
            <LayerToggle label="Fog" checked={fog} onChange={setFog} title="Haze toward the horizon" />
            <LayerToggle
              label="Grid"
              swatch="#ffffff"
              checked={showGrid}
              onChange={(on) => showLayer("grid", on)}
              title="Lines on the ground every 200 m (each 1 km one bolder), to show its height and slope where it is featureless"
            />
            {!WEB && (
              <LayerToggle
                label={interval !== null ? `Contours (${(interval * altUnit.factor).toFixed(decimalsFor("alt", 0, units))} ${altUnit.label})` : "Contours"}
                swatch="rgb(48,32,18)"
                checked={showContours}
                onChange={(on) => showLayer("contours", on)}
                title="Lines of equal ground height, each 5th one bolder; the interval follows the ground around the vehicle"
              />
            )}
          </LayersSection>
        }
        layers={
          <LayersSection title="On this map">
            <LayerToggle
              label="Mission"
              swatch="#ffe14d"
              checked={!hidden.has("mission")}
              onChange={(on) => showLayer("mission", on)}
              title="The selected vehicle's mission path, at its altitudes"
            />
            <LayerToggle
              label="Waypoints"
              checked={showMarks}
              onChange={setShowMarks}
              title="Numbered markers at the waypoints, each on a line down to the ground"
            />
            <LayerToggle
              label="Fence"
              swatch="#3ddc84"
              checked={!hidden.has("fence")}
              onChange={(on) => showLayer("fence", on)}
              title="The selected vehicle's geofence on the ground: inclusion areas green, exclusion areas red"
            />
            <LayerToggle
              label="Track"
              swatch="#d933bf"
              checked={!hidden.has("trail")}
              onChange={(on) => showLayer("trail", on)}
              title={synthetic ? "Where the vehicle has flown" : "Where the vehicle has flown (Clear track empties it)"}
              option={<TrackLengthOption />}
            />
            <LayerToggle
              label="Overlays"
              checked={!hidden.has("kml")}
              onChange={(on) => showLayer("kml", on)}
              title="The overlay files (PLAN > Overlay), on the ground and at altitude"
            />
          </LayersSection>
        }
      >
        {note && <div className="map-status">{note}</div>}
      </MapControls>
    </div>
  );
}
