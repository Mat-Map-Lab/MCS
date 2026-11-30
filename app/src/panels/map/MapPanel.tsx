// Map panel: MapLibre (GPU) map over Mission Planner's tile cache, with vehicle icons, track,
// home and heading / target-bearing lines. Updates happen in animation frames outside React.
import "./maplibreSetup";
import { useEffect, useRef, useState } from "react";
import { type GeoJSONSource, Map as MlMap, type MapMouseEvent, Marker, NavigationControl, ScaleControl } from "maplibre-gl";
import "maplibre-gl/dist/maplibre-gl.css";
import type { Feature, FeatureCollection } from "geojson";
import { api } from "../../core/api";
import { getSetting, setSetting, useSetting } from "../../core/settings";
import { selectedSysidStore, snapshotStore } from "../../core/telemetry";
import type { VehicleState } from "../../core/types";
import { ALL_LAYERS, MAP_TYPES, buildStyle, visibleLayers } from "./mapTypes";
import { trackStore } from "./track";
import { vehicleSvg } from "./vehicleIcon";

interface View {
  center: [number, number];
  zoom: number;
}

const EMPTY: FeatureCollection = { type: "FeatureCollection", features: [] };

/** Point `distM` metres from (lat, lon) along `bearingDeg`. */
function project(lat: number, lon: number, bearingDeg: number, distM: number): [number, number] {
  const b = (bearingDeg * Math.PI) / 180;
  const dLat = (distM * Math.cos(b)) / 111320;
  const dLon = (distM * Math.sin(b)) / (111320 * Math.cos((lat * Math.PI) / 180));
  return [lon + dLon, lat + dLat];
}

export function MapPanel() {
  const containerRef = useRef<HTMLDivElement>(null);
  const mapRef = useRef<MlMap | null>(null);
  const [mapType, setMapType] = useSetting("map.type", MAP_TYPES[0].id);
  const [follow, setFollow] = useSetting("map.follow", true);
  const [online, setOnline] = useSetting("map.online", true);
  const [cursor, setCursor] = useState<string>("");
  const followRef = useRef(follow);
  followRef.current = follow;

  // Tell the backend whether it may download missing tiles.
  useEffect(() => {
    api.setMapOnline(online).catch(() => {});
  }, [online]);

  // Create the map once.
  useEffect(() => {
    const view = getSetting<View>("map.view", { center: [0, 20], zoom: 2 });
    const map = new MlMap({
      container: containerRef.current!,
      style: buildStyle(getSetting("map.type", MAP_TYPES[0].id)),
      center: view.center,
      zoom: view.zoom,
      maxZoom: 21,
      attributionControl: false,
      fadeDuration: 0,
    });
    mapRef.current = map;
    map.addControl(new NavigationControl({ visualizePitch: false }), "top-right");
    map.addControl(new ScaleControl({ unit: "metric" }), "bottom-left");
    map.dragRotate.disable();
    map.touchZoomRotate.disableRotation();

    map.on("moveend", () => {
      const c = map.getCenter();
      setSetting<View>("map.view", { center: [c.lng, c.lat], zoom: map.getZoom() });
    });
    map.on("mousemove", (e: MapMouseEvent) => setCursor(`${e.lngLat.lat.toFixed(6)}, ${e.lngLat.lng.toFixed(6)}`));
    // Dragging the map turns off follow, like Mission Planner.
    map.on("dragstart", () => setSetting("map.follow", false));

    const markers = new Map<number, { marker: Marker; el: HTMLDivElement; cls: string }>();
    const homes = new Map<number, Marker>();
    let ready = false;
    let dirty = true;
    let lastTrackVersion = -1;
    let lastTrackPush = 0;
    let firstFix = true;
    let raf = 0;

    map.on("load", () => {
      map.addSource("track", { type: "geojson", data: EMPTY });
      map.addLayer({
        id: "track",
        type: "line",
        source: "track",
        paint: { "line-color": "#ff40ff", "line-width": 2 },
        layout: { "line-join": "round", "line-cap": "round" },
      });
      map.addSource("navlines", { type: "geojson", data: EMPTY });
      map.addLayer({
        id: "navlines",
        type: "line",
        source: "navlines",
        paint: { "line-color": ["get", "color"], "line-width": 2 },
      });
      ready = true;
      dirty = true;
    });

    const update = () => {
      const snap = snapshotStore.get();
      const selected = selectedSysidStore.get();
      const seen = new Set<number>();
      const navFeatures: Feature[] = [];
      // Heading/bearing lines ~100 px long whatever the zoom.
      const mpp = (lat: number) => (156543.03 * Math.cos((lat * Math.PI) / 180)) / 2 ** map.getZoom();

      for (const v of snap.vehicles as VehicleState[]) {
        if (!v.hasPosition) continue;
        seen.add(v.sysid);
        const isSel = v.sysid === selected;
        const color = !v.connected ? "#888888" : isSel ? "#ff2020" : "#ffd000";
        let m = markers.get(v.sysid);
        if (!m || m.cls !== v.vehicleClass + color) {
          m?.marker.remove();
          const el = document.createElement("div");
          el.className = "map-vehicle";
          el.innerHTML = vehicleSvg(v.vehicleClass, color);
          el.title = `System ${v.sysid}`;
          el.onclick = () => selectedSysidStore.set(v.sysid);
          const marker = new Marker({ element: el, rotationAlignment: "map" })
            .setLngLat([v.lon, v.lat])
            .addTo(map);
          m = { marker, el, cls: v.vehicleClass + color };
          markers.set(v.sysid, m);
        }
        m.marker.setLngLat([v.lon, v.lat]);
        m.marker.setRotation(v.heading);

        if (v.home) {
          let h: Marker | undefined = homes.get(v.sysid);
          if (!h) {
            const el = document.createElement("div");
            el.className = "map-home";
            el.textContent = "H";
            el.title = `Home (system ${v.sysid})`;
            h = new Marker({ element: el }).setLngLat([v.home.lon, v.home.lat]).addTo(map);
            homes.set(v.sysid, h);
          }
          h.setLngLat([v.home.lon, v.home.lat]);
        }

        const len = 100 * mpp(v.lat);
        navFeatures.push({
          type: "Feature",
          properties: { color: "#ff2020" },
          geometry: { type: "LineString", coordinates: [[v.lon, v.lat], project(v.lat, v.lon, v.heading, len)] },
        });
        if (v.armed && v.wpDist > 0) {
          navFeatures.push({
            type: "Feature",
            properties: { color: "#ff9a00" },
            geometry: { type: "LineString", coordinates: [[v.lon, v.lat], project(v.lat, v.lon, v.targetBearing, len)] },
          });
        }

        if (isSel && (followRef.current || firstFix)) {
          if (firstFix) map.jumpTo({ center: [v.lon, v.lat], zoom: Math.max(map.getZoom(), 15) });
          else map.setCenter([v.lon, v.lat]);
          firstFix = false;
        }
      }
      for (const [id, m] of markers) {
        if (!seen.has(id)) {
          m.marker.remove();
          markers.delete(id);
          homes.get(id)?.remove();
          homes.delete(id);
        }
      }
      if (snap.vehicles.length === 0) firstFix = true;

      if (!ready) return;
      (map.getSource("navlines") as GeoJSONSource).setData({ type: "FeatureCollection", features: navFeatures });
      // The track can be thousands of points: push it at most 4x a second.
      const now = performance.now();
      if (trackStore.version() !== lastTrackVersion && now - lastTrackPush > 250) {
        lastTrackVersion = trackStore.version();
        lastTrackPush = now;
        const features: Feature[] = [...trackStore.all().values()]
          .filter((pts) => pts.length > 1)
          .map((pts) => ({ type: "Feature", properties: {}, geometry: { type: "LineString", coordinates: pts } }));
        (map.getSource("track") as GeoJSONSource).setData({ type: "FeatureCollection", features });
      }
    };

    const frame = () => {
      raf = requestAnimationFrame(frame);
      if (!dirty) return;
      dirty = false;
      update();
    };
    raf = requestAnimationFrame(frame);
    const unsubs = [
      snapshotStore.subscribe(() => (dirty = true)),
      selectedSysidStore.subscribe(() => (dirty = true)),
    ];
    const ro = new ResizeObserver(() => map.resize());
    ro.observe(containerRef.current!);

    return () => {
      cancelAnimationFrame(raf);
      unsubs.forEach((u) => u());
      ro.disconnect();
      map.remove();
      mapRef.current = null;
    };
  }, []);

  // Switch tile layers without rebuilding the map.
  useEffect(() => {
    const map = mapRef.current;
    if (!map) return;
    const apply = () => {
      const vis = visibleLayers(mapType);
      for (const name of ALL_LAYERS) {
        if (map.getLayer(name)) map.setLayoutProperty(name, "visibility", vis.has(name) ? "visible" : "none");
      }
    };
    if (map.isStyleLoaded()) apply();
    else map.once("load", apply);
  }, [mapType]);

  const centerOnVehicle = () => {
    const v = snapshotStore.get().vehicles.find((x) => x.sysid === selectedSysidStore.get());
    if (v?.hasPosition) mapRef.current?.easeTo({ center: [v.lon, v.lat], zoom: Math.max(mapRef.current.getZoom(), 16) });
  };

  return (
    <div className="map-panel">
      <div ref={containerRef} className="map-canvas" />
      <div className="map-toolbar">
        <select value={mapType} onChange={(e) => setMapType(e.target.value)} title="Map type">
          {MAP_TYPES.map((t) => (
            <option key={t.id} value={t.id}>{t.label}</option>
          ))}
        </select>
        <label title="Keep the selected vehicle centred">
          <input type="checkbox" checked={follow} onChange={(e) => setFollow(e.target.checked)} /> Follow
        </label>
        <label title="Download tiles that are not in the Mission Planner cache (saved into it)">
          <input type="checkbox" checked={online} onChange={(e) => setOnline(e.target.checked)} /> Online
        </label>
        <button onClick={centerOnVehicle} title="Centre on the selected vehicle">Centre</button>
        <button onClick={() => trackStore.clear()} title="Clear the flight track">Clear track</button>
      </div>
      <div className="map-legend">
        <span style={{ color: "#ff4040" }}>━ Heading</span>
        <span style={{ color: "#ff9a00" }}>━ Target bearing</span>
        <span style={{ color: "#ff40ff" }}>━ Track</span>
      </div>
      <div className="map-cursor">{cursor}</div>
    </div>
  );
}
