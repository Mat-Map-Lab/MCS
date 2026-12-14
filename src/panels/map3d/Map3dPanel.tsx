// 3D Flight Map (issue #154): the terrain within 30 km of the vehicle (Rust's Terrain3d tiles),
// colored on a hypsometric scale from the lowest to the highest ground in that circle, with the
// vehicle, its trail and the mission path at their altitudes (scene3d.ts). Cameras: Orbit (the
// user's, around the vehicle or a picked point: orbit.ts), Chase (behind and above the vehicle)
// and Cockpit. Telemetry is smoothed (motion.ts).
import { useEffect, useRef, useState } from "react";
import { LngLat, Map as MlMap, type RasterDEMTileSource } from "maplibre-gl";
import "../map/maplibreSetup";
import { TILE_BASE, api } from "../../core/api";
import { useStore } from "../../core/store";
import { selectedSysidStore, vehicleStore } from "../../core/telemetry";
import type { MissionItem, TerrainRange } from "../../core/types";
import { isPositional } from "../../mission/catalog";
import { vehicleMissionStore } from "../../mission/vehicleMission";
import { usePanelSetting } from "../instances";
import { Motion, type Pose } from "./motion";
import { Orbit, type Pivot } from "./orbit";
import { type Point3, Scene3d } from "./scene3d";

export type CameraMode = "orbit" | "chase" | "cockpit";
const CAMERAS: { id: CameraMode; label: string }[] = [
  { id: "orbit", label: "Orbit" },
  { id: "chase", label: "Chase" },
  { id: "cockpit", label: "Cockpit" },
];
export const EXAGGERATIONS = [1, 1.5, 2, 3, 5];

/** Rust's terrain_heatmap::LAYER_3D, MIN_LEVEL_3D, MAX_LEVEL and NO_DATA. */
const LAYER_3D = "Terrain3d";
const NO_DATA = -12000;
/** A new terrain center once the vehicle is this far from the last (tiles reach 30 km). */
const REFOCUS_M = 3000;
/** Ask for the color range this often while terrain downloads, else on each new center. */
const RANGE_POLL_MS = 2000;
const CHASE_BACK_M = 150;
const CHASE_UP_M = 45;
/** The Orbit camera keeps at least this high above the ground under it (scene meters). */
const ORBIT_CLEAR_M = 25;
const ORBIT_HELP = "Drag: turn · Right-drag or Shift-drag: move · Wheel: zoom · Double-click: orbit that point · Home: back to the vehicle";
const TRAIL_STEP_M = 5;
const TRAIL_MAX = 3000;
/** Hypsometric colors (as AntennaLOS): low green → tan → brown → white. Map data colors. */
const HYPSO = ["rgb(94,140,74)", "rgb(160,186,102)", "rgb(226,214,145)", "rgb(196,150,94)", "rgb(150,104,72)", "rgb(245,243,240)"];
const GROUND_BEYOND = "#4a4a48";
const SKY = { "sky-color": "#3d7fd6", "horizon-color": "#cfe3f7", "fog-color": "#cfe3f7", "sky-horizon-blend": 0.6, "atmosphere-blend": 0 };

const D2R = Math.PI / 180;
const distM = (a: [number, number], b: [number, number]) =>
  Math.hypot((a[0] - b[0]) * 111_320, (a[1] - b[1]) * 111_320 * Math.cos(a[0] * D2R));

export function reliefRamp(min: number, max: number): unknown[] {
  const hi = Math.max(max, min + 1);
  const ramp: unknown[] = ["interpolate", ["linear"], ["elevation"], NO_DATA + 1, "rgba(0,0,0,0)", min - 0.5, "rgba(0,0,0,0)"];
  HYPSO.forEach((c, i) => ramp.push(min + ((hi - min) * i) / (HYPSO.length - 1), c));
  return ramp;
}

function demUrl(focus: [number, number], generation: number): string {
  return `${TILE_BASE}/${LAYER_3D}/${focus[0].toFixed(4)},${focus[1].toFixed(4)}/{z}/{x}/{y}?g=${generation}`;
}

function skyFor(fog: boolean) {
  return { ...SKY, "fog-ground-blend": fog ? 0.6 : 1, "horizon-fog-blend": fog ? 0.8 : 0 };
}

/** Mission points with their altitudes, m AMSL (terrain frames from the terrain folder). */
async function missionPoints(home: MissionItem | null, items: MissionItem[]): Promise<Point3[]> {
  const homeAlt = home?.z ?? 0;
  const pos = items.filter(isPositional).filter((it) => it.x !== 0 || it.y !== 0);
  const terrainIdx = pos.map((it, i) => (it.frame === 10 || it.frame === 11 ? i : -1)).filter((i) => i >= 0);
  const ground = terrainIdx.length ? await api.terrainElevations(terrainIdx.map((i) => [pos[i].x, pos[i].y])) : [];
  const pts: Point3[] = [];
  if (home && (home.x !== 0 || home.y !== 0)) pts.push([home.y, home.x, homeAlt]);
  pos.forEach((it, i) => {
    let alt = it.z;
    if (it.frame === 3 || it.frame === 6) alt = homeAlt + it.z;
    const t = terrainIdx.indexOf(i);
    if (t >= 0) alt = (ground[t] ?? 0) + it.z;
    pts.push([it.y, it.x, alt]);
  });
  return pts;
}

export function Map3dPanel() {
  const box = useRef<HTMLDivElement>(null);
  const [camera, setCamera] = usePanelSetting<CameraMode>("map3d.camera", "chase");
  const [exag, setExag] = usePanelSetting<number>("map3d.exaggeration", 3);
  const [fog, setFog] = usePanelSetting<boolean>("map3d.fog", false);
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
  cameraRef.current = camera;

  const vm = useStore(vehicleMissionStore);
  const selected = useStore(selectedSysidStore);
  const mission = vm && vm.sysid === selected ? vm.mission : null;

  // The map, the vehicle's motion and the per-frame camera.
  useEffect(() => {
    if (!box.current) return;
    const map = new MlMap({
      container: box.current,
      maxPitch: 180,
      attributionControl: { compact: true },
      center: [-87.6, 41.86],
      zoom: 12,
      style: {
        version: 8,
        sources: {},
        layers: [{ id: "bg", type: "background", paint: { "background-color": GROUND_BEYOND } }],
        sky: skyFor(false),
      },
    });
    map.setCenterClampedToGround(false);
    for (const h of [map.dragPan, map.dragRotate, map.scrollZoom, map.touchZoomRotate, map.touchPitch, map.keyboard, map.doubleClickZoom, map.boxZoom]) h.disable();
    map.once("load", () => setReady(true));
    mapRef.current = map;
    const scene = new Scene3d();
    sceneRef.current = scene;
    const motion = new Motion();
    const orbit = new Orbit();
    orbitRef.current = orbit;
    const syncFollowing = () => setFollowing(orbit.following);
    let focus: [number, number] | null = null;
    let generation = 0;
    let rangeTimer = 0;
    let disposed = false;

    const askRange = async () => {
      window.clearTimeout(rangeTimer);
      if (!focus || disposed) return;
      const r = await api.terrainRangeAround(focus[0], focus[1], 12).catch(() => null);
      if (!r || disposed) return;
      setRange(r);
      if (r.min !== null && r.max !== null && map.getLayer("relief")) map.setPaintProperty("relief", "color-relief-color", reliefRamp(r.min, r.max) as never);
      if (r.generation !== generation) {
        generation = r.generation;
        (map.getSource(LAYER_3D) as RasterDEMTileSource | undefined)?.setTiles([demUrl(focus, generation)]);
      }
      if (r.downloading) rangeTimer = window.setTimeout(askRange, RANGE_POLL_MS);
    };

    const refocus = (lat: number, lon: number) => {
      focus = [lat, lon];
      const src = map.getSource(LAYER_3D) as RasterDEMTileSource | undefined;
      if (src) src.setTiles([demUrl(focus, generation)]);
      else {
        map.addSource(LAYER_3D, { type: "raster-dem", tiles: [demUrl(focus, generation)], tileSize: 256, encoding: "terrarium", minzoom: 8, maxzoom: 14, attribution: "Terrain: NASA SRTM" });
        map.addLayer({ id: "relief", type: "color-relief", source: LAYER_3D, paint: { "color-relief-color": reliefRamp(0, 1000) as never } });
        map.addLayer({ id: "shade", type: "hillshade", source: LAYER_3D, paint: { "hillshade-exaggeration": 0.4, "hillshade-accent-color": "rgba(0,0,0,0)" } });
        map.setTerrain({ source: LAYER_3D, exaggeration: exagRef.current });
        map.addLayer(scene);
      }
      void askRange();
    };

    let lastTrail: Point3 | null = null;
    const onVehicle = () => {
      const v = vehicleStore.get();
      if (!v) return;
      const now = performance.now();
      motion.update(v, now);
      if (v.hasPosition) {
        const p: Point3 = [v.lon, v.lat, v.altMsl];
        if (!lastTrail || distM([p[1], p[0]], [lastTrail[1], lastTrail[0]]) > TRAIL_STEP_M || Math.abs(p[2] - lastTrail[2]) > TRAIL_STEP_M) {
          scene.trail.push(p);
          if (scene.trail.length > TRAIL_MAX) scene.trail.splice(0, scene.trail.length - TRAIL_MAX);
          lastTrail = p;
        }
      }
    };
    const unsub = vehicleStore.subscribe(onVehicle);
    onVehicle();

    // Orbit's own input: MapLibre's handlers turn around its center at sea level, far below the
    // terrain, so they stay off in every camera.
    const el = map.getCanvasContainer();
    const orbiting = () => cameraRef.current === "orbit";
    let drag: { x: number; y: number; t: number; pan: boolean } | null = null;
    const onDown = (e: PointerEvent) => {
      if (!orbiting() || (e.button !== 0 && e.button !== 2)) return;
      el.focus({ preventScroll: true });
      el.setPointerCapture(e.pointerId);
      drag = { x: e.clientX, y: e.clientY, t: performance.now(), pan: e.button === 2 || e.shiftKey };
      orbit.grab();
    };
    const onMove = (e: PointerEvent) => {
      if (!drag) return;
      const now = performance.now();
      const [dx, dy] = [e.clientX - drag.x, e.clientY - drag.y];
      if (drag.pan) {
        const cur = orbitPivot();
        if (cur) orbit.pan(dx, dy, el.clientHeight, cur);
        syncFollowing();
      } else orbit.rotate(dx, dy, now - drag.t);
      drag = { ...drag, x: e.clientX, y: e.clientY, t: now };
    };
    const onUp = (e: PointerEvent) => {
      if (!drag) return;
      if (el.hasPointerCapture(e.pointerId)) el.releasePointerCapture(e.pointerId);
      if (!drag.pan) orbit.release(performance.now() - drag.t);
      drag = null;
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
      const at = map.unproject([e.clientX - r.left, e.clientY - r.top]);
      const ground = map.queryTerrainElevation(at);
      // Off the terrain (the sky, beyond 30 km): back to the vehicle.
      orbit.moveTo(ground === null ? null : [at.lng, at.lat, ground], performance.now());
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
      orbit.grab();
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
    /** Where the vehicle is, in scene heights (× exaggeration), as Orbit's pivot. */
    const vehiclePivot = (): Pivot | null => {
      const ex = map.getTerrain()?.exaggeration ?? 1;
      return lastPose ? [lastPose.lon, lastPose.lat, lastPose.alt * ex] : null;
    };
    const orbitPivot = () => orbit.fixed ?? vehiclePivot();

    let raf = 0;
    let lastFrame = performance.now();
    const frame = () => {
      raf = requestAnimationFrame(frame);
      const now = performance.now();
      const dt = now - lastFrame;
      lastFrame = now;
      if (!map.isStyleLoaded()) return;
      const pose: Pose | null = motion.at(now);
      scene.pose = pose;
      lastPose = pose;
      if (!pose) return;
      setHasPose(true);
      if (!focus || distM([pose.lat, pose.lon], focus) > REFOCUS_M) refocus(pose.lat, pose.lon);
      const ex = map.getTerrain()?.exaggeration ?? 1;
      const mode = cameraRef.current;
      scene.showVehicle = mode !== "cockpit";
      scene.vehicleClass = vehicleStore.get()?.vehicleClass ?? "plane";
      if (mode === "chase") {
        const back = CHASE_BACK_M / 111_320;
        const from: [number, number] = [pose.lon - (back * Math.sin(pose.yaw * D2R)) / Math.cos(pose.lat * D2R), pose.lat - back * Math.cos(pose.yaw * D2R)];
        map.jumpTo(map.calculateCameraOptionsFromTo(new LngLat(from[0], from[1]), pose.alt * ex + CHASE_UP_M, new LngLat(pose.lon, pose.lat), pose.alt * ex));
      } else if (mode === "cockpit") {
        map.jumpTo(map.calculateCameraOptionsFromCameraLngLatAltRotation([pose.lon, pose.lat], pose.alt * ex, pose.yaw, 90 + pose.pitch, pose.roll));
      } else {
        orbit.start(pose.yaw);
        const o = orbit.step(dt, now, vehiclePivot());
        if (o) {
          const { pivot, camera: cam } = o;
          const ground = map.queryTerrainElevation([cam[0], cam[1]]);
          const camAlt = ground !== null ? Math.max(cam[2], ground + ORBIT_CLEAR_M) : cam[2];
          map.jumpTo(map.calculateCameraOptionsFromTo(new LngLat(cam[0], cam[1]), camAlt, new LngLat(pivot[0], pivot[1]), pivot[2]));
        }
      }
      map.triggerRepaint();
    };
    raf = requestAnimationFrame(frame);
    const ro = new ResizeObserver(() => map.resize());
    ro.observe(box.current);

    return () => {
      disposed = true;
      cancelAnimationFrame(raf);
      window.clearTimeout(rangeTimer);
      unsub();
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
    };
  }, []);

  const exagRef = useRef(exag);
  exagRef.current = exag;
  useEffect(() => {
    const map = mapRef.current;
    if (ready && map?.getSource(LAYER_3D)) map.setTerrain({ source: LAYER_3D, exaggeration: exag });
  }, [exag, ready]);
  useEffect(() => {
    if (ready) mapRef.current?.setSky(skyFor(fog));
  }, [fog, ready]);
  useEffect(() => {
    let stale = false;
    void missionPoints(mission?.home ?? null, mission?.items ?? []).then((pts) => {
      if (!stale && sceneRef.current) sceneRef.current.mission = pts;
    });
    return () => {
      stale = true;
    };
  }, [mission]);

  const note = !hasPose
    ? "Waiting for the vehicle's position"
    : range?.downloading
      ? "Terrain downloading…"
      : range && range.known < 1
        ? `No terrain for ${Math.round((1 - range.known) * 100)}% of the 30 km around the vehicle`
        : null;

  return (
    <div style={{ display: "flex", flexDirection: "column", height: "100%" }}>
      <div className="panel-toolbar">
        {CAMERAS.map((c) => (
          <button key={c.id} className={camera === c.id ? "active" : ""} onClick={() => setCamera(c.id)} title={c.id === "orbit" ? ORBIT_HELP : undefined}>
            {c.label}
          </button>
        ))}
        {camera === "orbit" && (
          <button
            disabled={following}
            title="Orbit the vehicle again (Home)"
            onClick={() => {
              orbitRef.current?.moveTo(null, performance.now());
              setFollowing(true);
            }}
          >
            ⌖ Vehicle
          </button>
        )}
        <span className="toolbar-sep" />
        <label>
          Exaggeration{" "}
          <select value={exag} onChange={(e) => setExag(Number(e.target.value))}>
            {EXAGGERATIONS.map((x) => (
              <option key={x} value={x}>
                {x}×
              </option>
            ))}
          </select>
        </label>
        <label>
          <input type="checkbox" checked={fog} onChange={(e) => setFog(e.target.checked)} /> Fog
        </label>
      </div>
      <div style={{ position: "relative", flex: 1, minHeight: 0 }}>
        <div ref={box} style={{ position: "absolute", inset: 0 }} />
        {note && (
          <div style={{ position: "absolute", left: 8, top: 8, padding: "3px 8px", background: "var(--bg-panel)", color: "var(--text)", border: "1px solid var(--border)", borderRadius: 4 }}>
            {note}
          </div>
        )}
      </div>
    </div>
  );
}
