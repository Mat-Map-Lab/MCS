// Shortest order through waypoints: exact for small runs, close for large ones.
import { describe, expect, it } from "vitest";
import { EXACT_MAX, type LatLon, pathLength, shortestOrder } from "./route";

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
