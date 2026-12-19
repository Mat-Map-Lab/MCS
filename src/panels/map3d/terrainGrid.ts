// The 3D views' ground grid and contour interval (3D Flight Map, Synthetic Vision): lines that
// lie on the terrain so its height and slope show even where it is featureless (flat ground,
// one color, no imagery). The grid: lines every 200 m north-south and east-west, each 5th (1 km)
// a major one, out to the terrain's edge around the vehicle; drawn draped over the terrain
// (MapLibre drapes every line layer). The contour lines themselves are Rust's tiles
// (terrain_contours.rs); here only their interval is chosen, a round number in the user's
// altitude unit.
import type { FeatureCollection, LineString } from "geojson";

export const GRID_STEP_M = 200;
export const GRID_MAJOR_EVERY = 5;
/** Rust's RADIUS_3D_M: the terrain ends there (a flat plane beyond). */
export const GRID_RADIUS_M = 30_000;
const M_PER_DEG = 111_320;
const D2R = Math.PI / 180;

export type GridLines = FeatureCollection<LineString, { major: boolean }>;

/** The grid within `radius` m of (lat, lon). Lines sit at whole multiples of the step from the
 *  equator and the prime meridian (east-west spacing at the whole degree of latitude), so a new
 *  center (the vehicle flew on) draws the same lines where they overlap: nothing jumps. */
export function gridLines(lat: number, lon: number, radius = GRID_RADIUS_M): GridLines {
  const features: GridLines["features"] = [];
  const cosAt = Math.cos(lat * D2R);
  const dLat = GRID_STEP_M / M_PER_DEG;
  const dLon = GRID_STEP_M / (M_PER_DEG * Math.cos(Math.round(lat) * D2R));
  const major = (i: number) => ((i % GRID_MAJOR_EVERY) + GRID_MAJOR_EVERY) % GRID_MAJOR_EVERY === 0;
  // Parallels: each a chord of the circle.
  const rLat = radius / M_PER_DEG;
  for (let i = Math.ceil((lat - rLat) / dLat); i * dLat <= lat + rLat; i++) {
    const y = (i * dLat - lat) * M_PER_DEG;
    const half = Math.sqrt(Math.max(radius * radius - y * y, 0)) / (M_PER_DEG * cosAt);
    if (half <= 0) continue;
    const at = i * dLat;
    features.push({
      type: "Feature",
      properties: { major: major(i) },
      geometry: {
        type: "LineString",
        coordinates: [
          [lon - half, at],
          [lon + half, at],
        ],
      },
    });
  }
  // Meridians.
  const rLon = radius / (M_PER_DEG * cosAt);
  for (let i = Math.ceil((lon - rLon) / dLon); i * dLon <= lon + rLon; i++) {
    const x = (i * dLon - lon) * M_PER_DEG * cosAt;
    const half = Math.sqrt(Math.max(radius * radius - x * x, 0)) / M_PER_DEG;
    if (half <= 0) continue;
    const at = i * dLon;
    features.push({
      type: "Feature",
      properties: { major: major(i) },
      geometry: {
        type: "LineString",
        coordinates: [
          [at, lat - half],
          [at, lat + half],
        ],
      },
    });
  }
  return { type: "FeatureCollection", features };
}

/** Rust's terrain_contours::MIN_INTERVAL_M is the floor it draws; below this the lines follow the
 *  noise in SRTM's whole-meter heights. */
const FINEST_M = 10;
/** About this many contour levels from the lowest to the highest ground around the vehicle. */
const LEVELS = 25;

/** The contour interval, m, for ground from `min` to `max` m: the smallest round number (1, 2,
 *  2.5 or 5 × a power of ten) in the altitude unit (`factor`: shown per m, e.g. 3.28 for ft)
 *  that gives at most LEVELS levels and is at least FINEST_M. Feet: 50, 100, 200, 250, 500 ft…
 *  Meters: 10, 20, 25, 50, 100 m… */
export function contourInterval(min: number, max: number, factor: number): number {
  const want = Math.max(((max - min) * factor) / LEVELS, FINEST_M * factor);
  for (let p = 1; ; p *= 10) {
    for (const m of [1, 2, 2.5, 5]) if (m * p >= want) return (m * p) / factor;
  }
}
