// PLAN map. Shows the mission, the geofence and the rally points together; only the list picked
// with the Mission / Fence / Rally switch is editable (the others are drawn faded and clicks go
// through them). Mission: click adds a waypoint. Fence: pick a shape in the toolbar, then click
// (a polygon gets a corner per click until Finish / Esc); drag corners, circle centres and radius
// handles; ⊕ on an edge inserts a corner. Rally: click adds a rally point. Right-click for menus.
import { useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { LngLatBounds, type Map as MlMap, type MapMouseEvent, Marker } from "maplibre-gl";
import { getSetting, useSetting } from "../../core/settings";
import { useStore } from "../../core/store";
import { vehicleStore } from "../../core/telemetry";
import type { MissionKind } from "../../core/types";
import { isPositional, setField } from "../../mission/catalogue";
import { fenceShapes } from "../../mission/fence";
import { missionPath } from "../../mission/geo";
import { greatCirclePath, wrapLon } from "../../mission/greatCircle";
import {
  CMD,
  type PlanMode,
  addCircle,
  addItem,
  addVertex,
  checkpoint,
  clearMission,
  currentFamily,
  docStore,
  fenceStore,
  insertItem,
  isCircle,
  isInclusion,
  isVertex,
  newPolygonId,
  newRallyPoint,
  newWaypoint,
  planModeStore,
  planStore,
  rallyStore,
  removeItem,
  removePolygon,
  select,
  setFenceType,
  setHome,
  setPolygonInclusion,
  setReturnPoint,
  updateItem,
  usePlanMode,
} from "../../mission/planStore";
import { circleRing } from "../../mission/radii";
import { MapTypeControls, createBaseMap, useMapTypeSync } from "../map/baseMap";
import { FenceOverlay, RallyOverlay } from "../map/fenceOverlay";
import { PluginOverlay } from "../map/pluginOverlay";
import { MissionOverlay } from "../map/missionOverlay";
import { OverlayLayer } from "../map/overlayLayer";
import { MeasureTool } from "../map/measure";
import { MeasureMenuItems } from "../map/MeasureMenuItems";
import { useMenuDismiss } from "../map/useMenuDismiss";
import { overlayStore, overlayZoomStore, shapePoints } from "../../mission/overlays";
import { vehicleSvg } from "../map/vehicleIcon";
import { type CursorPos, CursorReadout } from "../map/CursorReadout";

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
}

/** What a click on the map adds in Fence mode. */
type FenceTool = "polyIn" | "polyOut" | "circleIn" | "circleOut" | "return";
const FENCE_TOOLS: { id: FenceTool; label: string; title: string }[] = [
  { id: "polyIn", label: "▱ Inclusion", title: "Polygon the vehicle must stay inside: click the map for each corner, then Finish (or Esc)" },
  { id: "polyOut", label: "▱ Exclusion", title: "Polygon the vehicle must stay out of: click the map for each corner, then Finish (or Esc)" },
  { id: "circleIn", label: "◯ Inclusion", title: "Circle the vehicle must stay inside: click the centre (radius from the Circle radius default; drag its handle to change)" },
  { id: "circleOut", label: "◯ Exclusion", title: "Circle the vehicle must stay out of: click the centre" },
  { id: "return", label: "R Return", title: "Fence return point (ArduPlane flies here after a breach): click to place / move it" },
];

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
  // Event handlers registered once read the latest values through refs.
  const live = useRef({ clickAdds, fenceTool, drawing });
  live.current = { clickAdds, fenceTool, drawing };
  const [menu, setMenu] = useState<Menu | null>(null);
  const [cursor, setCursor] = useState<CursorPos | null>(null);
  // Measure distance (right-click menu); its state decides the menu items.
  const measureRef = useRef<MeasureTool | null>(null);
  const [measuring, setMeasuring] = useState({ measuring: false, shown: false });
  useMapTypeSync(map);

  // A polygon being drawn ends when the tool or mode changes, or it disappears (undo, delete).
  useEffect(() => setDrawing(null), [fenceTool, mode]);
  useEffect(() => {
    if (drawing !== null && drawingCorners === 0) setDrawing(null);
  }, [drawing, drawingCorners]);
  useMenuDismiss(menu !== null, () => setMenu(null), containerRef);

  // Esc / Enter finish the polygon.
  useEffect(() => {
    if (drawing === null) return;
    const win = containerRef.current?.ownerDocument.defaultView ?? window;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape" || e.key === "Enter") setDrawing(null);
    };
    win.addEventListener("keydown", onKey);
    return () => win.removeEventListener("keydown", onKey);
  }, [drawing]);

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

    // ---- mission
    const overlay = new MissionOverlay(m, {
      id: "plan",
      editable: editing("mission"),
      showHome: true,
      onSelect: (index) => {
        if (index >= 0) select(uidIn("mission", index) ?? null, "mission");
      },
      onDrag: (index, lat, lon, phase) => {
        if (phase === "start") {
          checkpoint("mission"); // one undo step per drag
          return;
        }
        if (index === -1) setHome(lat, lon, undefined, false);
        else {
          const uid = uidIn("mission", index);
          if (uid !== undefined) updateItem(uid, (it) => ({ ...it, x: lat, y: lon }), false, "mission");
        }
      },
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
      onSelect: (index) => select(uidIn("fence", index) ?? null, "fence"),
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
      onSelect: (index) => select(uidIn("rally", index) ?? null, "rally"),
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

    // What plugins draw (CONFIG > Plugins, the "map" permission).
    const pluginOverlay = new PluginOverlay(m);

    const selIndex = (k: MissionKind) => {
      const s = docStore(k).get();
      const i = s.items.findIndex((x) => x.uid === s.selected);
      return i >= 0 ? i : null;
    };
    const redrawMission = () => overlay.update(planStore.get().home, planStore.get().items, selIndex("mission"));
    const redrawFence = () => fenceOverlay.update(fenceStore.get().items, selIndex("fence"));
    const redrawRally = () => rallyOverlay.update(rallyStore.get().items, selIndex("rally"));
    const onMode = () => {
      overlay.setEditable(editing("mission"));
      fenceOverlay.setEditable(editing("fence"));
      rallyOverlay.setEditable(editing("rally"));
      redrawFence();
    };
    redrawMission();
    redrawFence();
    redrawRally();
    const unsubs = [
      planStore.subscribe(redrawMission),
      fenceStore.subscribe(redrawFence),
      rallyStore.subscribe(redrawRally),
      planModeStore.subscribe(onMode),
      overlayZoomStore.subscribe(() => {
        const z = overlayZoomStore.get();
        if (!z?.points.length) return;
        const b = new LngLatBounds();
        z.points.forEach(([lat, lon]) => b.extend([lon, lat]));
        m.fitBounds(b, { padding: 60, maxZoom: 17, duration: 300 });
      }),
    ];

    // Marker DOM events bubble into the map; clicks/drags on a marker must not add points.
    const onMarker = (e: MapMouseEvent) =>
      (e.originalEvent.target as HTMLElement | null)?.closest?.(".maplibregl-marker") != null;
    m.on("click", (e: MapMouseEvent) => {
      setMenu(null);
      // While measuring, clicks add measure points (MeasureTool), not waypoints.
      if (onMarker(e) || !live.current.clickAdds || measure.measuring) return;
      const lat = e.lngLat.lat;
      const lon = wrapLon(e.lngLat.lng);
      const kind = planModeStore.get();
      if (kind === "overlay") return; // overlays are reference lines: nothing to add
      if (kind === "mission") addItem(newWaypoint(lat, lon), true, "mission");
      else if (kind === "rally") addItem(newRallyPoint(lat, lon), true, "rally");
      else fenceClick(lat, lon);
    });
    m.on("contextmenu", (e: MapMouseEvent) => {
      e.preventDefault();
      const kind = planModeStore.get();
      if (onMarker(e)) return;
      setMenu({
        x: e.originalEvent.clientX,
        y: e.originalEvent.clientY,
        lat: e.lngLat.lat,
        lon: wrapLon(e.lngLat.lng),
        index: null,
        kind: kind === "overlay" ? null : kind,
      });
    });
    m.on("mousemove", (e: MapMouseEvent) => setCursor({ lat: e.lngLat.lat, lon: wrapLon(e.lngLat.lng), zoom: m.getZoom() }));
    m.on("movestart", () => setMenu(null));

    // Live vehicle position, as on Mission Planner's plan screen.
    let vehicleMarker: Marker | null = null;
    let vehicleKey = "";
    const unsubVehicle = vehicleStore.subscribe(() => {
      const v = vehicleStore.get();
      if (!v?.hasPosition) {
        vehicleMarker?.remove();
        vehicleMarker = null;
        return;
      }
      if (!vehicleMarker || vehicleKey !== v.vehicleClass) {
        vehicleMarker?.remove();
        const el = document.createElement("div");
        el.className = "map-vehicle plan-vehicle";
        el.innerHTML = vehicleSvg(v.vehicleClass, "#ff2020");
        vehicleMarker = new Marker({ element: el, rotationAlignment: "map" }).setLngLat([v.lon, v.lat]).addTo(m);
        vehicleKey = v.vehicleClass;
      }
      vehicleMarker.setLngLat([v.lon, v.lat]).setRotation(v.heading);
    });

    return () => {
      unsubs.forEach((u) => u());
      unsubVehicle();
      overlay.remove();
      fenceOverlay.remove();
      overlayLayer.remove();
      unsubMeasure();
      measure.remove();
      measureRef.current = null;
      rallyOverlay.remove();
      pluginOverlay.remove();
      m.remove();
      mapRef.current = null;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  /** A click in Fence mode, with the current tool. */
  function fenceClick(lat: number, lon: number, tool: FenceTool = live.current.fenceTool) {
    if (tool === "polyIn" || tool === "polyOut") {
      const inclusion = tool === "polyIn";
      let poly = live.current.drawing;
      const current = poly === null ? undefined : fenceStore.get().items.find((i) => i.poly === poly);
      if (poly === null || !current || isInclusion(current) !== inclusion) {
        poly = newPolygonId();
        setDrawing(poly);
        live.current.drawing = poly;
      }
      addVertex(lat, lon, poly, inclusion);
    } else if (tool === "circleIn" || tool === "circleOut") {
      addCircle(lat, lon, getSetting("plan.defaultFenceRadius", 100), tool === "circleIn");
    } else setReturnPoint(lat, lon);
  }

  /** Zoom to what is being edited (or everything planned, if that list is empty). */
  const fitPlan = () => {
    const b = new LngLatBounds();
    const add = (lon: number, lat: number) => b.extend([lon, lat]);
    const addKind = (k: PlanMode) => {
      if (k === "overlay") {
        overlayStore.get().filter((o) => o.visible).forEach((o) => shapePoints(o.shapes).forEach(([lat, lon]) => add(lon, lat)));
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
    addKind(mode);
    if (b.isEmpty()) (["mission", "fence", "rally"] as MissionKind[]).forEach(addKind);
    if (b.isEmpty() || !mapRef.current) return;
    mapRef.current.fitBounds(b, { padding: 60, maxZoom: 17, duration: 300 });
  };

  const menuAction = (fn: () => void) => {
    fn();
    setMenu(null);
  };
  const menuItem = menu && menu.kind && menu.index !== null && menu.index >= 0 ? docStore(menu.kind).get().items[menu.index] : undefined;
  const otherCircle = (c: number) => (c === CMD.CIRCLE_IN ? CMD.CIRCLE_OUT : CMD.CIRCLE_IN);

  return (
    <div className="map-panel">
      <div ref={containerRef} className="map-canvas" />
      <div className="map-toolbar">
        <MapTypeControls />
        {mode !== "overlay" && <label title={`Left-click on the map adds ${mode === "mission" ? "a waypoint at the end of the mission" : mode === "fence" ? "a fence shape (pick it on the right)" : "a rally point"}`}>
          <input type="checkbox" checked={clickAdds} onChange={(e) => setClickAdds(e.target.checked)} /> Click adds{" "}
          {mode === "mission" ? "WP" : mode === "fence" ? "fence" : "rally point"}
        </label>}
        {mode === "fence" && (
          <div className="fence-tools" role="radiogroup" aria-label="Fence shape">
            {FENCE_TOOLS.map((t) => (
              <button key={t.id} className={`${fenceTool === t.id ? "active" : ""} ${t.id.endsWith("Out") ? "excl" : t.id === "return" ? "" : "incl"}`}
                title={t.title} onClick={() => setFenceTool(t.id)}>
                {t.label}
              </button>
            ))}
          </div>
        )}
        {mode === "fence" && drawing !== null && (
          <span className="drawing-status">
            {drawingCorners} corner{drawingCorners === 1 ? "" : "s"}
            {drawingCorners < 3 && " (needs 3+)"}
            <button onClick={() => setDrawing(null)} title="Finish this polygon (Esc); the next click starts a new one">Finish</button>
          </span>
        )}
        <button onClick={fitPlan} title={`Zoom to show the whole ${mode === "rally" ? "set of rally points" : mode}`}>Fit</button>
      </div>
      <CursorReadout map={map} pos={cursor} decimals={7} />
      {/* On the page body: this panel lives in a transformed dockview layer, which would shift a
          position: fixed menu (and a popped-out map has its own document). */}
      {menu && createPortal(
        <div className="context-menu" style={{ left: menu.x, top: menu.y }}>
          {/* ---- empty map */}
          {menu.index === null && menu.kind === "mission" && (
            <>
              <button onClick={() => menuAction(() => addItem(newWaypoint(menu.lat, menu.lon), true, "mission"))}>Add waypoint here</button>
              <button onClick={() => menuAction(() => addItem(newWaypoint(menu.lat, menu.lon), false, "mission"))}>
                Insert waypoint after selected
              </button>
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
              <button onClick={() => menuAction(() => { setDrawing(null); live.current.drawing = null; fenceClick(menu.lat, menu.lon, "polyIn"); })}>
                Start inclusion polygon here
              </button>
              <button onClick={() => menuAction(() => { setDrawing(null); live.current.drawing = null; fenceClick(menu.lat, menu.lon, "polyOut"); })}>
                Start exclusion polygon here
              </button>
              <button onClick={() => menuAction(() => fenceClick(menu.lat, menu.lon, "circleIn"))}>Inclusion circle here</button>
              <button onClick={() => menuAction(() => fenceClick(menu.lat, menu.lon, "circleOut"))}>Exclusion circle here</button>
              <button onClick={() => menuAction(() => setReturnPoint(menu.lat, menu.lon))}>Set return point here</button>
            </>
          )}
          {menu.index === null && menu.kind === "rally" && (
            <button onClick={() => menuAction(() => addItem(newRallyPoint(menu.lat, menu.lon), true, "rally"))}>Add rally point here</button>
          )}
          {menu.index === null && <button onClick={() => menuAction(() => setHome(menu.lat, menu.lon))}>Set home here</button>}
          <MeasureMenuItems tool={measureRef.current} state={measuring} lat={menu.lat} lon={menu.lon} done={() => setMenu(null)} />

          {/* ---- on an item */}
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
              <button onClick={() => menuAction(() => { setDrawing(menuItem.poly ?? null); live.current.drawing = menuItem.poly ?? null; })}>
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

          {menu.kind && (
            <>
              <hr />
              <button className="danger-text" onClick={() => menuAction(() => menu.kind && clearMission(menu.kind))}>
                Clear {menu.kind === "mission" ? "mission" : menu.kind === "fence" ? "fence" : "rally points"}
              </button>
            </>
          )}
        </div>,
        containerRef.current?.ownerDocument.body ?? document.body,
      )}
    </div>
  );
}
