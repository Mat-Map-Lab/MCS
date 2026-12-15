// 3D terrain around the vehicle for the 3D Flight Map: Rust's
// Terrain3d tiles (within 30 km of a point, re-centered as the vehicle flies), colored by a ramp the
// caller picks, with hill shading. The ground range
// within the circle comes from `terrain_range_around` and follows the vehicle.
import type { Map as MlMap, RasterDEMTileSource } from "maplibre-gl";
import { TILE_BASE, api } from "../../core/api";
import type { TerrainRange } from "../../core/types";

/** Rust's terrain_heatmap::LAYER_3D and NO_DATA. */
export const LAYER_3D = "Terrain3d";
const NO_DATA = -12000;
/** A new terrain center once the vehicle is this far from the last (tiles reach 30 km). */
const REFOCUS_M = 3000;
/** Ask for the color range this often while terrain downloads, else on each new center. */
const RANGE_POLL_MS = 2000;
export const TERRAIN_ATTRIBUTION = "Terrain: NASA SRTM";

/** Hypsometric colors (as AntennaLOS): low green → tan → brown → white. Map data colors. */
const HYPSO = ["rgb(94,140,74)", "rgb(160,186,102)", "rgb(226,214,145)", "rgb(196,150,94)", "rgb(150,104,72)", "rgb(245,243,240)"];
const D2R = Math.PI / 180;
export const distM = (a: [number, number], b: [number, number]) =>
  Math.hypot((a[0] - b[0]) * 111_320, (a[1] - b[1]) * 111_320 * Math.cos(a[0] * D2R));

/** Hypsometric ramp from the lowest to the highest ground; no-data samples transparent. */
export function reliefRamp(min: number, max: number): unknown[] {
  const hi = Math.max(max, min + 1);
  const ramp: unknown[] = ["interpolate", ["linear"], ["elevation"], NO_DATA + 1, "rgba(0,0,0,0)", min - 0.5, "rgba(0,0,0,0)"];
  HYPSO.forEach((c, i) => ramp.push(min + ((hi - min) * i) / (HYPSO.length - 1), c));
  return ramp;
}

function demUrl(focus: [number, number], generation: number): string {
  return `${TILE_BASE}/${LAYER_3D}/${focus[0].toFixed(4)},${focus[1].toFixed(4)}/{z}/{x}/{y}?g=${generation}`;
}

export interface TerrainFollowerOptions {
  exaggeration: number;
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

/** Keeps a map's terrain centered on the vehicle. */
export class TerrainFollower {
  range: TerrainRange | null = null;
  private focus: [number, number] | null = null;
  private generation = 0;
  private timer = 0;
  private disposed = false;

  constructor(
    private map: MlMap,
    private opts: TerrainFollowerOptions,
  ) {}

  /** The vehicle is here: load terrain around it (again once it is REFOCUS_M from the last center). */
  follow(lat: number, lon: number) {
    if (this.focus && distM([lat, lon], this.focus) <= REFOCUS_M) return;
    this.focus = [lat, lon];
    const map = this.map;
    const src = map.getSource(LAYER_3D) as RasterDEMTileSource | undefined;
    if (src) src.setTiles([demUrl(this.focus, this.generation)]);
    else {
      map.addSource(LAYER_3D, { type: "raster-dem", tiles: [demUrl(this.focus, this.generation)], tileSize: 256, encoding: "terrarium", minzoom: 8, maxzoom: 14, attribution: TERRAIN_ATTRIBUTION });
      map.addLayer({ id: "relief", type: "color-relief", source: LAYER_3D, paint: { "color-relief-color": reliefRamp(0, 1000) as never } }, this.opts.before);
      map.addLayer({ id: "shade", type: "hillshade", source: LAYER_3D, paint: { "hillshade-exaggeration": this.opts.shade ?? 0.4, "hillshade-accent-color": "rgba(0,0,0,0)" } }, this.opts.before);
      map.setTerrain({ source: LAYER_3D, exaggeration: this.opts.exaggeration });
      this.opts.onAdded?.();
    }
    void this.askRange();
  }

  /** Colors again from the last range (the ramp's inputs changed). */
  recolor() {
    const ramp = this.range ? this.opts.ramp(this.range) : null;
    if (ramp && this.map.getLayer("relief")) this.map.setPaintProperty("relief", "color-relief-color", ramp as never);
  }

  dispose() {
    this.disposed = true;
    window.clearTimeout(this.timer);
  }

  private async askRange() {
    window.clearTimeout(this.timer);
    const focus = this.focus;
    if (!focus || this.disposed) return;
    const r = await api.terrainRangeAround(focus[0], focus[1], 12).catch(() => null);
    if (!r || this.disposed) return;
    this.range = r;
    this.opts.onRange?.(r);
    this.recolor();
    if (r.generation !== this.generation) {
      this.generation = r.generation;
      (this.map.getSource(LAYER_3D) as RasterDEMTileSource | undefined)?.setTiles([demUrl(focus, this.generation)]);
    }
    if (r.downloading) this.timer = window.setTimeout(() => void this.askRange(), RANGE_POLL_MS);
  }
}
