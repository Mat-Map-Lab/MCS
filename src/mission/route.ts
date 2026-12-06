// Shortest order to fly through a set of waypoints (an open travelling-salesman path), from a
// fixed point before them to a fixed point after them; either end may be left free.
import { distanceM } from "../core/fields";

export interface LatLon {
  lat: number;
  lon: number;
}

/** Up to this many points the order is exact (Held-Karp); past it, a heuristic. */
export const EXACT_MAX = 12;

/** The order (indices into `pts`) with the shortest path start → pts… → end. `start` / `end`
 *  null: that end is free. Exact up to EXACT_MAX points, else nearest neighbour then 2-opt and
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
