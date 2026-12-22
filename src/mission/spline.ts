// The curve a copter flies to a SPLINE_WAYPOINT: one shape for the PLAN / DATA maps, the Mission
// Graph and the ground check, so the line drawn is the line checked.
//
// ArduCopter flies a spline leg as a cubic Hermite curve between its ends (AC_WPNav and
// SplineCurve, read for their behavior). The vector it leaves the start with, and the one it
// reaches the end with, follow its legs before and after:
// - start: stopped there (no leg before, a hold, a non-waypoint, or the altitude frame changes
//   between Terrain and not) → none; after a straight leg → that leg (its whole length); after a
//   spline → that spline's end vector;
// - end: stops there (no leg after, a delay, or the frame changes) → none; a straight leg after →
//   from the end to the next point; a spline after → from the start to the next point;
// - both scaled down together when their lengths add up to more than four times the leg (no big
//   swing out before a short leg).
// With neither vector it is the straight line.

import { t } from "@lingui/core/macro";
import type { MissionItem } from "../core/types";

export const SPLINE_WAYPOINT = 82;
const TERRAIN = 10;
/** MAV_CMD_NAV_RETURN_TO_LAUNCH. */
const RTL = 20;
const WAYPOINT = 16;

export type Pt = { lat: number; lon: number };
type V = [number, number];

/** A leg's end, in the order flown. */
export interface SplineEnd extends Pt {
  /** The leg to it is a spline. */
  spline: boolean;
  /** The vehicle flies through it without stopping (a waypoint or spline waypoint, no delay). */
  through: boolean;
  /** Its altitude is above terrain (Terrain frame): a change between legs stops the vehicle. */
  terrain?: boolean;
}

/** Whether a mission item is flown through without stopping (for SplineEnd.through). */
export const flownThrough = (it: MissionItem | null | undefined): boolean =>
  !!it && (it.command === WAYPOINT || it.command === SPLINE_WAYPOINT) && !(it.param1 > 0);

/** Points along each curve (evenly spaced), and the steps it is computed in first. */
const STEPS = 64;
const FINE = 1024;

/** Points along the spline leg to `ends[k]` (from `ends[k - 1]`), STEPS + 1 of them evenly spaced
 *  along it (the middle one halfway), its ends exactly on the two points; null when that leg is
 *  straight or there is none before it. */
export function splineCurve(ends: readonly SplineEnd[], k: number): Pt[] | null {
  const b = ends[k];
  const a = ends[k - 1];
  if (!b?.spline || !a) return null;
  // East / north meters from `a` (the short way round the antimeridian).
  const cos = Math.cos((a.lat * Math.PI) / 180);
  const M = 111_320;
  const en = (p: Pt): V => [(((p.lon - a.lon + 540) % 360) - 180) * M * cos, (p.lat - a.lat) * M];
  const sub = (p: V, q: V): V => [p[0] - q[0], p[1] - q[1]];
  const B = en(b);
  const len = Math.hypot(B[0], B[1]);
  if (len < 1)
    return [
      { lat: a.lat, lon: a.lon },
      { lat: b.lat, lon: b.lon },
    ];
  const none: V = [0, 0];
  const sameFrame = (p: SplineEnd, q: SplineEnd) => !!p.terrain === !!q.terrain;
  // The end vector of the spline from ends[j - 1] to ends[j] (in meters from `a`).
  const endVec = (j: number): V => {
    const next = ends[j + 1];
    if (!next || !ends[j].through || !sameFrame(ends[j], next)) return none;
    return sub(en(next), en(next.spline ? ends[j - 1] : ends[j]));
  };
  const before = ends[k - 2];
  const v0: V = !before || !a.through || !sameFrame(a, b) ? none : a.spline ? endVec(k - 1) : sub(none, en(before));
  const v1 = endVec(k);
  const sum = Math.hypot(v0[0], v0[1]) + Math.hypot(v1[0], v1[1]);
  const scale = sum > 4 * len ? (4 * len) / sum : 1;
  // Finely along the curve, then STEPS + 1 points evenly spaced by length (the curve's own
  // parameter bunches them where a long end vector makes it slow).
  const fine: V[] = [];
  const dist = [0];
  for (let s = 0; s <= FINE; s++) {
    const u = s / FINE;
    const u2 = u * u;
    const u3 = u2 * u;
    const h10 = (u3 - 2 * u2 + u) * scale;
    const h01 = -2 * u3 + 3 * u2;
    const h11 = (u3 - u2) * scale;
    fine.push([h10 * v0[0] + h01 * B[0] + h11 * v1[0], h10 * v0[1] + h01 * B[1] + h11 * v1[1]]);
    if (s) dist.push(dist[s - 1] + Math.hypot(fine[s][0] - fine[s - 1][0], fine[s][1] - fine[s - 1][1]));
  }
  const out: Pt[] = [];
  for (let s = 0, j = 0; s <= STEPS; s++) {
    const at = (dist[FINE] * s) / STEPS;
    while (j < FINE - 1 && dist[j + 1] < at) j++;
    const f = dist[j + 1] > dist[j] ? (at - dist[j]) / (dist[j + 1] - dist[j]) : 0;
    const x = fine[j][0] + (fine[j + 1][0] - fine[j][0]) * f;
    const y = fine[j][1] + (fine[j + 1][1] - fine[j][1]) * f;
    let lon = a.lon + x / (M * cos);
    if (lon > 180) lon -= 360;
    else if (lon < -180) lon += 360;
    out.push({ lat: a.lat + y / M, lon });
  }
  out[0] = { lat: a.lat, lon: a.lon };
  out[STEPS] = { lat: b.lat, lon: b.lon };
  return out;
}

/** Why a copter stops at a waypoint its spline path would otherwise fly through (a hover note
 *  on its marker and its Frame cell). */
export const splineStopNote = () =>
  t`The copter stops here: the altitude frame changes between Terrain and not, and ArduCopter can't fly a spline through that change. To fly through, use Terrain on both sides, or Absolute / Relative on both.`;

/** The waypoints (item indexes) where a copter stops on its spline path for a change of altitude
 *  frame between Terrain and not: flown through otherwise, with a spline leg in or out. Along the
 *  mission in list order (geo.ts's missionPath), as pathCurves. */
export function splineStops(path: readonly { index: number; lat: number; lon: number }[], items: readonly MissionItem[], copter: boolean): Set<number> {
  const out = new Set<number>();
  if (!copter) return out;
  const end = (k: number) => (path[k].index >= 0 ? items[path[k].index] : null);
  for (let k = 0; k + 1 < path.length; k++) {
    const it = end(k);
    const next = end(k + 1);
    if (!it || !next || !flownThrough(it)) continue;
    if (it.command !== SPLINE_WAYPOINT && next.command !== SPLINE_WAYPOINT) continue;
    if ((it.frame === TERRAIN) !== (next.frame === TERRAIN)) out.add(path[k].index);
  }
  return out;
}

/** A RETURN_TO_LAUNCH between path point `k` and the next: the vehicle stops at `k` (the RTL has
 *  no location to aim at, ModeAuto::get_spline_from_cmd). */
function rtlBefore(path: readonly { index: number }[], items: readonly MissionItem[], k: number): boolean {
  return k + 1 < path.length && items.slice(path[k].index + 1, path[k + 1].index).some((it) => it.command === RTL);
}

/** What shapes pathCurves' (and splineStops') curves, as a string: a cache key. Each point's
 *  place, command, delay and Terrain frame, a RETURN_TO_LAUNCH before the next one, and whether a
 *  copter flies it. */
export function curvesKey(path: readonly { index: number; lat: number; lon: number }[], items: readonly MissionItem[], copter: boolean): string {
  return (
    `${copter}|` +
    path
      .map((p, k) => {
        const it = p.index >= 0 ? items[p.index] : null;
        return `${p.index}:${p.lon},${p.lat}${copter && it ? `:${it.command}:${it.param1 > 0}:${it.frame}${rtlBefore(path, items, k) ? ":rtl" : ""}` : ""}`;
      })
      .join(";")
  );
}

/** The spline legs of a mission drawn in list order (geo.ts's missionPath: home, then each
 *  positional item), by the index of the item each goes to; none unless a copter flies it. */
export function pathCurves(path: readonly { index: number; lat: number; lon: number }[], items: readonly MissionItem[], copter: boolean): Map<number, Pt[]> {
  const out = new Map<number, Pt[]>();
  if (!copter || !items.some((it) => it.command === SPLINE_WAYPOINT)) return out;
  const rtlNext = (k: number) => rtlBefore(path, items, k);
  const ends: SplineEnd[] = path.map((p, k) => {
    const it = p.index >= 0 ? items[p.index] : null;
    return { lat: p.lat, lon: p.lon, spline: it?.command === SPLINE_WAYPOINT, through: flownThrough(it) && !rtlNext(k), terrain: it?.frame === TERRAIN };
  });
  ends.forEach((_, k) => {
    const curve = splineCurve(ends, k);
    if (curve) out.set(path[k].index, curve);
  });
  return out;
}

/** A DO_JUMP's leg as a copter flies it when it jumps to a spline waypoint: a curve from the
 *  waypoint it jumps from (arriving as it does along the path before it) to the target, aimed on at
 *  the point after the target; as terrainLegs.flownVisits curves it. Null when the target isn't a
 *  spline waypoint, or not a copter. `path`: geo.ts's missionPath. */
export function jumpCurve(
  path: readonly { index: number; lat: number; lon: number }[],
  items: readonly MissionItem[],
  jump: { fromIndex: number; toIndex: number },
  copter: boolean,
): Pt[] | null {
  if (!copter || items[jump.toIndex]?.command !== SPLINE_WAYPOINT) return null;
  const kFrom = path.findIndex((p) => p.index === jump.fromIndex);
  const kTo = path.findIndex((p) => p.index === jump.toIndex);
  if (kFrom < 0 || kTo < 0) return null;
  const endAt = (k: number): SplineEnd => {
    const it = path[k].index >= 0 ? items[path[k].index] : null;
    return { lat: path[k].lat, lon: path[k].lon, spline: it?.command === SPLINE_WAYPOINT, through: flownThrough(it), terrain: it?.frame === TERRAIN };
  };
  const ends = [...(kFrom > 0 ? [endAt(kFrom - 1)] : []), endAt(kFrom), endAt(kTo), ...(kTo + 1 < path.length ? [endAt(kTo + 1)] : [])];
  return splineCurve(ends, kFrom > 0 ? 2 : 1);
}

/** A curve's points as [lon, lat], each longitude within 180° of the one before (continuous across
 *  the antimeridian, as a map line needs before it is split there). */
export function curveLonLat(curve: readonly Pt[]): [number, number][] {
  const out: [number, number][] = [];
  let shift = 0;
  curve.forEach((p, k) => {
    if (k) {
      const d = p.lon + shift - out[k - 1][0];
      if (d > 180) shift -= 360;
      else if (d < -180) shift += 360;
    }
    out.push([p.lon + shift, p.lat]);
  });
  return out;
}
