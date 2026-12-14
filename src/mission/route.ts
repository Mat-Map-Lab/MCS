// Shortest order to fly through a set of waypoints (an open traveling-salesman path), from a
// fixed point before them to a fixed point after them; either end may be left free.
import { distanceM } from "../core/fields";

export interface LatLon {
  lat: number;
  lon: number;
}

/** Up to this many points the order is exact (Held-Karp); past it, a heuristic. */
export const EXACT_MAX = 12;

/** The order (indices into `pts`) with the shortest path start → pts… → end. `start` / `end`
 *  null: that end is free. Exact up to EXACT_MAX points, else nearest neighbor then 2-opt and
 *  Or-opt until nothing improves. */
export function shortestOrder(pts: LatLon[], start: LatLon | null, end: LatLon | null): number[] {
  const n = pts.length;
  if (n < 2) return pts.map((_, i) => i);
  // Nodes 0..n-1 are the points, n is the start and n+1 the end; a free end is 0 from everything.
  const S = n;
  const E = n + 1;
  const all = [...pts, start, end];
  const d = Array.from({ length: n + 2 }, () => new Float64Array(n + 2));
  for (let i = 0; i < n + 2; i++) {
    for (let j = i + 1; j < n + 2; j++) {
      const a = all[i];
      const b = all[j];
      d[i][j] = d[j][i] = a && b ? distanceM(a.lat, a.lon, b.lat, b.lon) : 0;
    }
  }
  return n <= EXACT_MAX ? heldKarp(n, d, S, E) : improve(nearest(n, d, S), d, S, E);
}

/** Total length of start → order… → end (free ends count 0). */
export function pathLength(pts: LatLon[], order: number[], start: LatLon | null, end: LatLon | null): number {
  const seq = [start, ...order.map((i) => pts[i]), end].filter((p): p is LatLon => p !== null);
  let total = 0;
  for (let i = 1; i < seq.length; i++) total += distanceM(seq[i - 1].lat, seq[i - 1].lon, seq[i].lat, seq[i].lon);
  return total;
}

function heldKarp(n: number, d: Float64Array[], S: number, E: number): number[] {
  const full = 1 << n;
  const cost = new Float64Array(full * n).fill(Infinity);
  const from = new Int8Array(full * n).fill(-1);
  for (let j = 0; j < n; j++) cost[(1 << j) * n + j] = d[S][j];
  for (let mask = 1; mask < full; mask++) {
    for (let j = 0; j < n; j++) {
      const c = cost[mask * n + j];
      if (!(mask & (1 << j)) || c === Infinity) continue;
      for (let k = 0; k < n; k++) {
        if (mask & (1 << k)) continue;
        const next = mask | (1 << k);
        const nc = c + d[j][k];
        if (nc < cost[next * n + k]) {
          cost[next * n + k] = nc;
          from[next * n + k] = j;
        }
      }
    }
  }
  let best = Infinity;
  let last = 0;
  for (let j = 0; j < n; j++) {
    const c = cost[(full - 1) * n + j] + d[j][E];
    if (c < best) [best, last] = [c, j];
  }
  const order: number[] = [];
  for (let mask = full - 1, j = last; j >= 0; ) {
    order.push(j);
    const p = from[mask * n + j];
    mask &= ~(1 << j);
    j = p;
  }
  return order.reverse();
}

function nearest(n: number, d: Float64Array[], S: number): number[] {
  const left = new Set(Array.from({ length: n }, (_, i) => i));
  const order: number[] = [];
  for (let at = S; left.size; ) {
    let best = -1;
    for (const k of left) if (best < 0 || d[at][k] < d[at][best]) best = k;
    order.push(best);
    left.delete(best);
    at = best;
  }
  return order;
}

/** 2-opt and Or-opt (moving runs of 1-3 points) on the open path S → order → E. */
function improve(order: number[], d: Float64Array[], S: number, E: number): number[] {
  const r = [S, ...order, E];
  const m = r.length;
  const GAIN = 1e-6;
  for (let pass = 0, better = true; better && pass < 1000; pass++) {
    better = false;
    for (let i = 1; i < m - 2; i++) {
      for (let k = i + 1; k < m - 1; k++) {
        const delta = d[r[i - 1]][r[k]] + d[r[i]][r[k + 1]] - d[r[i - 1]][r[i]] - d[r[k]][r[k + 1]];
        if (delta < -GAIN) {
          for (let a = i, b = k; a < b; a++, b--) [r[a], r[b]] = [r[b], r[a]];
          better = true;
        }
      }
    }
    for (let len = 1; len <= 3; len++) {
      for (let i = 1; i + len < m; i++) {
        const j = i + len - 1; // the run r[i..j]
        const cut = d[r[i - 1]][r[j + 1]] - d[r[i - 1]][r[i]] - d[r[j]][r[j + 1]];
        for (let p = 0; p < m - 1; p++) {
          if (p >= i - 1 && p <= j) continue; // put it between r[p] and r[p+1]
          const fwd = d[r[p]][r[i]] + d[r[j]][r[p + 1]] - d[r[p]][r[p + 1]];
          const rev = d[r[p]][r[j]] + d[r[i]][r[p + 1]] - d[r[p]][r[p + 1]];
          if (cut + Math.min(fwd, rev) >= -GAIN) continue;
          const run = r.slice(i, j + 1);
          if (rev < fwd) run.reverse();
          r.splice(i, len);
          r.splice(p < i ? p + 1 : p + 1 - len, 0, ...run);
          better = true;
          break;
        }
      }
    }
  }
  return r.slice(1, -1);
}

// ---------------------------------------------------------------- stops flown more than one way
/** One way to fly a stop: where it is entered and left, and the length flown inside it (m). A
 *  waypoint is one way (entry = exit, length 0); a survey has one per corner it can start at. */
export interface Way {
  entry: LatLon;
  exit: LatLon;
  length: number;
}

/** A stop as its ways (at least one). */
export type Stop = Way[];

/** Up to this many stops the order and ways are exact (Held-Karp over each stop's ways). */
export const EXACT_STOPS = 12;

/** The order (indices into `stops`) and each stop's way (index into it, by stop) with the
 *  shortest path start → each stop's entry, inside it, exit → … → end. Exact up to EXACT_STOPS
 *  stops; past it nearest neighbor, then moves of runs and reversals, with the ways picked best
 *  for each order tried (exact for that order). Waypoints only: same as shortestOrder. */
export function shortestStops(stops: Stop[], start: LatLon | null, end: LatLon | null): { order: number[]; way: number[] } {
  const n = stops.length;
  // Waypoints only (one way each, left where entered): plain points.
  if (stops.every((s) => s.length === 1 && s[0].entry.lat === s[0].exit.lat && s[0].entry.lon === s[0].exit.lon && s[0].length === 0)) {
    return { order: shortestOrder(stops.map((s) => s[0].entry), start, end), way: stops.map(() => 0) };
  }
  if (n <= EXACT_STOPS) return heldKarpWays(stops, start, end);
  let order = nearestWays(stops, start);
  let way = waysFor(stops, order, start, end);
  // Reorder with each stop's way fixed (moves checked in constant time), then pick the best ways
  // for the new order; again until neither helps.
  for (let round = 0; round < 20; round++) {
    order = improveFixed(stops, order, way.way, start, end);
    const next = waysFor(stops, order, start, end);
    const gain = way.length - next.length;
    way = next;
    if (gain < 1e-6) break;
  }
  return { order, way: way.way };
}

/** 2-opt and Or-opt on start → order → end with each stop flown way `way[stop]`: the distance
 *  from one stop to the next is from its exit to the next one's entry (not the same both ways
 *  round), so a reversed run is costed by prefix sums of both directions. */
function improveFixed(stops: Stop[], order: number[], way: number[], start: LatLon | null, end: LatLon | null): number[] {
  const n = stops.length;
  const S = n;
  const E = n + 1;
  const exitOf = (k: number) => (k === S ? start : k === E ? null : stops[k][way[k]].exit);
  const entryOf = (k: number) => (k === E ? end : k === S ? null : stops[k][way[k]].entry);
  const d = Array.from({ length: n + 2 }, (_, a) => Float64Array.from({ length: n + 2 }, (_, b) => between(exitOf(a), entryOf(b))));
  const r = [S, ...order, E];
  const m = r.length;
  const fwd = new Float64Array(m);
  const rev = new Float64Array(m);
  // fwd[i]: r[0]→…→r[i] forward; rev[i]: the same legs flown backward (r[i]→…→r[0]).
  const sums = () => {
    for (let i = 1; i < m; i++) {
      fwd[i] = fwd[i - 1] + d[r[i - 1]][r[i]];
      rev[i] = rev[i - 1] + d[r[i]][r[i - 1]];
    }
  };
  sums();
  const GAIN = 1e-6;
  for (let pass = 0, better = true; better && pass < 1000; pass++) {
    better = false;
    for (let i = 1; i < m - 2; i++) {
      for (let k = i + 1; k < m - 1; k++) {
        // Reverse r[i..k].
        const inside = rev[k] - rev[i] - (fwd[k] - fwd[i]);
        const delta = d[r[i - 1]][r[k]] + d[r[i]][r[k + 1]] - d[r[i - 1]][r[i]] - d[r[k]][r[k + 1]] + inside;
        if (delta < -GAIN) {
          for (let a = i, b = k; a < b; a++, b--) [r[a], r[b]] = [r[b], r[a]];
          sums();
          better = true;
        }
      }
    }
    for (let len = 1; len <= 3; len++) {
      for (let i = 1; i + len < m; i++) {
        const j = i + len - 1; // the run r[i..j], moved as it is
        const cut = d[r[i - 1]][r[j + 1]] - d[r[i - 1]][r[i]] - d[r[j]][r[j + 1]];
        for (let p = 0; p < m - 1; p++) {
          if (p >= i - 1 && p <= j) continue; // put it between r[p] and r[p+1]
          if (cut + d[r[p]][r[i]] + d[r[j]][r[p + 1]] - d[r[p]][r[p + 1]] >= -GAIN) continue;
          const run = r.slice(i, j + 1);
          r.splice(i, len);
          r.splice(p < i ? p + 1 : p + 1 - len, 0, ...run);
          sums();
          better = true;
          break;
        }
      }
    }
  }
  return r.slice(1, -1);
}

const between = (a: LatLon | null, b: LatLon | null) => (a && b ? distanceM(a.lat, a.lon, b.lat, b.lon) : 0);

/** Total length of start → the stops in `order`, each flown its way `way[stop]` → end. */
export function stopsLength(stops: Stop[], order: number[], way: number[], start: LatLon | null, end: LatLon | null): number {
  let total = 0;
  let at = start;
  for (const k of order) {
    const w = stops[k][way[k]];
    total += between(at, w.entry) + w.length;
    at = w.exit;
  }
  return total + between(at, end);
}

/** The best way for each stop with the stops in this order (dynamic programming along it). */
function waysFor(stops: Stop[], order: number[], start: LatLon | null, end: LatLon | null): { length: number; way: number[] } {
  let cost = stops[order[0]].map((w) => between(start, w.entry) + w.length);
  const back: Int16Array[] = [];
  for (let i = 1; i < order.length; i++) {
    const prev = stops[order[i - 1]];
    const here = stops[order[i]];
    const next = new Array<number>(here.length).fill(Infinity);
    const from = new Int16Array(here.length);
    here.forEach((w, b) => {
      prev.forEach((p, a) => {
        const c = cost[a] + between(p.exit, w.entry) + w.length;
        if (c < next[b]) [next[b], from[b]] = [c, a];
      });
    });
    back.push(from);
    cost = next;
  }
  const last = stops[order[order.length - 1]];
  let b = 0;
  let length = Infinity;
  last.forEach((w, k) => {
    const c = cost[k] + between(w.exit, end);
    if (c < length) [length, b] = [c, k];
  });
  const way = new Array<number>(stops.length).fill(0);
  for (let i = order.length - 1; i >= 0; i--) {
    way[order[i]] = b;
    if (i > 0) b = back[i - 1][b];
  }
  return { length, way };
}

function nearestWays(stops: Stop[], start: LatLon | null): number[] {
  const left = new Set(stops.map((_, i) => i));
  const order: number[] = [];
  for (let at = start; left.size; ) {
    let best = -1;
    let bestW = 0;
    let bestD = Infinity;
    for (const k of left) {
      stops[k].forEach((w, j) => {
        const d = between(at, w.entry) + w.length;
        if (d < bestD) [best, bestW, bestD] = [k, j, d];
      });
    }
    order.push(best);
    left.delete(best);
    at = stops[best][bestW].exit;
  }
  return order;
}

/** Held-Karp over (stops visited, last stop, its way). */
function heldKarpWays(stops: Stop[], start: LatLon | null, end: LatLon | null): { order: number[]; way: number[] } {
  const n = stops.length;
  // States: every (stop, way), numbered; base[k] is stop k's first.
  const base: number[] = [];
  const stopOf: number[] = [];
  const ways: Way[] = [];
  stops.forEach((s, k) => {
    base.push(ways.length);
    s.forEach((w) => {
      stopOf.push(k);
      ways.push(w);
    });
  });
  const V = ways.length;
  const d = Array.from({ length: V }, (_, a) => Float64Array.from(ways, (w) => between(ways[a].exit, w.entry) + w.length));
  const full = 1 << n;
  const cost = new Float64Array(full * V).fill(Infinity);
  const from = new Int32Array(full * V).fill(-1);
  for (let b = 0; b < V; b++) cost[(1 << stopOf[b]) * V + b] = between(start, ways[b].entry) + ways[b].length;
  for (let mask = 1; mask < full; mask++) {
    for (let a = 0; a < V; a++) {
      const c = cost[mask * V + a];
      if (c === Infinity) continue;
      for (let k = 0; k < n; k++) {
        if (mask & (1 << k)) continue;
        const next = mask | (1 << k);
        for (let b = base[k]; b < base[k] + stops[k].length; b++) {
          const nc = c + d[a][b];
          if (nc < cost[next * V + b]) {
            cost[next * V + b] = nc;
            from[next * V + b] = a;
          }
        }
      }
    }
  }
  let best = Infinity;
  let last = 0;
  for (let a = 0; a < V; a++) {
    const c = cost[(full - 1) * V + a] + between(ways[a].exit, end);
    if (c < best) [best, last] = [c, a];
  }
  const order: number[] = [];
  const way = new Array<number>(n).fill(0);
  for (let mask = full - 1, a = last; a >= 0; ) {
    const k = stopOf[a];
    order.push(k);
    way[k] = a - base[k];
    const p = from[mask * V + a];
    mask &= ~(1 << k);
    a = p;
  }
  return { order: order.reverse(), way };
}
