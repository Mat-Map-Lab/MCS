// The KML overlays (the same ones the DATA and PLAN maps show, mission/overlays.ts) on the 3D
// Flight Map, at their altitudes as the KML gives them (Rust's kml.rs, after the KML reference):
// clampToGround shapes are draped on the terrain (MapLibre lines and circles follow it); shapes
// relativeToGround or absolute are drawn at altitude by the 3D scene, points with a line down to
// the ground. KML <extrude> (walls down to the ground) isn't drawn.
import type { GeoJSONSource, Map as MlMap } from "maplibre-gl";
import type { Feature, FeatureCollection, Geometry } from "geojson";
import { api } from "../../core/api";
import type { AltitudeMode, KmlShape } from "../../core/types";
import { type MapOverlay, overlayStore } from "../../mission/overlays";
import type { Point3, Scene3d } from "./scene3d";

const SOURCE = "kml3d";

/** A shape's altitudes and mode. Overlays saved before MCS kept them have neither: they were
 *  drawn on the ground, which is what clampToGround does. */
function heights(s: KmlShape): { mode: AltitudeMode; alts: number[] } {
  const x = s as Partial<{ altitudeMode: AltitudeMode; alts: number[]; outerAlts: number[] }>;
  const mode = x.altitudeMode ?? "clampToGround";
  if (s.type === "point") return { mode, alts: [s.alt] };
  const n = s.type === "line" ? s.points.length : s.outer.length;
  const alts = (s.type === "line" ? x.alts : x.outerAlts) ?? [];
  return { mode, alts: Array.from({ length: n }, (_, i) => alts[i] ?? 0) };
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
      if (heights(s).mode !== "clampToGround") {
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

/** One shape at altitude: its polylines (lon, lat, m AMSL). `ground(i)`: ground height at its
 *  i-th point (relativeToGround), from the terrain folder. */
export function airLines(s: KmlShape, ground: (i: number) => number): Point3[][] {
  const { mode, alts } = heights(s);
  const at = (i: number) => (mode === "relativeToGround" ? ground(i) + alts[i] : alts[i]);
  if (s.type === "point") return [[[s.lon, s.lat, ground(0)], [s.lon, s.lat, at(0)]]];
  if (s.type === "line") return [s.points.map(([lat, lon], i) => [lon, lat, at(i)] as Point3)];
  // A polygon: its outer ring closed; holes (KML gives them their own altitudes, which MCS doesn't
  // keep) at the outer ring's first altitude.
  const outer = s.outer.map(([lat, lon], i) => [lon, lat, at(i)] as Point3);
  const holes = s.holes.map((h) => h.map(([lat, lon]) => [lon, lat, at(0)] as Point3));
  return [outer, ...holes].map((r) => [...r, r[0]]);
}

/** The ground points a shape at altitude needs (its points: relativeToGround; a point's foot). */
function groundPoints(s: KmlShape): [number, number][] {
  if (s.type === "point") return [[s.lat, s.lon]];
  return heights(s).mode === "relativeToGround" ? (s.type === "line" ? s.points : s.outer) : [];
}

/** Keeps a 3D map's KML in step with the overlay list. */
export class KmlLayers {
  private unsub: (() => void) | null = null;
  private seq = 0;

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
    this.unsub = overlayStore.subscribe(() => void this.update());
    void this.update();
  }

  dispose() {
    this.unsub?.();
    this.seq++;
  }

  private async update() {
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
    this.scene.extra = air.map(({ o, s }, j) => {
      const base = k;
      k += asks[j].length;
      return { lines: airLines(s, (i) => ground[base + i] ?? 0), color: rgba(o.color) };
    });
  }
}
