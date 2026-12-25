// Dimensions on a runway's approaches, as on a CAD drawing: for each waypoint held there, a line
// beside the centerline from the runway's nearer end to the waypoint, with its distance. Pure
// geometry; drawn by panels/map/runwayOverlay.ts, on when RUNWAY_DIMS_KEY is.
import type { LonLat } from "./greatCircle";
import { type RunwayEnd, type RunwayEnds, alongRunway, onCenterline, pointFrom, runwayHeading, runwayLength } from "./runwayGeo";

/** The setting: dimensions shown (the RWY tab's checkbox). */
export const RUNWAY_DIMS_KEY = "plan.runwayDims";

/** A waypoint held on a runway's approach; `n`: its number in the mission. */
export interface HeldPoint {
  lat: number;
  lon: number;
  n: number;
  /** The end whose approach it is on. */
  end: RunwayEnd;
}
export interface RunwayDims {
  /** Extension lines, dimension lines and their arrowheads. */
  lines: LonLat[][];
  /** Each waypoint's distance (m) to the runway's nearer end, written at the middle of its line. */
  labels: { at: LonLat; n: number; m: number }[];
}

/** Lines are this far apart, as a share of the farthest distance, and at least this many meters. */
const STEP = 0.06;
const MIN_STEP_M = 15;

/** The dimensions of the waypoints held on runway `r`; one over the runway itself has none. */
export function runwayDims(r: RunwayEnds, held: readonly HeldPoint[]): RunwayDims {
  const out: RunwayDims = { lines: [], labels: [] };
  const heading = runwayHeading(r);
  const length = runwayLength(r);
  /** The point `along` meters past the threshold and `off` meters right of the centerline. */
  const at = (along: number, off: number): LonLat => {
    const c = onCenterline(r, along);
    const p = pointFrom(c.lat, c.lon, heading + 90, off);
    return [p.lon, p.lat];
  };
  const placed = held.map((p) => ({ n: p.n, along: alongRunway(r, p.lat, p.lon) }));
  // The approach to the threshold, then the one to the far end: `dir` points away from the runway.
  for (const [end, dir] of [
    [0, -1],
    [length, 1],
  ]) {
    const side = placed
      .map(({ n, along }) => ({ n, m: (along - end) * dir }))
      .filter(({ m }) => m >= 1)
      .sort((a, b) => a.m - b.m); // the nearest innermost, so no line crosses another's
    if (!side.length) continue;
    const step = Math.max(MIN_STEP_M, STEP * side[side.length - 1].m);
    const extension = (along: number, to: number) => out.lines.push([at(along, 0.25 * step), at(along, to + 0.3 * step)]);
    extension(end, side.length * step);
    side.forEach(({ n, m }, i) => {
      const off = (i + 1) * step;
      const far = end + dir * m;
      extension(far, off);
      out.lines.push([at(end, off), at(far, off)]);
      const head = Math.min(0.35 * step, m / 4);
      for (const [tip, back] of [
        [end, dir],
        [far, -dir],
      ])
        out.lines.push([at(tip + back * head, off - head / 3), at(tip, off), at(tip + back * head, off + head / 3)]);
      out.labels.push({ at: at(end + (dir * m) / 2, off), n, m });
    });
  }
  return out;
}
