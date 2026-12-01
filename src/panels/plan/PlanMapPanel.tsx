// PLAN map: click to add waypoints, drag markers (incl. home) to move them, right-click for a
// context menu. Reads/writes the plan store; the table panel shows the same data.
import { useEffect, useRef, useState } from "react";
import { LngLatBounds, type Map as MlMap, type MapMouseEvent, Marker } from "maplibre-gl";
import { useSetting } from "../../core/settings";
import { vehicleStore } from "../../core/telemetry";
import { isPositional } from "../../mission/catalogue";
import { missionPath } from "../../mission/geo";
import { greatCirclePath, wrapLon } from "../../mission/greatCircle";
import {
  addItem,
  checkpoint,
  clearMission,
  insertItem,
  newWaypoint,
  planStore,
  removeItem,
  select,
  setHome,
  updateItem,
} from "../../mission/planStore";
import { MapTypeControls, createBaseMap, useMapTypeSync } from "../map/baseMap";
import { MissionOverlay } from "../map/missionOverlay";
import { vehicleSvg } from "../map/vehicleIcon";

interface Menu {
  x: number;
  y: number;
  lat: number;
  lon: number;
  /** Item index under the cursor (-1 = home), or null for empty map. */
  index: number | null;
}

export function PlanMapPanel() {
  const containerRef = useRef<HTMLDivElement>(null);
  const mapRef = useRef<MlMap | null>(null);
  const [map, setMap] = useState<MlMap | null>(null);
  const [clickAdds, setClickAdds] = useSetting("plan.clickAdds", true);
  const clickAddsRef = useRef(clickAdds);
  clickAddsRef.current = clickAdds;
  const [menu, setMenu] = useState<Menu | null>(null);
  const [cursor, setCursor] = useState("");
  useMapTypeSync(map);

  useEffect(() => {
    const m = createBaseMap(containerRef.current!, "plan.view");
    mapRef.current = m;
    setMap(m);

    const uidAt = (index: number) => planStore.get().items[index]?.uid;
    const overlay = new MissionOverlay(m, {
      id: "plan",
      editable: true,
      showHome: true,
      onSelect: (index) => {
        if (index >= 0) select(uidAt(index) ?? null);
      },
      onDrag: (index, lat, lon, phase) => {
        if (phase === "start") {
          checkpoint(); // one undo step per drag
          return;
        }
        if (index === -1) setHome(lat, lon, undefined, false);
        else {
          const uid = uidAt(index);
          if (uid !== undefined) updateItem(uid, (it) => ({ ...it, x: lat, y: lon }), false);
        }
      },
      onContextMenu: (index, x, y) => {
        const s = planStore.get();
        const it = index === -1 ? s.home : s.items[index];
        if (it) setMenu({ x, y, lat: it.x, lon: it.y, index });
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
        insertItem(wp, index);
      },
    });

    const redraw = () => {
      const s = planStore.get();
      const selIndex = s.items.findIndex((i) => i.uid === s.selected);
      overlay.update(s.home, s.items, selIndex >= 0 ? selIndex : null);
    };
    redraw();
    const unsubPlan = planStore.subscribe(redraw);

    // Marker DOM events bubble into the map; clicks/drags on a marker must not add waypoints.
    const onMarker = (e: MapMouseEvent) =>
      (e.originalEvent.target as HTMLElement | null)?.closest?.(".maplibregl-marker") != null;
    m.on("click", (e: MapMouseEvent) => {
      setMenu(null);
      if (onMarker(e)) return;
      if (clickAddsRef.current) addItem(newWaypoint(e.lngLat.lat, e.lngLat.lng));
    });
    m.on("contextmenu", (e: MapMouseEvent) => {
      e.preventDefault();
      if (onMarker(e)) return;
      setMenu({ x: e.originalEvent.clientX, y: e.originalEvent.clientY, lat: e.lngLat.lat, lon: wrapLon(e.lngLat.lng), index: null });
    });
    m.on("mousemove", (e: MapMouseEvent) => setCursor(`${e.lngLat.lat.toFixed(7)}, ${wrapLon(e.lngLat.lng).toFixed(7)}`));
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
      unsubPlan();
      unsubVehicle();
      overlay.remove();
      m.remove();
      mapRef.current = null;
    };
  }, []);

  const fitMission = () => {
    const s = planStore.get();
    const pts = missionPath(s.home, s.items);
    if (!pts.length || !mapRef.current) return;
    const path = greatCirclePath(pts.map((p) => [p.lon, p.lat]));
    const b = new LngLatBounds(path[0], path[0]);
    path.forEach((p) => b.extend(p));
    mapRef.current.fitBounds(b, { padding: 60, maxZoom: 17, duration: 300 });
  };

  const menuAction = (fn: () => void) => {
    fn();
    setMenu(null);
  };

  return (
    <div className="map-panel">
      <div ref={containerRef} className="map-canvas" />
      <div className="map-toolbar">
        <MapTypeControls />
        <label title="Left-click on the map adds a waypoint at the end of the mission">
          <input type="checkbox" checked={clickAdds} onChange={(e) => setClickAdds(e.target.checked)} /> Click adds WP
        </label>
        <button onClick={fitMission} title="Zoom to show the whole mission">Fit mission</button>
      </div>
      <div className="map-cursor">{cursor}</div>
      {menu && (
        <div className="context-menu" style={{ left: menu.x, top: menu.y }} onMouseLeave={() => setMenu(null)}>
          {menu.index === null && (
            <>
              <button onClick={() => menuAction(() => addItem(newWaypoint(menu.lat, menu.lon)))}>Add waypoint here</button>
              <button onClick={() => menuAction(() => addItem(newWaypoint(menu.lat, menu.lon), false))}>
                Insert waypoint after selected
              </button>
              <button onClick={() => menuAction(() => setHome(menu.lat, menu.lon))}>Set home here</button>
            </>
          )}
          {menu.index !== null && menu.index >= 0 && (
            <button
              onClick={() =>
                menuAction(() => {
                  const uid = planStore.get().items[menu.index!]?.uid;
                  if (uid !== undefined) removeItem(uid);
                })
              }
            >
              Delete item {menu.index + 1}
            </button>
          )}
          <hr />
          <button className="danger-text" onClick={() => menuAction(clearMission)}>Clear mission</button>
        </div>
      )}
    </div>
  );
}
