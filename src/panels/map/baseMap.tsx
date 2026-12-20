// Shared map setup for every map in MCS (DATA, PLAN, SIMULATION): same tile layers, controls,
// the view slot MapControls.tsx fills, map-type switching (incl. the FAA VFR sectional and its out-of-date advisory), the overlay menu
// (terrain, the sectional, IEM / NOAA weather radar, the user's overlay servers; overlaySetting.ts,
// terrain in terrainOverlay.ts, loops in loopOverlay.ts) and per-map saved view.
import { ensureMaplibreCss } from "./maplibreSetup"; // first: also MapLibre's CSS
import { useEffect, useMemo, useState } from "react";
import type { ChartStatus } from "../../core/types";
import { createStore, useStore } from "../../core/store";
import { onStyleReady, trackStyleReady } from "./styleReady";
import { enableDragWrap } from "./dragWrap";
import { AttributionControl, type IControl, Map as MlMap, NavigationControl, RasterTileSource, ScaleControl } from "maplibre-gl";
import { api } from "../../core/api";
import { dataDirStore } from "../../core/dataDir";
import { backOnlineStore, followNetOverview, netOverviewStore, networkStore } from "../../core/network";
import { terrainStore } from "../../core/terrainSource";
import { cachedOnly, mapData } from "./cachedOnly";
import { NOT_IN_DEMO, WEB } from "../../core/platform";
import { TERRAIN_ATTRIBUTION } from "../../web/terrain";
import { getSetting, isSettingSaved, setSetting, useSetting } from "../../core/settings";
import { startupMark } from "../../core/startup";
import {
  COMMERCIAL_LAYERS,
  CUSTOM_LAYER_BEFORE,
  MAP_TYPES,
  RADAR_BEFORE,
  SECTIONAL_LAYER,
  SECTIONAL_TYPE,
  allLayers,
  buildStyle,
  layerSource,
  kindsOf,
  mapTypeOf,
  notInDemoMapTypes,
  shownMapTypes,
  KIND_SOURCE_KEY,
  tileUrl,
  typeForKind,
  visibleLayers,
} from "./mapTypes";
import { CUSTOM_PREFIX, customServersStore } from "./customTiles";
import { applyCommercialTiles, commercialReloadStore, tilePolicyStore } from "./tilePolicy";
import {
  type OverlayDef,
  OVERLAY_KEY,
  type OverlaySetting,
  defaultOverlay,
  normOverlay,
  notInDemoOverlays,
  opacityOf,
  overlayDefs,
  overlayOf,
} from "./overlaySetting";
import {
  fmtZulu,
  loopAdvice,
  loopPlayStore,
  loopStore,
  refreshLoop,
  setLoopFrame,
  setLoopPlaying,
  showLoopFrame,
  shownFrame,
  syncLoopLayers,
  useLoopFeed,
} from "./loopOverlay";
import { reloadTerrainOverlay, syncTerrainOverlay } from "./terrainOverlay";

interface View {
  center: [number, number];
  zoom: number;
}

/** A map's zoom as a tile level: the number Mission Planner shows and MPDataFetcher packages
 *  ("level 18"). MapLibre counts 512 px tiles and our tiles are 256 px, so it is MapLibre's + 1. */
export const tileZoom = (mapZoom: number) => mapZoom + 1;

/** An empty box in the bottom-left stack (scale above it, attribution below) that CursorReadout
 *  fills with the ground and coordinates boxes, so the stack never overlaps however tall the
 *  attribution wraps. */
class CursorSlotControl implements IControl {
  readonly el = document.createElement("div");
  onAdd(): HTMLElement {
    this.el.className = "maplibregl-ctrl map-cursor-slot";
    return this.el;
  }
  onRemove(): void {
    this.el.remove();
  }
}
const cursorSlots = new WeakMap<MlMap, HTMLElement>();
/** Where a map's CursorReadout goes (see CursorSlotControl). */
export const cursorSlotOf = (map: MlMap | null) => (map ? (cursorSlots.get(map) ?? null) : null);

/** An empty box in the top-right stack, under zoom and the compass, that MapControls fills with
 *  the map's view buttons and its Layers button (the same column on every map, 2D and 3D). */
class SlotControl implements IControl {
  readonly el = document.createElement("div");
  constructor(private readonly cls: string) {}
  onAdd(): HTMLElement {
    this.el.className = `maplibregl-ctrl ${this.cls}`;
    return this.el;
  }
  onRemove(): void {
    this.el.remove();
  }
}
const viewSlots = new WeakMap<MlMap, HTMLElement>();
const noteSlots = new WeakMap<MlMap, HTMLElement>();
/** Adds a map's view slot, and its note slot bottom right (under the terrain overlay's scale,
 *  added later) for the "cached only" note (createBaseMap does; the 3D map calls it itself). */
export function addViewSlot(map: MlMap) {
  const slot = new SlotControl("map-view-slot");
  map.addControl(slot, "top-right");
  viewSlots.set(map, slot.el);
  const note = new SlotControl("map-note-slot");
  map.addControl(note, "bottom-right");
  noteSlots.set(map, note.el);
}
/** Where a map's view buttons go (see addViewSlot). */
export const viewSlotOf = (map: MlMap | null) => (map ? (viewSlots.get(map) ?? null) : null);
/** Where a map's bottom-right notes go (see addViewSlot). */
export const noteSlotOf = (map: MlMap | null) => (map ? (noteSlots.get(map) ?? null) : null);

/** The zoom level under the +/- buttons; updated straight in the DOM (no React) while zooming. */
class ZoomLevelControl implements IControl {
  private el: HTMLDivElement | null = null;
  private map: MlMap | null = null;
  private readonly update = () => {
    if (this.el && this.map) this.el.textContent = tileZoom(this.map.getZoom()).toFixed(1);
  };
  onAdd(map: MlMap): HTMLElement {
    this.map = map;
    const el = (this.el = document.createElement("div"));
    el.className = "maplibregl-ctrl maplibregl-ctrl-group map-zoom-level";
    el.title = "Zoom level (as Mission Planner and MPDataFetcher count it)";
    map.on("zoom", this.update);
    this.update();
    return el;
  }
  onRemove(): void {
    this.map?.off("zoom", this.update);
    this.el?.remove();
    this.el = this.map = null;
  }
}

export const MAP_TYPE_KEY = "map.type";

/** Fresh install: over the former Meigs Field, Chicago (lon, lat; the user's chosen center). */
const MEIGS_VIEW: View = { center: [-87.6084718, 41.8593747], zoom: 14 };

/** A usable map position: finite, on the map, and not "Null Island" (0,0 is what an autopilot
 *  reports before it has a position, so a view there is a leftover of following one). */
export function isRealPlace(lat: number, lon: number): boolean {
  if (!Number.isFinite(lat) || !Number.isFinite(lon) || Math.abs(lat) > 90) return false;
  const w = ((((lon + 180) % 360) + 360) % 360) - 180; // the map can report lon beyond ±180 after panning around
  return Math.abs(lat) > 0.001 || Math.abs(w) > 0.001;
}

const isValidView = (v: View | null | undefined): v is View =>
  !!v && Array.isArray(v.center) && isRealPlace(v.center[1], v.center[0]) && Number.isFinite(v.zoom);

/** Where a map starts when it has no (valid) saved view: the last SITL start location, else
 *  Meigs Field. */
export function defaultView(): View {
  // Only a location the user really set (SIMULATION reads the options with Meigs as its default).
  const sim = isSettingSaved("sim.options") ? getSetting<{ homeLat?: number; homeLon?: number } | null>("sim.options", null) : null;
  if (sim && typeof sim.homeLat === "number" && typeof sim.homeLon === "number" && isRealPlace(sim.homeLat, sim.homeLon)) {
    return { center: [sim.homeLon, sim.homeLat], zoom: 15 };
  }
  return MEIGS_VIEW;
}

/** Create a map in `container`. `viewKey` names the setting its center/zoom is saved under
 *  (`startViewKey`: where it starts if that has none, e.g. a new copy of a map starts where the
 *  first one is); `typeKey` the setting for its map type (default: shared by all maps). */
export function createBaseMap(container: HTMLElement, viewKey: string, opts: { typeKey?: string; startViewKey?: string } = {}): MlMap {
  const saved = getSetting<View | null>(viewKey, null);
  const start = opts.startViewKey ? getSetting<View | null>(opts.startViewKey, null) : null;
  const view = isValidView(saved) ? saved : isValidView(start) ? start : defaultView();
  const tileKey = dataDirStore.get().tileKey;
  ensureMaplibreCss(container.ownerDocument);
  const map = new MlMap({
    container,
    style: buildStyle(getSetting(opts.typeKey ?? MAP_TYPE_KEY, getSetting(MAP_TYPE_KEY, MAP_TYPES[0].id)), tileKey),
    center: view.center,
    zoom: view.zoom,
    maxZoom: 21,
    attributionControl: false, // added below, bottom-left
    fadeDuration: 0,
  });
  trackStyleReady(map); // first, so onStyleReady sees the map as ready before other load handlers run
  map.once("load", () => startupMark("ui:map-ready")); // startup timeline: the first map is drawn
  map.addControl(new NavigationControl({ visualizePitch: false }), "top-right");
  map.addControl(new ZoomLevelControl(), "top-right");
  addViewSlot(map);
  // Bottom-left, bottom up (MapLibre stacks each later bottom control above the earlier ones):
  // each provider's attribution while its layer is visible (OpenStreetMap, EOX and the others
  // require it; always open), the cursor readout, the scale.
  // The web planner's ground heights (cursor readout) come from another terrain source: credited
  // on its maps.
  map.addControl(new AttributionControl({ compact: false, ...(WEB ? { customAttribution: TERRAIN_ATTRIBUTION } : {}) }), "bottom-left");
  const slot = new CursorSlotControl();
  map.addControl(slot, "bottom-left");
  cursorSlots.set(map, slot.el);
  map.addControl(new ScaleControl({ unit: "metric" }), "bottom-left");
  map.dragRotate.disable();
  map.touchZoomRotate.disableRotation();
  map.doubleClickZoom.disable(); // double-click is used for editing on the PLAN map
  // Panning past an edge: the cursor wraps to the other (Rust moves it; not in a browser).
  const stopDragWrap = WEB ? () => {} : enableDragWrap(map);
  map.on("moveend", () => {
    const c = map.getCenter();
    const v: View = { center: [c.lng, c.lat], zoom: map.getZoom() };
    if (isValidView(v)) setSetting<View>(viewKey, v);
  });
  // resize() clears the canvas and draws on the next frame, which flashes black on every resize
  // step; redraw() draws now, before the browser paints.
  const ro = new ResizeObserver(() => map.resize().redraw());
  ro.observe(container);
  const stopTiles = followTileChanges(map);
  map.on("remove", () => {
    ro.disconnect();
    stopDragWrap();
    stopTiles();
  });
  return map;
}

/** Keep a map's tile layers (the ones `buildStyle` made) pointed at the right tiles: another data
 *  folder, Google / Bing downloads turned on, tile servers added or removed, back online.
 *  `maxZoom`: the deepest level a tile server added later is loaded at (its own, if lower).
 *  Returns the unsubscribe. */
export function followTileChanges(map: MlMap, maxZoom?: number): () => void {
  let tileKey = dataDirStore.get().tileKey;
  // Another data folder (SYSTEM > Settings): reload every tile layer from it.
  const unsubDataDir = dataDirStore.subscribe(() => {
    const key = dataDirStore.get().tileKey;
    if (key === tileKey) return;
    tileKey = key;
    for (const name of allLayers()) {
      const src = map.getSource(name);
      if (src instanceof RasterTileSource) src.setTiles([tileUrl(name, key, reloadOf(name))]);
    }
  });
  // Google / Bing downloads turned on: ask again for the tiles that were missing.
  const unsubCommercial = commercialReloadStore.subscribe(() => {
    for (const name of COMMERCIAL_LAYERS) {
      const src = map.getSource(name);
      if (src instanceof RasterTileSource) src.setTiles([tileUrl(name, tileKey, reloadOf(name))]);
    }
  });
  // Tile servers added / removed on SYSTEM > Online services.
  const unsubCustom = customServersStore.subscribe(() => onStyleReady(map, () => syncCustomLayers(map, tileKey, maxZoom)));
  // Back online: load the chart again (new URL, so neither MapLibre nor the WebView reuses the
  // out-of-date tiles it has; the Rust side fetches stale ones again).
  const unsubChart = chartReloadStore.subscribe(() => {
    const src = map.getSource(SECTIONAL_LAYER);
    if (src instanceof RasterTileSource) src.setTiles([tileUrl(SECTIONAL_LAYER, tileKey, chartReloadStore.get())]);
    reloadTerrainOverlay(map); // missing terrain can download now
  });
  return () => {
    unsubDataDir();
    unsubChart();
    unsubCommercial();
    unsubCustom();
  };
}

/** The `r=` a layer's tile URL carries now (see tileUrl). */
function reloadOf(name: string): number {
  if (name === SECTIONAL_LAYER) return chartReloadStore.get();
  return COMMERCIAL_LAYERS.has(name) ? commercialReloadStore.get() : 0;
}

/** Add the sources / layers of newly added tile servers (hidden until chosen) and remove those
 *  of deleted ones. */
function syncCustomLayers(map: MlMap, tileKey: string, maxZoom?: number) {
  const wanted = new Set(allLayers());
  for (const l of map.getStyle().layers) {
    if (l.id.startsWith(CUSTOM_PREFIX) && !wanted.has(l.id)) {
      map.removeLayer(l.id);
      if (map.getSource(l.id)) map.removeSource(l.id);
    }
  }
  for (const name of wanted) {
    if (map.getSource(name)) continue;
    const src = layerSource(name, tileKey);
    if (maxZoom !== undefined) src.maxzoom = Math.min(src.maxzoom ?? maxZoom, maxZoom);
    map.addSource(name, src);
    map.addLayer({ id: name, type: "raster", source: name, layout: { visibility: "none" } }, CUSTOM_LAYER_BEFORE);
  }
}

/** Keep a map's tile layers in sync with the chosen map type and overlay (`typeKey`: its own type
 *  setting). */
export function useMapTypeSync(map: MlMap | null, typeKey = MAP_TYPE_KEY, overlayKey = OVERLAY_KEY) {
  const [mapType] = useSetting(typeKey, getSetting(MAP_TYPE_KEY, MAP_TYPES[0].id));
  const custom = useStore(customServersStore);
  const downloads = useStore(tilePolicyStore)?.commercialDownloads ?? false;
  const cached = useStore(dataDirStore).info?.mapLayers;
  const isChartType = mapTypeOf(mapType, shownMapTypes(custom, downloads, cached ?? [])).id === SECTIONAL_TYPE;
  const { setting, def } = useActiveOverlay(isChartType, overlayKey);
  const staticLayer = def?.kind === "static" ? def.layer : null;
  const opacity = def ? opacityOf(setting, def) : 1;
  useEffect(() => {
    if (!map) return;
    const apply = () => {
      const vis = visibleLayers(mapType, staticLayer, shownMapTypes(custom, downloads, cached ?? []));
      for (const name of allLayers(custom)) {
        if (map.getLayer(name)) map.setLayoutProperty(name, "visibility", vis.has(name) ? "visible" : "none");
      }
      // Laid over a map, an overlay is see-through; the chart as its own map type is solid.
      if (staticLayer && map.getLayer(staticLayer)) map.setPaintProperty(staticLayer, "raster-opacity", opacity);
      if (isChartType && map.getLayer(SECTIONAL_LAYER)) map.setPaintProperty(SECTIONAL_LAYER, "raster-opacity", 1);
    };
    // Not map.isStyleLoaded(): it is false while tiles download (see styleReady.ts).
    return onStyleReady(map, apply);
  }, [map, mapType, staticLayer, opacity, isChartType, custom, downloads, cached]);

  // The Terrain overlay (added to the map the first time it is shown).
  const terrainOpacity = def?.kind === "terrain" ? opacity : null;
  useEffect(() => {
    if (!map) return;
    return onStyleReady(map, () => syncTerrainOverlay(map, terrainOpacity));
  }, [map, terrainOpacity]);

  // A loop overlay: its frames on the map, the one shown at the overlay's opacity.
  const loopDef = def?.kind === "loop" ? def : null;
  useLoopFeed(loopDef);
  const frames = useLoopFrames(loopDef);
  const play = useStore(loopPlayStore);
  useEffect(() => {
    if (!map) return;
    return onStyleReady(map, () => syncLoopLayers(map, loopDef, frames, RADAR_BEFORE));
  }, [map, loopDef, frames]);
  useEffect(() => {
    if (!map || !loopDef) return;
    // The radars' hidden frames load only while the loop plays.
    const ahead = loopDef.preload === "always" || play.playing;
    return onStyleReady(map, () => showLoopFrame(map, loopDef.base, frames, shownFrame(play.index, frames.length), opacity, ahead));
  }, [map, loopDef, frames, play.index, play.playing, opacity]);
}

const NO_FRAMES: number[] = [];

/** A loop overlay's frames (none while they are another overlay's or not known yet). */
function useLoopFrames(def: OverlayDef | null): number[] {
  const loop = useStore(loopStore);
  return def && loop.key === def.id ? loop.frames : NO_FRAMES;
}

/** Bumped when the chart should be loaded again (going online); maps re-point their sectional
 *  source at a new URL and the advisory asks again. */
export const chartReloadStore = createStore(0);

// Back online (the desktop app, from any of the places that change the state): reload the chart on
// every map (see createBaseMap: out-of-date tiles fetched again) and ask for a loop overlay's
// newest frames.
if (!WEB) {
  backOnlineStore.subscribe(() => {
    chartReloadStore.update((n) => n + 1);
    void refreshLoop();
  });
}

/** The overlay laid over the maps now (null: none, or one no longer offered), with the setting
 *  and every entry of the menu. On the sectional map type the chart is already there (solid): no
 *  sectional overlay on it. `overlayKey`: the 2D maps share OVERLAY_KEY; a map with its own
 *  (the 3D Flight Map, Synthetic Vision) starts with none, a copy of it with its first copy's. */
function useActiveOverlay(isChartType: boolean, overlayKey: string): { setting: OverlaySetting; defs: OverlayDef[]; def: OverlayDef | null } {
  const base = overlayKey.split("@")[0];
  const [raw] = useSetting<OverlaySetting>(
    overlayKey,
    overlayKey === OVERLAY_KEY
      ? defaultOverlay()
      : base !== overlayKey
        ? getSetting<OverlaySetting>(base, { id: "none", opacity: {} })
        : { id: "none", opacity: {} },
  );
  const setting = useMemo(() => normOverlay(raw), [raw]);
  const custom = useStore(customServersStore);
  const defs = useMemo(() => overlayDefs(custom), [custom]);
  const def = overlayOf(setting.id, defs);
  return { setting, defs, def: def && !(isChartType && def.id === "sectional") ? def : null };
}

/** What the map menus need: the map types offered, the active one, the overlay. The type is
 *  shared by all maps unless `typeKey` gives a map its own (copies of the Flight Map); the overlay
 *  likewise with `overlayKey` (the 3D Flight Map and Synthetic Vision, each its own). */
function useMapLayerChoice(typeKey: string, overlayKey: string) {
  const [mapType, setMapTypeSetting] = useSetting(typeKey, getSetting(MAP_TYPE_KEY, MAP_TYPES[0].id));
  const [kindSource, setKindSource] = useSetting<Record<string, string>>(KIND_SOURCE_KEY, {});
  // The network state Rust owns (core/network.ts; the top bar and SYSTEM > Online services change
  // it). The web planner has none: always online.
  const net = useStore(networkStore);
  const online = net ? net.state !== "off" : true;
  const custom = useStore(customServersStore);
  const policy = useStore(tilePolicyStore);
  useEffect(() => {
    if (!tilePolicyStore.get()) applyCommercialTiles().catch(() => {});
  }, []);
  const commercialDownloads = policy?.commercialDownloads ?? false;
  const cached = useStore(dataDirStore).info?.mapLayers;
  // Google / Bing sources appear only with tiles in the cache or downloads on (shownMapTypes).
  const types = shownMapTypes(custom, commercialDownloads, cached ?? []);
  const active = mapTypeOf(mapType, types);
  const setMapType = (id: string) => {
    const t = mapTypeOf(id, types);
    setKindSource({ ...kindSource, [t.kind]: t.id });
    setMapTypeSetting(t.id);
  };
  const isChartType = active.id === SECTIONAL_TYPE;
  return { types, active, setMapType, kindSource, online, isChartType, ...useActiveOverlay(isChartType, overlayKey) };
}

/** The base map (kind + source) and the overlay with its opacity: the "Map" part of every map's
 *  Layers panel (MapControls.tsx). Notes and a loop's player are on the map itself (MapNotes). */
export function MapTypeControls({ typeKey = MAP_TYPE_KEY, overlayKey = OVERLAY_KEY }: { typeKey?: string; overlayKey?: string }) {
  const { types, active, setMapType, kindSource, isChartType, setting, defs, def } = useMapLayerChoice(typeKey, overlayKey);
  const sources = types.filter((t) => t.kind === active.kind);
  const setOverlay = (o: OverlaySetting) => setSetting<OverlaySetting>(overlayKey, o);
  const builtIn = defs.filter((d) => !d.id.startsWith("custom:"));
  const mine = defs.filter((d) => d.id.startsWith("custom:"));
  // The web demo lists Google / Bing (and Hybrid, theirs only) and the overlays it can't make,
  // greyed out: seen, never chosen.
  const demoTypes = notInDemoMapTypes();
  const offered = new Set(kindsOf(types).map((k) => k.id));
  const demoSources = demoTypes.filter((t) => t.kind === active.kind);
  const demoOverlays = notInDemoOverlays();
  return (
    <div className="layers-fields">
      <span className="layers-field-label">Map</span>
      <select
        value={active.kind}
        onChange={(e) => setMapType(typeForKind(e.target.value, active, types, kindSource).id)}
        title="Map type"
        aria-label="Map type"
      >
        {kindsOf([...types, ...demoTypes]).map((k) =>
          offered.has(k.id) ? (
            <option key={k.id} value={k.id}>
              {k.label}
            </option>
          ) : (
            <option key={k.id} value={k.id} disabled>
              {k.label} ({NOT_IN_DEMO})
            </option>
          ),
        )}
      </select>
      <span className="layers-field-label">Source</span>
      {/* Always there, so the rows after it never move. */}
      <select
        className="map-source"
        value={active.id}
        onChange={(e) => setMapType(e.target.value)}
        disabled={sources.length + demoSources.length < 2}
        title={
          sources.length < 2
            ? `Map source: ${active.source} (the only one for this map type${demoSources.length ? " in the web demo" : ""})`
            : `Map source: ${active.source}`
        }
        aria-label="Map source"
      >
        {sources.map((t) => (
          <option key={t.id} value={t.id}>
            {t.source}
          </option>
        ))}
        {demoSources.map((t) => (
          <option key={t.id} value={t.id} disabled>
            {t.source} ({NOT_IN_DEMO})
          </option>
        ))}
      </select>
      <span className="layers-field-label">Overlay</span>
      <select
        value={def?.id ?? "none"}
        onChange={(e) => setOverlay({ ...setting, id: e.target.value })}
        aria-label="Map overlay"
        title={def ? `Overlay: ${def.title}` : "Lay terrain colors, a chart, weather radar or one of your overlay servers over this map"}
      >
        <option value="none">No overlay</option>
        {builtIn.map((d) => (
          <option key={d.id} value={d.id} disabled={isChartType && d.id === "sectional"}>
            {d.label}
          </option>
        ))}
        {demoOverlays.map((d) => (
          <option key={d.id} value={d.id} disabled>
            {d.label} ({NOT_IN_DEMO})
          </option>
        ))}
        {mine.length > 0 && (
          <optgroup label="Your tile servers">
            {mine.map((d) => (
              <option key={d.id} value={d.id}>
                {d.label}
              </option>
            ))}
          </optgroup>
        )}
      </select>
      <span className="layers-field-label">Opacity</span>
      {/* Always there (disabled with no overlay), so the panel never changes height. */}
      <input
        type="range"
        min={0.1}
        max={1}
        step={0.05}
        value={def ? opacityOf(setting, def) : 1}
        disabled={!def}
        onChange={(e) => def && setOverlay({ ...setting, opacity: { ...setting.opacity, [def.id]: Number(e.target.value) } })}
        aria-label={def ? `${def.label} opacity` : "Overlay opacity"}
        title={def ? `How see-through ${def.label} is` : "Pick an overlay first"}
      />
    </div>
  );
}

/** On the map, under its tools (MapControls.tsx): the VFR chart edition, a loop overlay's age and
 *  its player. Kept in view, not in the Layers panel: a chart out of date
 *  or old radar is a caution the pilot must see. */
export function MapNotes({ typeKey = MAP_TYPE_KEY, overlayKey = OVERLAY_KEY }: { typeKey?: string; overlayKey?: string }) {
  const { online, isChartType, def } = useMapLayerChoice(typeKey, overlayKey);
  const chart = isChartType || def?.id === "sectional";
  const loop = def?.kind === "loop" ? def : null;
  if (!chart && !loop) return null;
  return (
    <div className="maptype-notes">
      {chart && <ChartAdvisory />}
      {loop && <LoopAdvisory def={loop} online={online} />}
      {loop && (
        <span className="map-loop" role="group" aria-label={`${loop.label} loop`}>
          <LoopControls def={loop} />
        </span>
      )}
    </div>
  );
}

/** Bottom right on the map (MapControls puts it in the note slot): the data on this map (base map,
 *  overlay) that can't be downloaded now, so shows only what is in the cache (cachedOnly.ts). */
export function CachedOnlyNote({ typeKey = MAP_TYPE_KEY, overlayKey = OVERLAY_KEY }: { typeKey?: string; overlayKey?: string }) {
  const { active, def } = useMapLayerChoice(typeKey, overlayKey);
  const status = useStore(networkStore);
  const overview = useStore(netOverviewStore);
  const policy = useStore(tilePolicyStore);
  const terrain = useStore(terrainStore);
  useEffect(followNetOverview, []);
  const cached = cachedOnly(mapData(active, def, terrain), status, overview, policy);
  if (cached.length === 0) return null;
  return (
    <span className="chart-advisory muted" title={`Only what is already in the cache is shown for:\n${cached.map((c) => `${c.name}: ${c.why}`).join("\n")}`}>
      {cached.map((c) => c.name).join(", ")}: cached only
    </span>
  );
}

/** Play / pause and the frame slider of a loop overlay, with the time of the frame shown. */
function LoopControls({ def }: { def: OverlayDef }) {
  const frames = useLoopFrames(def);
  const play = useStore(loopPlayStore);
  const none = frames.length === 0;
  const i = none ? 0 : shownFrame(play.index, frames.length);
  const minsAgo = none ? 0 : Math.round((frames[frames.length - 1] - frames[i]) / 60_000);
  const frameTitle = none
    ? "No frames yet"
    : `${def.label} as of ${fmtZulu(frames[i])}${minsAgo ? `, ${minsAgo} minutes before the latest frame` : " (the latest frame)"}`;
  return (
    <>
      <button
        className="loop-play"
        disabled={frames.length < 2}
        onClick={() => setLoopPlaying(!play.playing)}
        aria-label={play.playing ? "Pause the loop" : "Play the loop"}
        title={play.playing ? "Pause the loop" : `Play the last ${frames.length} frames of ${def.label}`}
      >
        {play.playing ? "❚❚" : "▶"}
      </button>
      <input
        type="range"
        className="loop-frames"
        min={0}
        max={Math.max(0, frames.length - 1)}
        step={1}
        value={i}
        disabled={none}
        onChange={(e) => setLoopFrame(Number(e.target.value))}
        aria-label="Loop frame"
        title={frameTitle}
      />
      <span className="loop-time" title={frameTitle}>
        {none ? "--:--Z" : fmtZulu(frames[i])}
      </span>
    </>
  );
}

/** How old a loop overlay's newest frame is (the time it shows, not when it was downloaded);
 *  radar: a caution when it is old. Updated every 15 s. */
function LoopAdvisory({ def, online }: { def: OverlayDef & { kind: "loop" }; online: boolean }) {
  const loop = useStore(loopStore);
  const [, tick] = useState(0);
  useEffect(() => {
    const t = setInterval(() => tick((n) => n + 1), 15_000);
    return () => clearInterval(t);
  }, []);
  const mine = loop.key === def.id;
  const a = loopAdvice(def, mine ? loop.latestMs : null, Date.now(), online, mine ? loop.refusedUntilMs : null);
  return (
    <span className={`chart-advisory ${a.caution ? "caution" : "muted"}`} title={a.detail}>
      {a.text}
    </span>
  );
}

const DAY_MS = 86_400_000;
const fmtDay = (day: number, withYear = true) =>
  new Date(day * DAY_MS).toLocaleDateString("en-GB", { day: "numeric", month: "short", ...(withYear ? { year: "numeric" } : {}), timeZone: "UTC" });

/** Which chart edition is on screen and until when it is valid, or a caution when it's out of
 *  date (charts are replaced every 56 days; cached tiles can be from an older edition when MCS
 *  is offline). Checked every 10 s while a sectional is shown. */
function ChartAdvisory() {
  const [s, setS] = useState<ChartStatus | null>(null);
  const reload = useStore(chartReloadStore);
  useEffect(() => {
    let live = true;
    const ask = () =>
      api
        .chartStatus()
        .then((x) => live && setS(x))
        .catch(() => {});
    // After a reload, give the maps a moment to fetch the chart again before asking.
    const first = setTimeout(ask, reload ? 3000 : 0);
    const t = setInterval(ask, 10_000);
    return () => {
      live = false;
      clearTimeout(first);
      clearInterval(t);
    };
  }, [reload]);
  if (!s) return null;
  const a = chartAdvice(s);
  if (!a)
    return (
      <span className="chart-advisory muted" title="No chart tiles shown yet: zoom in to level 8 or closer over the US">
        VFR chart: zoom in to see it
      </span>
    );
  return (
    <span className={`chart-advisory ${a.caution ? "caution" : "muted"}`} title={a.detail}>
      {a.text}
    </span>
  );
}

/** The chart edition shown: the older of what the cached tiles were fetched under and what the
 *  FAA service holds; null when neither is known yet. */
export function chartAdvice(s: ChartStatus): { text: string; detail: string; caution: boolean } | null {
  const editionOf = (day: number) => s.currentEditionDay + Math.floor((day - s.currentEditionDay) / s.cycleDays) * s.cycleDays;
  const fromTiles = s.oldestTileDay !== null ? editionOf(s.oldestTileDay) : null;
  const shown = fromTiles !== null && s.serviceEditionDay !== null ? Math.min(fromTiles, s.serviceEditionDay) : (fromTiles ?? s.serviceEditionDay);
  if (shown === null) return null;
  const expires = shown + s.cycleDays; // the next edition's first day
  const detail = `Edition ${fmtDay(shown)}, valid to ${fmtDay(expires - 1)}. Current edition: ${fmtDay(s.currentEditionDay)}.`;
  const late = s.today - expires;
  if (late >= 0) {
    return {
      caution: true,
      text: late === 0 ? "⚠ Caution: VFR chart expired today" : `⚠ Caution: VFR chart is ${late} day${late === 1 ? "" : "s"} out of date`,
      detail: `${detail} Go online to load the current edition.`,
    };
  }
  return { caution: false, text: `VFR chart ${fmtDay(shown)}, valid to ${fmtDay(expires - 1, false)}`, detail };
}
