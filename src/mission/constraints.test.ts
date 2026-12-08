// The waypoint constraint solver: locks hold, everything else moves as little as possible.
import { describe, expect, it } from "vitest";
import { distanceM } from "../core/fields";
import { type LockAttr, type SolvePoint, bearingJet, crossTrackJet, distanceJet, solve } from "./constraints";
import { bearingDeg } from "./geo";

/** Points on a line east along 40°N, ~850 m apart, 100 m up (Rel). */
const line = (n: number, locks: Record<number, LockAttr[]> = {}): SolvePoint[] =>
  Array.from({ length: n }, (_, i) => ({ lat: 40, lon: -87 + i * 0.01, alt: 100, frame: 3, locks: locks[i] }));
const dist = (a: { lat: number; lon: number }, b: { lat: number; lon: number }) => distanceM(a.lat, a.lon, b.lat, b.lon);
const brg = (a: { lat: number; lon: number }, b: { lat: number; lon: number }) => bearingDeg(a.lat, a.lon, b.lat, b.lon);
const same = (a: { lat: number; lon: number }, b: { lat: number; lon: number }, tol = 1e-3) => dist(a, b) < tol;
/** On the cursor (to the centimetre). */
const atCursor = (a: { lat: number; lon: number }, lat: number, lon: number) => same(a, { lat, lon }, 0.01);

describe("constraint solver", () => {
  it("without locks a drag moves only the dragged point", () => {
    const pts = line(4);
    const r = solve(pts, 0, { kind: "drag", point: 2, lat: 40.005, lon: -86.98 });
    expect(r.ok).toBe(true);
    expect(r.moved).toEqual([2]);
    expect(atCursor(r.points[2], 40.005, -86.98)).toBe(true);
  });

  it("a locked distance pulls the previous waypoint along, and stops there", () => {
    const pts = line(4, { 2: ["dist"] }); // leg 1 → 2
    const d0 = dist(pts[1], pts[2]);
    const r = solve(pts, 0, { kind: "drag", point: 2, lat: 40.004, lon: -86.975 });
    expect(r.ok).toBe(true);
    expect(dist(r.points[1], r.points[2])).toBeCloseTo(d0, 2);
    expect(atCursor(r.points[2], 40.004, -86.975)).toBe(true);
    expect(r.moved).toEqual([1, 2]); // 0 and 3 have no locked leg to 1 or 2
  });

  it("a pinned neighbor keeps a dragged point on its circle, as near the cursor as it can be", () => {
    const pts = line(3, { 1: ["pos"], 2: ["dist"] });
    const d0 = dist(pts[1], pts[2]);
    const r = solve(pts, 0, { kind: "drag", point: 2, lat: 40.01, lon: -86.98 }); // straight north of 2
    expect(r.ok).toBe(true);
    expect(same(r.points[1], pts[1])).toBe(true);
    expect(dist(r.points[1], r.points[2])).toBeCloseTo(d0, 2);
    // On the circle, towards the cursor: north-east of 1.
    const b = brg(r.points[1], r.points[2]);
    expect(b).toBeGreaterThan(20);
    expect(b).toBeLessThan(70);
  });

  it("a locked distance and bearing make the leg rigid: both ends move together", () => {
    const pts = line(3, { 2: ["bearing", "dist"] }); // leg 1 → 2
    const r = solve(pts, 0, { kind: "drag", point: 2, lat: 40.002, lon: -86.97 });
    expect(r.ok).toBe(true);
    expect(dist(r.points[1], r.points[2])).toBeCloseTo(dist(pts[1], pts[2]), 2);
    expect(brg(r.points[1], r.points[2])).toBeCloseTo(brg(pts[1], pts[2]), 3);
    expect(same(r.points[0], pts[0])).toBe(true);
  });

  it("a waypoint with a locked position stays put when dragged, and so do its neighbors", () => {
    const pts = line(3, { 1: ["pos"], 2: ["dist"] });
    const r = solve(pts, 0, { kind: "drag", point: 1, lat: 40.01, lon: -86.995 });
    expect(r.ok).toBe(true);
    expect(r.moved).toEqual([]);
  });

  it("a waypoint its locks hold in place stays put when dragged", () => {
    // 1 is between two locked positions, its distance to each locked (+ altitude, so the
    // climb angle can't make way): it can only stay, or flip to the mirror point far away.
    const pts = line(3, { 0: ["pos"], 1: ["dist"], 2: ["pos", "dist"] });
    pts[1].lat = 40.002;
    const r = solve(pts, 0, { kind: "drag", point: 1, lat: 40.0025, lon: -86.99 });
    expect(r.ok).toBe(true);
    expect(dist(r.points[1], pts[1])).toBeLessThan(0.01);
  });

  it("a typed distance moves the waypoint along its leg; the others stay", () => {
    const pts = line(4);
    const b0 = brg(pts[1], pts[2]);
    const r = solve(pts, 0, { kind: "leg", point: 2, attr: "dist", value: 500 });
    expect(r.ok).toBe(true);
    expect(dist(r.points[1], r.points[2])).toBeCloseTo(500, 2);
    expect(brg(r.points[1], r.points[2])).toBeCloseTo(b0, 2);
    expect(r.moved).toEqual([2]);
  });

  it("a typed bearing turns the leg to this waypoint round the previous one, keeping its length", () => {
    const pts = line(3);
    const d0 = dist(pts[1], pts[2]);
    const r = solve(pts, 0, { kind: "leg", point: 2, attr: "bearing", value: 180 });
    expect(r.ok).toBe(true);
    expect(brg(r.points[1], r.points[2])).toBeCloseTo(180, 3);
    expect(dist(r.points[1], r.points[2])).toBeCloseTo(d0, 2);
    expect(r.moved).toEqual([2]);
  });

  it("a typed bearing moves the start of the leg when its end is pinned", () => {
    const pts = line(3, { 2: ["pos"] });
    const r = solve(pts, 0, { kind: "leg", point: 2, attr: "bearing", value: 45 });
    expect(r.ok).toBe(true);
    expect(same(r.points[2], pts[2])).toBe(true);
    expect(brg(r.points[1], r.points[2])).toBeCloseTo(45, 3);
  });

  it("a typed climb angle changes this waypoint's altitude", () => {
    const pts = line(3);
    const r = solve(pts, 0, { kind: "leg", point: 1, attr: "aoc", value: 5 });
    expect(r.ok).toBe(true);
    const d = dist(pts[0], pts[1]);
    expect(r.points[1].alt).toBeCloseTo(100 + d * Math.tan((5 * Math.PI) / 180), 2);
    expect(same(r.points[1], pts[1])).toBe(true);
  });

  it("a locked climb angle keeps it when the leg is stretched", () => {
    const pts = line(2, { 0: ["pos", "alt"], 1: ["aoc"] });
    pts[1].alt = 150;
    const tan = 50 / dist(pts[0], pts[1]);
    const r = solve(pts, 0, { kind: "drag", point: 1, lat: 40, lon: -86.97 });
    expect(r.ok).toBe(true);
    expect(r.points[1].alt - 100).toBeCloseTo(dist(r.points[0], r.points[1]) * tan, 2);
  });

  it("a locked altitude and climb angle are kept, even when the other end has to move", () => {
    const pts = line(2, { 0: ["pos", "alt"], 1: ["alt", "aoc"] });
    pts[1].alt = 150;
    const r = solve(pts, 0, { kind: "drag", point: 1, lat: 40, lon: -86.97 });
    expect(r.ok).toBe(true);
    expect(r.points[1].alt).toBe(150);
    expect(dist(r.points[0], r.points[1])).toBeCloseTo(dist(pts[0], pts[1]), 2); // can't stretch
  });

  it("a leg with a Terrain end takes no climb angle, Terrain to Terrain too (it follows the ground)", () => {
    const mixed = line(3);
    mixed[1].frame = 10;
    expect(solve(mixed, 0, { kind: "leg", point: 1, attr: "aoc", value: 5 }).ok).toBe(false);
    expect(solve(mixed, 0, { kind: "leg", point: 2, attr: "aoc", value: 5 }).ok).toBe(false);
    const ground = line(3).map((p) => ({ ...p, frame: 10 }));
    expect(solve(ground, 0, { kind: "leg", point: 1, attr: "aoc", value: 5 }).ok).toBe(false);
    // Same-frame Rel and Abs legs still do.
    expect(solve(line(3), 0, { kind: "leg", point: 1, attr: "aoc", value: 5 }).ok).toBe(true);
  });

  it("refuses a typed value the locks can't allow", () => {
    const pts = line(3, { 1: ["pos"], 2: ["pos"] });
    const r = solve(pts, 0, { kind: "leg", point: 2, attr: "dist", value: 300 });
    expect(r.ok).toBe(false);
  });

  it("home (fixed) is never moved by the solver, but moving it carries locked legs along", () => {
    const pts = line(3, { 1: ["dist", "bearing"] });
    pts[0].fixed = true;
    const pulled = solve(pts, 0, { kind: "drag", point: 1, lat: 40.003, lon: -86.99 });
    expect(same(pulled.points[0], pts[0])).toBe(true);
    const moved = solve(pts, 0, { kind: "drag", point: 0, lat: 40.002, lon: -87 });
    expect(moved.ok).toBe(true);
    expect(same(moved.points[0], { lat: 40.002, lon: -87 })).toBe(true);
    expect(dist(moved.points[1], { lat: 40.002, lon: -86.99 })).toBeLessThan(0.05); // translated
  });

  it("random missions and locks: drags solve, or stop where they can't go on; locks always hold (rope drags)", () => {
    let seed = 12345;
    const rnd = () => ((seed = (seed * 1103515245 + 12345) % 2 ** 31) / 2 ** 31);
    const ALL: LockAttr[] = ["pos", "alt", "dist", "bearing", "aoc"];
    let frames = 0;
    let stopped = 0;
    for (let trial = 0; trial < 40; trial++) {
      let pts: SolvePoint[] = Array.from({ length: 6 + Math.floor(rnd() * 6) }, () => ({
        lat: 40 + rnd() * 0.05, lon: -87 + rnd() * 0.05, alt: 50 + rnd() * 100, frame: 3,
        locks: ALL.filter(() => rnd() < 0.25),
      }));
      const n = pts.length;
      const legs = (q: SolvePoint[]) => q.map((p, i) => ({
        d: i > 0 ? dist(q[i - 1], p) : 0,
        b: i > 0 ? brg(q[i - 1], p) : 0,
        z: p.alt,
      }));
      const before = legs(pts);
      const k = Math.floor(rnd() * n);
      let cur = { lat: pts[k].lat, lon: pts[k].lon };
      for (let step = 0; step < 25; step++) {
        // A rope: each move solves from where the points are now.
        cur = { lat: cur.lat + (rnd() - 0.5) * 0.004, lon: cur.lon + (rnd() - 0.5) * 0.004 };
        const r = solve(pts, 0, { kind: "drag", point: k, ...cur });
        frames++;
        // No answer (e.g. dragged past a pinned point its locked bearing points at): the rope
        // stops for this move; planStore then keeps the last good position.
        if (!r.ok) {
          stopped++;
          continue;
        }
        pts = pts.map((p, i) => ({ ...p, ...r.points[i] }));
      }
      const after = legs(pts);
      pts.forEach((p, i) => {
        if (p.locks?.includes("dist") && i > 0) expect(after[i].d).toBeCloseTo(before[i].d, 1);
        if (p.locks?.includes("bearing") && i > 0 && before[i].d > 1) expect(Math.abs(((after[i].b - before[i].b + 540) % 360) - 180)).toBeLessThan(0.01);
        if (p.locks?.includes("alt")) expect(after[i].z).toBe(before[i].z);
      });
    }
    expect(stopped / frames).toBeLessThan(0.05);
  });

  it("solves a long locked chain quickly enough to drag", () => {
    const pts = line(300, Object.fromEntries(Array.from({ length: 300 }, (_, i) => [i, ["dist"] as LockAttr[]])));
    const t = performance.now();
    const r = solve(pts, 0, { kind: "drag", point: 150, lat: 40.01, lon: pts[150].lon });
    expect(r.ok).toBe(true);
    expect(performance.now() - t).toBeLessThan(500); // ~10 ms here: loose, for any PC, debug or not
  });

  it("exact derivatives of distance, bearing and cross-track distance match finite differences", () => {
    const g = new Float64Array(4), h = new Float64Array(16), gp = new Float64Array(4), gm = new Float64Array(4);
    // Long and short legs, either hemisphere, across a meridian.
    const legs = [[0.7, -1.4, 0.72, -1.38], [0.5, 0.1, 0.49, 0.1001], [-0.3, 2, 0.4, 2.5], [0.1, -0.001, 0.1002, 0.001]];
    const crossTrack = (p1: number, l1: number, p2: number, l2: number, g: Float64Array, h: Float64Array | null) => crossTrackJet(p1, l1, p2, l2, 0.7, g, h);
    for (const fn of [distanceJet, bearingJet, crossTrack]) for (const v of legs) {
      fn(v[0], v[1], v[2], v[3], g, h);
      const e = 1e-7;
      for (let i = 0; i < 4; i++) {
        const p = [...v], m = [...v];
        p[i] += e;
        m[i] -= e;
        const slope = (fn(p[0], p[1], p[2], p[3], gp, null) - fn(m[0], m[1], m[2], m[3], gm, null)) / (2 * e);
        expect(Math.abs(slope - g[i])).toBeLessThan(1e-6 * (Math.abs(g[i]) + 1));
        for (let j = 0; j < 4; j++) expect(Math.abs((gp[j] - gm[j]) / (2 * e) - h[i * 4 + j])).toBeLessThan(1e-5 * (Math.abs(h[i * 4 + j]) + 1));
      }
    }
  });

  it("a drag pulled far past a lock's limit is still solved (the locks hold exactly, however hard it pulls)", () => {
    const pts = line(4, { 1: ["pos"], 2: ["dist"] });
    const d0 = dist(pts[1], pts[2]);
    for (const far of [0.01, 1, 4]) {
      const r = solve(pts, 0, { kind: "drag", point: 2, lat: 40.2, lon: pts[2].lon + far });
      expect(r.ok).toBe(true);
      expect(r.residual).toBeLessThan(1e-6);
      expect(dist(r.points[1], r.points[2])).toBeCloseTo(d0, 4);
    }
  });

  it("a drag that would pull a bearing-locked leg down to nothing slides along that limit instead of stopping", () => {
    // Bearings locked all along a zigzag from home: the dragged point follows the cursor (the
    // chain can reach it), though on the way legs reach zero length.
    let pts: SolvePoint[] = Array.from({ length: 31 }, (_, i) => ({
      lat: 41 + Math.sin(i) * 0.5, lon: -82 + i * 0.4, alt: 100, frame: 3, fixed: i === 0, locks: i ? ["bearing"] as LockAttr[] : undefined,
    }));
    const brg0 = pts.map((p, i) => (i ? brg(pts[i - 1], p) : 0));
    const start = { lat: pts[15].lat, lon: pts[15].lon };
    let target = start;
    for (let f = 1; f <= 40; f++) {
      target = { lat: start.lat + f * 0.01, lon: start.lon + f * 0.012 };
      const r = solve(pts, 0, { kind: "drag", point: 15, ...target });
      expect(r.ok).toBe(true);
      pts = pts.map((p, i) => ({ ...p, ...r.points[i] }));
    }
    expect(atCursor(pts[15], target.lat, target.lon)).toBe(true);
    pts.forEach((p, i) => {
      if (i && dist(pts[i - 1], p) > 1) expect(Math.abs(((brg(pts[i - 1], p) - brg0[i] + 540) % 360) - 180)).toBeLessThan(0.01);
    });
  });

  it("long missions, local or regional, any mix of locks: drags follow the cursor or stop, and locks always hold", () => {
    const ALL: LockAttr[] = ["pos", "alt", "dist", "bearing", "aoc"];
    let frames = 0;
    let refused = 0;
    for (let trial = 0; trial < 16; trial++) {
      let seed = trial + 7;
      const rnd = () => ((seed = (seed * 16807) % 2147483647) / 2147483647);
      const n = 20 + Math.floor(rnd() * 40);
      const scale = trial % 2 ? 0.01 : 0.4; // ~1 km or ~40 km legs
      const share = 0.2 + rnd() * 0.7;
      let pts: SolvePoint[] = Array.from({ length: n }, (_, i) => ({
        lat: 41 + rnd() * scale * 3, lon: -82 + i * scale + (rnd() * scale) / 2, alt: 50 + rnd() * 200, frame: 3,
        locks: ALL.filter((a) => rnd() < (a === "pos" ? 0.03 : share)), fixed: i === 0,
      }));
      const before = pts.map((p, i) => ({ d: i ? dist(pts[i - 1], p) : 0, b: i ? brg(pts[i - 1], p) : 0, z: p.alt }));
      const k = 1 + Math.floor(rnd() * (n - 1));
      const step = { lat: (rnd() - 0.5) * scale * 0.2, lon: (rnd() - 0.5) * scale * 0.2 };
      let cur = { lat: pts[k].lat, lon: pts[k].lon };
      for (let f = 0; f < 25; f++) {
        cur = { lat: cur.lat + step.lat, lon: cur.lon + step.lon };
        const r = solve(pts, 0, { kind: "drag", point: k, ...cur });
        frames++;
        if (!r.ok) refused++;
        else pts = pts.map((p, i) => ({ ...p, ...r.points[i] }));
      }
      pts.forEach((p, i) => {
        if (!i) return;
        if (p.locks?.includes("dist")) expect(Math.abs(dist(pts[i - 1], p) - before[i].d)).toBeLessThan(0.05);
        if (p.locks?.includes("bearing") && before[i].d > 1) expect(Math.abs(((brg(pts[i - 1], p) - before[i].b + 540) % 360) - 180)).toBeLessThan(0.01);
        if (p.locks?.includes("alt")) expect(p.alt).toBe(before[i].z);
      });
    }
    // Refused only where the locks leave nothing to move (a rigid chain to home or a pinned point).
    expect(refused / frames).toBeLessThan(0.05);
  });
});
