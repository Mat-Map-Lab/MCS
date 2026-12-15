// The KML overlays (the same ones the DATA and PLAN maps show, mission/overlays.ts) on the 3D
// Flight Map, at their altitudes as the KML gives them (Rust's kml.rs, after the KML reference):
// clampToGround shapes are draped on the terrain (MapLibre lines and circles follow it); shapes
// relativeToGround or absolute are drawn at altitude by the 3D scene, points with a line down to
// the ground. KML <extrude> (walls down to the ground) isn't drawn.
import type { GeoJSONSource, Map as MlMap } from "maplibre-gl";
import type { Feature, FeatureCollection, Geometry } from "geojson";
import { api } from "../../core/api";
import { dataDirStore } from "../../core/dataDir";
import type { AltitudeMode, KmlShape } from "../../core/types";
import { type MapOverlay, overlayStore } from "../../mission/overlays";
import type { Point3, Scene3d } from "./scene3d";

const SOURCE = "kml3d";
/** Ground still unknown under a shape (downloading): ask again this often, this many times. */
const RETRY_MS = 3000;
const RETRIES = 20;

/** A shape's mode. Overlays saved before MCS kept it have none: they were drawn on the ground,
 *  which is what clampToGround does. */
function modeOf(s: KmlShape): AltitudeMode {
  return s.altitudeMode ?? "clampToGround";
}

/** A shape's polylines (a polygon's outer ring, then its holes) as lat / lon points with their
 *  altitudes (0 where none was kept). */
function rings(s: KmlShape): { pts: [number, number][]; alts: number[] }[] {
  const fill = (pts: [number, number][], alts: number[] | undefined) => ({ pts, alts: pts.map((_, i) => alts?.[i] ?? 0) });
  if (s.type === "point") return [{ pts: [[s.lat, s.lon]], alts: [s.alt] }];
  if (s.type === "line") return [fill(s.points, s.alts)];
  return [fill(s.outer, s.outerAlts), ...s.holes.map((h, j) => fill(h, s.holeAlts?.[j]))];
}

/** "#rrggbb" → RGBA 0..1. */
export function rgba(hex: string, a = 0.95): number[] {
  const m = /^#?([0-9a-f]{2})([0-9a-f]{2})([0-9a-f]{2})$/i.exec(hex);
  return m ? [parseInt(m[1], 16) / 255, parseInt(m[2], 16) / 255, parseInt(m[3], 16) / 255, a] : [1, 1, 1, a];
}

/** The draped part (clampToGround) as GeoJSON, and the lat / lon points whose ground height the
 *  rest needs. */
export function splitOverlays(overlays: MapOverlay[]): { draped: FeatureCollection; air: { o: MapOverlay; s: KmlShape }[] } {
  const features: Feature[] = [];
  const air: { o: MapOverlay; s: KmlShape }[] = [];
  for (const o of overlays) {
    if (!o.visible) continue;
    for (const s of o.shapes) {
      if (modeOf(s) !== "clampToGround") {
        air.push({ o, s });
        continue;
      }
      const ll = ([lat, lon]: [number, number]) => [lon, lat];
      const ring = (r: [number, number][]) => [...r, r[0]].map(ll);
      const geometry: Geometry =
        s.type === "point"
          ? { type: "Point", coordinates: [s.lon, s.lat] }
          : s.type === "line"
            ? { type: "LineString", coordinates: s.points.map(ll) }
            : { type: "MultiLineString", coordinates: [ring(s.outer), ...s.holes.map(ring)] };
      features.push({ type: "Feature", geometry, properties: { color: o.color } });
    }
  }
  return { draped: { type: "FeatureCollection", features }, air };
}

/** One shape at altitude: its polylines (lon, lat, m AMSL), each vertex at its own altitude.
 *  `ground(i)`: ground height at the i-th point of [`groundPoints`], null while unknown; then
 *  the shape isn't drawn (yet): not at a guessed height. */
export function airLines(s: KmlShape, ground: (i: number) => number | null): Point3[][] | null {
  const relative = modeOf(s) === "relativeToGround";
  if (s.type === "point") {
    const g = ground(0);
    return g === null ? null : [[[s.lon, s.lat, g], [s.lon, s.lat, relative ? g + s.alt : s.alt]]];
  }
  let k = 0;
  const out: Point3[][] = [];
  for (const r of rings(s)) {
    const line: Point3[] = [];
    for (let i = 0; i < r.pts.length; i++) {
      const [lat, lon] = r.pts[i];
      const g = relative ? ground(k++) : 0;
      if (g === null) return null;
      line.push([lon, lat, relative ? g + r.alts[i] : r.alts[i]]);
    }
    out.push(s.type === "polygon" ? [...line, line[0]] : line);
  }
  return out;
}

/** The ground points a shape at altitude needs (every vertex: relativeToGround; a point's foot). */
export function groundPoints(s: KmlShape): [number, number][] {
  if (s.type === "point") return [[s.lat, s.lon]];
  return modeOf(s) === "relativeToGround" ? rings(s).flatMap((r) => r.pts) : [];
}

/** Keeps a 3D map's KML in step with the overlay list. */
export class KmlLayers {
  private unsubs: (() => void)[] = [];
  private seq = 0;
  private timer = 0;
  private tries = 0;

  constructor(
    private map: MlMap,
    private scene: Scene3d,
  ) {}

  /** Add the draped layers (call once the terrain layers are on the map, before the 3D scene). */
  add() {
    const map = this.map;
    map.addSource(SOURCE, { type: "geojson", data: { type: "FeatureCollection", features: [] } });
    map.addLayer({ id: "kml3d-line", type: "line", source: SOURCE, filter: ["!=", ["geometry-type"], "Point"], paint: { "line-color": ["get", "color"], "line-width": 2.5 }, layout: { "line-join": "round", "line-cap": "round" } });
    map.addLayer({ id: "kml3d-point", type: "circle", source: SOURCE, filter: ["==", ["geometry-type"], "Point"], paint: { "circle-color": ["get", "color"], "circle-radius": 5, "circle-stroke-color": "#000", "circle-stroke-width": 1 } });
    // Another overlay list or data folder: their ground heights again.
    const again = () => {
      this.tries = 0;
      void this.update();
    };
    this.unsubs = [overlayStore.subscribe(again), dataDirStore.subscribe(again)];
    again();
  }

  dispose() {
    for (const u of this.unsubs) u();
    this.seq++;
    window.clearTimeout(this.timer);
  }

  private async update() {
    window.clearTimeout(this.timer);
    const seq = ++this.seq;
    const { draped, air } = splitOverlays(overlayStore.get());
    (this.map.getSource(SOURCE) as GeoJSONSource | undefined)?.setData(draped);
    // No draped shapes: the layers off (even empty, they cost a texture pass per terrain tile).
    const vis = draped.features.length ? "visible" : "none";
    for (const id of ["kml3d-line", "kml3d-point"]) if (this.map.getLayer(id)) this.map.setLayoutProperty(id, "visibility", vis);
    // Ground heights for the shapes that need them, in one request.
    const asks = air.map(({ s }) => groundPoints(s));
    const flat = asks.flat();
    const ground = flat.length ? await api.terrainElevations(flat, "maps").catch(() => flat.map(() => null)) : [];
    if (seq !== this.seq) return;
    let k = 0;
    const extra: Scene3d["extra"] = [];
    for (const [j, { o, s }] of air.entries()) {
      const base = k;
      k += asks[j].length;
      const lines = airLines(s, (i) => ground[base + i] ?? null);
      if (lines) extra.push({ lines, color: rgba(o.color) });
    }
    this.scene.extra = extra;
    // Ground still unknown (downloading): those shapes come once it has arrived.
    if (ground.some((g) => g === null) && this.tries++ < RETRIES) this.timer = window.setTimeout(() => void this.update(), RETRY_MS);
  }
}
