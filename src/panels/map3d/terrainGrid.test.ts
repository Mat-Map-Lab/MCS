import { describe, expect, it } from "vitest";
import { GRID_RADIUS_M, GRID_STEP_M, contourInterval, gridLayers, gridLines } from "./terrainGrid";

const FT = 1 / 0.3048;
const M_PER_DEG = 111_320;

describe("gridLines", () => {
  const lat = 41.86;
  const lon = -87.6;
  const grid = gridLines(lat, lon);
  const parallels = grid.features.filter((f) => f.geometry.coordinates[0][1] === f.geometry.coordinates[1][1]);
  const meridians = grid.features.filter((f) => f.geometry.coordinates[0][0] === f.geometry.coordinates[1][0]);

  it("covers the terrain's circle with lines every 200 m, each 5th major", () => {
    const across = (2 * GRID_RADIUS_M) / GRID_STEP_M;
    expect(parallels.length).toBeGreaterThanOrEqual(across - 1);
    expect(parallels.length).toBeLessThanOrEqual(across + 1);
    expect(meridians.length).toBeGreaterThanOrEqual(across - 1);
    expect(parallels.length + meridians.length).toBe(grid.features.length);
    const lats = parallels.map((f) => f.geometry.coordinates[0][1]).sort((a, b) => a - b);
    expect((lats[1] - lats[0]) * M_PER_DEG).toBeCloseTo(GRID_STEP_M, 6);
    const majors = parallels.filter((f) => f.properties.major).length;
    expect(majors / parallels.length).toBeCloseTo(1 / 5, 1);
  });

  it("ends each line at the circle's edge", () => {
    const cos = Math.cos((lat * Math.PI) / 180);
    for (const f of grid.features)
      for (const [x, y] of f.geometry.coordinates) {
        const d = Math.hypot((x - lon) * M_PER_DEG * cos, (y - lat) * M_PER_DEG);
        expect(d).toBeCloseTo(GRID_RADIUS_M, 0);
      }
  });

  it("keeps the same lines when the center moves (nothing jumps)", () => {
    const moved = gridLines(lat + 0.02, lon + 0.03);
    const key = (f: (typeof grid.features)[number]) => {
      const [[x0, y0], [x1]] = f.geometry.coordinates;
      return x0 === x1 ? `m${x0.toFixed(9)}` : `p${y0.toFixed(9)}`;
    };
    const before = new Set(grid.features.map(key));
    const shared = moved.features.filter((f) => before.has(key(f)));
    expect(shared.length).toBeGreaterThan(moved.features.length * 0.8);
  });
});

describe("contourInterval", () => {
  it("is a round number in meters", () => {
    expect(contourInterval(0, 50, 1)).toBe(10); // flat: never below 10 m (SRTM noise)
    expect(contourInterval(200, 800, 1)).toBe(25);
    expect(contourInterval(700, 2800, 1)).toBe(100);
    expect(contourInterval(0, 6000, 1)).toBe(250);
  });

  it("is a round number in feet when altitudes are shown in feet", () => {
    const ft = (min: number, max: number) => Math.round(contourInterval(min, max, FT) * FT * 1e6) / 1e6;
    expect(ft(0, 50)).toBe(50);
    expect(ft(200, 800)).toBe(100);
    expect(ft(700, 2800)).toBe(500);
  });

  it("gives at most 25 levels", () => {
    for (const span of [1, 99, 333, 1234, 4321, 8848]) expect(span / contourInterval(0, span, 1)).toBeLessThanOrEqual(25);
  });
});

describe("gridLayers", () => {
  const layers = gridLayers();

  it("puts every casing under the white lines", () => {
    const firstLine = layers.findIndex((l) => !l.casing);
    expect(layers.slice(0, firstLine).every((l) => l.casing)).toBe(true);
    expect(layers.slice(firstLine).every((l) => !l.casing)).toBe(true);
  });

  it("widens with the camera's zoom, major lines wider and shown on coarser tiles", () => {
    for (const l of layers) for (let i = 1; i < l.width.length; i++) expect(l.width[i][1]).toBeGreaterThan(l.width[i - 1][1]);
    const line = (major: boolean) => layers.find((l) => !l.casing && l.major === major)!;
    expect(line(true).width.at(-1)![1]).toBeGreaterThan(line(false).width.at(-1)![1]);
    expect(line(true).minLevel).toBeLessThan(line(false).minLevel);
  });
});
