// Shortest order through waypoints: exact for small runs, close for large ones.
import { describe, expect, it } from "vitest";
import { EXACT_MAX, EXACT_STOPS, type LatLon, type Stop, pathLength, shortestOrder, shortestStops, stopsLength } from "./route";

/** Deterministic pseudo-random points within ~2 km. */
function points(n: number, seed: number): LatLon[] {
  let x = seed;
  const rnd = () => ((x = (x * 1103515245 + 12345) % 2147483648) / 2147483648);
  return Array.from({ length: n }, () => ({ lat: 40 + rnd() * 0.02, lon: -87 + rnd() * 0.02 }));
}

function permutations(n: number): number[][] {
  if (n === 1) return [[0]];
  return permutations(n - 1).flatMap((p) => Array.from({ length: n }, (_, i) => [...p.slice(0, i), n - 1, ...p.slice(i)]));
}

describe("shortestOrder", () => {
  it("matches brute force, with fixed ends and with free ends", () => {
    for (let seed = 1; seed <= 10; seed++) {
      const [s, e, ...pts] = points(9, seed);
      for (const [start, end] of [[s, e], [s, null], [null, e], [null, null]] as const) {
        const best = Math.min(...permutations(pts.length).map((p) => pathLength(pts, p, start, end)));
        const got = shortestOrder(pts, start, end);
        expect([...got].sort((a, b) => a - b)).toEqual(pts.map((_, i) => i));
        expect(pathLength(pts, got, start, end)).toBeCloseTo(best, 3);
      }
    }
  });

  it("untangles a zig-zag along a line", () => {
    const pts = [0, 4, 1, 3, 2].map((k) => ({ lat: 40, lon: -87 + k * 0.001 }));
    expect(shortestOrder(pts, { lat: 40, lon: -87.001 }, { lat: 40, lon: -86.99 })).toEqual([0, 2, 4, 3, 1]);
  });

  it("past the exact size, a valid order within a few % of a grid's optimum, quickly", () => {
    // A 6x6 grid, 100 m apart, from one corner to the next one along: the best path is 35 legs.
    const pts: LatLon[] = [];
    for (let i = 0; i < 6; i++) for (let j = 0; j < 6; j++) pts.push({ lat: 40 + i * 0.0009, lon: -87 + j * 0.00117 });
    const shuffled = [...pts].sort((a, b) => Math.sin(a.lat * 1e5 + a.lon * 3e5) - Math.sin(b.lat * 1e5 + b.lon * 3e5));
    expect(shuffled.length).toBeGreaterThan(EXACT_MAX);
    const t = performance.now();
    const got = shortestOrder(shuffled, null, null);
    expect(performance.now() - t).toBeLessThan(500);
    expect(new Set(got).size).toBe(36);
    const leg = pathLength(pts, [0, 1], null, null);
    expect(pathLength(shuffled, got, null, null)).toBeLessThan(35 * leg * 1.08);
  });

  it("a 300-point run stays fast", () => {
    const pts = points(300, 7);
    const t = performance.now();
    const got = shortestOrder(pts, pts[0], null);
    expect(performance.now() - t).toBeLessThan(3000);
    expect(new Set(got).size).toBe(300);
  });
});

/** Stops from points: every third one a "survey" with 4 ways (its corners of a ~300 m box,
 *  entered at one and left at the opposite, 1 km flown inside). */
function stops(n: number, seed: number): Stop[] {
  return points(n, seed).map((p, i) => {
    if (i % 3 !== 0) return [{ entry: p, exit: p, length: 0 }];
    const c = [0, 1, 2, 3].map((k) => ({ lat: p.lat + (k & 1) * 0.003, lon: p.lon + (k >> 1) * 0.004 }));
    return [0, 1, 2, 3].map((k) => ({ entry: c[k], exit: c[3 - k], length: 1000 + k * 10 }));
  });
}

describe("shortestStops", () => {
  it("stops of one way are shortestOrder", () => {
    const pts = points(8, 3);
    const got = shortestStops(pts.map((p) => [{ entry: p, exit: p, length: 0 }]), pts[0], null);
    expect(got.order).toEqual(shortestOrder(pts, pts[0], null));
    expect(got.way).toEqual(pts.map(() => 0));
  });

  it("a stop of one way left somewhere else than entered isn't taken as a point", () => {
    // Along one line (steps of 0.001°): start 0, end 10, a survey flown 1 → 10, waypoints 2 and 3.
    // Taken as a point at 1 it would go first (legs 1 + 8 + 1 + 7); best is last (legs 2 + 1 + 2).
    const at = (k: number) => ({ lat: 0, lon: k * 0.001 });
    const st: Stop[] = [[{ entry: at(1), exit: at(10), length: 0 }], [{ entry: at(2), exit: at(2), length: 0 }], [{ entry: at(3), exit: at(3), length: 0 }]];
    const got = shortestStops(st, at(0), at(10));
    const step = stopsLength([[{ entry: at(0), exit: at(0), length: 0 }]], [0], [0], at(0), at(1));
    expect(stopsLength(st, got.order, got.way, at(0), at(10)) / step).toBeCloseTo(5, 3);
  });

  it("matches brute force over orders and ways", () => {
    for (let seed = 1; seed <= 6; seed++) {
      const [s, e] = points(2, seed + 100);
      const st = stops(6, seed);
      let best = Infinity;
      for (const p of permutations(st.length)) {
        for (let m = 0; m < 4 ** 2; m++) {
          const way = st.map(() => 0);
          way[0] = m % 4;
          way[3] = m >> 2;
          best = Math.min(best, stopsLength(st, p, way, s, e));
        }
      }
      const got = shortestStops(st, s, e);
      expect([...got.order].sort((a, b) => a - b)).toEqual(st.map((_, i) => i));
      expect(stopsLength(st, got.order, got.way, s, e)).toBeCloseTo(best, 3);
    }
  });

  it("past the exact size, never longer than flying the stops in the order given", () => {
    const st = stops(40, 5);
    expect(st.length).toBeGreaterThan(EXACT_STOPS);
    const [s] = points(1, 9);
    const t = performance.now();
    const got = shortestStops(st, s, null);
    const ms = performance.now() - t;
    expect(new Set(got.order).size).toBe(40);
    const given = st.map((_, i) => i);
    expect(stopsLength(st, got.order, got.way, s, null)).toBeLessThan(stopsLength(st, given, given.map(() => 0), s, null));
    expect(ms).toBeLessThan(3000);
  });
});
