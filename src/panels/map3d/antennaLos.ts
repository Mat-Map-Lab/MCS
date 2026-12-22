// The 3D Flight Map's Antenna LOS layer (brought in from the Antenna LOS plugin,
// Mat-Map-Lab/antennaLOS-mcsPlugin): where terrain stands between the ground stations' antennas
// and the aircraft. The mission path is drawn colored by the best line of sight any of them has
// (green clear, yellow Fresnel zone obstructed, red terrain blocked; hover it for each one's), with
// each antenna's marker and a live line from it to the
// vehicle. The math is Rust's (crates/mcs-map/src/antenna_los.rs); the ground stations, radio and
// cruise speed are the plan's (mission/gcs.ts, edited in PLAN > GCS). This file holds the plugin's
// obstruction criteria and the colors, and the obstructed stretches of the path with how long each
// takes to fly at the cruise speed, and with several ground stations (other crews taking the link
// over) where two or more see it: the windows to hand the link over in.
import { t } from "@lingui/core/macro";
import { distanceM } from "../../core/fields";
import { createStore } from "../../core/store";
import type { LosAntenna, LosCriterion, LosRadio, LosResult, LosSample, LosStatus, MissionItem } from "../../core/types";
import type { GroundStations } from "../../mission/gcs";
import type { Station } from "../../mission/gcsEdit";
import type { Point3 } from "./scene3d";

/** The plane's cruise airspeed, m/s (AIRSPEED_CRUISE; TRIM_ARSPD_CM, cm/s, before it), or null
 *  while not read (or not a plane: those are ArduPlane's). */
export function vehicleCruise(param: (name: string) => number | undefined): number | null {
  const v = param("AIRSPEED_CRUISE");
  if (v !== undefined && v > 0) return v;
  const cm = param("TRIM_ARSPD_CM");
  return cm !== undefined && cm > 0 ? cm / 100 : null;
}

export const CRITERIA: { id: LosCriterion; label: string; mhz?: number; pct?: number }[] = [
  {
    id: "geometric",
    get label() {
      return t`Geometric line of sight`;
    },
  },
  {
    id: "f2400",
    get label() {
      return t`2.4 GHz, 60% of the first Fresnel zone`;
    },
    mhz: 2400,
    pct: 60,
  },
  {
    id: "f900",
    get label() {
      return t`900 MHz, 30% of the first Fresnel zone`;
    },
    mhz: 900,
    pct: 30,
  },
  {
    id: "custom",
    get label() {
      return t`Custom Fresnel zone`;
    },
  },
];

/** What Rust checks against, from the plan's criterion. */
export function radioOf(c: GroundStations): LosRadio {
  const preset = CRITERIA.find((x) => x.id === c.criterion) ?? CRITERIA[0];
  const mhz = c.criterion === "custom" ? c.customMhz : preset.mhz;
  const pct = c.criterion === "custom" ? c.customPct : preset.pct;
  return {
    fresnel: mhz !== undefined && pct !== undefined && mhz > 0 ? { frequency: mhz * 1e6, clearance: Math.min(1, Math.max(0, pct / 100)) } : null,
    kFactor: c.curvature && c.kFactor > 0 ? c.kFactor : null,
  };
}

/** The home position home's ground station stands at: the vehicle's (where it armed), else the
 *  mission's; null when neither is known (a 0, 0 home is none). */
export function homePosition(
  vehicleHome: { lat: number; lon: number } | null | undefined,
  missionHome: MissionItem | null | undefined,
): { lat: number; lon: number } | null {
  if (vehicleHome && (vehicleHome.lat !== 0 || vehicleHome.lon !== 0)) return { lat: vehicleHome.lat, lon: vehicleHome.lon };
  if (missionHome && (missionHome.x !== 0 || missionHome.y !== 0)) return { lat: missionHome.x, lon: missionHome.y };
  return null;
}

/** The antenna Rust checks from, for a station. */
export const antennaOf = (s: Station): LosAntenna => ({ lat: s.lat, lon: s.lon, height: s.height });

/** The line of sight to the vehicle now from one station (null: no vehicle position, or not
 *  checked yet). */
export interface LiveLos {
  status: LosStatus;
  /** m against the criterion (negative: obstructed by that much); null when not known. */
  clearance: number | null;
}

/** Map data colors (the same in every theme): a green-yellow-red scale, by the best line any
 *  ground station has; gray where the terrain isn't known (yellow is the mission line's too: an
 *  unchecked stretch mustn't read as Fresnel). */
export const LOS_CSS: Record<Exclude<LosStatus, "unknown">, string> = { clear: "#1a9e4b", fresnel: "#f2c200", blocked: "#d42a2a" };
export const UNKNOWN_CSS = "#8a8f98";
/** Where two or more ground stations see the vehicle clearly (an Overlap: a handover window): the
 *  theme's --los-overlap, purple. */
export const OVERLAP_CSS = "var(--los-overlap)";
const OVERLAP_FALLBACK = "#9b5cff";
/** --los-overlap as RGBA for the 3D scene (WebGL takes no CSS variables). */
export function overlapRgba(): number[] {
  const v = typeof document === "undefined" ? "" : getComputedStyle(document.documentElement).getPropertyValue("--los-overlap").trim();
  return rgba(/^#[0-9a-f]{6}$/i.test(v) ? v : OVERLAP_FALLBACK, 0.95);
}
export const LOS_LABEL: Record<LosStatus, string> = {
  get clear() {
    return t({ message: "Clear", context: "line of sight: nothing in the way" });
  },
  get fresnel() {
    return t`Fresnel zone obstructed`;
  },
  get blocked() {
    return t`Terrain blocked`;
  },
  get unknown() {
    return t`Terrain not known`;
  },
};
const rgba = (hex: string, a: number) => [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16) / 255).concat(a);
export const LOS_RGBA: Record<LosStatus, number[]> = {
  clear: rgba(LOS_CSS.clear, 0.95),
  fresnel: rgba(LOS_CSS.fresnel, 0.95),
  blocked: rgba(LOS_CSS.blocked, 0.95),
  unknown: rgba(UNKNOWN_CSS, 0.9),
};
const RANK: Record<LosStatus, number> = { clear: 0, fresnel: 1, blocked: 2, unknown: -1 };

const worse = (a: LosStatus, b: LosStatus): LosStatus => (a === "unknown" || b === "unknown" ? "unknown" : RANK[a] >= RANK[b] ? a : b);

/** The best line among the stations' (null: that station's check left out): clear if any is,
 *  else unknown if any is (it might be clear), else the better of Fresnel and blocked. */
export function bestOf(st: readonly (LosStatus | null)[]): LosStatus {
  const known = st.filter((x): x is LosStatus => x !== null);
  if (known.includes("clear")) return "clear";
  if (!known.length || known.includes("unknown")) return "unknown";
  return known.reduce((b, x) => (RANK[x] < RANK[b] ? x : b));
}

/** A station's check, if it is of the same paths as the first's, sampled alike (the sampling is
 *  the path's, not the antenna's: a check of an older path is left out). */
function sameSamples(r: LosResult, r2: LosResult | null | undefined): LosResult | null {
  if (!r2 || r2.paths.length !== r.paths.length) return null;
  return r2.paths.every((p, i) => p.length === r.paths[i].length) ? r2 : null;
}

/** A piece of the path between two samples: the best line any station has there (each one's the
 *  worse of its ends), how many see it clearly, and over how many the terrain isn't known. */
interface Piece {
  a: LosSample;
  b: LosSample;
  status: LosStatus;
  clear: number;
  unknown: number;
}

/** Each path's pieces, from the stations' checks (`rs`, the first's sampling; a check of other
 *  paths is left out). */
function pieces(rs: readonly LosResult[]): Piece[][] {
  const r = rs[0];
  if (!r) return [];
  const all = rs.map((x, i) => (i === 0 ? x : sameSamples(r, x)));
  return r.paths.map((path, k) => {
    const out: Piece[] = [];
    for (let i = 0; i + 1 < path.length; i++) {
      const st = all.map((x) => (x ? worse(x.paths[k][i].status, x.paths[k][i + 1].status) : null));
      out.push({
        a: path[i],
        b: path[i + 1],
        status: bestOf(st),
        clear: st.filter((x) => x === "clear").length,
        unknown: st.filter((x) => x === "unknown").length,
      });
    }
    return out;
  });
}

/** Whether two or more of the checks count (handover windows can be found). */
export const severalChecked = (rs: readonly LosResult[]) => rs.length > 1 && rs.slice(1).some((x) => sameSamples(rs[0], x) !== null);

/** Each station's status at sample `i` of path `k` (null: its check is of another path). */
export function statusesAt(rs: readonly LosResult[], k: number, i: number): (LosStatus | null)[] {
  const r = rs[0];
  return rs.map((x, j) => (j === 0 || sameSamples(r, x) ? (x.paths[k]?.[i]?.status ?? null) : null));
}

/** The checked paths as polylines (lon, lat, m AMSL), one group per status of the best line any
 *  station has, and the Overlaps (two or more see it clearly, as `overlaps` finds them: `minOverlap`
 *  m or longer) in --los-overlap. They replace the mission line (drawn over it, the two fought for
 *  the same pixels). */
export function losLines(rs: readonly LosResult[], minOverlap = 0): { lines: Point3[][]; color: number[] }[] {
  type Kind = LosStatus | "overlap";
  const several = severalChecked(rs);
  const by: Record<Kind, Point3[][]> = { clear: [], overlap: [], fresnel: [], blocked: [], unknown: [] };
  for (const path of pieces(rs)) {
    let run: { kind: Kind; pts: Point3[]; length: number } | null = null;
    const close = () => {
      // An Overlap too short to hand over in is plain clear.
      if (run) by[run.kind === "overlap" && run.length < minOverlap ? "clear" : run.kind].push(run.pts);
      run = null;
    };
    for (const { a, b, status, clear } of path) {
      const kind: Kind = several && clear >= 2 ? "overlap" : status;
      const pb: Point3 = [b.lon, b.lat, b.alt];
      const d = Math.hypot(distanceM(a.lat, a.lon, b.lat, b.lon), b.alt - a.alt);
      if (run && run.kind === kind) {
        run.pts.push(pb);
        run.length += d;
      } else {
        close();
        run = { kind, pts: [[a.lon, a.lat, a.alt], pb], length: d };
      }
    }
    close();
  }
  const color = (k: Kind) => (k === "overlap" ? overlapRgba() : LOS_RGBA[k]);
  return (["unknown", "clear", "overlap", "fresnel", "blocked"] as const).filter((k) => by[k].length).map((k) => ({ lines: by[k], color: color(k) }));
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
 *  Blocked; with several stations' checks, where none sees the path clearly. A clear
 *  stretch shorter than `joinGap` (m) between two joins them into one, its length counted in; a
 *  longer one, an unknown piece or the end of a path ends one. One from the first point of the
 *  first path (the takeoff) shorter than `takeoff` (m) is left out. */
export function obstructions(rs: readonly LosResult[], joinGap = 0, takeoff = 0): Obstruction[] {
  const out: Obstruction[] = [];
  type Run = { status: "fresnel" | "blocked"; pts: Point3[]; len: number[] };
  pieces(rs).forEach((path, k) => {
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
      if (status === "clear") {
        if (!run) return;
        gap.pts.push(pb);
        gap.d.push(d);
        // Too long to join: the run ends where it was last obstructed (the gap isn't in it).
        if (gap.d.reduce((x, y) => x + y, 0) >= joinGap) close();
        return;
      }
      if (!run) {
        run = { status: status as "fresnel" | "blocked", pts: [[a.lon, a.lat, a.alt]], len: [0] };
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

/** A stretch of the path two or more ground stations see clearly: a window to hand the link over in.
 *  Its length (m, along the path, climbs included) and the point halfway along it. */
export interface Overlap {
  length: number;
  mid: Point3;
}

/** Overlaps shorter than this much flight are left out: where the two stations' coverage only
 *  touches, too short to hand the link over in. */
export const MIN_OVERLAP_S = 2;

/** The stretches two or more stations see clearly, those shorter than `min` (m) left out; none with only one station's check (or others' of
 *  another path). */
export function overlaps(rs: readonly LosResult[], min = 0): Overlap[] {
  if (!severalChecked(rs)) return [];
  const out: Overlap[] = [];
  for (const path of pieces(rs)) {
    let pts: Point3[] = [];
    let len: number[] = [];
    const close = () => {
      if (pts.length > 1 && len[len.length - 1] >= min) out.push({ length: len[len.length - 1], mid: halfway(pts, len) });
      pts = [];
      len = [];
    };
    for (const { a, b, clear } of path) {
      if (clear < 2) {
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
export function unknownShare(rs: readonly LosResult[]): number {
  return shareWhere(rs, (p) => p.status === "unknown");
}

/** The share (0..1) of the checked paths' length where a handover window could still be, once
 *  the terrain is known: fewer than two stations see it clearly, but two would with those whose
 *  terrain isn't known (one clear link there says nothing of a second). */
export function overlapUnknownShare(rs: readonly LosResult[]): number {
  return shareWhere(rs, (p) => p.clear < 2 && p.clear + p.unknown >= 2);
}

function shareWhere(rs: readonly LosResult[], counts: (p: Piece) => boolean): number {
  let all = 0;
  let some = 0;
  for (const path of pieces(rs)) {
    for (const p of path) {
      const d = Math.hypot(distanceM(p.a.lat, p.a.lon, p.b.lat, p.b.lon), p.b.alt - p.a.alt);
      all += d;
      if (counts(p)) some += d;
    }
  }
  return all > 0 ? some / all : 0;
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

// ---------------------------------------------------------------- the check, for PLAN > GCS
/** What a 3D Flight Map with Antenna LOS on found, for PLAN > GCS to show (the 3D map checks: it
 *  has the path as drawn and its terrain). */
export interface LosReport {
  /** The stations checked, in order (`live` follows it). */
  stations: Pick<Station, "key" | "name" | "color">[];
  /** Why the check failed (Rust's text), or null. */
  error: string | null;
  obstructed: Obstruction[];
  /** With several stations: the stretches two or more see clearly (the handover windows). */
  overlapped: Overlap[];
  /** The share (0..1) of the path whose terrain isn't known yet; null while not checked yet. */
  unknown: number | null;
  /** The same for the overlaps: where a second clear link isn't known yet (overlapUnknownShare). */
  overlapUnknown: number | null;
  /** Parts of the path are missing from the check: their altitude isn't known. */
  partial: boolean;
  /** The line to the vehicle now from each station. */
  live: (LiveLos | null)[];
  /** The vehicle's cruise airspeed (m/s), used while the plan has none; null while not read. */
  vehicleCruise: number | null;
}

/** The latest report and which map it is from (each 3D map with Antenna LOS on writes it; the one
 *  that wrote it clears it when it closes or turns Antenna LOS off). */
export const losReportStore = createStore<{ owner: object; report: LosReport } | null>(null);
