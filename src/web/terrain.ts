// Ground elevation in the web planner. The desktop app reads SRTM squares from
// terrain.ardupilot.org (crates/mcs-map/src/srtm.rs), but that server doesn't let web pages read
// it (no CORS), so the browser uses the AWS Open Data "Terrain Tiles" instead (Mapzen's Terrarium
// PNGs, which allow it: SRTM and other national elevation models, ~38 m per pixel at the level
// used here). Its attribution is on every web map (TERRAIN_ATTRIBUTION, baseMap.tsx).
import type { TerrainAt, TerrainRange } from "../core/generated";
import { TERRAIN_RADIUS, clampRadius } from "../panels/map3d/terrainRadius";

/** The tiles as a MapLibre `raster-dem` source's template (Terrarium encoding, levels 0-15): the 3D
 *  Flight Map's terrain in the browser. */
export const TERRAIN_TILES_TEMPLATE = "https://s3.amazonaws.com/elevation-tiles-prod/terrarium/{z}/{x}/{y}.png";
const URL_OF = (z: number, x: number, y: number) => TERRAIN_TILES_TEMPLATE.replace("{z}", String(z)).replace("{x}", String(x)).replace("{y}", String(y));
/** Tile level looked up: 256 px tiles of ~38 m pixels at the equator (SRTM1 is ~30 m). */
const LEVEL = 12;
const SIZE = 256;
/** Tiles kept decoded (~256 KB each). */
const KEEP = 48;
/** Terrarium has sea-floor depths; below this it is sea, not land (the lowest land, the Dead Sea
 *  shore, is about -430 m), and is answered as the desktop app answers the ocean: 0. Shallow
 *  coastal water above it reads as small negative heights. */
const SEA_BELOW = -500;

/** Their credit (the desktop app's Terrain overlay uses it too, core/terrainSource.ts). */
export const TERRAIN_TILES_CREDIT =
  '<a href="https://registry.opendata.aws/terrain-tiles/" target="_blank" rel="noopener">Terrain Tiles</a> (Mapzen; <a href="https://github.com/tilezen/joerd/blob/master/docs/attribution.md" target="_blank" rel="noopener">sources</a>)';
export const TERRAIN_ATTRIBUTION = `Terrain: ${TERRAIN_TILES_CREDIT}`;

const tiles = new Map<string, Float32Array>();
const loading = new Map<string, Promise<Float32Array | null>>();
/** Tiles that failed (key → when), not asked for again for a minute. */
const failed = new Map<string, number>();

/** Whether missing tiles are downloaded. The web planner has no switch (its map tiles always come
 *  from their sources too): always on, unless `set_map_online` says otherwise. Off, a lookup
 *  answers from tiles already here. */
let online = true;

export function setTerrainOnline(on: boolean): void {
  online = on;
  if (on) failed.clear(); // try again now, as the desktop app does
}

function decode(bitmap: ImageBitmap): Float32Array {
  const canvas = new OffscreenCanvas(SIZE, SIZE);
  const ctx = canvas.getContext("2d", { willReadFrequently: true })!;
  ctx.drawImage(bitmap, 0, 0);
  const px = ctx.getImageData(0, 0, SIZE, SIZE).data;
  const h = new Float32Array(SIZE * SIZE);
  for (let i = 0; i < h.length; i++) h[i] = px[4 * i] * 256 + px[4 * i + 1] + px[4 * i + 2] / 256 - 32768;
  return h;
}

function tile(x: number, y: number, fetchIt: boolean, level = LEVEL): Float32Array | Promise<Float32Array | null> | null {
  const key = `${level}/${x}/${y}`;
  const t = tiles.get(key);
  if (t) {
    tiles.delete(key); // most recently used last
    tiles.set(key, t);
    return t;
  }
  const pending = loading.get(key);
  if (pending) return pending;
  if (!fetchIt || !online || Date.now() - (failed.get(key) ?? 0) < 60_000) return null;
  const p = fetch(URL_OF(level, x, y))
    .then((r) => (r.ok ? r.blob() : Promise.reject(r.status)))
    .then(createImageBitmap)
    .then((b) => {
      const h = decode(b);
      tiles.set(key, h);
      while (tiles.size > KEEP) tiles.delete(tiles.keys().next().value!);
      return h;
    })
    .catch(() => {
      failed.set(key, Date.now());
      return null;
    })
    .finally(() => loading.delete(key));
  loading.set(key, p);
  return p;
}

/** Ground elevation (m AMSL) at a point, bilinear between pixels; `fetch`: download its tile if
 *  it isn't here yet (else "missing"). */
export async function terrainAt(lat: number, lon: number, fetchIt: boolean): Promise<TerrainAt> {
  if (!Number.isFinite(lat) || !Number.isFinite(lon) || Math.abs(lat) > 85) return { elevation: null, status: "missing", dataset: "terrainTiles" };
  const n = 2 ** LEVEL;
  const wx = (((((lon + 180) / 360) % 1) + 1) % 1) * n * SIZE;
  const s = Math.sin((lat * Math.PI) / 180);
  const wy = (0.5 - Math.log((1 + s) / (1 - s)) / (4 * Math.PI)) * n * SIZE;
  // Pixel centers: interpolate between the four around the point (they may be in two tiles).
  const x0 = Math.floor(wx - 0.5);
  const y0 = Math.floor(wy - 0.5);
  const fx = wx - 0.5 - x0;
  const fy = wy - 0.5 - y0;
  const at = async (px: number, py: number) => {
    const wrapped = ((px % (n * SIZE)) + n * SIZE) % (n * SIZE);
    const cy = Math.min(Math.max(py, 0), n * SIZE - 1);
    const got = tile(Math.floor(wrapped / SIZE), Math.floor(cy / SIZE), fetchIt);
    const h = got instanceof Promise ? await got : got;
    return h ? h[(cy % SIZE) * SIZE + (wrapped % SIZE)] : null;
  };
  const v = await Promise.all([at(x0, y0), at(x0 + 1, y0), at(x0, y0 + 1), at(x0 + 1, y0 + 1)]);
  if (v.some((x) => x === null)) return { elevation: null, status: fetchIt ? "offline" : "missing", dataset: "terrainTiles" };
  const [a, b, c, d] = v as number[];
  const h = (a * (1 - fx) + b * fx) * (1 - fy) + (c * (1 - fx) + d * fx) * fy;
  return h < SEA_BELOW
    ? { elevation: 0, status: "ocean", dataset: "terrainTiles" }
    : { elevation: Math.round(h * 10) / 10, status: "ok", dataset: "terrainTiles" };
}

/** How the 3D views' circle is sampled: a grid this many points a side, at a level whose tiles
 *  are ~60 km wide (a few cover the circle). */
const RANGE_SAMPLES = 48;
const RANGE_LEVEL = 9;
const EARTH_RADIUS_M = 6_371_000;

/** The lowest and highest ground within `radius` m of a point (kept within the 3D views' limits,
 *  terrainRadius.ts) and the share of it known, as the desktop app's `terrain_range_around` (its
 *  tiles are downloaded here, then the range is final: never `downloading`). Sea floor is sea
 *  level, as in terrainAt. */
export async function rangeAround(lat: number, lon: number, radius: number = TERRAIN_RADIUS.default): Promise<TerrainRange> {
  const out: TerrainRange = { min: null, max: null, known: 0, downloading: false, generation: 0 };
  if (!Number.isFinite(lat) || !Number.isFinite(lon) || Math.abs(lat) > 85) return out;
  const n = 2 ** RANGE_LEVEL * SIZE;
  const dLat = (clampRadius(radius) / EARTH_RADIUS_M) * (180 / Math.PI);
  const dLon = dLat / Math.cos((lat * Math.PI) / 180);
  const pts: [number, number][] = [];
  for (let i = 0; i < RANGE_SAMPLES; i++) {
    for (let j = 0; j < RANGE_SAMPLES; j++) {
      const la = lat - dLat + (2 * dLat * (i + 0.5)) / RANGE_SAMPLES;
      const lo = lon - dLon + (2 * dLon * (j + 0.5)) / RANGE_SAMPLES;
      if (Math.hypot(la - lat, (lo - lon) * Math.cos((lat * Math.PI) / 180)) <= dLat) pts.push([la, lo]);
    }
  }
  // Each sample: the pixel under it.
  const heights = await Promise.all(
    pts.map(async ([la, lo]) => {
      const wx = Math.floor((((((lo + 180) / 360) % 1) + 1) % 1) * n);
      const s = Math.sin((Math.max(-85, Math.min(85, la)) * Math.PI) / 180);
      const wy = Math.min(n - 1, Math.max(0, Math.floor((0.5 - Math.log((1 + s) / (1 - s)) / (4 * Math.PI)) * n)));
      const got = tile(Math.floor(wx / SIZE), Math.floor(wy / SIZE), true, RANGE_LEVEL);
      const h = got instanceof Promise ? await got : got;
      return h ? h[(wy % SIZE) * SIZE + (wx % SIZE)] : null;
    }),
  );
  let found = 0;
  for (const raw of heights) {
    if (raw === null) continue;
    const h = raw < SEA_BELOW ? 0 : raw;
    found++;
    out.min = out.min === null ? h : Math.min(out.min, h);
    out.max = out.max === null ? h : Math.max(out.max, h);
  }
  out.known = pts.length ? found / pts.length : 0;
  return out;
}
