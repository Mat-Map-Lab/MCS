// 3D terrain around the vehicle for the 3D Flight Map: Rust's
// Terrain3d tiles (within the view's radius of a point, terrainRadius.ts, 30 km unless the user
// chose another; re-centered as the vehicle flies), colored by a ramp the
// caller picks, with hill shading. The ground range
// within the circle comes from `terrain_range_around` and follows the vehicle. In the browser (web
// planner, demo) the AWS Terrain Tiles straight from their source instead, uncut, and the range
// from web/terrain.ts. Over it, so its height and slope show where it is featureless: contour
// lines (Rust's TerrainContours tiles, none in the browser) and a ground grid (terrainGrid.ts).
import type { GeoJSONSource, Map as MlMap, RasterDEMTileSource, RasterTileSource } from "maplibre-gl";
import { gridLayers, gridLines } from "./terrainGrid";
import { TILE_BASE, api } from "../../core/api";
import { dataDirStore } from "../../core/dataDir";
import { WEB } from "../../core/platform";
import { terrainStore } from "../../core/terrainSource";
import type { TerrainRange } from "../../core/types";
import { TERRAIN_ATTRIBUTION as WEB_TERRAIN_ATTRIBUTION, TERRAIN_TILES_TEMPLATE } from "../../web/terrain";
import { chartReloadStore } from "../map/baseMap";

/** Rust's terrain_heatmap::LAYER_3D and NO_DATA. */
export const LAYER_3D = "Terrain3d";
const NO_DATA = -12000;
/** A new terrain center once the vehicle is this far from the last, or a fifth of the radius if
 *  that is less (the terrain's edge stays well ahead with a small one). */
const REFOCUS_M = 3000;
export const refocusM = (radius: number) => Math.min(REFOCUS_M, radius / 5);
/** Ask for the color range this often while terrain downloads, */
const RANGE_POLL_MS = 2000;
/** and this often otherwise: tiles MapLibre asks for later (the camera turned toward a square not
 *  sampled yet) start downloads of their own, whose arrival (Rust's generation) replaces the plane
 *  drawn meanwhile. */
const RANGE_IDLE_MS = 10_000;
export const TERRAIN_ATTRIBUTION = "Terrain: NASA SRTM";

/** Ground heights still unknown (downloading, or none there): how long to wait before asking
 *  again after `tries` earlier tries, 3 s doubling up to a minute, for as long as any is unknown.
 *  Terrain arriving around the vehicle asks again at once (the range's generation). */
export function retryDelay(tries: number): number {
  return Math.min(3000 * 2 ** tries, 60_000);
}

/** Runs `task` now, and again after retryDelay for as long as it answers true (something is
 *  still unknown) or fails. `live()`: false once stopped (a reply then changes nothing). Returns
 *  the stop. */
export function retryWhile(task: (live: () => boolean) => Promise<boolean>): () => void {
  let stopped = false;
  let timer = 0;
  let tries = 0;
  const live = () => !stopped;
  const run = () =>
    void task(live)
      .catch(() => true)
      .then((again) => {
        if (again && !stopped) timer = window.setTimeout(run, retryDelay(tries++));
      });
  run();
  return () => {
    stopped = true;
    window.clearTimeout(timer);
  };
}

/** Hypsometric colors (as AntennaLOS): low green → tan → brown → white. Map data colors. */
const HYPSO = ["rgb(94,140,74)", "rgb(160,186,102)", "rgb(226,214,145)", "rgb(196,150,94)", "rgb(150,104,72)", "rgb(245,243,240)"];
const D2R = Math.PI / 180;
export const distM = (a: [number, number], b: [number, number]) => Math.hypot((a[0] - b[0]) * 111_320, (a[1] - b[1]) * 111_320 * Math.cos(a[0] * D2R));

/** Hypsometric ramp from the lowest to the highest ground; no-data samples transparent. */
export function reliefRamp(min: number, max: number): unknown[] {
  const hi = Math.max(max, min + 1);
  const ramp: unknown[] = ["interpolate", ["linear"], ["elevation"], NO_DATA + 1, "rgba(0,0,0,0)", min - 0.5, "rgba(0,0,0,0)"];
  HYPSO.forEach((c, i) => ramp.push(min + ((hi - min) * i) / (HYPSO.length - 1), c));
  return ramp;
}

/** The tiles' point and radius (m): `<lat>,<lon>,<radius>` (Rust's Radius3d::parse_focus). */
const focusPath = (focus: [number, number], radius: number) => `${focus[0].toFixed(4)},${focus[1].toFixed(4)},${Math.round(radius)}`;

/** The terrain within `radius` m of `focus`. `generation`: Rust's (terrain arrived); `reload`:
 *  ours (another folder, back online, another terrain setting): a new URL either way, so the
 *  tiles are asked for again. */
export function demUrl(focus: [number, number], radius: number, generation: number, reload: number): string {
  return `${TILE_BASE}/${LAYER_3D}/${focusPath(focus, radius)}/{z}/{x}/{y}?g=${generation}&r=${reload}`;
}

/** Contour tiles every `interval` m within `radius` of `focus` (Rust's terrain_contours.rs), as demUrl. */
export function contourUrl(focus: [number, number], radius: number, interval: number, generation: number, reload: number): string {
  return `${TILE_BASE}/${LAYER_CONTOURS}/${focusPath(focus, radius)}/${+interval.toFixed(4)}/{z}/{x}/{y}?g=${generation}&r=${reload}`;
}

export interface TerrainFollowerOptions {
  /** Read when the terrain is put on the map (after that the caller sets it). */
  exaggeration: () => number;
  /** How far from the vehicle the terrain reaches, m (terrainRadius.ts); read at the start,
   *  then the caller sets it (setRadius). */
  radius: () => number;
  /** The relief colors for a ground range; null leaves them as they are. */
  ramp: (r: TerrainRange) => unknown[] | null;
  onRange?: (r: TerrainRange) => void;
  /** Called once the terrain layers are on the map (add layers that go above them here). */
  onAdded?: () => void;
  /** Hill shading strength (0 = none). */
  shade?: number;
  /** Add the relief and shade layers below this layer. */
  before?: string;
}

/** Rust's terrain_contours::LAYER and its levels. */
export const LAYER_CONTOURS = "TerrainContours";
const CONTOURS_MIN_ZOOM = 11;
const CONTOURS_MAX_ZOOM = 18;
export const GRID = "grid";
export const CONTOURS = "contours";
/** The grid's layers (gridLayers, terrainGrid.ts: why they are made so). */
const GRID_LAYERS = gridLayers();

/** Keeps a map's terrain centered on the vehicle. */
export class TerrainFollower {
  range: TerrainRange | null = null;
  private focus: [number, number] | null = null;
  private generation = 0;
  private reload = 0;
  /** The newest range request: an older one's answer is for a center left behind. */
  private seq = 0;
  private timer = 0;
  /** Contour lines every this many m (null: none to draw yet, no ground range). */
  private interval: number | null = null;
  private contoursOn = true;
  private gridOn = true;
  private disposed = false;
  private unsubs: (() => void)[];
  private radius: number;

  constructor(
    private map: MlMap,
    private opts: TerrainFollowerOptions,
  ) {
    this.radius = opts.radius();
    let tileKey = dataDirStore.get().tileKey;
    this.unsubs = [
      dataDirStore.subscribe(() => {
        if (dataDirStore.get().tileKey === tileKey) return;
        tileKey = dataDirStore.get().tileKey;
        this.refresh();
      }),
      chartReloadStore.subscribe(() => this.refresh()),
      terrainStore.subscribe(() => this.refresh()),
    ];
  }

  /** The vehicle is here: load terrain around it (again once it is refocusM from the last center). */
  follow(lat: number, lon: number) {
    if (this.focus && distM([lat, lon], this.focus) <= refocusM(this.radius)) return;
    this.focus = [lat, lon];
    const map = this.map;
    const src = map.getSource(LAYER_3D) as RasterDEMTileSource | undefined;
    if (src) {
      this.repoint();
      (map.getSource(GRID) as GeoJSONSource | undefined)?.setData(gridLines(lat, lon, this.radius));
    } else {
      // In the browser there is no Rust to cut the terrain at its radius: the Terrain Tiles as they are
      // (all the way to the horizon), which the browser may read (web/terrain.ts).
      map.addSource(
        LAYER_3D,
        WEB
          ? { type: "raster-dem", tiles: [TERRAIN_TILES_TEMPLATE], tileSize: 256, encoding: "terrarium", maxzoom: 15, attribution: WEB_TERRAIN_ATTRIBUTION }
          : {
              type: "raster-dem",
              tiles: [this.url(this.focus)],
              tileSize: 256,
              encoding: "terrarium",
              minzoom: 8,
              maxzoom: 14,
              attribution: TERRAIN_ATTRIBUTION,
            },
      );
      map.addLayer({ id: "relief", type: "color-relief", source: LAYER_3D, paint: { "color-relief-color": reliefRamp(0, 1000) as never } }, this.opts.before);
      map.addLayer(
        {
          id: "shade",
          type: "hillshade",
          source: LAYER_3D,
          paint: { "hillshade-exaggeration": this.opts.shade ?? 0.4, "hillshade-accent-color": "rgba(0,0,0,0)" },
        },
        this.opts.before,
      );
      // Contours come from Rust (none in the browser); the grid is drawn here.
      if (!WEB) {
        map.addSource(LAYER_CONTOURS, {
          type: "raster",
          tiles: [this.contourUrl(this.focus)],
          tileSize: 256,
          minzoom: CONTOURS_MIN_ZOOM,
          maxzoom: CONTOURS_MAX_ZOOM,
          attribution: TERRAIN_ATTRIBUTION,
        });
        map.addLayer(
          { id: CONTOURS, type: "raster", source: LAYER_CONTOURS, layout: { visibility: this.contoursVisibility() }, paint: { "raster-fade-duration": 0 } },
          this.opts.before,
        );
      }
      // Its own tiles to level 23 (GeoJSON's default stops at 18), where the cockpit camera drapes.
      map.addSource(GRID, { type: "geojson", data: gridLines(lat, lon, this.radius), maxzoom: 23 });
      for (const l of GRID_LAYERS)
        map.addLayer(
          {
            id: l.id,
            type: "line",
            source: GRID,
            filter: ["all", ["==", ["get", "major"], l.major], [">=", ["zoom"], l.minLevel]],
            layout: { visibility: this.gridOn ? "visible" : "none" },
            paint: {
              "line-color": l.casing ? "#000000" : "#ffffff",
              "line-width": ["interpolate", ["linear"], ["zoom"], ...l.width.flat()],
              "line-opacity": l.opacity,
              ...(l.casing ? { "line-blur": 1 } : {}),
            } as never,
          },
          this.opts.before,
        );
      map.setTerrain({ source: LAYER_3D, exaggeration: this.opts.exaggeration() });
      this.opts.onAdded?.();
    }
    void this.askRange();
  }

  /** Colors again from the last range (the ramp's inputs changed). */
  recolor() {
    const ramp = this.range ? this.opts.ramp(this.range) : null;
    if (ramp && this.map.getLayer("relief")) this.map.setPaintProperty("relief", "color-relief-color", ramp as never);
  }

  /** Contour lines every `interval` m, or none (`null`, or `on` false). */
  setContours(on: boolean, interval: number | null) {
    const moved = interval !== this.interval;
    this.contoursOn = on;
    this.interval = interval;
    if (moved) this.repoint();
    if (this.map.getLayer(CONTOURS)) this.map.setLayoutProperty(CONTOURS, "visibility", this.contoursVisibility());
  }

  /** The terrain reaches this far now, m (the user changed it): its tiles, grid and range again
   *  around the same center. */
  setRadius(m: number) {
    if (m === this.radius) return;
    this.radius = m;
    if (!this.focus || this.disposed) return;
    this.repoint();
    (this.map.getSource(GRID) as GeoJSONSource | undefined)?.setData(gridLines(this.focus[0], this.focus[1], m));
    void this.askRange();
  }

  /** The ground grid on or off. */
  setGrid(on: boolean) {
    this.gridOn = on;
    for (const { id } of GRID_LAYERS) if (this.map.getLayer(id)) this.map.setLayoutProperty(id, "visibility", on ? "visible" : "none");
  }

  private contoursVisibility(): "visible" | "none" {
    return this.contoursOn && this.interval !== null ? "visible" : "none";
  }

  dispose() {
    this.disposed = true;
    window.clearTimeout(this.timer);
    for (const u of this.unsubs) u();
  }

  /** The terrain may be different where the vehicle is (another folder, back online, another
   *  terrain setting): its tiles and range again. */
  private refresh() {
    if (!this.focus || this.disposed) return;
    this.reload++;
    this.repoint();
    void this.askRange();
  }

  /** The terrain source at the current center's tiles (the browser's are the same everywhere). */
  private repoint() {
    if (WEB || !this.focus) return;
    (this.map.getSource(LAYER_3D) as RasterDEMTileSource | undefined)?.setTiles([this.url(this.focus)]);
    (this.map.getSource(LAYER_CONTOURS) as RasterTileSource | undefined)?.setTiles([this.contourUrl(this.focus)]);
  }

  private url(focus: [number, number]): string {
    return demUrl(focus, this.radius, this.generation, this.reload);
  }

  /** The contour tiles around `focus` (any interval until one is chosen: hidden meanwhile). */
  private contourUrl(focus: [number, number]): string {
    return contourUrl(focus, this.radius, this.interval ?? 10, this.generation, this.reload);
  }

  private async askRange() {
    window.clearTimeout(this.timer);
    const focus = this.focus;
    if (!focus || this.disposed) return;
    const seq = ++this.seq;
    const r = await api.terrainRangeAround(focus[0], focus[1], this.radius, 12).catch(() => null);
    if (!r || this.disposed || seq !== this.seq) return;
    this.range = r;
    this.opts.onRange?.(r);
    this.recolor();
    if (r.generation !== this.generation) {
      this.generation = r.generation;
      this.repoint();
    }
    // The browser's tiles come straight from their source: nothing to wait for between centers.
    if (r.downloading || !WEB) this.timer = window.setTimeout(() => void this.askRange(), r.downloading ? RANGE_POLL_MS : RANGE_IDLE_MS);
  }
}
