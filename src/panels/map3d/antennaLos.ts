// The 3D Flight Map's Antenna LOS layer (brought in from the Antenna LOS plugin,
// Mat-Map-Lab/antennaLOS-mcsPlugin): where terrain stands between the ground station's antenna and
// the aircraft. The mission path is drawn colored by line of sight (green clear, orange Fresnel
// zone obstructed, red terrain blocked), with the antenna's marker and a live line from it to the
// vehicle. The math is Rust's (crates/mcs-map/src/antenna_los.rs); this file holds the settings,
// the plugin's obstruction criteria and the colors, and the obstructed stretches of the path with
// how long each takes to fly at the cruise speed. A second ground station (another crew taking the
// link over) is checked too when it is on: the path is then colored by which of them sees it.
import { distanceM } from "../../core/fields";
import type { LosAntenna, LosRadio, LosResult, LosSample, LosStatus, MissionItem } from "../../core/types";
import type { Point3 } from "./scene3d";

/** Where the antenna is: the home position (the vehicle's, else the mission's), or a position
 *  typed in or picked on the map. */
export type GcsSource = "home" | "coords";
/** Which ground station Pick on map places (null: not picking). */
export type PickTarget = "first" | "second" | null;
/** What must be clear: the line only, or part of the first Fresnel zone (the plugin's choices). */
export type LosCriterion = "geometric" | "f2400" | "f900" | "custom";

export interface AntennaLosConfig {
  source: GcsSource;
  /** The position typed in or picked (degrees), kept while Home is chosen. */
  lat: number | null;
  lon: number | null;
  /** Antenna height above the ground, m. */
  height: number;
  criterion: LosCriterion;
  /** Custom Fresnel zone: frequency (MHz, as radios are labeled) and % of its radius clear. */
  customMhz: number;
  customPct: number;
  /** Earth curvature, with the effective Earth radius factor k. */
  curvature: boolean;
  kFactor: number;
  /** Speed the obstructed stretches are timed at, m/s; null: the vehicle's cruise airspeed
   *  (vehicleCruise). */
  cruise: number | null;
  /** A second ground station (another crew's, to hand the link over to): on or off, its position
   *  (typed or picked, degrees) and antenna height (m). It has the same radio and criterion. */
  second: boolean;
  lat2: number | null;
  lon2: number | null;
  height2: number;
}

/** The antenna and radio (one per PC: where the ground station stands and what radio it has,
 *  shared by every copy of the map; not in UI profiles). */
export const ANTENNA_LOS_KEY = "antennaLos.v1";

/** The plugin's defaults: a 5 ft mast, geometric line of sight, curvature with k = 4/3. */
export const DEFAULT_ANTENNA_LOS: AntennaLosConfig = {
  source: "home",
  lat: null,
  lon: null,
  height: 1.524,
  criterion: "geometric",
  customMhz: 2400,
  customPct: 60,
  curvature: true,
  kFactor: 4 / 3,
  cruise: null,
  second: false,
  lat2: null,
  lon2: null,
  height2: 1.524,
};

/** The plane's cruise airspeed, m/s (AIRSPEED_CRUISE; TRIM_ARSPD_CM, cm/s, before it), or null
 *  while not read (or not a plane: those are ArduPlane's). */
export function vehicleCruise(param: (name: string) => number | undefined): number | null {
  const v = param("AIRSPEED_CRUISE");
  if (v !== undefined && v > 0) return v;
  const cm = param("TRIM_ARSPD_CM");
  return cm !== undefined && cm > 0 ? cm / 100 : null;
}

export const CRITERIA: { id: LosCriterion; label: string; mhz?: number; pct?: number }[] = [
  { id: "geometric", label: "Geometric line of sight" },
  { id: "f2400", label: "2.4 GHz, 60% of the first Fresnel zone", mhz: 2400, pct: 60 },
  { id: "f900", label: "900 MHz, 30% of the first Fresnel zone", mhz: 900, pct: 30 },
  { id: "custom", label: "Custom Fresnel zone" },
];

/** A saved config over the defaults (an older one lacks newer fields). */
export function withDefaults(saved: Partial<AntennaLosConfig> | null | undefined): AntennaLosConfig {
  return { ...DEFAULT_ANTENNA_LOS, ...(saved ?? {}) };
}

/** What Rust checks against, from the chosen criterion. */
export function radioOf(c: AntennaLosConfig): LosRadio {
  const preset = CRITERIA.find((x) => x.id === c.criterion) ?? CRITERIA[0];
  const mhz = c.criterion === "custom" ? c.customMhz : preset.mhz;
  const pct = c.criterion === "custom" ? c.customPct : preset.pct;
  return {
    fresnel: mhz !== undefined && pct !== undefined && mhz > 0 ? { frequency: mhz * 1e6, clearance: Math.min(1, Math.max(0, pct / 100)) } : null,
    kFactor: c.curvature && c.kFactor > 0 ? c.kFactor : null,
  };
}

/** The home position the antenna stands at by default: the vehicle's (where it armed), else the
 *  mission's; null when neither is known (a 0, 0 home is none). */
export function homePosition(
  vehicleHome: { lat: number; lon: number } | null | undefined,
  missionHome: MissionItem | null | undefined,
): { lat: number; lon: number } | null {
  if (vehicleHome && (vehicleHome.lat !== 0 || vehicleHome.lon !== 0)) return { lat: vehicleHome.lat, lon: vehicleHome.lon };
  if (missionHome && (missionHome.x !== 0 || missionHome.y !== 0)) return { lat: missionHome.x, lon: missionHome.y };
  return null;
}

/** The antenna Rust checks from, or null when its position isn't known (Home with no home yet, or
 *  no position typed). */
export function antennaOf(c: AntennaLosConfig, home: { lat: number; lon: number } | null): LosAntenna | null {
  const at = c.source === "home" ? home : c.lat !== null && c.lon !== null ? { lat: c.lat, lon: c.lon } : null;
  return at ? { lat: at.lat, lon: at.lon, height: Math.max(0, c.height) } : null;
}

/** The second ground station's antenna, or null while it is off or has no position. */
export function secondAntennaOf(c: AntennaLosConfig): LosAntenna | null {
  return c.second && c.lat2 !== null && c.lon2 !== null ? { lat: c.lat2, lon: c.lon2, height: Math.max(0, c.height2) } : null;
}

/** Map data colors (the plugin's; the same in every theme). */
export const LOS_CSS: Record<Exclude<LosStatus, "unknown">, string> = { clear: "#1a9e4b", fresnel: "#e08a00", blocked: "#d42a2a" };
export const LOS_LABEL: Record<LosStatus, string> = {
  clear: "Clear",
  fresnel: "Fresnel zone obstructed",
  blocked: "Terrain blocked",
  unknown: "Terrain not known",
};
const rgba = (hex: string, a: number) => [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16) / 255).concat(a);
export const LOS_RGBA: Record<Exclude<LosStatus, "unknown">, number[]> = {
  clear: rgba(LOS_CSS.clear, 0.95),
  fresnel: rgba(LOS_CSS.fresnel, 0.95),
  blocked: rgba(LOS_CSS.blocked, 0.95),
};
/** With two ground stations, the stretches only one of them sees clearly (where both do is
 *  green, as with one; where neither does, the better of their two lines: orange or red). */
export const ONLY_CSS = { first: "#2f7fd8", second: "#a44fd8" };
export const ONLY_RGBA = { first: rgba(ONLY_CSS.first, 0.95), second: rgba(ONLY_CSS.second, 0.95) };
const RANK: Record<LosStatus, number> = { clear: 0, fresnel: 1, blocked: 2, unknown: -1 };

/** A piece of the path between two samples: its status from the one ground station (the worse of
 *  its ends; unknown if either is), or with two: "clear" where both see it clearly, "first" /
 *  "second" where only that one does, else the better of the two (unknown if either is). */
export type Piece = LosStatus | "first" | "second";

const worse = (a: LosStatus, b: LosStatus): LosStatus => (a === "unknown" || b === "unknown" ? "unknown" : RANK[a] >= RANK[b] ? a : b);

function pieceOf(one: LosStatus, two: LosStatus | null): Piece {
  if (two === null) return one;
  if (one === "unknown" || two === "unknown") return "unknown";
  if (one === "clear") return two === "clear" ? "clear" : "first";
  if (two === "clear") return "second";
  return RANK[one] <= RANK[two] ? one : two;
}

/** The second ground station's check, if it is of the same paths, sampled alike (the sampling is
 *  the path's, not the antenna's: a check of an older path is left out). */
function sameSamples(r: LosResult, r2: LosResult | null | undefined): LosResult | null {
  if (!r2 || r2.paths.length !== r.paths.length) return null;
  return r2.paths.every((p, i) => p.length === r.paths[i].length) ? r2 : null;
}

/** Each path's pieces: their two samples and their status. */
function pieces(r: LosResult, r2?: LosResult | null): { a: LosSample; b: LosSample; status: Piece }[][] {
  const two = sameSamples(r, r2);
  return r.paths.map((path, k) => {
    const out: { a: LosSample; b: LosSample; status: Piece }[] = [];
    for (let i = 0; i + 1 < path.length; i++) {
      const second = two ? worse(two.paths[k][i].status, two.paths[k][i + 1].status) : null;
      out.push({ a: path[i], b: path[i + 1], status: pieceOf(worse(path[i].status, path[i + 1].status), second) });
    }
    return out;
  });
}

/** The checked paths as polylines (lon, lat, m AMSL), one group per piece status (with a second
 *  ground station's check: who sees it). They replace the mission line (drawn over it, the two
 *  fought for the same pixels): an unknown group's color is null, the mission line's. */
export function losLines(r: LosResult, r2?: LosResult | null): { lines: Point3[][]; color: number[] | null }[] {
  const by: Record<Piece, Point3[][]> = { clear: [], first: [], second: [], fresnel: [], blocked: [], unknown: [] };
  for (const path of pieces(r, r2)) {
    let run: { status: Piece; pts: Point3[] } | null = null;
    for (const { a, b, status } of path) {
      const pa: Point3 = [a.lon, a.lat, a.alt];
      const pb: Point3 = [b.lon, b.lat, b.alt];
      if (run && run.status === status) run.pts.push(pb);
      else {
        run = { status, pts: [pa, pb] };
        by[status].push(run.pts);
      }
    }
  }
  return (["unknown", "clear", "first", "second", "fresnel", "blocked"] as const)
    .filter((s) => by[s].length)
    .map((s) => ({ lines: by[s], color: s === "unknown" ? null : s === "first" || s === "second" ? ONLY_RGBA[s] : LOS_RGBA[s] }));
}

/** How long an obstruction lasts, roughly: "<1s", "42s", "3m56s", "1h02m05s". */
export function obstructedTime(seconds: number): string {
  if (seconds < 1) return "<1s";
  const t = Math.round(seconds);
  const [h, m, sec] = [Math.floor(t / 3600), Math.floor((t % 3600) / 60), t % 60];
  const pad = (n: number) => String(n).padStart(2, "0");
  if (h) return `${h}h${pad(m)}m${pad(sec)}s`;
  return m ? `${m}m${pad(sec)}s` : `${sec}s`;
}

/** Obstructed stretches less than this much flight apart (at the cruise speed) are one. */
export const JOIN_GAP_S = 5;
/** An obstructed stretch from the very start of the path shorter than this much flight is left
 *  out: the takeoff, on the ground beside the antenna, where its line grazes the ground's bumps. */
export const TAKEOFF_S = 2;

/** A stretch of the path where the line of sight is obstructed: its worst status, length (m,
 *  along the path, climbs included) and the point halfway along it (where its label goes). */
export interface Obstruction {
  status: "fresnel" | "blocked";
  length: number;
  mid: Point3;
}

/** The checked paths' obstructed stretches: runs of pieces (as losLines) that are Fresnel or
 *  Blocked; with a second ground station's check, where neither sees the path clearly. A clear
 *  stretch shorter than `joinGap` (m) between two joins them into one, its length counted in; a
 *  longer one, an unknown piece or the end of a path ends one. One from the first point of the
 *  first path (the takeoff) shorter than `takeoff` (m) is left out. */
export function obstructions(r: LosResult, joinGap = 0, r2?: LosResult | null, takeoff = 0): Obstruction[] {
  const out: Obstruction[] = [];
  type Run = { status: "fresnel" | "blocked"; pts: Point3[]; len: number[] };
  pieces(r, r2).forEach((path, k) => {
    let run: Run | null = null;
    /** The run began at the path's first point (the takeoff, on the first path). */
    let fromStart = false;
    /** Clear pieces since the run's last obstructed one: their ends and lengths. */
    let gap: { pts: Point3[]; d: number[] } = { pts: [], d: [] };
    const close = () => {
      const length = run ? run.len[run.len.length - 1] : 0;
      if (run && !(fromStart && length < takeoff)) out.push({ status: run.status, length, mid: halfway(run.pts, run.len) });
      run = null;
      fromStart = false;
      gap = { pts: [], d: [] };
    };
    const add = (r: Run, p: Point3, d: number) => {
      r.pts.push(p);
      r.len.push(r.len[r.len.length - 1] + d);
    };
    path.forEach(({ a, b, status }, i) => {
      const pb: Point3 = [b.lon, b.lat, b.alt];
      const d = Math.hypot(distanceM(a.lat, a.lon, b.lat, b.lon), b.alt - a.alt);
      if (status === "unknown") return close();
      if (status === "clear" || status === "first" || status === "second") {
        if (!run) return;
        gap.pts.push(pb);
        gap.d.push(d);
        // Too long to join: the run ends where it was last obstructed (the gap isn't in it).
        if (gap.d.reduce((x, y) => x + y, 0) >= joinGap) close();
        return;
      }
      if (!run) {
        run = { status, pts: [[a.lon, a.lat, a.alt]], len: [0] };
        fromStart = k === 0 && i === 0;
      } else gap.pts.forEach((p, k) => add(run!, p, gap.d[k]));
      gap = { pts: [], d: [] };
      if (status === "blocked") run.status = "blocked";
      add(run, pb, d);
    });
    close();
  });
  return out;
}

/** A stretch of the path both ground stations see clearly: the window to hand the link over in.
 *  Its length (m, along the path, climbs included) and the point halfway along it. */
export interface Overlap {
  length: number;
  mid: Point3;
}

/** Overlaps shorter than this much flight are left out: where the two stations' coverage only
 *  touches, too short to hand the link over in. */
export const MIN_OVERLAP_S = 2;

/** The stretches both ground stations see clearly (runs of pieces green with two: losLines),
 *  those shorter than `min` (m) left out; none without the second's check (or with one of
 *  another path). */
export function overlaps(r: LosResult, r2: LosResult | null | undefined, min = 0): Overlap[] {
  if (!sameSamples(r, r2)) return [];
  const out: Overlap[] = [];
  for (const path of pieces(r, r2)) {
    let pts: Point3[] = [];
    let len: number[] = [];
    const close = () => {
      if (pts.length > 1 && len[len.length - 1] >= min) out.push({ length: len[len.length - 1], mid: halfway(pts, len) });
      pts = [];
      len = [];
    };
    for (const { a, b, status } of path) {
      if (status !== "clear") {
        close();
        continue;
      }
      if (!pts.length) {
        pts = [[a.lon, a.lat, a.alt]];
        len = [0];
      }
      pts.push([b.lon, b.lat, b.alt]);
      len.push(len[len.length - 1] + Math.hypot(distanceM(a.lat, a.lon, b.lat, b.lon), b.alt - a.alt));
    }
    close();
  }
  return out;
}

/** The share (0..1) of the checked paths' length whose terrain isn't known (yet), as losLines
 *  colors them: none found obstructed there means nothing about it. */
export function unknownShare(r: LosResult, r2?: LosResult | null): number {
  let all = 0;
  let unknown = 0;
  for (const path of pieces(r, r2)) {
    for (const { a, b, status } of path) {
      const d = Math.hypot(distanceM(a.lat, a.lon, b.lat, b.lon), b.alt - a.alt);
      all += d;
      if (status === "unknown") unknown += d;
    }
  }
  return all > 0 ? unknown / all : 0;
}

/** The point `len` (running lengths) puts halfway along `pts` (the short way across the
 *  antimeridian). */
export function halfway(pts: Point3[], len: number[]): Point3 {
  const half = len[len.length - 1] / 2;
  let i = 1;
  while (i < len.length - 1 && len[i] < half) i++;
  const f = len[i] > len[i - 1] ? (half - len[i - 1]) / (len[i] - len[i - 1]) : 0;
  const [a, b] = [pts[i - 1], pts[i]];
  const dLon = ((((b[0] - a[0] + 180) % 360) + 360) % 360) - 180;
  const lon = ((((a[0] + dLon * f + 180) % 360) + 360) % 360) - 180;
  return [lon, a[1] + (b[1] - a[1]) * f, a[2] + (b[2] - a[2]) * f];
}
