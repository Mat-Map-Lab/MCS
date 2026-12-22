// The "Terrain" overlay (overlay menu, overlaySetting.ts): the ground colored from the lowest to
// the highest point in view, with hill shading, over any map type (as Mission Planner's terrain
// heatmap). Rust draws elevation tiles from the terrain chosen for the maps (SRTM or the AWS
// Terrain Tiles, core/terrainSource.ts; mcs_map::terrain_heatmap, Terrarium PNG); MapLibre colors
// (`color-relief`) and shades (`hillshade`) them on the GPU. Its credit names every dataset it
// may draw (mapsTerrainAttribution), and changes with the setting.
//
// The color scale is the color-relief layer's ramp. Once the map stops moving, the view's
// range is asked of Rust (a grid of samples, `terrain_range`) and the ramp replaced, which only
// rebuilds a tiny texture: panning and zooming never draw or fetch a tile again for it. A legend
// (bottom right) shows the scale in the user's altitude unit.
//
// Added to a map the first time the overlay is shown on it; hidden, its tiles are not loaded.
import { t } from "@lingui/core/macro";
import type { ExpressionSpecification, IControl, Map as MlMap, RasterDEMSourceSpecification } from "maplibre-gl";
import { RasterTileSource } from "maplibre-gl";
import { api } from "../../core/api";
import { dataDirStore } from "../../core/dataDir";
import { mapsTerrainAttribution, terrainStore } from "../../core/terrainSource";
import { formatQ, subscribeUnits } from "../../core/units";
import { RADAR_BEFORE, tileUrl } from "./mapTypes";

/** Rust's `terrain_heatmap::LAYER`, MIN_LEVEL, MAX_LEVEL and NO_DATA. */
export const TERRAIN_LAYER = "TerrainHeatmap";
export const TERRAIN_MIN_LEVEL = 9;
export const TERRAIN_MAX_LEVEL = 14;
const NO_DATA = -12000;

const RELIEF = "terrain-relief";
const SHADE = "terrain-shade";
/** Wait this long after the map stops before asking for the view's range. */
const SETTLE_MS = 150;
/** While terrain in view downloads, ask again this often (tiles reload when it arrives). */
const DOWNLOAD_POLL_MS = 1500;
/** The flattest view still spreads the colors over this many meters. */
const MIN_SPAN_M = 10;

/** Low (purple) to high (red), as Mission Planner's heatmap. Map data colors, not UI chrome:
 *  the same in every theme. */
export const TERRAIN_COLORS = ["#5a2d8c", "#3a4fc4", "#2b9ad6", "#33b97c", "#bfd24a", "#f0a133", "#d7301f"];

export interface TerrainScale {
  min: number;
  max: number;
}

/** The color ramp for ground from `min` to `max` m: lowest color below `min`, highest above
 *  `max`, and transparent where Rust knows no terrain (NO_DATA, far below any ground). */
export function reliefRamp(scale: TerrainScale): ExpressionSpecification {
  const min = Math.max(scale.min, NO_DATA + 100);
  const max = Math.max(scale.max, min + MIN_SPAN_M);
  const stops = TERRAIN_COLORS.flatMap((c, i) => [min + ((max - min) * i) / (TERRAIN_COLORS.length - 1), c]);
  return ["interpolate", ["linear"], ["elevation"], NO_DATA + 1, "rgba(0,0,0,0)", NO_DATA + 2, TERRAIN_COLORS[0], ...stops] as ExpressionSpecification;
}

/** Before the first range is known. */
const START_SCALE: TerrainScale = { min: 0, max: 3000 };

/** The tile level a map shows (as under its +/- buttons; tileZoom in baseMap). */
const levelOf = (map: MlMap) => Math.floor(map.getZoom() + 1);

/** What the legend says. */
export type LegendState = { kind: "zoomIn" } | { kind: "scale"; scale: TerrainScale; downloading: boolean } | { kind: "none"; downloading: boolean };

/** The legend's text: the scale's ends in the altitude unit, or why there is none. */
export function legendText(s: LegendState): { low: string; high: string; note: string } {
  const level = TERRAIN_MIN_LEVEL;
  if (s.kind === "zoomIn") return { low: "", high: "", note: t`Terrain: zoom in to level ${level}` };
  if (s.kind === "none") return { low: "", high: "", note: s.downloading ? t`Terrain: downloading…` : t`Terrain: no data here` };
  return { low: formatQ("alt", s.scale.min, 0), high: formatQ("alt", s.scale.max, 0), note: s.downloading ? t`downloading…` : "" };
}

/** The legend under the map's bottom-right corner: the color bar with its lowest and highest
 *  ground. Fixed width, so it never jumps as the numbers change. */
class TerrainLegend implements IControl {
  private el = document.createElement("div");
  private low = document.createElement("span");
  private high = document.createElement("span");
  private note = document.createElement("div");
  private bar = document.createElement("div");
  private state: LegendState = { kind: "none", downloading: false };
  private unsubUnits = () => {};

  onAdd(): HTMLElement {
    this.el.className = "maplibregl-ctrl map-terrain-legend";
    this.el.title = t`Terrain colors: the lowest to the highest ground in view (SRTM, above mean sea level). The scale changes when the map stops moving.`;
    this.bar.className = "map-terrain-legend-bar";
    this.bar.style.background = `linear-gradient(to right, ${TERRAIN_COLORS.join(", ")})`;
    const labels = document.createElement("div");
    labels.className = "map-terrain-legend-labels";
    labels.append(this.low, this.high);
    this.note.className = "map-terrain-legend-note";
    this.el.append(this.bar, labels, this.note);
    this.unsubUnits = subscribeUnits(() => this.render());
    this.render();
    return this.el;
  }

  onRemove(): void {
    this.unsubUnits();
    this.el.remove();
  }

  show(s: LegendState) {
    this.state = s;
    this.render();
  }

  private render() {
    const text = legendText(this.state);
    this.low.textContent = text.low;
    this.high.textContent = text.high;
    this.note.textContent = text.note;
    const scale = this.state.kind === "scale";
    this.bar.style.visibility = scale ? "visible" : "hidden";
    this.note.style.display = text.note ? "" : "none";
  }
}

/** The Terrain overlay of one map. */
class TerrainOverlay {
  private shown = false;
  private opacity = 0.6;
  private scale: TerrainScale | null = null;
  private generation = 0;
  /** Bumped to load the tiles again (terrain arrived, back online, another data folder). */
  private reload = 0;
  private tileKey = dataDirStore.get().tileKey;
  private busy = false;
  private again = false;
  private settle: number | undefined;
  private poll: number | undefined;
  private readonly legend = new TerrainLegend();
  private readonly unsubDataDir: () => void;
  private readonly unsubTerrain: () => void;
  private attribution = mapsTerrainAttribution(terrainStore.get());

  constructor(private readonly map: MlMap) {
    // Another data folder (SYSTEM > Settings): its terrain, and its range.
    this.unsubDataDir = dataDirStore.subscribe(() => {
      const key = dataDirStore.get().tileKey;
      if (key === this.tileKey) return;
      this.tileKey = key;
      this.reloadTiles();
    });
    // Another terrain source (the same page): its tiles, its range and its credit.
    this.unsubTerrain = terrainStore.subscribe(() => this.terrainChanged());
    map.on("remove", () => {
      this.unsubDataDir();
      this.unsubTerrain();
      this.stop();
    });
  }

  private terrainChanged() {
    const attribution = mapsTerrainAttribution(terrainStore.get());
    if (attribution === this.attribution || !this.map.getSource(TERRAIN_LAYER)) {
      this.attribution = attribution;
      this.reloadTiles();
      return;
    }
    // A source's credit is fixed when it is added: add it again with the new one.
    this.attribution = attribution;
    this.reload++;
    const shown = this.shown;
    if (shown) this.set(null);
    for (const id of [RELIEF, SHADE]) if (this.map.getLayer(id)) this.map.removeLayer(id);
    this.map.removeSource(TERRAIN_LAYER);
    if (shown) this.set(this.opacity);
  }

  /** Show the overlay at `opacity` (0.1 … 1), or hide it (null). */
  set(opacity: number | null) {
    if (opacity === null) {
      if (!this.shown) return;
      this.shown = false;
      this.stop();
      for (const id of [RELIEF, SHADE]) if (this.map.getLayer(id)) this.map.setLayoutProperty(id, "visibility", "none");
      this.map.removeControl(this.legend);
      return;
    }
    this.opacity = opacity;
    this.addLayers();
    this.map.setPaintProperty(RELIEF, "color-relief-opacity", opacity);
    this.map.setPaintProperty(SHADE, "hillshade-shadow-color", `rgba(0,0,0,${(0.7 * opacity).toFixed(3)})`);
    this.map.setPaintProperty(SHADE, "hillshade-highlight-color", `rgba(255,255,255,${(0.4 * opacity).toFixed(3)})`);
    if (this.shown) return;
    this.shown = true;
    for (const id of [RELIEF, SHADE]) this.map.setLayoutProperty(id, "visibility", "visible");
    this.map.addControl(this.legend, "bottom-right");
    this.map.on("moveend", this.onMoveEnd);
    this.ask();
  }

  /** Going online: missing terrain can download now. */
  reloadTiles() {
    this.reload++;
    const src = this.map.getSource(TERRAIN_LAYER);
    if (src instanceof RasterTileSource) src.setTiles([tileUrl(TERRAIN_LAYER, this.tileKey, this.reload)]);
    if (this.shown) this.ask();
  }

  private addLayers() {
    if (this.map.getSource(TERRAIN_LAYER)) return;
    const source: RasterDEMSourceSpecification = {
      type: "raster-dem",
      tiles: [tileUrl(TERRAIN_LAYER, this.tileKey, this.reload)],
      tileSize: 256,
      encoding: "terrarium",
      minzoom: TERRAIN_MIN_LEVEL,
      maxzoom: TERRAIN_MAX_LEVEL,
      attribution: this.attribution,
    };
    this.map.addSource(TERRAIN_LAYER, source);
    // Over the imagery and the chart, under Google's hybrid labels, radar and MCS's own drawing.
    this.map.addLayer(
      {
        id: RELIEF,
        type: "color-relief",
        source: TERRAIN_LAYER,
        layout: { visibility: "none" },
        paint: { "color-relief-color": reliefRamp(this.scale ?? START_SCALE), "color-relief-opacity": this.opacity },
      },
      RADAR_BEFORE,
    );
    this.map.addLayer(
      {
        id: SHADE,
        type: "hillshade",
        source: TERRAIN_LAYER,
        layout: { visibility: "none" },
        paint: { "hillshade-exaggeration": 0.6, "hillshade-accent-color": "rgba(0,0,0,0)" },
      },
      RADAR_BEFORE,
    );
  }

  private readonly onMoveEnd = () => {
    window.clearTimeout(this.settle);
    this.settle = window.setTimeout(this.ask, SETTLE_MS);
  };

  /** Ask for the view's range (one request at a time; the view when it answers is asked next). */
  private readonly ask = () => {
    window.clearTimeout(this.poll);
    if (!this.shown) return;
    if (this.busy) {
      this.again = true;
      return;
    }
    const level = levelOf(this.map);
    if (level < TERRAIN_MIN_LEVEL) {
      this.legend.show({ kind: "zoomIn" });
      return;
    }
    const b = this.map.getBounds();
    this.busy = true;
    api
      .terrainRange(b.getWest(), b.getSouth(), b.getEast(), b.getNorth(), Math.min(level, TERRAIN_MAX_LEVEL))
      .then((r) => {
        if (!this.shown) return;
        if (r.generation !== this.generation) {
          this.generation = r.generation;
          this.reloadTiles(); // terrain arrived
        }
        if (r.min !== null && r.max !== null) {
          this.scale = { min: r.min, max: r.max };
          if (this.map.getLayer(RELIEF)) this.map.setPaintProperty(RELIEF, "color-relief-color", reliefRamp(this.scale));
          this.legend.show({ kind: "scale", scale: this.scale, downloading: r.downloading });
        } else {
          this.legend.show({ kind: "none", downloading: r.downloading });
        }
        if (r.downloading) this.poll = window.setTimeout(this.ask, DOWNLOAD_POLL_MS);
      })
      .catch(() => {})
      .finally(() => {
        this.busy = false;
        if (this.again) {
          this.again = false;
          this.ask();
        }
      });
  };

  private stop() {
    this.map.off("moveend", this.onMoveEnd);
    window.clearTimeout(this.settle);
    window.clearTimeout(this.poll);
    this.again = false;
  }
}

const overlays = new WeakMap<MlMap, TerrainOverlay>();

/** Show the Terrain overlay on a map at `opacity`, or hide it (null). Call when its style is
 *  ready (onStyleReady). */
export function syncTerrainOverlay(map: MlMap, opacity: number | null) {
  let o = overlays.get(map);
  if (!o) {
    if (opacity === null) return; // never shown on this map: nothing to hide
    o = new TerrainOverlay(map);
    overlays.set(map, o);
  }
  o.set(opacity);
}

/** Going online: load the terrain tiles of every map showing it again. */
export function reloadTerrainOverlay(map: MlMap) {
  overlays.get(map)?.reloadTiles();
}
