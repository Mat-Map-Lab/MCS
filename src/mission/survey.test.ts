// Survey patterns: lines, crosshatch and concentric rings over a polygon, and the mission items.
import { beforeEach, describe, expect, it } from "vitest";
import { distanceM } from "../core/fields";
import type { MissionItem } from "../core/types";
import { startApp } from "../test/harness";
import { bearingDeg } from "./geo";
import { type LatLonPair, type SurveySettings, areaM2, defaultSettings, insetPolygon, longestEdgeAngle, startCornerNames, surveyPath } from "./survey";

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
    const l: [number, number][] = [[0, 0], [200, 0], [200, 40], [40, 40], [40, 200], [0, 200]];
    const r = insetPolygon(l, 10)!;
    expect(r).toHaveLength(6);
    expect(r[0][0]).toBeCloseTo(10);
    expect(r[0][1]).toBeCloseTo(10);
    expect(insetPolygon(l, 25)).toBeNull();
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
        { id: 206, name: "DO_SET_CAM_TRIGG_DIST", description: "", kind: "mission", vehicles: ALL, hasLocation: false, hasAlt: false,
          params: [{ field: "distance", slot: 1, vehicles: ALL, choices: [] }] },
      ],
    });
  });
  const wp = (lat: number, lon: number): MissionItem => ({ command: 16, frame: 3, param1: 0, param2: 0, param3: 0, param4: 0, x: lat, y: lon, z: 100, autocontinue: true });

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
    const area: LatLonPair[] = [[60, 179.999], [60, -179.999], [60 + 200 / M, -179.999], [60 + 200 / M, 179.999]];
    const p = surveyPath(area, settings({ spacing: 20 }));
    expect(p.problem).toBeNull();
    // About 111 m wide at 60° N: 6 lines, every point in -180..180 and within the area.
    expect(p.passes).toBe(Math.floor((2 * 0.001 * k) / 20) + 1);
    for (const [, lon] of p.points) expect(Math.abs(lon)).toBeGreaterThan(179.998);
  });

  it("stops the rings where an inset only touches itself (the area would split)", () => {
    // 300 × 100 with a 20 m wide notch from the top down to 20 m above the bottom: inset by 10 m,
    // the notch's floor lies on the bottom edge's inset.
    const notch: [number, number][] = [[0, 0], [300, 0], [300, 100], [160, 100], [160, 20], [140, 20], [140, 100], [0, 100]];
    expect(insetPolygon(notch, 5)).not.toBeNull();
    expect(insetPolygon(notch, 10)).toBeNull();
  });

  it("stops the rings where an inset would reach outside the area once edges drop out", () => {
    // From review: dropping two short edges left a triangle reaching ~54 m past the area's top.
    let poly: [number, number][] = [[42, 5], [-79, -19], [-66, -73], [32, -20], [26, -9]];
    const area2 = poly.reduce((a, p, i) => a + p[0] * poly[(i + 1) % poly.length][1] - poly[(i + 1) % poly.length][0] * p[1], 0);
    if (area2 < 0) poly = [...poly].reverse();
    expect(insetPolygon(poly, 40)).toBeNull();
    expect(insetPolygon(poly, 5)).not.toBeNull();
  });
});
