// Survey patterns: lines, crosshatch, zigzag, rings, spiral and sector search over a polygon, and the mission items.
import { beforeEach, describe, expect, it } from "vitest";
import { distanceM } from "../core/fields";
import type { MissionItem } from "../core/types";
import { startApp } from "../test/harness";
import { bearingDeg } from "./geo";
import {
  type LatLonPair,
  type SurveySettings,
  areaM2,
  circleArea,
  defaultSettings,
  insetPolygon,
  lineArea,
  lineOrder,
  longestEdgeAngle,
  startCornerNames,
  surveyPath,
} from "./survey";

// Meigs Field.
const LAT0 = 41.8586;
const LON0 = -87.6075;
const M = 111319.49;
/** A point `e` m east and `n` m north of LAT0 / LON0. */
const pt = (e: number, n: number): LatLonPair => [LAT0 + n / M, LON0 + e / (M * Math.cos((LAT0 * Math.PI) / 180))];
/** Meters east / north of LAT0 / LON0 (the inverse of `pt`). */
const en = ([lat, lon]: LatLonPair): [number, number] => [(lon - LON0) * M * Math.cos((LAT0 * Math.PI) / 180), (lat - LAT0) * M];
/** A 200 m square, corners SW, SE, NE, NW. */
const SQUARE = [pt(0, 0), pt(200, 0), pt(200, 200), pt(0, 200)];
const settings = (s: Partial<SurveySettings> = {}): SurveySettings => ({ ...defaultSettings(50, 3), spacing: 50, ...s });
const near = (a: number, b: number, tol = 0.5) => expect(Math.abs(a - b)).toBeLessThan(tol);

describe("lines", () => {
  it("covers the area with lines `spacing` apart, flown back and forth", () => {
    const p = surveyPath(SQUARE, settings());
    expect(p.problem).toBeNull();
    // 200 m across at 50 m: 5 lines, 2 waypoints each.
    expect(p.passes).toBe(5);
    expect(p.points).toHaveLength(10);
    const xy = p.points.map(en);
    // Angle 0: lines run north-south, at x = 0, 50, …, 200, each from edge to edge.
    for (let k = 0; k < 5; k++) {
      near(xy[2 * k][0], xy[2 * k + 1][0]);
      near(Math.abs(xy[2 * k][1] - xy[2 * k + 1][1]), 200);
      if (k) near(Math.abs(xy[2 * k][0] - xy[2 * k - 2][0]), 50);
    }
    // Back and forth: each line starts at the end the last one finished.
    for (let k = 1; k < 5; k++) near(xy[2 * k][1], xy[2 * k - 1][1]);
  });

  it("goes past the edge by the overshoot and keeps the edge margin", () => {
    const xy = surveyPath(SQUARE, settings({ overshoot: 20, margin: 25 })).points.map(en);
    const ys = xy.map((p) => p[1]);
    near(Math.min(...ys), -20);
    near(Math.max(...ys), 220);
    const xs = xy.map((p) => p[0]);
    expect(Math.min(...xs)).toBeGreaterThanOrEqual(25 - 0.5);
    expect(Math.max(...xs)).toBeLessThanOrEqual(175 + 0.5);
  });

  it("turns with the angle", () => {
    const p = surveyPath(SQUARE, settings({ angle: 90 }));
    const [a, b] = p.points;
    const brg = bearingDeg(a[0], a[1], b[0], b[1]);
    expect(Math.min(Math.abs(brg - 90), Math.abs(brg - 270))).toBeLessThan(0.5);
  });

  it("starts at the corner nearest the point flown from, or the corner chosen", () => {
    const from = pt(260, -40); // past the SE corner
    near(distanceM(...surveyPath(SQUARE, settings(), from).points[0], ...pt(200, 0)), 0, 1);
    const names = startCornerNames(SQUARE, settings());
    expect(new Set(names)).toEqual(new Set(["SW", "NW", "SE", "NE"]));
    for (let c = 0 as 0 | 1 | 2 | 3; c < 4; c++) {
      const first = surveyPath(SQUARE, settings({ start: c }), from).points[0];
      const [e, n] = en(first);
      // The corner's compass name matches where the path starts.
      expect(names[c]).toBe(`${n > 100 ? "N" : "S"}${e > 100 ? "E" : "W"}`);
    }
  });

  it("flies a concave area's lines end to end", () => {
    // A U open to the north: lines north-south over the gap still go edge to edge.
    const u = [pt(0, 0), pt(300, 0), pt(300, 300), pt(200, 300), pt(200, 100), pt(100, 100), pt(100, 300), pt(0, 300)];
    const p = surveyPath(u, settings({ spacing: 100 }));
    expect(p.passes).toBe(4);
    const xy = p.points.map(en);
    // The line at x = 100 is on the gap's west edge; x = 200 on its east edge: each spans 0-300.
    near(Math.abs(xy[3][1] - xy[2][1]), 300);
  });
});

describe("crosshatch", () => {
  it("flies the lines, then lines at 90° starting where the first pass ended", () => {
    const p = surveyPath(SQUARE, settings({ pattern: "crosshatch" }));
    expect(p.passes).toBe(10);
    expect(p.points).toHaveLength(20);
    const [a, b] = [p.points[10], p.points[11]];
    const brg = bearingDeg(a[0], a[1], b[0], b[1]);
    expect(Math.min(Math.abs(brg - 90), Math.abs(brg - 270))).toBeLessThan(0.5);
    near(distanceM(...p.points[9], ...p.points[10]), 0, 1);
  });
});

describe("zigzag", () => {
  it("crosses the area on diagonal legs, turning on each side every `spacing`", () => {
    const p = surveyPath(SQUARE, settings({ pattern: "zigzag" }));
    expect(p.problem).toBeNull();
    // 200 m across, a turn every 25 m: 9 turns, 8 legs.
    expect(p.points).toHaveLength(9);
    expect(p.passes).toBe(8);
    const xy = p.points.map(en);
    for (let k = 1; k < 9; k++) {
      near(Math.abs(xy[k][0] - xy[k - 1][0]), 25);
      near(Math.abs(xy[k][1] - xy[k - 1][1]), 200);
      if (k > 1) near(Math.abs(xy[k][0] - xy[k - 2][0]), 50);
    }
  });

  it("keeps the overshoot and margin, and starts at the corner chosen", () => {
    const s = settings({ pattern: "zigzag", overshoot: 20, margin: 25 });
    const xy = surveyPath(SQUARE, s).points.map(en);
    near(Math.min(...xy.map((q) => q[1])), -20);
    near(Math.max(...xy.map((q) => q[1])), 220);
    near(Math.min(...xy.map((q) => q[0])), 25);
    near(Math.max(...xy.map((q) => q[0])), 175);
    const names = startCornerNames(SQUARE, s);
    for (let c = 0 as 0 | 1 | 2 | 3; c < 4; c++) {
      const [e, n] = en(surveyPath(SQUARE, { ...s, start: c }).points[0]);
      expect(names[c]).toBe(`${n > 100 ? "N" : "S"}${e > 100 ? "E" : "W"}`);
    }
  });

  it("flies an area too narrow to turn in along its one line", () => {
    const strip = [pt(0, 0), pt(20, 0), pt(20, 200), pt(0, 200)];
    const p = surveyPath(strip, settings({ pattern: "zigzag" }));
    expect(p.passes).toBe(1);
    expect(p.points).toHaveLength(2);
    near(distanceM(...p.points[0], ...p.points[1]), 200);
  });
});

describe("concentric", () => {
  it("flies closed rings from the boundary in, spacing apart", () => {
    const p = surveyPath(SQUARE, settings({ pattern: "concentric" }));
    // Insets 0 and 50 m; 100 m leaves nothing.
    expect(p.passes).toBe(2);
    expect(p.points).toHaveLength(10);
    const xy = p.points.map(en);
    // Each ring ends where it started.
    near(distanceM(...p.points[0], ...p.points[4]), 0, 0.01);
    near(distanceM(...p.points[5], ...p.points[9]), 0, 0.01);
    // The second is 50 m inside the first.
    expect(Math.min(...xy.slice(5).map((q) => q[0]))).toBeCloseTo(50, 0);
    expect(Math.max(...xy.slice(5).map((q) => q[1]))).toBeCloseTo(150, 0);
  });

  it("flies outward and either way round, as chosen", () => {
    const out = surveyPath(SQUARE, settings({ pattern: "concentric", rings: "outward" })).points.map(en);
    expect(Math.min(...out.slice(0, 5).map((q) => q[0]))).toBeCloseTo(50, 0);
    const turn = (pts: [number, number][]) => {
      let s = 0;
      for (let i = 0; i < 4; i++) s += pts[i][0] * pts[i + 1][1] - pts[i + 1][0] * pts[i][1];
      return Math.sign(s); // > 0 counterclockwise
    };
    expect(turn(surveyPath(SQUARE, settings({ pattern: "concentric", turn: "cw" })).points.map(en))).toBe(-1);
    expect(turn(surveyPath(SQUARE, settings({ pattern: "concentric", turn: "ccw" })).points.map(en))).toBe(1);
  });

  it("insets a concave area, dropping edges that shrink away", () => {
    // An L: the short arm (40 m wide) is gone after a 25 m inset; the rest stays a simple polygon.
    const l: [number, number][] = [
      [0, 0],
      [200, 0],
      [200, 40],
      [40, 40],
      [40, 200],
      [0, 200],
    ];
    const r = insetPolygon(l, 10)!;
    expect(r).toHaveLength(6);
    expect(r[0][0]).toBeCloseTo(10);
    expect(r[0][1]).toBeCloseTo(10);
    expect(insetPolygon(l, 25)).toBeNull();
  });
});

describe("skipping lines", () => {
  it("flies every line once from the first, each turn wider than the lines skipped", () => {
    expect(lineOrder(5, 0)).toEqual([0, 1, 2, 3, 4]);
    expect(lineOrder(7, 2)).toEqual([0, 4, 1, 5, 2, 6, 3]);
    for (let n = 1; n <= 80; n++) {
      for (let skip = 0; skip <= 8; skip++) {
        const o = lineOrder(n, skip);
        expect([...o].sort((a, b) => a - b)).toEqual(Array.from({ length: n }, (_, i) => i));
        expect(o[0]).toBe(0);
        const turns = o.slice(1).map((x, i) => Math.abs(x - o[i]));
        const want = Math.max(1, Math.min(skip + 1, Math.floor((n - 1) / 2)));
        expect(Math.min(...turns, Infinity), `${n} lines, skip ${skip}: ${o}`).toBeGreaterThanOrEqual(want);
      }
    }
  });

  it("flies the same lines back and forth, in lines and crosshatch", () => {
    for (const pattern of ["lines", "crosshatch"] as const) {
      const plain = surveyPath(SQUARE, settings({ pattern, spacing: 25 }));
      const p = surveyPath(SQUARE, settings({ pattern, spacing: 25, skip: 2 }));
      expect(p.passes).toBe(plain.passes);
      const xy = p.points.slice(0, 18).map(en);
      for (let k = 1; k < 9; k++) {
        near(xy[2 * k][1], xy[2 * k - 1][1]);
        expect(Math.abs(xy[2 * k][0] - xy[2 * k - 1][0])).toBeGreaterThan(74);
      }
      const key = (q: LatLonPair) =>
        en(q)
          .map((c) => Math.round(c) + 0)
          .join();
      expect(p.points.map(key).sort()).toEqual(plain.points.map(key).sort());
    }
  });
});

/** Distance from `q` to the path. */
const toPath = (q: [number, number], xy: [number, number][]) => {
  let best = Infinity;
  for (let i = 1; i < xy.length; i++) {
    const [ax, ay] = xy[i - 1];
    const [dx, dy] = [xy[i][0] - ax, xy[i][1] - ay];
    const k = Math.max(0, Math.min(1, ((q[0] - ax) * dx + (q[1] - ay) * dy) / Math.max(1e-9, dx * dx + dy * dy)));
    best = Math.min(best, Math.hypot(q[0] - ax - k * dx, q[1] - ay - k * dy));
  }
  return best;
};

describe("spiral", () => {
  const circle = { lat: LAT0, lon: LON0, radius: 200 };
  const round = (s: Partial<SurveySettings>, from: LatLonPair | null = null) =>
    surveyPath(circleArea(circle), settings({ pattern: "spiral", spacing: 30, ...s }), from, circle).points.map(en);

  it("over a circle: the radius shrinks evenly with the angle, one spacing each time round", () => {
    for (const turn of ["cw", "ccw"] as const) {
      const xy = round({ turn }, pt(500, 0));
      near(xy[0][0], 200); // starts on the edge, on the side it comes from
      near(xy[0][1], 0);
      let flown = 0;
      for (let i = 1; i < xy.length; i++) {
        const [a, b] = [xy[i - 1], xy[i]];
        const step = Math.atan2(a[0] * b[1] - a[1] * b[0], a[0] * b[0] + a[1] * b[1]);
        expect(Math.sign(step)).toBe(turn === "ccw" ? 1 : -1);
        flown += Math.abs(step);
        near(Math.hypot(...b), 200 - (30 * flown) / (2 * Math.PI), 0.6);
      }
      near(Math.hypot(...xy[xy.length - 1]), 7.5, 0.1);
      // Few waypoints: at most 24 a turn.
      expect(xy.length).toBeLessThan(140);
    }
  });

  it("outward: from the middle to the edge, round the way chosen", () => {
    for (const turn of ["cw", "ccw"] as const) {
      const xy = round({ turn, rings: "outward" });
      expect(Math.hypot(...xy[0])).toBeLessThan(8);
      near(Math.hypot(...xy[xy.length - 1]), 200);
      const [a, b] = xy.slice(-2);
      expect(Math.sign(a[0] * b[1] - a[1] * b[0])).toBe(turn === "ccw" ? 1 : -1);
    }
  });

  it("over a square: parallel to the sides, each pass one spacing inside the last, no diagonal step", () => {
    const xy = surveyPath(SQUARE, settings({ pattern: "spiral", spacing: 40, turn: "ccw" }), pt(-10, -10)).points.map(en);
    near(xy[0][0], 0);
    near(xy[0][1], 0);
    const depth: number[][] = [[], [], [], []];
    for (let i = 1; i < xy.length; i++) {
      const [dx, dy] = [xy[i][0] - xy[i - 1][0], xy[i][1] - xy[i - 1][1]];
      expect(Math.min(Math.abs(dx), Math.abs(dy))).toBeLessThan(0.01);
      const side = Math.abs(dx) > Math.abs(dy) ? (dx > 0 ? 0 : 2) : dy > 0 ? 1 : 3;
      expect(side).toBe((i - 1) % 4);
      depth[side].push([xy[i][1], 200 - xy[i][0], 200 - xy[i][1], xy[i][0]][side]);
    }
    depth.forEach((d, side) => d.forEach((x, k) => near(x, 40 * k + 10 * side, 0.1)));
  });

  it("covers the area: nothing is farther from the path than the gap allows", () => {
    const hex = Array.from({ length: 6 }, (_, i) => pt(200 * Math.sin((i * Math.PI) / 3), 200 * Math.cos((i * Math.PI) / 3)));
    const areas: [LatLonPair[], typeof circle | undefined, (e: number, n: number) => number][] = [
      [circleArea(circle), circle, (e, n) => 200 - Math.hypot(e, n)],
      [SQUARE, undefined, (e, n) => Math.min(e, n, 200 - e, 200 - n)],
      [
        hex,
        undefined,
        (e, n) => 173.2 - Math.max(...[30, 90, 150].map((a) => Math.abs(e * Math.sin((a * Math.PI) / 180) + n * Math.cos((a * Math.PI) / 180)))),
      ],
    ];
    for (const [area, round, inside] of areas) {
      for (const rings of ["inward", "outward"] as const) {
        const xy = surveyPath(area, settings({ pattern: "spiral", spacing: 30, rings }), pt(0, -400), round).points.map(en);
        for (let e = -200; e <= 200; e += 9) {
          for (let n = -200; n <= 200; n += 9) {
            const d = inside(e, n);
            if (d < 0) continue;
            // Half a gap between passes; at the edge up to a whole one, where the spiral leaves it.
            expect(toPath([e, n], xy), `${e},${n}`).toBeLessThan(d < 30 ? 31 : 18);
          }
        }
      }
    }
  });

  it("stays inside irregular areas as corners drop out, with no repeated point", () => {
    const areas = [
      [pt(0, 0), pt(300, 0), pt(320, 40), pt(150, 260)],
      [pt(0, 0), pt(300, 0), pt(300, 15), pt(290, 200), pt(0, 180), pt(-10, 90)],
      [pt(0, 0), pt(400, 0), pt(400, 150), pt(150, 150), pt(150, 400), pt(0, 400)],
    ];
    for (const area of areas) {
      const poly = area.map(en);
      const outside = ([x, y]: [number, number]) => {
        let inside = false;
        let edge = Infinity;
        poly.forEach(([ax, ay], i) => {
          const [bx, by] = poly[(i + 1) % poly.length];
          if (ay > y !== by > y && x < ((bx - ax) * (y - ay)) / (by - ay) + ax) inside = !inside;
          const k = Math.max(0, Math.min(1, ((x - ax) * (bx - ax) + (y - ay) * (by - ay)) / ((bx - ax) ** 2 + (by - ay) ** 2)));
          edge = Math.min(edge, Math.hypot(x - ax - k * (bx - ax), y - ay - k * (by - ay)));
        });
        return inside ? 0 : edge;
      };
      for (const turn of ["cw", "ccw"] as const) {
        for (const start of area) {
          const xy = surveyPath(area, settings({ pattern: "spiral", spacing: 12, turn }), start).points.map(en);
          expect(xy.length).toBeGreaterThan(12);
          for (let i = 1; i < xy.length; i++) {
            expect(Math.hypot(xy[i][0] - xy[i - 1][0], xy[i][1] - xy[i - 1][1])).toBeGreaterThan(0.01);
            for (let k = 0; k <= 10; k++) {
              const q: [number, number] = [xy[i - 1][0] + ((xy[i][0] - xy[i - 1][0]) * k) / 10, xy[i - 1][1] + ((xy[i][1] - xy[i - 1][1]) * k) / 10];
              expect(outside(q)).toBeLessThan(0.1);
            }
          }
        }
      }
    }
  });
});

describe("circles", () => {
  it("flies rings with few waypoints, evenly spaced, each closed", () => {
    const circle = { lat: LAT0, lon: LON0, radius: 250 };
    const p = surveyPath(circleArea(circle), settings({ pattern: "concentric", spacing: 50 }), null, circle);
    expect(p.passes).toBe(5);
    expect(p.points.length).toBeLessThanOrEqual(100);
    const r = [...new Set(p.points.map((q) => Math.round(Math.hypot(...en(q)))))];
    expect(r).toEqual([250, 200, 150, 100, 50]);
  });

  it("flies a sector search to the circle itself at any angle", () => {
    const circle = { lat: LAT0, lon: LON0, radius: 250 };
    const p = surveyPath(circleArea(circle), settings({ pattern: "sector", angle: 7, sectors: 7 }), null, circle);
    for (const q of p.points.slice(1, -1)) near(Math.hypot(...en(q)), 250, 0.05);
  });
});

describe("sector search", () => {
  const CIRCLE = Array.from({ length: 72 }, (_, i) => pt(200 * Math.sin((i * Math.PI) / 36), 200 * Math.cos((i * Math.PI) / 36)));

  it("flies the standard pattern over a round area: 120° right turns, from the center and back", () => {
    const p = surveyPath(CIRCLE, settings({ pattern: "sector", angle: 40, spacing: 0 }));
    expect(p.passes).toBe(3);
    expect(p.points).toHaveLength(8); // nine legs, the two straight through the center as one each
    near(Math.hypot(...en(p.points[0])), 0);
    near(Math.hypot(...en(p.points[7])), 0);
    const brg = p.points.slice(1).map((b, i) => bearingDeg(...p.points[i], ...b));
    near(brg[0], 40);
    for (let i = 1; i < brg.length; i++) near((brg[i] - brg[i - 1] + 360) % 360, 120);
    [200, 200, 400, 200, 400, 200, 200].forEach((d, i) => near(distanceM(...p.points[i], ...p.points[i + 1]), d, 2));
  });

  it("flies every spoke once for each number of passes, the way round chosen, inside the margin", () => {
    for (const sectors of [3, 5, 7, 9, 15]) {
      for (const turn of ["cw", "ccw"] as const) {
        const xy = surveyPath(CIRCLE, settings({ pattern: "sector", sectors, turn, margin: 20 }))
          .points.map(en)
          .slice(1, -1);
        expect(xy).toHaveLength(2 * sectors);
        const step = 180 / sectors;
        expect(new Set(xy.map(([e, n]) => Math.round(((Math.atan2(e, n) * 180) / Math.PI + 360) / step) % (2 * sectors))).size).toBe(2 * sectors);
        for (const q of xy) near(Math.hypot(...q), 180, 1);
        expect(Math.sign(xy[1][0])).toBe(turn === "cw" ? 1 : -1);
      }
    }
  });

  it("says why there is no path", () => {
    const u = [pt(0, 0), pt(300, 0), pt(300, 300), pt(280, 300), pt(280, 20), pt(20, 20), pt(20, 300), pt(0, 300)];
    expect(surveyPath(u, settings({ pattern: "sector" })).problem).toMatch(/center is outside/);
    expect(surveyPath(CIRCLE, settings({ pattern: "sector", margin: 300 })).problem).toMatch(/margin/);
  });
});

describe("expanding square search", () => {
  const circle = { lat: LAT0, lon: LON0, radius: 250 };
  const fly = (s: Partial<SurveySettings>, area = circleArea(circle), c: typeof circle | null = circle) =>
    surveyPath(area, settings({ pattern: "square", ...s }), null, c ?? undefined);

  it("flies legs of 1, 1, 2, 2, 3, 3… spacings from the center, each turn 90° the way chosen", () => {
    for (const [turn, by] of [
      ["cw", 90],
      ["ccw", 270],
    ] as const) {
      const p = fly({ turn, angle: 30 });
      near(Math.hypot(...en(p.points[0])), 0);
      expect(p.passes).toBe(p.points.length - 1);
      const legs = p.points.slice(1).map((b, i) => ({ d: distanceM(...p.points[i], ...b), brg: bearingDeg(...p.points[i], ...b) }));
      near(legs[0].brg, 30);
      legs.forEach((l, i) => {
        if (i) near((l.brg - legs[i - 1].brg + 360) % 360, by, 0.2);
        // The last one is cut short by the edge.
        if (i < legs.length - 1) near(l.d, 50 * (Math.floor(i / 2) + 1), 1);
        else expect(l.d).toBeLessThanOrEqual(50 * (Math.floor(i / 2) + 1) + 1);
      });
      expect(legs.length).toBeGreaterThan(10);
    }
  });

  it("stays inside the area by the margin", () => {
    for (const q of fly({ margin: 40 }).points) expect(Math.hypot(...en(q))).toBeLessThan(210.1);
    for (const q of fly({ spacing: 15, margin: 10 }, SQUARE, null).points) for (const v of en(q)) near(v, 100, 90.1);
  });

  it("doesn't cross a gap in a concave area", () => {
    // A slot from the top down to 20 m above the center.
    const slot = [pt(0, 0), pt(400, 0), pt(400, 300), pt(230, 300), pt(230, 170), pt(220, 170), pt(220, 300), pt(0, 300)];
    const xy = fly({ spacing: 40 }, slot, null).points.map(en);
    expect(xy.length).toBeGreaterThan(2);
    for (let i = 1; i < xy.length; i++) {
      for (let k = 0; k <= 1; k += 0.01) {
        const [e, n] = [0, 1].map((z) => xy[i - 1][z] + (xy[i][z] - xy[i - 1][z]) * k);
        expect(e > 220.1 && e < 229.9 && n > 170.1).toBe(false);
      }
    }
  });

  it("says why there is no path", () => {
    expect(fly({ spacing: 400 }).problem).toMatch(/first two legs/);
    expect(fly({ margin: 300 }).problem).toMatch(/margin/);
    expect(fly({ spacing: 0.1 }).problem).toMatch(/Spacing/);
  });
});

describe("along a line", () => {
  const BENT = [pt(0, 0), pt(600, 0), pt(900, 400), pt(900, 900)];
  const fly = (s: Partial<SurveySettings>, points = BENT, width = 100, from: LatLonPair | null = null) =>
    surveyPath(lineArea({ points, width }), settings(s), from, undefined, { points, width });
  const line = BENT.map(en);

  it("flies passes side by side, spacing apart, each the whole way, round the bends", () => {
    const p = fly({ pattern: "lines", spacing: 25, start: 0 });
    expect(p.passes).toBe(5);
    const xy = p.points.map(en);
    expect(xy).toHaveLength(5 * 4);
    for (let k = 0; k < 5; k++) for (const q of xy.slice(k * 4 + 1, k * 4 + 3)) near(toPath(q, line), Math.abs(50 - 25 * k), k === 2 ? 0.5 : 14);
    // Left of the line first (north of its first, eastbound leg), then back the other way.
    near(xy[0][1], 50);
    near(xy[0][0], 0);
    near(xy[4][1], 900);
    // Between bends a pass is exactly its distance from the line.
    for (let k = 0; k < 5; k++) {
      const pass = xy.slice(k * 4, k * 4 + 4);
      for (let i = 1; i < 4; i++) near(toPath([(pass[i - 1][0] + pass[i][0]) / 2, (pass[i - 1][1] + pass[i][1]) / 2], line), Math.abs(50 - 25 * k), 0.5);
    }
  });

  it("follows the line itself in one pass when the strip is narrower than the spacing", () => {
    const p = fly({ pattern: "lines", spacing: 200 });
    p.points.map(en).forEach((q, i) => {
      near(q[0], line[i][0]);
      near(q[1], line[i][1]);
    });
  });

  it("starts at the end and side nearest the point before it, or at the one set", () => {
    const at = (s: Partial<SurveySettings>, from: LatLonPair | null = null) => en(fly({ pattern: "lines", spacing: 50, ...s }, BENT, 100, from).points[0]);
    near(at({}, pt(1000, 1000))[0], 950);
    near(at({ start: 0 })[1], 50);
    near(at({ start: 1 })[1], -50);
    // Left and right as seen from the first point, whichever end is first.
    near(at({ start: 2 })[0], 850);
    near(at({ start: 3 })[0], 950);
  });

  it("goes past the ends by the overshoot, and leaves a stretch too short for its bend out", () => {
    near(en(fly({ pattern: "lines", spacing: 50, start: 0, overshoot: 30 }).points[0])[0], -30);
    const kink = [pt(0, 0), pt(300, 0), pt(300, 10), pt(600, 10)];
    for (const q of fly({ pattern: "lines", spacing: 50 }, kink).points.map(en)) expect(toPath(q, kink.map(en))).toBeLessThan(75);
  });

  it("zigzags from side to side to the end", () => {
    const xy = fly({ pattern: "zigzag", spacing: 100, start: 0 }, [pt(0, 0), pt(600, 0)]).points.map(en);
    expect(xy).toHaveLength(13);
    xy.forEach(([e, n], i) => {
      near(e, 50 * i);
      near(n, i % 2 ? -50 : 50);
    });
  });

  it("loops: full circles across the strip, one after the other, the way round chosen", () => {
    for (const turn of ["cw", "ccw"] as const) {
      const p = fly({ pattern: "loops", spacing: 200, start: 0, turn }, [pt(0, 0), pt(600, 0)]);
      expect(p.passes).toBe(4);
      const xy = p.points.map(en);
      expect(xy).toHaveLength(4 * 9);
      for (let k = 0; k < 4; k++) {
        const loop = xy.slice(k * 9, k * 9 + 9);
        for (const [e, n] of loop) near(Math.hypot(e - 200 * k, n), 50);
        near(loop[0][1], turn === "cw" ? 50 : -50);
        near(loop[0][0], loop[8][0]);
        near(loop[0][1], loop[8][1]);
        // Leaves the way it is going: eastward.
        expect(loop[1][0]).toBeGreaterThan(loop[0][0]);
      }
    }
    for (const q of fly({ pattern: "loops", spacing: 120 }).points.map(en)) expect(toPath(q, line)).toBeLessThan(75);
  });

  it("says why there is no path", () => {
    expect(fly({}, BENT.slice(0, 1)).problem).toMatch(/2 points/);
    expect(fly({}, [BENT[0], BENT[0]]).problem).toMatch(/2 points/);
    expect(fly({ margin: 60 }).problem).toMatch(/margin/);
    expect(fly({ pattern: "loops", spacing: 0.5 }).problem).toMatch(/waypoints/);
  });
});

describe("drift", () => {
  const circle = { lat: LAT0, lon: LON0, radius: 250 };
  /** Flown at `speed`: where each waypoint is from the center as it has drifted by then. */
  const fromCenter = (points: LatLonPair[], speed: number, center: (t: number) => [number, number]) => {
    let t = 0;
    return points.map((p, i) => {
      if (i) t += distanceM(...points[i - 1], ...p) / speed;
      const [a, b] = [en(p), center(t)];
      return [a[0] - b[0], a[1] - b[1]];
    });
  };

  it("keeps the pattern round the drifting center", () => {
    for (const pattern of ["sector", "square"] as const) {
      const still = surveyPath(circleArea(circle), settings({ pattern }), null, circle).points.map(en);
      const p = surveyPath(circleArea(circle), settings({ pattern, speed: 10, driftSpeed: 3, driftDir: 90 }), null, circle);
      expect(p.points).toHaveLength(still.length);
      near(Math.hypot(...en(p.points[0])), 0);
      fromCenter(p.points, 10, (t) => [3 * t, 0]).forEach((q, i) => {
        near(q[0], still[i][0], 2);
        near(q[1], still[i][1], 2);
      });
    }
  });

  it("follows the line drawn, round its bends", () => {
    const points = [pt(0, 0), pt(300, 0), pt(300, 4000)];
    const l = { points, width: 500 };
    const s = settings({ pattern: "sector", speed: 10, driftSpeed: 2, driftDir: 200 });
    const p = surveyPath(lineArea(l), s, null, undefined, l);
    const still = surveyPath(lineArea(l), { ...s, driftSpeed: 0 }, null, undefined, l).points.map(en);
    // Again and again to the end of the line, the last one finished round it.
    const runs = (p.points.length - 1) / (still.length - 1);
    expect(runs).toBeGreaterThan(2);
    expect(runs % 1).toBe(0);
    expect(p.passes).toBe(3 * runs);
    const center = (t: number): [number, number] => (2 * t < 300 ? [2 * t, 0] : [300, Math.min(4000, 2 * t - 300)]);
    fromCenter(p.points, 10, center).forEach((q, i) => {
      const at = still[i % (still.length - 1)];
      near(q[0], at[0], 6);
      near(q[1], at[1], 6);
    });
    const end = en(p.points[p.points.length - 1]);
    near(end[0], 300, 1);
    near(end[1], 4000, 1);
    // The center crawling along: too many waypoints, said rather than made.
    expect(surveyPath(lineArea(l), { ...s, driftSpeed: 0.01 }, null, undefined, l).problem).toMatch(/end of the line/);
  });

  it("needs a search speed above the drift; other patterns ignore it", () => {
    const at = (s: Partial<SurveySettings>) => surveyPath(circleArea(circle), settings({ pattern: "sector", ...s }), null, circle);
    expect(at({ driftSpeed: 2 }).problem).toMatch(/search speed/);
    expect(at({ driftSpeed: 5, speed: 5 }).problem).toMatch(/slower/);
    expect(at({ driftSpeed: 5, pattern: "lines" }).points).toEqual(at({ pattern: "lines" }).points);
  });
});

describe("limits", () => {
  it("says why there is no path", () => {
    expect(surveyPath(SQUARE.slice(0, 2), settings()).problem).toMatch(/3 corners/);
    expect(surveyPath(SQUARE, settings({ spacing: 0.1 })).problem).toMatch(/Spacing/);
    const big = [pt(0, 0), pt(20000, 0), pt(20000, 20000), pt(0, 20000)];
    expect(surveyPath(big, settings({ spacing: 1 })).problem).toMatch(/waypoints/);
    expect(surveyPath(SQUARE, settings({ margin: 150 })).problem).toMatch(/margin/);
  });

  it("measures the area and its longest edge", () => {
    near(areaM2(SQUARE), 40000, 5);
    // A wide east-west strip: lines along it run 90° (/ 270°, the same lines).
    expect(longestEdgeAngle([pt(0, 0), pt(300, 0), pt(300, 50), pt(0, 50)])).toBeCloseTo(90, 0);
  });
});

describe("mission items", () => {
  beforeEach(async () => {
    await startApp({ connected: false });
    // What Rust's catalog (mission_commands.rs) says about the commands used: the camera distance is P1.
    const { catalogStore } = await import("./catalog");
    const ALL = 0xffff;
    catalogStore.set({
      fields: [],
      commands: [
        { id: 16, name: "WAYPOINT", description: "", kind: "mission", vehicles: ALL, hasLocation: true, hasAlt: true, params: [] },
        {
          id: 206,
          name: "DO_SET_CAM_TRIGG_DIST",
          description: "",
          kind: "mission",
          vehicles: ALL,
          hasLocation: false,
          hasAlt: false,
          params: [{ field: "distance", slot: 1, vehicles: ALL, choices: [] }],
        },
      ],
    });
  });
  const wp = (lat: number, lon: number): MissionItem => ({
    command: 16,
    frame: 3,
    param1: 0,
    param2: 0,
    param3: 0,
    param4: 0,
    x: lat,
    y: lon,
    z: 100,
    autocontinue: true,
  });

  // After startApp, from the fresh modules it loaded (the catalog it filled in).
  it("makes waypoints at the survey altitude and frame", async () => {
    const { PLANE } = await import("./catalog");
    const { surveyItems } = await import("./survey");
    const items = surveyItems(SQUARE, settings({ alt: 60, frame: 10 }), PLANE, wp);
    expect(items.map((i) => [i.command, i.z, i.frame])).toEqual(SQUARE.map(() => [16, 60, 10]));
  });

  it("starts the camera after the first waypoint and stops it after the last", async () => {
    const { PLANE, getField } = await import("./catalog");
    const { surveyItems } = await import("./survey");
    const items = surveyItems(SQUARE, settings({ camDist: 12 }), PLANE, wp);
    expect(items.map((i) => i.command)).toEqual([16, 206, 16, 16, 16, 206]);
    expect(getField(items[1], "distance", PLANE)).toBe(12);
    expect(getField(items[5], "distance", PLANE)).toBe(0);
  });
});

describe("edge cases", () => {
  it("surveys an area across the antimeridian as the small area it is", () => {
    const k = M * Math.cos((60 * Math.PI) / 180);
    const area: LatLonPair[] = [
      [60, 179.999],
      [60, -179.999],
      [60 + 200 / M, -179.999],
      [60 + 200 / M, 179.999],
    ];
    const p = surveyPath(area, settings({ spacing: 20 }));
    expect(p.problem).toBeNull();
    // About 111 m wide at 60° N: 6 lines, every point in -180..180 and within the area.
    expect(p.passes).toBe(Math.floor((2 * 0.001 * k) / 20) + 1);
    for (const [, lon] of p.points) expect(Math.abs(lon)).toBeGreaterThan(179.998);
  });

  it("stops the rings where an inset only touches itself (the area would split)", () => {
    // 300 × 100 with a 20 m wide notch from the top down to 20 m above the bottom: inset by 10 m,
    // the notch's floor lies on the bottom edge's inset.
    const notch: [number, number][] = [
      [0, 0],
      [300, 0],
      [300, 100],
      [160, 100],
      [160, 20],
      [140, 20],
      [140, 100],
      [0, 100],
    ];
    expect(insetPolygon(notch, 5)).not.toBeNull();
    expect(insetPolygon(notch, 10)).toBeNull();
  });

  it("stops the rings where an inset would reach outside the area once edges drop out", () => {
    // From review: dropping two short edges left a triangle reaching ~54 m past the area's top.
    let poly: [number, number][] = [
      [42, 5],
      [-79, -19],
      [-66, -73],
      [32, -20],
      [26, -9],
    ];
    const area2 = poly.reduce((a, p, i) => a + p[0] * poly[(i + 1) % poly.length][1] - poly[(i + 1) % poly.length][0] * p[1], 0);
    if (area2 < 0) poly = [...poly].reverse();
    expect(insetPolygon(poly, 40)).toBeNull();
    expect(insetPolygon(poly, 5)).not.toBeNull();
  });
});
