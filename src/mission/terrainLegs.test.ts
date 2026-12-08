// Legs with a Terrain end: the slope flown over the ground, as the autopilot follows it.
import { describe, expect, it } from "vitest";
import type { MissionItem } from "../core/types";
import { nextLegs } from "./geo";
import { type LegEnd, SLOPE_WINDOW_M, aboveHomeLeg, flownProfile, legSamples, legSlopes, straightClearance } from "./terrainLegs";

const DEG = 180 / Math.PI;
/** Two ends ~2.5 km apart east along 40°N. */
const end = (lon: number, alt: number, frame: number): LegEnd => ({ lat: 40, lon, alt, frame });
const A = (alt: number, frame: number) => end(-87, alt, frame);
const B = (alt: number, frame: number) => end(-86.97, alt, frame);

describe("legSamples", () => {
  it("covers the leg end to end, about every 30 m", () => {
    const s = legSamples(A(0, 10), B(0, 10));
    const d = s.at(-1)!.s;
    expect(d).toBeGreaterThan(2500);
    expect(s[0]).toMatchObject({ lat: 40, lon: -87, s: 0 });
    expect(s.at(-1)!.lon).toBeCloseTo(-86.97, 6);
    expect(d / (s.length - 1)).toBeLessThanOrEqual(30);
  });

  it("goes the short way across the antimeridian", () => {
    const s = legSamples({ lat: 0, lon: 179.99 }, { lat: 0, lon: -179.99 });
    expect(s.every((p) => Math.abs(p.lon) > 179.98)).toBe(true);
  });
});

describe("flownProfile", () => {
  const s = legSamples(A(0, 10), B(0, 10));
  const d = s.at(-1)!.s;
  /** Ground rising 300 m evenly along the leg. */
  const ramp = s.map((p) => 200 + (300 * p.s) / d);

  it("Terrain to Terrain follows the ground: 100 m over a 300 m rise climbs the rise", () => {
    const z = flownProfile(A(100, 10), B(100, 10), s, ramp, null)!;
    expect(z[0]).toBeCloseTo(300);
    expect(z.at(-1)).toBeCloseTo(600);
    expect(legSlopes(s, z).aoc).toBeCloseTo(Math.atan2(300, d) * DEG, 3);
  });

  it("to a Terrain waypoint, the height above ground blends from the start's", () => {
    // Abs 400 m over ground at 200 m: 200 m above it, to 50 m above the ground at the end.
    const z = flownProfile(A(400, 0), B(50, 10), s, ramp, null)!;
    const mid = Math.floor(s.length / 2);
    expect(z[mid] - ramp[mid]).toBeCloseTo(200 + (50 - 200) * (s[mid].s / d), 6);
    expect(z.at(-1)).toBeCloseTo(550);
  });

  it("to an Absolute or Relative waypoint, straight from the start's height", () => {
    const z = flownProfile(A(100, 10), B(50, 3), s, ramp, 250)!; // 300 → 300 AMSL
    expect(z.every((h) => Math.abs(h - 300) < 1e-9)).toBe(true);
  });

  it("Relative without home: unknown", () => {
    expect(flownProfile(A(100, 3), B(100, 10), s, ramp, null)).toBeNull();
  });
});

describe("aboveHomeLeg (no terrain data on board, or TERRAIN_ENABLE 0)", () => {
  const s = legSamples(A(0, 10), B(0, 10));
  const d = s.at(-1)!.s;
  const ramp = s.map((p) => 200 + (300 * p.s) / d); // 200 → 500 m

  it("flies Terrain altitudes above home, in a straight line, and finds the lowest clearance", () => {
    // Home at 200 m: 100 m "above ground" is 300 m AMSL at both ends, into the 500 m end of the ridge.
    const r = aboveHomeLeg(A(100, 10), B(100, 10), s, ramp, 200)!;
    expect(r.aoc).toBeCloseTo(0, 6);
    expect(r.clearance!.m).toBeCloseTo(-200, 6);
    expect(r.clearance!.at).toBeCloseTo(d, 6);
  });

  it("an Absolute end stays where it is; the slope needs no ground, the clearance does", () => {
    const r = aboveHomeLeg(A(400, 0), B(100, 10), s, null, 200)!; // 400 → 300 AMSL
    expect(r.aoc).toBeCloseTo(Math.atan2(-100, d) * DEG, 6);
    expect(r.clearance).toBeNull();
  });

  it("needs home", () => {
    expect(aboveHomeLeg(A(100, 10), B(100, 10), s, ramp, null)).toBeNull();
  });
});

describe("straightClearance (legs to an Absolute or Relative waypoint)", () => {
  const s = legSamples(A(0, 0), B(0, 0));
  const d = s.at(-1)!.s;
  /** Flat 100 m with a 250 m hill in the middle. */
  const hill = s.map((p) => (Math.abs(p.s - d / 2) < 100 ? 250 : 100));

  it("finds where the straight line comes lowest over the ground, and into it", () => {
    const c = straightClearance(A(300, 0), B(200, 0), s, hill, null, null)!; // 300 → 200 AMSL
    expect(c.m).toBeLessThan(0); // ~250 AMSL line over the 250 m hill top: just into it
    expect(Math.abs(c.at - d / 2)).toBeLessThan(130);
    expect(straightClearance(A(400, 0), B(400, 0), s, hill, null, null)!.m).toBeCloseTo(150, 6);
  });

  it("Relative ends use home's altitude, and need it", () => {
    // Home 0 m (field elevation 0), Rel 100 over the 250 m hill: 150 m into it.
    expect(straightClearance(A(100, 3), B(100, 3), s, hill, 0, null)!.m).toBeCloseTo(-150, 6);
    expect(straightClearance(A(100, 3), B(100, 3), s, hill, null, null)).toBeNull();
  });

  it("an Absolute altitude below a high field goes into the ground", () => {
    const field = s.map(() => 1500); // field elevation 1500 m, Abs 1400 meant as above the field
    expect(straightClearance(A(1600, 0), B(1400, 0), s, field, 1500, null)!.m).toBeCloseTo(-100, 6);
  });

  it("a Terrain start flies straight from its height above the ground there", () => {
    // 100 m above the 100 m ground at the start (200 AMSL) to Abs 200: level at 200, into the hill.
    expect(straightClearance(A(100, 10), B(200, 0), s, hill, null, null)!.m).toBeCloseTo(-50, 6);
  });

  it("a plane's descent under ALT_SLOPE_MIN is flown at the lower altitude the whole leg", () => {
    const ground = s.map((p) => (p.s < 100 ? 190 : 100)); // a 190 m ridge at the start
    // 210 → 200 AMSL: the line clears the ridge by ~20 m, but ArduPlane goes to 200 at once.
    expect(straightClearance(A(210, 0), B(200, 0), s, ground, null, null)!.m).toBeGreaterThan(19);
    expect(straightClearance(A(210, 0), B(200, 0), s, ground, null, 15)!.m).toBeCloseTo(10, 6);
    expect(straightClearance(A(210, 0), B(200, 0), s, ground, null, 0)!.m).toBeCloseTo(10, 6); // 0: never sloped
    expect(straightClearance(A(240, 0), B(200, 0), s, ground, null, 15)!.m).toBeGreaterThan(40); // 40 m: sloped
    expect(straightClearance(A(200, 0), B(210, 0), s, ground, null, 15)!.m).toBeCloseTo(10, 6); // a climb: the line
  });
});

describe("legSlopes", () => {
  it("finds the steepest stretch over the window, both ways", () => {
    // Flat, then up 100 m over 200 m, flat, then down 50 m over 200 m.
    const s = Array.from({ length: 101 }, (_, k) => ({ lat: 0, lon: 0, s: k * 20 }));
    const z = s.map(({ s: x }) => (x < 400 ? 0 : x < 600 ? (x - 400) / 2 : x < 1400 ? 100 : x < 1600 ? 100 - (x - 1400) / 4 : 50));
    const r = legSlopes(s, z);
    expect(r.climb).toBeCloseTo(Math.atan2(100, SLOPE_WINDOW_M) * DEG, 6);
    expect(r.descent).toBeCloseTo(Math.atan2(50, SLOPE_WINDOW_M) * DEG, 6);
    expect(r.aoc).toBeCloseTo(Math.atan2(50, 2000) * DEG, 6);
  });

  it("one steep cell (a cliff) counts over the window, not as a wall", () => {
    const s = Array.from({ length: 21 }, (_, k) => ({ lat: 0, lon: 0, s: k * 30 }));
    const z = s.map((_, k) => (k >= 10 ? 30 : 0)); // 30 m up between two samples 30 m apart
    expect(legSlopes(s, z).climb).toBeLessThan(10);
  });
});

describe("nextLegs", () => {
  const item = (lon: number, frame: number): MissionItem => ({
    command: 16, frame, param1: 0, param2: 0, param3: 0, param4: 0, x: 40, y: lon, z: 100, autocontinue: true,
  });
  it("marks a leg with a Terrain end, and gives it no flat angle", () => {
    const legs = nextLegs(null, [item(-87, 3), item(-86.99, 10), item(-86.98, 10), item(-86.97, 3), item(-86.96, 3)]);
    expect(legs.items.map((l) => l?.terrain)).toEqual([true, true, true, false, undefined]);
    expect(legs.items.map((l) => l?.aoc ?? null)).toEqual([null, null, null, 0, null]);
  });
});
