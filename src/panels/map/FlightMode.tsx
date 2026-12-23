// The map's Flight mode (MapView.tsx; the Flight Map is a map locked to it): vehicle icons, track,
// home and heading / target-bearing lines, the vehicle's mission, fence and rally points, traffic,
// Fly To Here. Nothing on the map is editable. Updates happen in animation frames outside React; the
// vehicles and their lines move every frame, smoothed between telemetry messages (motion.ts).
// Everything it adds to the map is taken off again when the map leaves Flight mode.
import { useEffect, useRef, useState } from "react";
import { t } from "@lingui/core/macro";
import { type GeoJSONSource, LngLatBounds, type Map as MlMap, type MapMouseEvent, Marker } from "maplibre-gl";
import type { Feature, FeatureCollection } from "geojson";
import { setSetting, useSetting } from "../../core/settings";
import { selectedSysidStore, snapshotStore } from "../../core/telemetry";
import { playbackRate, tlogStore } from "../../core/tlog";
import type { VehicleState } from "../../core/types";
import { wrapLon } from "../../mission/greatCircle";
import { vehicleListStore, vehicleMissionStore } from "../../mission/vehicleMission";
import { useStore } from "../../core/store";
import type { MissionItem } from "../../core/types";
import { useGroundCheck } from "../../mission/groundCheck";
import { firstSeq, usePlanFamily } from "../../mission/planStore";
import { GroundMarkers } from "./groundMarks";
import { onStyleReady } from "./styleReady";
import { DataLayerToggles, IconCenter, IconFollow, LayerToggle, LayersSection, MapControls, ViewButton, useDataLayers } from "./MapControls";
import type { DataLayer } from "./dataLayers";
import { setAdsb, useAdsb } from "./adsb";
import { usePanelKey } from "../instances";
import type { ModeChrome } from "./MapView";
import { PluginOverlay } from "./pluginOverlay";
import { FLIGHT_RENAME, listLayers } from "./listLayers";
import { VIEW_IDS, useListGroups } from "./listGroups";
import { ListsLegend } from "./ListsLegend";
import { OverlayLayer } from "./overlayLayer";
import { overlayZoomStore } from "../../mission/overlays";
import { trackStore } from "./track";
import { ClearTrackTool, TrackLengthOption } from "./TrackControls";
import { MeasureTool } from "./measure";
import { FlightMenu, type FlightMenuAt } from "./FlightMenu";
import { rightDragGuard } from "./rightDrag";
import { vehicleSvg } from "./vehicleIcon";
import { WindIndicator } from "./WindIndicator";
import { type CursorPos, CursorReadout } from "./CursorReadout";
import { type FlyToPoint, FlyToAltDialog } from "./FlyTo";
import { GuidedTargetOverlay } from "./guidedOverlay";
import { SIM_START_LAYER, SimStartTool, setSimStart, useSimStartFlag, useSimStartKeys, useSimStartLayer } from "../sim/simStart";
import { JumpToDialog, jumpMap } from "./JumpTo";
import { firstFixFor } from "./firstFix";
import { AdsbOverlay } from "./adsbOverlay";
import { Motion, TargetBearing } from "./motion";

const EMPTY: FeatureCollection = { type: "FeatureCollection", features: [] };

const NO_ITEMS: MissionItem[] = [];

// The heading and target-bearing lines are in the vehicle markers (styles.css, .map-nav-line).
const HEADING_COLOR = "var(--nav-heading)";
const BEARING_COLOR = "var(--nav-target)";
const TRACK_COLOR = "#a970ff";

/** The track's length, at the right of its switch in Layers. */
const TRACK_OPTION = { track: <TrackLengthOption /> };

/** What the Flight Map draws that its Layers panel can hide (dataLayers.ts). The vehicles, their
 *  homes and where Fly To Here sent them are always drawn. */
const FLIGHT_LAYERS: DataLayer[] = [
  {
    id: "track",
    get label() {
      return t({ message: "Track", context: "map layer: the flight track" });
    },
    swatch: TRACK_COLOR,
    layers: ["track"],
    get title() {
      return t`Where the vehicles have flown (Clear track empties it)`;
    },
  },
  {
    id: "heading",
    get label() {
      return t({ message: "Heading", context: "map layer: heading line" });
    },
    swatch: HEADING_COLOR,
    get title() {
      return t`A line ahead of each vehicle along its heading`;
    },
  },
  {
    id: "bearing",
    get label() {
      return t`Target bearing`;
    },
    swatch: BEARING_COLOR,
    get title() {
      return t`A line toward the waypoint each armed vehicle is flying to`;
    },
  },
  {
    id: "kml",
    get label() {
      return t`Overlays`;
    },
    layers: ["kml-overlays-"],
    get title() {
      return t`The overlay files loaded on the MISSION screen (Overlay)`;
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
/** The mission lists (listLayers.ts): the vehicle's and the plan's, both shown. */
const VEHICLE_LAYERS = listLayers("vehicle", { mission: [`${VIEW_IDS.vehicle.mission}-`], fence: [`${VIEW_IDS.vehicle.fence}-`] }, false);
const PLAN_LAYERS = listLayers("plan", { mission: [`${VIEW_IDS.plan.mission}-`], fence: [`${VIEW_IDS.plan.fence}-`] }, false);
/** Every layer of this mode, under one setting. */
const ALL_LAYERS = [...FLIGHT_LAYERS, ...VEHICLE_LAYERS, ...PLAN_LAYERS];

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
    const g = new GroundMarkers(map, () => {}, "vehicle");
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

/** Flight mode on `map`. `followKey` / `hiddenKey`: its Follow and hidden layers settings (per
 *  panel copy); `typeKey`: the map's type setting; `chrome`: what the map adds to its controls. */
export function FlightMode({
  map,
  followKey: followBase,
  hiddenKey,
  typeKey,
  chrome,
}: {
  map: MlMap;
  followKey: string;
  hiddenKey: string;
  typeKey: string;
  chrome: ModeChrome;
}) {
  const mapInstance = map;
  const mapRef = useRef<MlMap | null>(map);
  mapRef.current = map;
  const doc = map.getContainer().ownerDocument;
  // Each copy of the map has its own follow (panels/instances).
  const followKey = usePanelKey(followBase);
  const [follow, setFollow] = useSetting(followKey, true);
  const [cursor, setCursor] = useState<CursorPos | null>(null);
  // Right-click menu (FlightMenu.tsx) and the measuring tool's state for it.
  const [menu, setMenu] = useState<FlightMenuAt | null>(null);
  /** "Fly To Here Alt": the point the altitude window is asking about. */
  const [askAlt, setAskAlt] = useState<FlyToPoint | null>(null);
  /** The "Jump to" window is open. */
  const [jumpOpen, setJumpOpen] = useState(false);
  /** The selected vehicle's first position centers the map once, unless the user jumped first. */
  const firstFix = firstFixFor(map);
  const measureRef = useRef<MeasureTool | null>(null);
  const [measuring, setMeasuring] = useState({ measuring: false, shown: false });
  const followRef = useRef(follow);
  followRef.current = follow;
  useGroundMarks(mapInstance);
  const layers = useDataLayers(mapInstance, ALL_LAYERS, hiddenKey, undefined, FLIGHT_RENAME);
  // The vehicle's and the plan's mission, geofence and rally points (listGroups.ts).
  const lists = useListGroups(map, "flight", layers.hidden);
  // The simulator's start: its flag, and the tool that moves it (Follow waits meanwhile).
  const { placing, setPlacing } = chrome.simStart;
  const [startShown, showStart] = useSimStartLayer(hiddenKey);
  const placingRef = useRef(placing);
  placingRef.current = placing;
  const placeStart = (lat: number, lon: number) => {
    setSimStart(lat, lon);
    showStart(true);
    setPlacing(false);
  };
  const placeRef = useRef(placeStart);
  placeRef.current = placeStart;
  useSimStartKeys(map, chrome.simStart);
  useSimStartFlag(map, startShown || placing, {
    onDrag: placing ? placeStart : undefined,
    // Only while there is no vehicle: a map watching a flight never jumps.
    goTo: (lat, lon) => {
      if (!snapshotStore.get().vehicles.some((v) => v.hasPosition) && !map.getBounds().contains([lon, lat])) map.jumpTo({ center: [lon, lat] });
    },
  });
  // The tool and measuring both take the map's clicks: one at a time.
  useEffect(() => {
    if (placing) measureRef.current?.finish();
  }, [placing]);
  useEffect(() => {
    if (measuring.measuring) setPlacing(false);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [measuring.measuring]);
  const adsb = useAdsb();

  // Everything Flight mode draws, while the map is in it.
  useEffect(() => {
    // The map's own events this mode listens to (unsubscribed when it leaves the mode).
    const subs: { unsubscribe(): void }[] = [];
    // KML overlays first, so they are drawn under everything else.
    const overlayLayer = new OverlayLayer(map);
    const measure = new MeasureTool(map, "flight");
    measureRef.current = measure;
    const unsubMeasure = measure.state.subscribe(() => setMeasuring(measure.state.get()));
    // A right-drag turned the map: no menu when it is let go.
    const rightDrag = rightDragGuard(map.getCanvasContainer());
    subs.push({ unsubscribe: rightDrag.dispose });
    subs.push(
      map.on("contextmenu", (e: MapMouseEvent) => {
        e.preventDefault();
        if (rightDrag.dragged(e.originalEvent)) return;
        if ((e.originalEvent.target as HTMLElement | null)?.closest?.(".maplibregl-marker")) return;
        setMenu({ x: e.originalEvent.clientX, y: e.originalEvent.clientY, lat: e.lngLat.lat, lon: wrapLon(e.lngLat.lng) });
      }),
    );
    subs.push(
      map.on("click", (e: MapMouseEvent) => {
        if (!placingRef.current || (e.originalEvent.target as HTMLElement | null)?.closest?.(".maplibregl-marker")) return;
        placeRef.current(e.lngLat.lat, e.lngLat.lng);
      }),
    );
    // Only the user's own drag / zoom closes the menu: Follow re-centers the map on every
    // position update (no originalEvent), which would close it at once in flight. The menu keeps
    // the point that was right-clicked.
    subs.push(
      map.on("movestart", (e) => {
        if (e.originalEvent) setMenu(null);
      }),
    );
    // Where "Fly To Here" sent each vehicle: green pin + dashed loiter circle, while in Guided.
    const guidedOverlay = new GuidedTargetOverlay(map);
    // ADS-B traffic from the vehicles' receivers (LAYOUT > ADS-B traffic).
    const adsbOverlay = new AdsbOverlay(map);
    // What plugins draw (SYSTEM > Plugins, the "map" permission).
    const pluginOverlay = new PluginOverlay(map);
    const unsubLists = [
      overlayZoomStore.subscribe(() => {
        const z = overlayZoomStore.get();
        if (!z?.points.length) return;
        const b = new LngLatBounds();
        z.points.forEach(([lat, lon]) => b.extend([lon, lat]));
        setSetting(followKey, false); // or following the vehicle would undo the zoom
        map.fitBounds(b, { padding: 60, maxZoom: 17, duration: 300 });
      }),
    ];

    subs.push(map.on("mousemove", (e: MapMouseEvent) => setCursor({ lat: e.lngLat.lat, lon: wrapLon(e.lngLat.lng), zoom: map.getZoom() })));
    // Dragging the map turns off follow, like Mission Planner.
    subs.push(map.on("dragstart", () => setSetting(followKey, false)));

    // The heading and target-bearing lines are inside the marker (`target`: the bearing line), so
    // they move with the icon in the same frame (a GeoJSON layer is drawn frames later, from where
    // the vehicle was). `shown`: what the marker was last placed at, so one at rest isn't touched.
    const markers = new Map<number, { marker: Marker; el: HTMLDivElement; target: HTMLDivElement; cls: string; shown: string }>();
    // Each vehicle's smoothed motion, and its last state (what its bearing line needs besides the pose).
    const motions = new Map<number, Motion>();
    const bearings = new Map<number, TargetBearing>();
    const latest = new Map<number, VehicleState>();
    // Where Follow last centered the map ("" when not following).
    let centered = "";
    const homes = new Map<number, Marker>();
    let ready = false;
    let dirty = true;
    let lastTrackVersion = -1;
    let lastTrackPush = 0;
    let raf = 0;

    const cancelTrack = onStyleReady(map, () => {
      if (!map.getSource("track")) map.addSource("track", { type: "geojson", data: EMPTY });
      if (!map.getLayer("track")) {
        map.addLayer({
          id: "track",
          type: "line",
          source: "track",
          paint: { "line-color": TRACK_COLOR, "line-width": 2 },
          layout: { "line-join": "round", "line-cap": "round" },
        });
      }
      ready = true;
      dirty = true;
    });

    const update = () => {
      const snap = snapshotStore.get();
      const selected = selectedSysidStore.get();
      const seen = new Set<number>();
      const now = performance.now();

      for (const v of snap.vehicles as VehicleState[]) {
        if (!v.hasPosition) continue;
        seen.add(v.sysid);
        const isSel = v.sysid === selected;
        let motion = motions.get(v.sysid);
        if (!motion) {
          motions.set(v.sysid, (motion = new Motion()));
          motion.setRate(playbackRate(), now);
        }
        motion.update(v, now);
        let tb = bearings.get(v.sysid);
        if (!tb) bearings.set(v.sysid, (tb = new TargetBearing()));
        tb.update(v, motion.at(now), now);
        latest.set(v.sysid, v);
        const color = !v.connected ? "#888888" : isSel ? "#ff2020" : "#ffd000";
        let m = markers.get(v.sysid);
        if (!m || m.cls !== v.vehicleClass + color) {
          m?.marker.remove();
          const el = doc.createElement("div");
          el.className = "map-vehicle";
          el.innerHTML = `<div class="map-nav-line heading"></div><div class="map-nav-line target"></div>${vehicleSvg(v.vehicleClass, color)}`;
          const sysid = v.sysid;
          el.title = t`System ${sysid}`;
          el.onclick = () => selectedSysidStore.set(v.sysid);
          const marker = new Marker({ element: el, rotationAlignment: "map" }).setLngLat([v.lon, v.lat]).addTo(map);
          m = { marker, el, target: el.querySelector<HTMLDivElement>(".map-nav-line.target")!, cls: v.vehicleClass + color, shown: "" };
          markers.set(v.sysid, m);
        }

        if (v.home) {
          let h: Marker | undefined = homes.get(v.sysid);
          if (!h) {
            const el = doc.createElement("div");
            el.className = "map-home";
            el.textContent = "H";
            const sysid = v.sysid;
            el.title = t`Home (system ${sysid})`;
            h = new Marker({ element: el }).setLngLat([v.home.lon, v.home.lat]).addTo(map);
            homes.set(v.sysid, h);
          }
          h.setLngLat([v.home.lon, v.home.lat]);
        }

        // Follow keeps it centered from then on (place()).
        if (isSel && !placingRef.current && firstFix.pending && firstFix.take()) map.jumpTo({ center: [v.lon, v.lat], zoom: Math.max(map.getZoom(), 15) });
      }
      for (const [id, m] of markers) {
        if (!seen.has(id)) {
          m.marker.remove();
          markers.delete(id);
          motions.delete(id);
          bearings.delete(id);
          latest.delete(id);
          homes.get(id)?.remove();
          homes.delete(id);
        }
      }
      firstFix.snapshot(snap.vehicles.length);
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

    /** Every frame: each vehicle (its heading and target-bearing lines with it) and Follow's
     *  center at the smoothed pose, so they move together between telemetry messages. */
    const place = (now: number) => {
      const selected = selectedSysidStore.get();
      let follow = "";
      for (const [sysid, m] of markers) {
        const v = latest.get(sysid);
        const pose = motions.get(sysid)?.at(now);
        if (!v || !pose) continue;
        const at = `${pose.lon},${pose.lat},${pose.yaw}`;
        const bearing = v.armed && v.wpDist > 0 ? bearings.get(sysid)?.at(pose, now) : null;
        const shown = `${at},${bearing ?? ""}`;
        if (shown !== m.shown) {
          m.shown = shown;
          m.marker.setLngLat([pose.lon, pose.lat]).setRotation(pose.yaw);
          // The marker is turned to the heading: the bearing line is turned by the rest.
          m.target.style.display = bearing == null ? "none" : "";
          if (bearing != null) m.target.style.transform = `rotate(${bearing - pose.yaw}deg)`;
        }
        if (sysid === selected && followRef.current && !placingRef.current && !firstFix.pending) {
          follow = at;
          if (at !== centered) map.setCenter([pose.lon, pose.lat]);
        }
      }
      centered = follow;
    };

    const frame = () => {
      raf = requestAnimationFrame(frame);
      if (dirty) {
        dirty = false;
        update();
      }
      place(performance.now());
      pushTrack();
    };
    raf = requestAnimationFrame(frame);
    const unsubs = [
      snapshotStore.subscribe(() => (dirty = true)),
      selectedSysidStore.subscribe(() => (dirty = true)),
      // A log played fast carries the vehicles on at its pace; paused, they stay where drawn.
      tlogStore.subscribe(() => {
        const now = performance.now();
        for (const m of motions.values()) m.setRate(playbackRate(), now);
      }),
    ];

    return () => {
      cancelAnimationFrame(raf);
      unsubs.forEach((u) => u());
      unsubLists.forEach((u) => u());
      subs.forEach((s) => s.unsubscribe());
      cancelTrack();
      markers.forEach((m) => m.marker.remove());
      homes.forEach((h) => h.remove());
      if (map.getLayer("track")) map.removeLayer("track");
      if (map.getSource("track")) map.removeSource("track");
      overlayLayer.remove();
      unsubMeasure();
      measure.remove();
      measureRef.current = null;
      guidedOverlay.remove();
      adsbOverlay.remove();
      pluginOverlay.remove();
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [map, followKey]);

  const centerOnVehicle = () => {
    const v = snapshotStore.get().vehicles.find((x) => x.sysid === selectedSysidStore.get());
    if (v?.hasPosition) mapRef.current?.easeTo({ center: [v.lon, v.lat], zoom: Math.max(mapRef.current.getZoom(), 16) });
  };

  return (
    <>
      <MapControls
        map={mapInstance}
        typeKey={typeKey}
        tools={
          <>
            {chrome.tools}
            <ClearTrackTool />
            <SimStartTool {...chrome.simStart} />
          </>
        }
        layersTop={chrome.layersTop}
        view={
          <>
            {chrome.view}
            <ViewButton
              label={t({ message: "Follow", context: "map button: follow the vehicle" })}
              title={t`Follow: keep the selected vehicle centered (dragging the map stops it)`}
              icon={<IconFollow />}
              active={follow}
              onClick={() => setFollow(!follow)}
            />
            <ViewButton
              label={t({ message: "Center", context: "map button: center on the vehicle" })}
              title={t`Center on the selected vehicle`}
              icon={<IconCenter />}
              onClick={centerOnVehicle}
            />
          </>
        }
        layers={
          <>
            <LayersSection title={t`On vehicle`}>
              <DataLayerToggles defs={VEHICLE_LAYERS} hidden={layers.hidden} onToggle={layers.toggle} />
            </LayersSection>
            <LayersSection title={t({ message: "Plan", context: "map layers: the mission plan being edited" })}>
              <DataLayerToggles defs={PLAN_LAYERS} hidden={layers.hidden} onToggle={layers.toggle} />
            </LayersSection>
            <LayersSection title={t`On this map`}>
              <DataLayerToggles defs={FLIGHT_LAYERS} hidden={layers.hidden} onToggle={layers.toggle} options={TRACK_OPTION} />
              {/* The same setting as LAYOUT > ADS-B traffic's "Display on Flight Map" (every Flight Map). */}
              <LayerToggle
                label={t`ADS-B traffic`}
                checked={adsb.show}
                onChange={(show) => setAdsb({ show })}
                title={t`Aircraft from the vehicles' ADS-B receivers, on every Flight Map (more in SETTINGS > ADS-B traffic)`}
              />
            </LayersSection>
          </>
        }
        besideView={<WindIndicator />}
      >
        <ListsLegend state={lists} />
      </MapControls>
      <CursorReadout map={mapInstance} pos={cursor} decimals={6} />
      {menu && (
        <FlightMenu
          menu={menu}
          container={map.getContainer()}
          measure={measureRef.current}
          measuring={measuring}
          onAskAlt={setAskAlt}
          onJump={() => setJumpOpen(true)}
          onEditPlan={chrome.onEditPlan}
          onClose={() => setMenu(null)}
        />
      )}
      {jumpOpen && (
        <JumpToDialog
          doc={doc}
          onJump={(target) => {
            setSetting(followKey, false); // or following the vehicle would move the map back
            firstFix.cancel(); // nor its first position, when it gets one
            if (mapRef.current) jumpMap(mapRef.current, target);
          }}
          onClose={() => setJumpOpen(false)}
          returnFocus={() => mapRef.current?.getCanvas()}
        />
      )}
      {askAlt && <FlyToAltDialog point={askAlt} doc={doc} onClose={() => setAskAlt(null)} />}
    </>
  );
}
