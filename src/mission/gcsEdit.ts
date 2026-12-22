// Editing the plan's ground stations (mission/gcs.ts): adding, changing and removing the points
// placed, Pick on map, the stations Antenna LOS checks, and the 3D Flight Map's setting of an older
// MCS read into them. Loaded with the pages that use it (PLAN > GCS, the PLAN and 3D maps), not at
// startup.
import { t } from "@lingui/core/macro";
import { wrapLon } from "./greatCircle";
import { createStore } from "../core/store";
import { DEFAULT_GCS, type GcsPoint, type GroundStations, type LosCriterion, HOME_GCS_COLOR, gcsReplacedStore, gcsStore, setGcs } from "./gcs";

/** New points' colors, in turn: apart from the path's green / yellow / red, the mission's yellow
 *  and home's blue. */
const PALETTE = ["#a44fd8", "#17b8c9", "#e05fb8", "#8d6e63", "#5c6bc0", "#ffffff"];

/** A new ground station at `lat`, `lon` ("GCS 2", "GCS 3"…: home is the first), on. */
export function addGcsPoint(lat: number, lon: number): GcsPoint {
  const g = gcsStore.get();
  const id = freeId(g.points.map((p) => p.id));
  const names = new Set(g.points.map((p) => p.name));
  let n = g.points.length + 2;
  while (names.has(`GCS ${n}`)) n++;
  const p: GcsPoint = { id, name: `GCS ${n}`, lat, lon: wrapLon(lon), height: g.homeHeight, color: PALETTE[g.points.length % PALETTE.length], enabled: true };
  setGcs({ points: [...g.points, p] });
  return p;
}

/** The ids are a file's u32: one past the highest while that fits, else the lowest free one. */
const MAX_ID = 0xffff_ffff;
export function freeId(ids: number[]): number {
  const top = Math.max(0, ...ids);
  if (top < MAX_ID) return top + 1;
  const used = new Set(ids);
  let id = 1;
  while (used.has(id)) id++;
  return id;
}

export function updateGcsPoint(id: number, patch: Partial<Omit<GcsPoint, "id">>) {
  const fixed = patch.lon !== undefined ? { ...patch, lon: wrapLon(patch.lon) } : patch;
  setGcs({ points: gcsStore.get().points.map((p) => (p.id === id ? { ...p, ...fixed } : p)) });
}

export function removeGcsPoint(id: number) {
  setGcs({ points: gcsStore.get().points.filter((p) => p.id !== id) });
  if (gcsPickStore.get() === id) gcsPickStore.set(null);
}

// ---------------------------------------------------------------- picking on a map
/** "Pick on map": the next click on the PLAN map or a 3D map's terrain places this point ("new":
 *  adds one there). Null: not picking. Esc on either map cancels. */
export const gcsPickStore = createStore<number | "new" | null>(null);
// A pick belongs to the plan it started in: another plan opened ends it (a point of the same id
// there isn't the one picked for).
gcsReplacedStore.subscribe(() => gcsPickStore.set(null));

/** A pick landed at `lat`, `lon`: the point picked for moves there (or a new one is added). */
export function placePicked(lat: number, lon: number) {
  const target = gcsPickStore.get();
  if (target === null) return;
  if (target === "new") addGcsPoint(lat, lon);
  else updateGcsPoint(target, { lat, lon });
  gcsPickStore.set(null);
}

// ---------------------------------------------------------------- the stations checked
/** A ground station Antenna LOS checks from: home or a point, with its position known. */
export interface Station {
  key: "home" | number;
  name: string;
  color: string;
  lat: number;
  lon: number;
  /** Antenna height above the ground, m. */
  height: number;
}

/** The stations checked: home first (while on and known: `home` null while there is none), then
 *  each point that is on. */
export function stationsOf(g: GroundStations, home: { lat: number; lon: number } | null): Station[] {
  const out: Station[] = [];
  if (g.home && home)
    out.push({
      key: "home",
      name: t({ message: "Home", context: "ground station at the home position" }),
      color: HOME_GCS_COLOR,
      lat: home.lat,
      lon: home.lon,
      height: Math.max(0, g.homeHeight),
    });
  for (const p of g.points) if (p.enabled) out.push({ key: p.id, name: p.name, color: p.color, lat: p.lat, lon: p.lon, height: Math.max(0, p.height) });
  return out;
}

// ---------------------------------------------------------------- the setting of older versions
const num = (v: unknown, d: number) => (typeof v === "number" && Number.isFinite(v) ? v : d);
const lat = (v: unknown) => (typeof v === "number" && Number.isFinite(v) && Math.abs(v) <= 90 ? v : null);
const lon = (v: unknown) => (typeof v === "number" && Number.isFinite(v) ? wrapLon(v) : null);
const CRITERIA: LosCriterion[] = ["geometric", "f2400", "f900", "custom"];

/** The old setting as the plan's ground stations (null: nothing usable in it). Its antenna stood
 *  at home or at a position typed or picked: home stays the station only when it was chosen (a
 *  position typed meanwhile is kept, off); the second station comes in as it was, on or off. */
export function gcsFromOldSetting(v: unknown): GroundStations | null {
  if (!v || typeof v !== "object") return null;
  const o = v as Record<string, unknown>;
  const atHome = o.source !== "coords";
  const points: GcsPoint[] = [];
  const add = (name: string, la: unknown, lo: unknown, height: unknown, enabled: boolean) => {
    const [a, b] = [lat(la), lon(lo)];
    if (a === null || b === null) return;
    points.push({
      id: points.length + 1,
      name,
      lat: a,
      lon: b,
      height: Math.max(0, num(height, DEFAULT_GCS.homeHeight)),
      color: PALETTE[points.length],
      enabled,
    });
  };
  add("GCS", o.lat, o.lon, o.height, !atHome);
  add(points.length ? "GCS 2" : "Second GCS", o.lat2, o.lon2, o.height2, o.second === true);
  const cruise = typeof o.cruise === "number" && Number.isFinite(o.cruise) && o.cruise > 0 ? o.cruise : null;
  return {
    home: atHome,
    homeHeight: Math.max(0, num(o.height, DEFAULT_GCS.homeHeight)),
    points,
    criterion: CRITERIA.includes(o.criterion as LosCriterion) ? (o.criterion as LosCriterion) : DEFAULT_GCS.criterion,
    customMhz: num(o.customMhz, DEFAULT_GCS.customMhz),
    customPct: num(o.customPct, DEFAULT_GCS.customPct),
    curvature: typeof o.curvature === "boolean" ? o.curvature : DEFAULT_GCS.curvature,
    kFactor: num(o.kFactor, DEFAULT_GCS.kFactor),
    cruise,
  };
}
