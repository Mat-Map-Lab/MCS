// The plan's survey areas on a map in 3D (mission/surveyStore.ts), draped on the terrain in the
// theme's --survey as on the 2D map (surveyOverlay.ts): shown while the map shows the plan; the
// selected area stronger. Their corners are edited with handles (Map3dPanel.tsx).
import type { GeoJSONSource, Map as MlMap } from "maplibre-gl";
import type { Feature, FeatureCollection, LineString, Polygon } from "geojson";
import { unwrapLon } from "../../mission/greatCircle";
import { pointInPolygon } from "../map/areaSelect";
import type { Survey } from "../../mission/survey";

const SOURCE = "surveys3d";
const LAYERS = [`${SOURCE}-fill`, `${SOURCE}-line`];

/** Map layers take a color, not a CSS variable: the theme's --survey, read when they are made. */
const surveyColor = () => getComputedStyle(document.documentElement).getPropertyValue("--survey").trim() || "#ff9f43";

/** The areas as GeoJSON: a polygon from 3 corners, a line from 2; the line a
 *  survey goes along too. Longitudes are taken from the
 *  first corner's, so an area across the 180th meridian stays small. */
export function surveyFeatures(surveys: readonly Survey[], selected: number | null): FeatureCollection<Polygon | LineString, { selected: boolean }> {
  const features: Feature<Polygon | LineString, { selected: boolean }>[] = [];
  for (const v of surveys) {
    const ring = v.area.map(([lat, lon]) => [unwrapLon(v.area[0][1], lon), lat]);
    const properties = { selected: v.id === selected };
    if (ring.length >= 3) features.push({ type: "Feature", properties, geometry: { type: "Polygon", coordinates: [[...ring, ring[0]]] } });
    if (v.line && v.line.points.length >= 2) {
      const coordinates = v.line.points.map(([lat, lon]) => [unwrapLon(v.area[0][1], lon), lat]);
      features.push({ type: "Feature", properties, geometry: { type: "LineString", coordinates } });
    } else if (ring.length === 2) features.push({ type: "Feature", properties, geometry: { type: "LineString", coordinates: ring } });
  }
  return { type: "FeatureCollection", features };
}

/** The survey area lat, lon is in: the selected one if it is, else the last drawn; null: none. */
export function surveyUnder(surveys: readonly Survey[], selected: number | null, lat: number, lon: number): number | null {
  const ids = surveys
    .filter(
      (v) =>
        v.area.length >= 3 &&
        pointInPolygon(
          [unwrapLon(v.area[0][1], lon), lat],
          v.area.map(([a, o]) => [unwrapLon(v.area[0][1], o), a]),
        ),
    )
    .map((v) => v.id);
  return selected !== null && ids.includes(selected) ? selected : (ids[ids.length - 1] ?? null);
}

export class Surveys3d {
  /** The areas last set: drawn when the layers are added, if that is later. */
  private data = surveyFeatures([], null);

  constructor(private map: MlMap) {}

  /** Puts the layers on the map (above the terrain's, below what is added after). */
  add() {
    const map = this.map;
    if (map.getSource(SOURCE)) return;
    const color = surveyColor();
    map.addSource(SOURCE, { type: "geojson", data: this.data });
    map.addLayer({
      id: LAYERS[0],
      type: "fill",
      source: SOURCE,
      filter: ["==", ["geometry-type"], "Polygon"],
      paint: { "fill-color": color, "fill-opacity": ["case", ["get", "selected"], 0.18, 0.08] },
    });
    map.addLayer({
      id: LAYERS[1],
      type: "line",
      source: SOURCE,
      paint: { "line-color": color, "line-width": ["case", ["get", "selected"], 2.6, 1.6], "line-opacity": 0.95 },
    });
  }

  /** The areas shown (none: hidden). */
  set(surveys: readonly Survey[], selected: number | null) {
    this.data = surveyFeatures(surveys, selected);
    (this.map.getSource(SOURCE) as GeoJSONSource | undefined)?.setData(this.data);
  }
}
