// Where the log's vehicle was, for the Log Map in 2D and 3D: its pose at a moment, and each pass of
// its tracks near a point on screen (the right-click's Add bookmark here).
import type { Pose } from "../panels/map/motion";
import type { ReviewPath, ReviewSummary } from "../core/types";
import { isEkfPath } from "./reviewStore";

/** Moments nearer than this are one pass (the EKF and each GPS fly it together), s. */
const SAME_PASS_S = 5;
/** The heading is taken over at least this much of the track (m): a hover in place keeps it. */
const HEADING_SPAN_M = 2;
const D2R = Math.PI / 180;
const M_PER_DEG = 111_320;

/** Each pass of these tracks (screen points) within `px` of `pt`: the moment of its nearest point,
 *  in time order. A track that loops (a loiter circle) passes the same spot more than once. */
export function passesNear(tracks: { x: number[]; y: number[]; time: number[] }[], pt: { x: number; y: number }, px: number): number[] {
  const found: number[] = [];
  for (const tr of tracks) {
    let best: { d: number; t: number } | null = null;
    for (let i = 0; i <= tr.time.length; i++) {
      const d = i < tr.time.length ? Math.hypot(tr.x[i] - pt.x, tr.y[i] - pt.y) : Infinity;
      if (d < px) {
        if (!best || d < best.d) best = { d, t: tr.time[i] };
      } else if (best) {
        found.push(best.t);
        best = null;
      }
    }
  }
  found.sort((a, b) => a - b);
  return found.filter((t, i) => i === 0 || t - found[i - 1] >= SAME_PASS_S);
}

/** The track the vehicle is drawn on: the EKF's, else the first. */
export const mainPath = (summary: ReviewSummary | null): ReviewPath | null => summary?.paths.find((p) => isEkfPath(p.name)) ?? summary?.paths[0] ?? null;

/** Meters from point i to point j of `p`, flat (east, north, up). */
const offset = (p: ReviewPath, i: number, j: number): [number, number, number] => [
  (p.lon[j] - p.lon[i]) * M_PER_DEG * Math.cos(p.lat[i] * D2R),
  (p.lat[j] - p.lat[i]) * M_PER_DEG,
  p.alt[j] - p.alt[i],
];

/** The vehicle at moment `t` of track `p`: between its two points there, heading and climb along
 *  it (no roll: the track doesn't have it). Before the first point or after the last: there. Null:
 *  an empty track. */
export function poseAt(p: ReviewPath | null, t: number): Pose | null {
  const n = p?.time.length ?? 0;
  if (!p || !n) return null;
  // The last point at or before t (binary search).
  let lo = 0;
  let hi = n - 1;
  if (t <= p.time[0]) hi = 0;
  else
    while (lo < hi) {
      const mid = (lo + hi + 1) >> 1;
      if (p.time[mid] <= t) lo = mid;
      else hi = mid - 1;
    }
  const i = hi;
  const j = Math.min(n - 1, i + 1);
  const f = j > i && p.time[j] > p.time[i] ? Math.min(1, Math.max(0, (t - p.time[i]) / (p.time[j] - p.time[i]))) : 0;
  const mix = (a: number[]) => a[i] + (a[j] - a[i]) * f;
  // Heading and climb: over enough of the track on both sides to have a direction.
  let a = i;
  let b = j;
  const far = () => Math.hypot(...offset(p, a, b).slice(0, 2)) >= HEADING_SPAN_M;
  while (!far() && (a > 0 || b < n - 1)) {
    if (b < n - 1) b++;
    if (!far() && a > 0) a--;
  }
  const [e, nth, up] = offset(p, a, b);
  const flat = Math.hypot(e, nth);
  return {
    lat: mix(p.lat),
    lon: mix(p.lon),
    alt: mix(p.alt),
    roll: 0,
    pitch: flat > 0 ? Math.atan2(up, flat) / D2R : 0,
    yaw: flat > 0 ? (Math.atan2(e, nth) / D2R + 360) % 360 : 0,
  };
}

/** A track's color: the EKF's the first line color, each GPS the next ones. */
export function pathColor(paths: ReviewPath[], i: number, colors: string[]): string {
  const gps = paths.slice(0, i).filter((p) => !isEkfPath(p.name)).length;
  return isEkfPath(paths[i].name) ? colors[0] : colors[(1 + gps) % colors.length];
}
