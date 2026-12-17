// Map panel: MapLibre (GPU) map over Mission Planner's tile cache, with vehicle icons, track,
// home and heading / target-bearing lines. Updates happen in animation frames outside React.
import { useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { type GeoJSONSource, LngLatBounds, type Map as MlMap, type MapMouseEvent, Marker } from "maplibre-gl";
import type { Feature, FeatureCollection } from "geojson";
import { setSetting, useSetting } from "../../core/settings";
import { formatPosition, positionTitle, useCoordFormat } from "../../core/coords";
import { selectedSysidStore, snapshotStore } from "../../core/telemetry";
import type { VehicleState } from "../../core/types";
import { wrapLon } from "../../mission/greatCircle";
import { vehicleListStore, vehicleMissionStore } from "../../mission/vehicleMission";
import { useStore } from "../../core/store";
import type { MissionItem } from "../../core/types";
import { useGroundCheck } from "../../mission/groundCheck";
import { firstSeq, usePlanFamily } from "../../mission/planStore";
import { GroundMarkers } from "./groundMarks";
import { MAP_TYPE_KEY, createBaseMap, useMapTypeSync } from "./baseMap";
import { DataLayerToggles, IconCenter, IconFollow, LayerToggle, LayersSection, MapControls, ViewButton, useDataLayers } from "./MapControls";
import type { DataLayer } from "./dataLayers";
import { setAdsb, useAdsb } from "./adsb";
import { usePanelKey } from "../instances";
import { FenceOverlay, RallyOverlay } from "./fenceOverlay";
import { PluginOverlay } from "./pluginOverlay";
import { MissionOverlay } from "./missionOverlay";
import { OverlayLayer } from "./overlayLayer";
import { overlayZoomStore } from "../../mission/overlays";
import { trackStore } from "./track";
import { ClearTrackTool, TrackLengthOption } from "./TrackControls";
import { MeasureTool } from "./measure";
import { MeasureMenuItems } from "./MeasureMenuItems";
import { useMenuDismiss } from "./useMenuDismiss";
import { vehicleSvg } from "./vehicleIcon";
import { WindIndicator } from "./WindIndicator";
import { type CursorPos, CursorReadout } from "./CursorReadout";
import { type FlyToPoint, FlyToAltDialog, FlyToMenuItems } from "./FlyTo";
import { GuidedTargetOverlay } from "./guidedOverlay";
import { JumpToDialog, JumpToMenuItem, jumpMap } from "./JumpTo";
import { firstFixTracker } from "./firstFix";
import { AdsbOverlay } from "./adsbOverlay";

const EMPTY: FeatureCollection = { type: "FeatureCollection", features: [] };

/** Point `distM` meters from (lat, lon) along `bearingDeg`. */
function project(lat: number, lon: number, bearingDeg: number, distM: number): [number, number] {
  const b = (bearingDeg * Math.PI) / 180;
  const dLat = (distM * Math.cos(b)) / 111320;
  const dLon = (distM * Math.sin(b)) / (111320 * Math.cos((lat * Math.PI) / 180));
  return [lon + dLon, lat + dLat];
}

const NO_ITEMS: MissionItem[] = [];

const HEADING_COLOR = "#ff2020";
const BEARING_COLOR = "#ff9a00";
const TRACK_COLOR = "#ff40ff";

/** The track's length, at the right of its switch in Layers. */
const TRACK_OPTION = { track: <TrackLengthOption /> };

/** What the Flight Map draws that its Layers panel can hide (dataLayers.ts). The vehicles, their
 *  homes and where Fly To Here sent them are always drawn. */
const FLIGHT_LAYERS: DataLayer[] = [
  { id: "track", label: "Track", swatch: TRACK_COLOR, layers: ["track"], title: "Where the vehicles have flown (Clear track empties it)" },
  { id: "heading", label: "Heading", swatch: HEADING_COLOR, layers: ["nav-heading"], title: "A line ahead of each vehicle along its heading" },
  {
    id: "bearing",
    label: "Target bearing",
    swatch: BEARING_COLOR,
    layers: ["nav-bearing"],
    title: "A line toward the waypoint each armed vehicle is flying to",
  },
  { id: "mission", label: "Mission", swatch: "#ffe14d", layers: ["vmission-"], title: "The selected vehicle's mission, as read from it" },
  { id: "fence", label: "Geofence", layers: ["vfence-"], title: "The selected vehicle's geofence, as read from it" },
  { id: "rally", label: "Rally points", title: "The selected vehicle's rally points, as read from it" },
  { id: "kml", label: "Overlays", layers: ["kml-overlays-"], title: "The overlay files loaded on the PLAN screen (Overlay)" },
  { id: "plugins", label: "Plugin drawings", layers: ["plugin-overlay-"], title: "What plugins with the map permission draw (SETTINGS > Plugins)" },
];

/** The ground check's marks (as on the PLAN map and in the mission table) for the selected
 *  vehicle's mission as read from it. Hover says why; there is no row to select here. */
function useGroundMarks(map: MlMap | null) {
  const vm = useStore(vehicleMissionStore);
  const selected = useStore(selectedSysidStore);
  const { family } = usePlanFamily();
  const mission = vm && vm.sysid === selected ? vm.mission : null;
  // The vehicle's own rally points: where its RETURN_TO_LAUNCH may go.
  const vr = useStore(vehicleListStore("rally"));
  // Null until read: its RETURN_TO_LAUNCH marks say it may go to one instead of home.
  const rally = vr && vr.sysid === selected ? vr.mission.items : null;
  const items = mission?.items ?? NO_ITEMS;
  const { marks } = useGroundCheck(mission?.home ?? null, items, family, firstSeq(), mission !== null, rally);
  const markers = useRef<GroundMarkers | null>(null);
  useEffect(() => {
    if (!map) return;
    const g = new GroundMarkers(map, () => {});
    markers.current = g;
    return () => {
      g.remove();
      markers.current = null;
    };
  }, [map]);
  useEffect(
    () =>
      markers.current?.set(
        marks,
        items.map((it, i) => ({ uid: i, x: it.x, y: it.y })),
        (i) => String(i + 1),
      ),
    [marks, items, map],
  );
}

export function MapPanel() {
  const containerRef = useRef<HTMLDivElement>(null);
  const mapRef = useRef<MlMap | null>(null);
  const [mapInstance, setMapInstance] = useState<MlMap | null>(null);
  // Each copy of the Flight Map has its own view, follow and map type (panels/instances).
  const viewKey = usePanelKey("map.view");
  const followKey = usePanelKey("map.follow");
  const typeKey = usePanelKey(MAP_TYPE_KEY);
  const [follow, setFollow] = useSetting(followKey, true);
  const [cursor, setCursor] = useState<CursorPos | null>(null);
  const coords = useCoordFormat();
  // Right-click menu (Jump to, Fly To Here, measure distance) and the measuring tool's state for it.
  const [menu, setMenu] = useState<{ x: number; y: number; lat: number; lon: number } | null>(null);
  /** "Fly To Here Alt": the point the altitude window is asking about. */
  const [askAlt, setAskAlt] = useState<FlyToPoint | null>(null);
  /** The "Jump to" window is open. */
  const [jumpOpen, setJumpOpen] = useState(false);
  /** The selected vehicle's first position centers the map once, unless the user jumped first. */
  const [firstFix] = useState(firstFixTracker);
  const measureRef = useRef<MeasureTool | null>(null);
  const [measuring, setMeasuring] = useState({ measuring: false, shown: false });
  useMenuDismiss(menu !== null, () => setMenu(null), containerRef);
  const followRef = useRef(follow);
  followRef.current = follow;
  useMapTypeSync(mapInstance, typeKey);
  useGroundMarks(mapInstance);
  const layers = useDataLayers(mapInstance, FLIGHT_LAYERS, "map.hidden");
  const adsb = useAdsb();

  // Create the map once.
  useEffect(() => {
    const map = createBaseMap(containerRef.current!, viewKey, { typeKey, startViewKey: "map.view" });
    mapRef.current = map;
    setMapInstance(map);
    // KML overlays first, so they are drawn under everything else.
    const overlayLayer = new OverlayLayer(map);
    const measure = new MeasureTool(map, "flight");
    measureRef.current = measure;
    const unsubMeasure = measure.state.subscribe(() => setMeasuring(measure.state.get()));
    map.on("contextmenu", (e: MapMouseEvent) => {
      e.preventDefault();
      if ((e.originalEvent.target as HTMLElement | null)?.closest?.(".maplibregl-marker")) return;
      setMenu({ x: e.originalEvent.clientX, y: e.originalEvent.clientY, lat: e.lngLat.lat, lon: wrapLon(e.lngLat.lng) });
    });
    // Only the user's own drag / zoom closes the menu: Follow re-centers the map on every
    // position update (no originalEvent), which would close it at once in flight. The menu keeps
    // the point that was right-clicked.
    map.on("movestart", (e) => {
      if (e.originalEvent) setMenu(null);
    });
    const missionOverlay = new MissionOverlay(map, { id: "vmission", editable: false, showHome: false });
    // The selected vehicle's geofence and rally points (read-only), as read from it.
    const fenceOverlay = new FenceOverlay(map, { id: "vfence", editable: false });
    const rallyOverlay = new RallyOverlay(map, { editable: false });
    // Where "Fly To Here" sent each vehicle: green pin + dashed loiter circle, while in Guided.
    const guidedOverlay = new GuidedTargetOverlay(map);
    // ADS-B traffic from the vehicles' receivers (LAYOUT > ADS-B traffic).
    const adsbOverlay = new AdsbOverlay(map);
    // What plugins draw (SYSTEM > Plugins, the "map" permission).
    const pluginOverlay = new PluginOverlay(map);
    const drawLists = () => {
      const sel = selectedSysidStore.get();
      const f = vehicleListStore("fence").get();
      const r = vehicleListStore("rally").get();
      fenceOverlay.update(f && f.sysid === sel ? f.mission.items : [], null);
      const rally = r && r.sysid === sel ? r.mission.items : null;
      rallyOverlay.update(rally ?? [], null);
      missionOverlay.setRally(rally);
    };
    drawLists();
    const unsubLists = [
      vehicleListStore("fence").subscribe(drawLists),
      vehicleListStore("rally").subscribe(drawLists),
      selectedSysidStore.subscribe(drawLists),
      overlayZoomStore.subscribe(() => {
        const z = overlayZoomStore.get();
        if (!z?.points.length) return;
        const b = new LngLatBounds();
        z.points.forEach(([lat, lon]) => b.extend([lon, lat]));
        setSetting(followKey, false); // or following the vehicle would undo the zoom
        map.fitBounds(b, { padding: 60, maxZoom: 17, duration: 300 });
      }),
    ];

    map.on("mousemove", (e: MapMouseEvent) => setCursor({ lat: e.lngLat.lat, lon: wrapLon(e.lngLat.lng), zoom: map.getZoom() }));
    // Dragging the map turns off follow, like Mission Planner.
    map.on("dragstart", () => setSetting(followKey, false));

    const markers = new Map<number, { marker: Marker; el: HTMLDivElement; cls: string }>();
    const homes = new Map<number, Marker>();
    let ready = false;
    let dirty = true;
    let lastTrackVersion = -1;
    let lastTrackPush = 0;
    let raf = 0;

    map.on("load", () => {
      map.addSource("track", { type: "geojson", data: EMPTY });
      map.addLayer({
        id: "track",
        type: "line",
        source: "track",
        paint: { "line-color": TRACK_COLOR, "line-width": 2 },
        layout: { "line-join": "round", "line-cap": "round" },
      });
      map.addSource("navlines", { type: "geojson", data: EMPTY });
      // One layer per kind of line, so each can be hidden (Layers).
      for (const kind of ["heading", "bearing"])
        map.addLayer({
          id: `nav-${kind}`,
          type: "line",
          source: "navlines",
          filter: ["==", ["get", "kind"], kind],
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
          const marker = new Marker({ element: el, rotationAlignment: "map" }).setLngLat([v.lon, v.lat]).addTo(map);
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
          properties: { color: HEADING_COLOR, kind: "heading" },
          geometry: { type: "LineString", coordinates: [[v.lon, v.lat], project(v.lat, v.lon, v.heading, len)] },
        });
        if (v.armed && v.wpDist > 0) {
          navFeatures.push({
            type: "Feature",
            properties: { color: BEARING_COLOR, kind: "bearing" },
            geometry: { type: "LineString", coordinates: [[v.lon, v.lat], project(v.lat, v.lon, v.targetBearing, len)] },
          });
        }

        if (isSel && (followRef.current || firstFix.pending)) {
          if (firstFix.take()) map.jumpTo({ center: [v.lon, v.lat], zoom: Math.max(map.getZoom(), 15) });
          else map.setCenter([v.lon, v.lat]);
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
      firstFix.snapshot(snap.vehicles.length);

      // The selected vehicle's mission, with the item it's flying to highlighted.
      const vm = vehicleMissionStore.get();
      const sel = snap.vehicles.find((v) => v.sysid === selected);
      if (vm && sel && vm.sysid === sel.sysid) {
        // MISSION_CURRENT: ArduPilot counts home as item 0, PX4 doesn't.
        const currentIndex = sel.firmware === "Px4" ? sel.currentWp : sel.currentWp - 1;
        missionOverlay.update(vm.mission.home, vm.mission.items, null, sel.armed ? currentIndex : null);
      } else {
        missionOverlay.update(null, [], null);
      }

      if (!ready) return;
      (map.getSource("navlines") as GeoJSONSource).setData({ type: "FeatureCollection", features: navFeatures });
    };

    // The track can be thousands of points: push it at most 4x a second. Checked every frame, not
    // only on new telemetry: Clear track (on either map) and a shorter track length change it with
    // no new position, and a change that came too soon after the last push still goes out.
    const pushTrack = () => {
      const now = performance.now();
      if (!ready || trackStore.version() === lastTrackVersion || now - lastTrackPush <= 250) return;
      lastTrackVersion = trackStore.version();
      lastTrackPush = now;
      // One line per segment (a seek forward in a log starts another, never joined to the last).
      const features: Feature[] = trackStore.lines().map((pts) => ({ type: "Feature", properties: {}, geometry: { type: "LineString", coordinates: pts } }));
      (map.getSource("track") as GeoJSONSource).setData({ type: "FeatureCollection", features });
    };

    const frame = () => {
      raf = requestAnimationFrame(frame);
      if (dirty) {
        dirty = false;
        update();
      }
      pushTrack();
    };
    raf = requestAnimationFrame(frame);
    const unsubs = [
      snapshotStore.subscribe(() => (dirty = true)),
      selectedSysidStore.subscribe(() => (dirty = true)),
      vehicleMissionStore.subscribe(() => (dirty = true)),
    ];

    return () => {
      cancelAnimationFrame(raf);
      unsubs.forEach((u) => u());
      unsubLists.forEach((u) => u());
      missionOverlay.remove();
      fenceOverlay.remove();
      overlayLayer.remove();
      unsubMeasure();
      measure.remove();
      measureRef.current = null;
      rallyOverlay.remove();
      guidedOverlay.remove();
      adsbOverlay.remove();
      pluginOverlay.remove();
      map.remove();
      mapRef.current = null;
    };
  }, []);

  const centerOnVehicle = () => {
    const v = snapshotStore.get().vehicles.find((x) => x.sysid === selectedSysidStore.get());
    if (v?.hasPosition) mapRef.current?.easeTo({ center: [v.lon, v.lat], zoom: Math.max(mapRef.current.getZoom(), 16) });
  };

  return (
    <div className="map-panel">
      <div ref={containerRef} className="map-canvas" />
      <MapControls
        map={mapInstance}
        typeKey={typeKey}
        tools={<ClearTrackTool />}
        view={
          <>
            <ViewButton
              label="Follow"
              title="Follow: keep the selected vehicle centered (dragging the map stops it)"
              icon={<IconFollow />}
              active={follow}
              onClick={() => setFollow(!follow)}
            />
            <ViewButton label="Center" title="Center on the selected vehicle" icon={<IconCenter />} onClick={centerOnVehicle} />
          </>
        }
        layers={
          <LayersSection title="On this map">
            <DataLayerToggles defs={FLIGHT_LAYERS} hidden={layers.hidden} onToggle={layers.toggle} options={TRACK_OPTION} />
            {/* The same setting as LAYOUT > ADS-B traffic's "Display on Flight Map" (every Flight Map). */}
            <LayerToggle
              label="ADS-B traffic"
              checked={adsb.show}
              onChange={(show) => setAdsb({ show })}
              title="Aircraft from the vehicles' ADS-B receivers, on every Flight Map (more in SETTINGS > ADS-B traffic)"
            />
          </LayersSection>
        }
        besideView={<WindIndicator />}
      />
      <CursorReadout map={mapInstance} pos={cursor} decimals={6} />
      {/* On the page body: the map lives in a transformed dockview layer (see .agents/skills/mcs-windows/SKILL.md). */}
      {menu &&
        createPortal(
          <div className="context-menu" style={{ left: menu.x, top: menu.y }}>
            <div className="menu-coords" title={positionTitle(menu.lat, menu.lon)}>
              {formatPosition(menu.lat, menu.lon, 7, coords)}
            </div>
            <FlyToMenuItems point={{ lat: menu.lat, lon: menu.lon }} onAskAlt={() => setAskAlt({ lat: menu.lat, lon: menu.lon })} done={() => setMenu(null)} />
            <MeasureMenuItems tool={measureRef.current} state={measuring} lat={menu.lat} lon={menu.lon} done={() => setMenu(null)} />
            <JumpToMenuItem onOpen={() => setJumpOpen(true)} done={() => setMenu(null)} />
          </div>,
          containerRef.current?.ownerDocument.body ?? document.body,
        )}
      {jumpOpen && (
        <JumpToDialog
          doc={containerRef.current?.ownerDocument ?? document}
          onJump={(t) => {
            setSetting(followKey, false); // or following the vehicle would move the map back
            firstFix.cancel(); // nor its first position, when it gets one
            if (mapRef.current) jumpMap(mapRef.current, t);
          }}
          onClose={() => setJumpOpen(false)}
          returnFocus={() => mapRef.current?.getCanvas()}
        />
      )}
      {askAlt && <FlyToAltDialog point={askAlt} doc={containerRef.current?.ownerDocument ?? document} onClose={() => setAskAlt(null)} />}
    </div>
  );
}
