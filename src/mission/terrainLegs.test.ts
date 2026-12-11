// Legs with a Terrain end: the slope flown over the ground, as the autopilot follows it.
import { describe, expect, it } from "vitest";
import type { MissionItem } from "../core/types";
import { nextLegs } from "./geo";
import { distanceM } from "../core/fields";
import type { RadiusCircle } from "./radii";
import {
  type LegEnd, type VehicleModel, SLOPE_WINDOW_M, aboveHomeLeg, circleBearing, circleSamples, flownProfile, legSamples, legSlopes, legsOf, loiterClearance,
  curveId, flownVisits, loitersOf, lowestClearance, reachedItems, rtlLeg, rtlTarget, straightClearance,
} from "./terrainLegs";
import { COPTER, type Family, PLANE } from "./catalog";
import { routeLegs } from "./profile";
import type { JumpLine } from "./jumps";
import { jumpCurve } from "./spline";
import { missionPath } from "./geo";
import { greatCirclePoint } from "./greatCircle";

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

  it("follows the great circle the map draws, not the straight line in latitude / longitude", () => {
    // San Francisco to near Washington: halfway, the great circle runs ~3° north of the straight line.
    const a = { lat: 37.6, lon: -122.4 };
    const b = { lat: 38.9, lon: -77.0 };
    const s = legSamples(a, b);
    const mid = s[(s.length - 1) / 2];
    const [lon, lat] = greatCirclePoint([a.lon, a.lat], [b.lon, b.lat], 0.5);
    expect(mid.lat).toBeCloseTo(lat, 3);
    expect(mid.lon).toBeCloseTo(lon, 3);
    expect(mid.lat).toBeGreaterThan((a.lat + b.lat) / 2 + 2);
    expect(s[0].lat).toBeCloseTo(a.lat, 6);
    expect(s[0].lon).toBeCloseTo(a.lon, 6);
    expect(s.at(-1)!.lat).toBeCloseTo(b.lat, 6);
    expect(s.at(-1)!.lon).toBeCloseTo(b.lon, 6);
  });
});

describe("lowestClearance", () => {
  it("finds the deepest point and where each stretch under the ground starts", () => {
    const samples = [0, 1, 2, 3, 4, 5, 6].map((k) => ({ s: k * 30, lat: 40 + k * 0.001, lon: -87 }));
    const z = [100, 100, 100, 100, 100, 100, 100];
    const ground = [90, 110, 120, 95, 90, 105, 80];
    const c = lowestClearance(samples, z, ground);
    expect(c).toMatchObject({ m: -20, at: 60 });
    expect(c.impacts!.map((i) => i.at)).toEqual([30, 150]);
    expect(lowestClearance(samples, z, z.map(() => 50)).impacts).toBeUndefined();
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

describe("legsOf: DO_JUMP legs", () => {
  const wp = (lat: number, lon: number, z: number, frame = 3, command = 16): MissionItem => ({
    command, frame, param1: 0, param2: 0, param3: 0, param4: 0, x: lat, y: lon, z, autocontinue: true,
  });
  const home = wp(40, -87, 200, 0);
  // 0, 1, 2 waypoints; 3 jumps from 2 back to 0.
  const items = [wp(40, -86.99, 100), wp(40.02, -86.99, 100), wp(40.02, -86.95, 100), { ...wp(0, 0, 0), command: 177 }];
  const jump = { index: 3, from: { lat: 40.02, lon: -86.95 }, to: { lat: 40, lon: -86.99 }, fromIndex: 2, toIndex: 0, targetIndex: 0, target: 1, repeat: 2 };

  it("checks the jump as a leg of its own, on the DO_JUMP's row", () => {
    const j = legsOf(home, items, true, [jump]).find((w) => w.to === 3)!;
    expect(j.checked).toBe(true);
    expect([j.a.lat, j.a.lon, j.b.lat, j.b.lon]).toEqual([40.02, -86.95, 40, -86.99]);
    expect(legsOf(home, items, true).some((w) => w.to === 3)).toBe(false);
  });

  it("not when it never jumps (repeat 0), goes nowhere, or leaves or reaches the ground", () => {
    expect(legsOf(home, items, true, [{ ...jump, repeat: 0 }]).some((w) => w.to === 3)).toBe(false);
    expect(legsOf(home, items, true, [{ ...jump, toIndex: 2, targetIndex: 2 }]).some((w) => w.to === 3)).toBe(false);
    const land = items.map((it, i) => (i === 0 ? { ...it, command: 21 } : it));
    expect(legsOf(home, land, true, [jump]).find((w) => w.to === 3)).toBeUndefined();
    // Not checked (copter / plane only), but a Terrain target still gets its slope.
    const ter = items.map((it, i) => (i === 0 ? { ...it, frame: 10 } : it));
    expect(legsOf(home, ter, false, [jump]).find((w) => w.to === 3)).toMatchObject({ terrain: true, follows: true, checked: false });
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

describe("loiter circles against the ground", () => {
  const wp = (lat: number, lon: number, z: number, frame = 3, command = 16): MissionItem => ({
    command, frame, param1: 0, param2: 0, param3: 0, param4: 0, x: lat, y: lon, z, autocontinue: true,
  });
  const home = wp(40, -87, 200, 0);
  const circle = (index: number, it: MissionItem, radius = 800): RadiusCircle =>
    ({ index, lat: it.x, lon: it.y, radius, kind: "loiter", fromParam: false, direction: "cw" });

  it("samples the circle about every 30 m, at its radius", () => {
    const s = circleSamples(40, -87, 800);
    expect(s.length).toBeGreaterThanOrEqual(Math.ceil((2 * Math.PI * 800) / 30));
    for (const p of s) expect(distanceM(40, -87, p.lat, p.lon)).toBeGreaterThan(785);
    for (const p of s) expect(distanceM(40, -87, p.lat, p.lon)).toBeLessThan(815);
  });

  it("finds a hill under the circle the center doesn't see", () => {
    const items = [wp(40, -86.99, 100, 3, 18)]; // LOITER_TURNS 100 m above home (300 AMSL)
    const [w] = loitersOf(home, items, [circle(0, items[0])]);
    expect(w).toMatchObject({ index: 0, from: [], checked: true, terrain: false });
    // 200 m ground with a 290 m hill on the circle's east side.
    const ground = w.samples.map((p) => (p.lon > -86.99 + 0.009 ? 290 : 200));
    const c = loiterClearance(w, ground, 200)!;
    expect(c.m).toBeCloseTo(10, 6);
    expect(circleBearing(w, c)).toBeGreaterThan(45);
    expect(circleBearing(w, c)).toBeLessThan(135);
    expect(loiterClearance(w, ground, null)).toBeNull(); // Relative without home
  });

  it("LOITER_TO_ALT is checked at the lower of its arrival and target altitudes", () => {
    const items = [wp(40, -86.98, 50), wp(40, -86.99, 150, 3, 31)];
    const [w] = loitersOf(home, items, [circle(1, items[1])]);
    expect(w.from).toMatchObject([{ alt: 50, frame: 3 }]);
    expect(loiterClearance(w, w.samples.map(() => 200), 200)!.m).toBeCloseTo(50, 6);
  });

  it("LOITER_TO_ALT also counts the altitude a DO_JUMP to it arrives from", () => {
    // 0 Rel 50, 1 jumps to 3, 2 Rel 200 (skipped by the jump), 3 LOITER_TO_ALT Rel 150.
    const items = [wp(40, -86.97, 50), { ...wp(0, 0, 0), command: 177 }, wp(40, -86.98, 200), wp(40, -86.99, 150, 3, 31)];
    const jump = { index: 1, from: { lat: 40, lon: -86.97 }, to: { lat: 40, lon: -86.99 }, fromIndex: 0, toIndex: 3, targetIndex: 3, target: 4, repeat: 1 };
    const flat = (w: ReturnType<typeof loitersOf>[number]) => loiterClearance(w, w.samples.map(() => 280), 200)!.m;
    // In order it arrives at Rel 200 (400 AMSL); by the jump at Rel 50 (250 AMSL): into the 280 m hill.
    expect(flat(loitersOf(home, items, [circle(3, items[3])])[0])).toBeCloseTo(70, 6);
    expect(flat(loitersOf(home, items, [circle(3, items[3])], [jump])[0])).toBeCloseTo(-30, 6);
    expect(flat(loitersOf(home, items, [circle(3, items[3])], [{ ...jump, repeat: 0 }])[0])).toBeCloseTo(70, 6);
  });

  it("a Terrain arrival's altitude is taken over the ground where it was, not over the circle", () => {
    // Terrain 50 over 200 m ground (250 AMSL) to a Relative 200 LOITER_TO_ALT (400 AMSL, home 200):
    // a 300 m hill on the circle is 50 m above the altitude it arrives at.
    const items = [wp(40, -86.97, 50, 10), wp(40, -86.99, 200, 3, 31)];
    const [w] = loitersOf(home, items, [circle(1, items[1])]);
    expect(w.sources).toHaveLength(1);
    const hill = w.samples.map(() => 300);
    expect(loiterClearance(w, hill, 200, false, [200])!.m).toBeCloseTo(-50, 6);
  });

  it("a Terrain arrival from a loiter before it is taken where that circle is left, not at its center", () => {
    // 0 a Terrain 50 loiter, 1 a LOITER_TO_ALT east of it.
    const items = [wp(40, -86.99, 50, 10, 18), wp(40, -86.97, 200, 3, 31)];
    const circles = [circle(0, items[0], 300), circle(1, items[1])];
    const [, w] = loitersOf(home, items, circles);
    // Once round: left where it was reached from home (west of its center), on its circle.
    expect(distanceM(40, -86.99, w.sources[0].lat, w.sources[0].lon)).toBeCloseTo(300, -1);
    expect(w.sources[0].lon).toBeLessThan(-86.99);
    // Left on its exit tangent: from there.
    const exit = { lat: 40, lon: -86.99 + 0.0035 };
    const paths = new Map(circles.map((c) => [c.index, c.index === 0 ? { circle: c, exit } : { circle: c }]));
    const [, v] = loitersOf(home, items, circles, [], paths);
    expect(distanceM(exit.lat, exit.lon, v.sources[0].lat, v.sources[0].lon)).toBeLessThan(15);
  });

  it("the leg to a LOITER_TO_ALT holds the altitude it starts at (as the Mission Graph draws it)", () => {
    const items = [wp(40, -87.01, 50), wp(40, -86.99, 300, 3, 31)];
    const leg = legsOf(home, items, true, [], new Map([[1, { circle: circle(1, items[1], 300) }]])).find((w) => w.to === 1)!;
    expect(leg).toMatchObject({ checked: true, follows: false });
    expect(leg.b.hold).toBe(true);
    // Flown level at Rel 50 (250 AMSL), not climbing to 500: a 240 m rise before the circle is 10 m below it.
    const z = flownProfile(leg.a, leg.b, leg.samples, leg.samples.map(() => 240), 200)!;
    expect(Math.max(...z)).toBeCloseTo(250, 6);
    // From a Terrain start: its height over the ground there, kept.
    const ter = legsOf(home, [wp(40, -87.01, 50, 10), items[1]], true, [], new Map([[1, { circle: circle(1, items[1], 300) }]])).find((w) => w.to === 1)!;
    const g = ter.samples.map((_, k) => (k === 0 ? 200 : 400));
    expect(flownProfile(ter.a, ter.b, ter.samples, g, 200)!.at(-1)).toBeCloseTo(250, 6);
  });

  it("a DO_JUMP back to a loiter with no exit tangent: its departure from the jump's side is checked too", () => {
    // W, L (loiter), N, E, then a jump from E back to L: the second visit enters L from the east.
    const items = [wp(40, -87.01, 100), wp(40, -86.99, 100, 3, 18), wp(40.02, -86.99, 100), wp(40, -86.97, 100), { ...wp(0, 0, 0), command: 177 }];
    const jump = { index: 4, from: { lat: 40, lon: -86.97 }, to: { lat: 40, lon: -86.99 }, fromIndex: 3, toIndex: 1, targetIndex: 1, target: 2, repeat: 1 };
    const loiters = new Map([[1, { circle: circle(1, items[1], 500) }]]);
    const legs = legsOf(home, items, true, [jump], loiters).filter((w) => w.to === 2);
    expect(legs).toHaveLength(2);
    const [inOrder, again] = legs;
    expect(inOrder.extra).toBeUndefined();
    expect(inOrder.a.lon).toBeLessThan(-86.99); // left from the west side
    expect(again.extra).toBe(true);
    expect(again.a.lon).toBeGreaterThan(-86.99); // and from the east, after the jump
    // With an exit tangent both visits leave from the same point: nothing more to check.
    const tangent = new Map([[1, { circle: circle(1, items[1], 500), exit: { lat: 40.004, lon: -86.99 } }]]);
    expect(legsOf(home, items, true, [jump], tangent).filter((w) => w.to === 2)).toHaveLength(1);
  });

  it("after a DO_JUMP back, each loiter in a row with no exit tangent is left from its new side, as the graph flies it", () => {
    // W, L1, L2 (loiters), N, E, then a jump from E back to L1: L1 and then L2 are reached from
    // other sides, so the second L2 → N leg starts somewhere else too.
    const items = [wp(40, -87.01, 100), wp(40, -86.99, 100, 3, 18), wp(40.03, -86.99, 100, 3, 18), wp(40.05, -86.99, 100), wp(40, -86.96, 100), { ...wp(0, 0, 0), command: 177 }];
    const jump = { index: 5, from: { lat: 40, lon: -86.96 }, to: { lat: 40, lon: -86.99 }, fromIndex: 4, toIndex: 1, targetIndex: 1, target: 2, repeat: 1 };
    const loiters = new Map([1, 2].map((i) => [i, { circle: circle(i, items[i], 500) }]));
    const starts = (legs: { a: { lat: number; lon: number } }[]) => legs.map((l) => [l.a.lat, l.a.lon]).sort((x, y) => x[1] - y[1]);
    const checked = legsOf(home, items, true, [jump], loiters).filter((w) => w.to === 3);
    expect(checked).toHaveLength(2);
    const drawn = routeLegs(home, items, [jump], loiters).filter((l) => l.to === 3 && l.loiter === undefined);
    expect(drawn).toHaveLength(2);
    starts(checked).forEach(([lat, lon], k) => {
      expect(distanceM(lat, lon, starts(drawn)[k][0], starts(drawn)[k][1])).toBeLessThan(1);
    });
    expect(distanceM(checked[0].a.lat, checked[0].a.lon, checked[1].a.lat, checked[1].a.lon)).toBeGreaterThan(50);
  });

  it("a LOITER_TO_ALT after a loiter a DO_JUMP comes back to also arrives from that loiter's new side", () => {
    // W, L1 (Terrain 50, no exit tangent), L2 (LOITER_TO_ALT Relative 200), N, E, then a jump from
    // E back to L1. Home 200; ground 400 under L1's west side, 200 under its east, 300 round L2.
    const items = [wp(40, -87.01, 100), wp(40, -86.99, 50, 10, 18), wp(40.03, -86.99, 200, 3, 31), wp(40.05, -86.99, 100), wp(40, -86.96, 100), { ...wp(0, 0, 0), command: 177 }];
    const jump = { index: 5, from: { lat: 40, lon: -86.96 }, to: { lat: 40, lon: -86.99 }, fromIndex: 4, toIndex: 1, targetIndex: 1, target: 2, repeat: 1 };
    const circles = [circle(1, items[1], 500), circle(2, items[2], 500)];
    const w = loitersOf(home, items, circles, [jump]).find((l) => l.index === 2)!;
    expect(w.from).toHaveLength(2);
    const sides = w.sources.map((p) => (p.lon < -86.99 ? "west" : "east"));
    expect(sides.sort()).toEqual(["east", "west"]);
    // In order it arrives at 450 m; after the jump at 250 m, 50 m below the 300 m around L2.
    const sourceGround = w.sources.map((p) => (p.lon < -86.99 ? 400 : 200));
    expect(loiterClearance(w, w.samples.map(() => 300), 200, false, sourceGround)!.m).toBeCloseTo(-50, 6);
  });

  it("a DO_JUMP first taken after another leaves a loiter from the side the plane last reached it", () => {
    // 0 W, 1 L (no exit tangent), 2 jump A to 4 (skips 3), 3 jump C to 6, 4 E, 5 jump B back to 1, 6 S.
    // Flown: W, L (from the west), A to E, B back to L (from the east), A passed, C from L to S.
    const items = [
      wp(40, -87.01, 100), wp(40, -86.99, 100, 3, 18), { ...wp(0, 0, 0), command: 177 }, { ...wp(0, 0, 0), command: 177 },
      wp(40, -86.96, 100), { ...wp(0, 0, 0), command: 177 }, wp(40.03, -86.99, 100),
    ];
    const jump = (index: number, fromIndex: number, toIndex: number) => ({
      index, from: { lat: items[fromIndex].x, lon: items[fromIndex].y }, to: { lat: items[toIndex].x, lon: items[toIndex].y }, fromIndex, toIndex, targetIndex: toIndex, target: toIndex + 1, repeat: 1,
    });
    const jumps = [jump(2, 1, 4), jump(3, 1, 6), jump(5, 4, 1)];
    const loiters = new Map([[1, { circle: circle(1, items[1], 500) }]]);
    const c = legsOf(home, items, true, jumps, loiters).filter((w) => w.to === 3);
    expect(c).toHaveLength(1);
    expect(c[0].a.lon).toBeGreaterThan(-86.99); // the east side, where jump B brought it
    // The Mission Graph flies the same leg.
    const drawn = routeLegs(home, items, jumps, loiters).find((l) => l.jump === 3)!;
    expect([drawn.a.lat, drawn.a.lon]).toEqual([c[0].a.lat, c[0].a.lon]);
  });

  it("a loiter a forward DO_JUMP always skips isn't checked", () => {
    // 0 W, 1 jump to 3 (skips 2), 2 a loiter, 3 N.
    const items = [wp(40, -87.01, 100), { ...wp(0, 0, 0), command: 177 }, wp(40, -86.99, 100, 3, 18), wp(40.02, -86.99, 100)];
    const jump = { index: 1, from: { lat: 40, lon: -87.01 }, to: { lat: 40.02, lon: -86.99 }, fromIndex: 0, toIndex: 3, targetIndex: 3, target: 4, repeat: 1 };
    const circles = [circle(2, items[2], 500)];
    expect(loitersOf(home, items, circles)).toHaveLength(1);
    expect(loitersOf(home, items, circles, [jump])).toEqual([]);
    // Without home the first item is reached with no leg in: a loiter there is still checked.
    expect(loitersOf(null, [items[2]], [circle(0, items[2], 500)])).toHaveLength(1);
  });

  it("the leg to a VTOL_LAND is checked at the altitude before it", () => {
    const items = [wp(40, -87.01, 100), wp(40, -86.99, 0, 3, 85)];
    const leg = legsOf(home, items, true).find((w) => w.to === 1)!;
    expect(leg).toMatchObject({ checked: true, follows: false });
    expect(leg.b.hold).toBe(true);
    // Held at Relative 100 (300 m AMSL) over 250 m ground: 50 m clear all the way.
    expect(straightClearance(leg.a, leg.b, leg.samples, leg.samples.map(() => 250), 200, null)!.m).toBeCloseTo(50, 6);
  });

  it("RETURN_TO_LAUNCH: the leg home at the RTL altitude is checked, and the mission ends there", () => {
    // 0 W (Relative 100), 1 RTL, 2 a waypoint never flown.
    const items = [wp(40, -86.99, 100), { ...wp(0, 0, 0), command: 20 }, wp(40.02, -86.99, 100)];
    const plane: VehicleModel = { family: PLANE, param: () => undefined };
    const legs = legsOf(home, items, true, [], new Map(), plane);
    expect(legs.map((w) => w.to)).toEqual([1]); // H → 0 is from home; nothing after the RTL
    expect(legs[0]).toMatchObject({ checked: true, b: { lat: 40, lon: -87, alt: 100, frame: 3 } }); // ALT_HOLD_RTL 100 m
    expect(legsOf(home, items, true)).toEqual([]); // no RTL model: no leg home, still nothing after it
  });

  it("the leg home: a plane goes to ALT_HOLD_RTL on the way (-1 keeps its altitude), a copter climbs to RTL_ALT first", () => {
    const from: LegEnd = { lat: 40, lon: -86.99, alt: 50, frame: 3 };
    const homeEnd: LegEnd = { lat: 40, lon: -87, alt: 200, frame: 0 };
    expect(rtlLeg(from, homeEnd, { family: PLANE, param: () => 8000 })!.b).toMatchObject({ alt: 80, frame: 3 });
    expect(rtlLeg(from, homeEnd, { family: PLANE, param: () => -1 })!.b).toMatchObject({ alt: 50, frame: 3, hold: true });
    const copter = rtlLeg(from, homeEnd, { family: COPTER, param: (n) => (n === "RTL_ALT" ? 3000 : undefined) })!;
    expect([copter.a.alt, copter.b.alt]).toEqual([50, 50]); // already above RTL_ALT's 30 m
    const low = rtlLeg({ ...from, alt: 10 }, homeEnd, { family: COPTER, param: () => undefined })!;
    expect([low.a.alt, low.b.alt]).toEqual([15, 15]); // climbs to the 15 m default first
  });

  it("a copter's spline leg is checked along the curve it flies; a plane's along the straight line", () => {
    // 0 W north of home, 1 SPLINE_WAYPOINT east of it, 2 W south of that: the spline bows out.
    const items = [wp(40.01, -87, 100), wp(40.01, -86.98, 100, 3, 82), wp(39.99, -86.98, 100)];
    const off = (lat: number) => Math.abs(lat - 40.01) * 111_320; // meters off the straight leg 0 → 1
    const copter = legsOf(home, items, true, [], new Map(), { family: COPTER, param: () => undefined }).find((w) => w.to === 1)!;
    const plane = legsOf(home, items, true, [], new Map(), { family: PLANE, param: () => undefined }).find((w) => w.to === 1)!;
    expect(Math.max(...copter.samples.map((p) => off(p.lat)))).toBeGreaterThan(50);
    expect(Math.max(...plane.samples.map((p) => off(p.lat)))).toBeLessThan(1);
    const c = copter.samples;
    expect([c[0].lat, c[0].lon, c[c.length - 1].lat, c[c.length - 1].lon]).toEqual([40.01, -87, 40.01, -86.98]);
    // The Mission Graph walks the same curve.
    const route = routeLegs(home, items, [], new Map(), { family: COPTER, param: () => undefined }).find((r) => r.to === 1)!;
    expect(route.samples.map((p) => [p.lat, p.lon])).toEqual(c.map((p) => [p.lat, p.lon]));
  });

  describe("RETURN_TO_LAUNCH to a rally point (AP_Rally)", () => {
    const homeEnd: LegEnd = { lat: 40, lon: -87, alt: 200, frame: 0 };
    const rp = (lat: number, lon: number, z = 80, frame = 3): MissionItem => ({ ...wp(lat, lon, z, frame), command: 5100 });
    // ~850 m east of home; rally points ~1.7 km and ~4.3 km away from it.
    const from: LegEnd = { lat: 40, lon: -86.99, alt: 50, frame: 3 };
    const near = rp(40, -86.97);
    const far = rp(40, -86.94);
    const model = (family: Family, params: Record<string, number> = {}, rally = [far, near]): VehicleModel => ({ family, param: (n) => params[n], rally });

    it("goes to the nearest rally point, or home when there is none", () => {
      expect(rtlTarget(from, homeEnd, model(PLANE))).toMatchObject({ end: { lat: 40, lon: -86.97 }, rally: 1 });
      expect(rtlTarget(from, homeEnd, model(PLANE, {}, []))).toEqual({ end: homeEnd });
    });

    it("home when all rally points are past RALLY_LIMIT_KM (0: no limit)", () => {
      expect(rtlTarget(from, homeEnd, model(PLANE, { RALLY_LIMIT_KM: 1 })).rally).toBeUndefined();
      expect(rtlTarget(from, homeEnd, model(PLANE, { RALLY_LIMIT_KM: 0 })).rally).toBe(1);
    });

    it("with RALLY_INCL_HOME (a copter's default), home when it is nearer", () => {
      expect(rtlTarget(from, homeEnd, model(COPTER, { RALLY_LIMIT_KM: 0 })).rally).toBeUndefined();
      expect(rtlTarget(from, homeEnd, model(COPTER, { RALLY_LIMIT_KM: 0, RALLY_INCL_HOME: 0 })).rally).toBe(1);
      expect(rtlTarget(from, homeEnd, model(PLANE, { RALLY_INCL_HOME: 1 })).rally).toBeUndefined();
    });

    it("a plane flies to the rally point at its altitude", () => {
      expect(rtlLeg(from, homeEnd, model(PLANE))).toMatchObject({ a: from, b: { lat: 40, lon: -86.97, alt: 80, frame: 3 }, rally: 1 });
    });

    it("a copter climbs to the highest of the rally point's altitude, RTL_ALT_M and its own, capped by the cone", () => {
      const c = (params: Record<string, number>, rally = [rp(40, -86.98, 120)]) =>
        rtlLeg(from, homeEnd, model(COPTER, { RALLY_INCL_HOME: 0, RALLY_LIMIT_KM: 0, RTL_CONE_SLOPE: 0, ...params }, rally))!;
      expect(c({}).b).toMatchObject({ lat: 40, lon: -86.98, alt: 120, frame: 3 }); // the rally point's 120 m
      expect(c({ RTL_ALT_M: 150 }).b.alt).toBe(150);
      expect(c({ RTL_ALT: 16000 }).b.alt).toBe(160); // before Copter 4.7: RTL_ALT in cm
      expect(c({ RTL_ALT_M: 150, RTL_ALT: 16000 }).b.alt).toBe(150); // RTL_ALT_M first
      expect(c({ RTL_CLIMB_MIN_M: 100 }).b.alt).toBe(150); // 50 m now, at least 100 m more
      // Cone slope 0.5 over the ~170 m to a rally point: at most ~85 m; over ~43 m, its own 50 m.
      expect(c({ RTL_CONE_SLOPE: 0.5 }, [rp(40, -86.988, 120)]).b.alt).toBeCloseTo(85.3, 0);
      expect(c({ RTL_CONE_SLOPE: 0.5 }, [rp(40, -86.9895, 120)]).b.alt).toBe(50);
      expect(c({ RTL_CONE_SLOPE: 0.4 }, [rp(40, -86.988, 120)]).b.alt).toBe(120); // under 0.5: no cone
    });

    it("the leg is marked with the rally point it goes to", () => {
      const items = [wp(40, -86.99, 50), { ...wp(0, 0, 0), command: 20 }];
      const [leg] = legsOf(home, items, true, [], new Map(), model(PLANE));
      expect(leg).toMatchObject({ to: 1, rally: 1, b: { lon: -86.97, alt: 80 } });
    });
  });

  it("a Terrain loiter follows the ground; checked above home only", () => {
    const items = [wp(40, -86.99, 60, 10, 17)];
    const [w] = loitersOf(home, items, [circle(0, items[0])]);
    expect(w).toMatchObject({ checked: false, terrain: true });
    const ground = w.samples.map(() => 280);
    expect(loiterClearance(w, ground, 200)!.m).toBeCloseTo(60, 6);
    expect(loiterClearance(w, ground, 200, true)!.m).toBeCloseTo(-20, 6); // 260 AMSL over 280 m ground
  });

  it("acceptance circles and rover holds are not loiters", () => {
    const items = [wp(40, -86.99, 100, 3, 18)];
    expect(loitersOf(home, items, [{ ...circle(0, items[0]), kind: "accept", direction: undefined }])).toEqual([]);
    expect(loitersOf(home, items, [{ ...circle(0, items[0]), direction: undefined }])).toEqual([]);
  });

  it("the leg after an exit-tangent loiter starts where it leaves the circle", () => {
    const items = [wp(40, -86.99, 100, 3, 18), wp(40.05, -86.99, 100)];
    const exit = { lat: 40.001, lon: -86.98 };
    const leg = legsOf(home, items, true, [], new Map([[0, { circle: circle(0, items[0]), exit }]])).find((w) => w.to === 1)!;
    expect([leg.a.lat, leg.a.lon, leg.a.alt]).toEqual([40.001, -86.98, 100]);
    expect(legsOf(home, items, true).find((w) => w.to === 1)!.a.lon).toBe(-86.99);
  });

  it("the legs to and from a loiter meet its circle where the Mission Graph's do", () => {
    // From the waypoint west of it to the loiter, then north: in at its west side, out from there.
    const items = [wp(40, -87.01, 100), wp(40, -86.99, 100, 3, 18), wp(40.05, -86.99, 100)];
    const c = circle(1, items[1], 500);
    const legs = legsOf(home, items, true, [], new Map([[1, { circle: c }]]));
    const inn = legs.find((w) => w.to === 1)!;
    const out = legs.find((w) => w.to === 2)!;
    expect(distanceM(40, -86.99, inn.b.lat, inn.b.lon)).toBeCloseTo(500, 0);
    expect(inn.b.lon).toBeLessThan(-86.99);
    expect([out.a.lat, out.a.lon]).toEqual([inn.b.lat, inn.b.lon]);
    const graph = routeLegs(home, items, [], new Map([[1, { circle: c }]]));
    expect([graph[1].b.lat, graph[1].b.lon]).toEqual([inn.b.lat, inn.b.lon]);
    expect([graph[3].a.lat, graph[3].a.lon]).toEqual([out.a.lat, out.a.lon]);
  });
});

describe("the walk as flown (CodeRabbit's eighth review)", () => {
  const wp = (lat: number, lon: number, z: number, frame = 3, command = 16): MissionItem => ({
    command, frame, param1: 0, param2: 0, param3: 0, param4: 0, x: lat, y: lon, z, autocontinue: true,
  });
  const home = wp(40, -87, 200, 0);
  const cmd = (command: number) => ({ ...wp(0, 0, 0), command });
  const jumpOf = (items: MissionItem[], index: number, fromIndex: number, targetIndex: number, toIndex = targetIndex): JumpLine => ({
    index, from: { lat: items[fromIndex].x, lon: items[fromIndex].y }, to: { lat: items[toIndex]?.x ?? 0, lon: items[toIndex]?.y ?? 0 },
    fromIndex, toIndex, targetIndex, target: targetIndex + 1, repeat: 1,
  });
  const copter: VehicleModel = { family: COPTER, param: () => undefined };

  it("a copter mission may end on a spline waypoint", () => {
    const items = [wp(40.01, -87, 100), wp(40.01, -86.98, 100, 3, 82)];
    const legs = legsOf(home, items, true, [], new Map(), copter);
    expect(legs.find((w) => w.to === 1)!.samples.length).toBeGreaterThan(2);
  });

  it("a DO_JUMP to a RETURN_TO_LAUNCH returns from where it jumps, and the mission ends", () => {
    // 0 W, 1 DO_JUMP to 3, 2 W (skipped), 3 RTL, 4 W (never flown).
    const items = [wp(40, -86.99, 100), cmd(177), wp(40.02, -86.99, 100), cmd(20), wp(40.03, -86.99, 100)];
    const jump = jumpOf(items, 1, 0, 3, 4);
    const v = flownVisits(home, items, [jump], new Map(), { family: PLANE, param: () => undefined });
    expect(v.map((x) => [x.from, x.to, !!x.rtl])).toEqual([[-1, 0, false], [0, 3, true]]);
  });

  it("without home, a loiter after a RETURN_TO_LAUNCH isn't reached", () => {
    const items = [cmd(20), wp(40, -86.99, 100, 0, 18)];
    expect(reachedItems(null, items, flownVisits(null, items)).has(1)).toBe(false);
    expect(reachedItems(null, [items[1]], []).has(0)).toBe(true);
  });

  it("a spline flown again another way (after a jump) is checked again, and its marks know which curve", () => {
    // 0 X south, 1 A, 2 S east of A (spline), 3 C north, 4 DO_JUMP back to 1: A → S again, aimed from C.
    const items = [wp(39.99, -87, 100), wp(40, -87, 100), wp(40, -86.98, 100, 3, 82), wp(40.02, -86.98, 100), cmd(177)];
    const jump = jumpOf(items, 4, 3, 1);
    const toS = legsOf(home, items, true, [jump], new Map(), copter).filter((w) => w.to === 2);
    expect(toS).toHaveLength(2);
    expect(toS[0].curveId).toBeDefined();
    expect(toS[0].curveId).not.toEqual(toS[1].curveId);
  });

  it("a DO_JUMP to a spline waypoint: the map's jump curve is the one checked", () => {
    // 0 W, 1 W, 2 S (spline), 3 W, 4 DO_JUMP back to 2 (from 3).
    const items = [wp(40, -87.01, 100), wp(40, -87, 100), wp(40.01, -86.99, 100, 3, 82), wp(40.02, -86.98, 100), cmd(177)];
    const jump = jumpOf(items, 4, 3, 2);
    const checked = legsOf(home, items, true, [jump], new Map(), copter).find((w) => w.to === 4)!;
    const drawn = jumpCurve(missionPath(home, items), items, jump, true)!;
    expect(checked.samples[0]).toMatchObject(drawn[0]);
    expect(checked.samples[checked.samples.length - 1]).toMatchObject(drawn[drawn.length - 1]);
    const mid = drawn[Math.floor(drawn.length / 2)];
    expect(Math.min(...checked.samples.map((p) => distanceM(p.lat, p.lon, mid.lat, mid.lon)))).toBeLessThan(20);
    expect(jumpCurve(missionPath(home, items), items, jump, false)).toBeNull();
  });

  it("a copter with RTL_ALT_TYPE 1 follows the ground home at RTL_ALT_M", () => {
    const from: LegEnd = { lat: 40, lon: -86.98, alt: 50, frame: 3 };
    const leg = rtlLeg(from, { lat: 40, lon: -87, alt: 200, frame: 0 }, { family: COPTER, param: (n) => ({ RTL_ALT_TYPE: 1, RTL_ALT_M: 40 } as Record<string, number>)[n] })!;
    expect([leg.a.frame, leg.b.frame, leg.a.alt, leg.b.alt]).toEqual([10, 10, 40, 40]);
    const items = [wp(40, -86.98, 50), cmd(20)];
    const w = legsOf(home, items, true, [], new Map(), { family: COPTER, param: (n) => (n === "RTL_ALT_TYPE" ? 1 : undefined) }).find((x) => x.to === 1)!;
    expect(w).toMatchObject({ follows: true, checked: false });
  });

  it("legs that meet or leave a loiter of an assumed radius say so", () => {
    const items = [wp(40, -87.01, 100), wp(40, -86.99, 100, 3, 18), wp(40.02, -86.99, 100)];
    const c: RadiusCircle = { index: 1, lat: 40, lon: -86.99, radius: 60, kind: "loiter", direction: "cw", fromParam: true, assumed: true };
    const legs = legsOf(home, items, true, [], new Map([[1, { circle: c }]]));
    expect(legs.filter((w) => w.assumed).map((w) => w.to)).toEqual([1, 2]);
    expect(legs.some((w) => w.to === 0 && w.assumed)).toBe(false);
  });

  it("the leg back after a RETURN_TO_LAUNCH from a loiter of an assumed radius says so", () => {
    const items = [wp(40, -87.01, 100), wp(40, -86.99, 100, 3, 18), cmd(20)];
    const c: RadiusCircle = { index: 1, lat: 40, lon: -86.99, radius: 60, kind: "loiter", direction: "cw", fromParam: true, assumed: true };
    const legs = legsOf(home, items, true, [], new Map([[1, { circle: c }]]), { family: PLANE, param: () => undefined });
    expect(legs.find((w) => w.to === 2)?.assumed).toBe(true);
  });

  it("curveId tells apart curves that share their middle", () => {
    const line = (bend: number) => [0, 1, 2, 3, 4].map((k) => ({ lat: 40 + (k === 1 || k === 3 ? bend : 0), lon: -87 + k * 1e-3 }));
    expect(line(0)[2]).toEqual(line(1e-4)[2]);
    expect(curveId(line(0))).not.toBe(curveId(line(1e-4)));
    expect(curveId(line(1e-4))).toBe(curveId(line(1e-4)));
  });

  it("a stretch into the ground across a circle's first sample is one impact", () => {
    const n = 8;
    const samples = Array.from({ length: n }, (_, k) => ({ lat: 40, lon: -87 + k * 1e-4, s: k * 10 }));
    const z = samples.map(() => 100);
    const ground = [120, 50, 50, 50, 50, 50, 50, 120]; // under at both ends: one ridge across north
    expect(lowestClearance(samples, z, ground, true).impacts).toHaveLength(1);
    expect(lowestClearance(samples, z, ground).impacts).toHaveLength(2); // a straight leg: two
    expect(lowestClearance(samples, z, samples.map(() => 150), true).impacts).toHaveLength(1); // all under
  });
});
