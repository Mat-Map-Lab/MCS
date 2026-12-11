// The mission's profile along its route (Mission Graph): legs from home, the altitude flown over
// the ground, and the values the graphs show.
import { describe, expect, it } from "vitest";
import type { MissionItem } from "../core/types";
import { buildGraph, niceTicks, routeMarks, terrainAssumption } from "../panels/graph/graphs";
import { PLANE } from "./catalog";
import { climbAngles, distanceFromHome, elevationFromHome, heightAboveGround, routeLegs, routeProfile } from "./profile";
import { distanceM } from "../core/fields";
import type { RadiusCircle } from "./radii";
import type { LoiterPath } from "./terrainLegs";

/** Loiter paths (as terrainLegs.loiterPaths) for `circles`, leaving on `exits` where given. */
const paths = (circles: RadiusCircle[], exits = new Map<number, { lat: number; lon: number }>()) =>
  new Map<number, LoiterPath>(circles.map((c) => [c.index, exits.has(c.index) ? { circle: c, exit: exits.get(c.index)! } : { circle: c }]));

const wp = (lat: number, lon: number, z: number, frame = 3, command = 16): MissionItem => ({
  command, frame, param1: 0, param2: 0, param3: 0, param4: 0, x: lat, y: lon, z, autocontinue: true,
});
const home = wp(40, -87, 200, 0);
const flat = (h: number) => () => h;

describe("routeProfile", () => {
  it("has no legs without home, and skips items with no position", () => {
    expect(routeLegs(null, [wp(40, -86.99, 100)])).toEqual([]);
    const legs = routeLegs(home, [wp(40, -86.99, 100), { ...wp(0, 0, 0), command: 178 }, wp(40.01, -86.99, 100)]);
    expect(legs.map((l) => [l.from, l.to])).toEqual([[-1, 0], [0, 2]]);
  });

  it("takes each DO_JUMP once: the jump is a leg, the loop is flown again, then the route goes on", () => {
    // 0, 1, 2 waypoints; 3 jumps back to 0; 4 after the loop.
    const items = [wp(40, -86.99, 100), wp(40, -86.98, 100), wp(40.01, -86.98, 100), { ...wp(0, 0, 0), command: 177 }, wp(40.02, -86.98, 100)];
    const jump = { index: 3, from: { lat: 40.01, lon: -86.98 }, to: { lat: 40, lon: -86.99 }, fromIndex: 2, toIndex: 0, targetIndex: 0, target: 1, repeat: 1 };
    const legs = routeLegs(home, items, [jump]);
    expect(legs.map((l) => [l.from, l.to, l.jump])).toEqual([
      [-1, 0, undefined], [0, 1, undefined], [1, 2, undefined],
      [2, 0, 3], // the jump
      [0, 1, undefined], [1, 2, undefined], [2, 4, undefined],
    ]);
    // The route stays continuous: distance only grows.
    const p = routeProfile(legs, 200, flat(150), null);
    for (let k = 1; k < p.points.length; k++) expect(p.points[k].s).toBeGreaterThan(p.points[k - 1].s);
    // Repeat 0 never jumps; forever (-1) is taken once like any other.
    expect(routeLegs(home, items, [{ ...jump, repeat: 0 }]).some((l) => l.jump !== undefined)).toBe(false);
    expect(routeLegs(home, items, [{ ...jump, repeat: -1 }]).filter((l) => l.jump !== undefined)).toHaveLength(1);
  });

  it("a jump into ground on the way back shows in the height above terrain", () => {
    // A triangle 0, 1, 2; the jump from 2 back to 0 is the only leg over the hill.
    const items = [wp(40, -86.99, 100), wp(40.02, -86.99, 100), wp(40.02, -86.95, 100), { ...wp(0, 0, 0), command: 177 }];
    const jump = { index: 3, from: { lat: 40.02, lon: -86.95 }, to: { lat: 40, lon: -86.99 }, fromIndex: 2, toIndex: 0, targetIndex: 0, target: 1, repeat: 1 };
    const hill = (lat: number, lon: number) => (lat < 40.015 && lon > -86.975 ? 600 : 150);
    const noJump = routeProfile(routeLegs(home, items), 200, hill, null);
    const withJump = routeProfile(routeLegs(home, items, [jump]), 200, hill, null);
    const lowest = (p: typeof noJump) => Math.min(...heightAboveGround(p).filter((v): v is number => v !== null));
    expect(lowest(withJump)).toBeLessThan(lowest(noJump));
    expect(lowest(withJump)).toBeLessThan(0);
  });

  it("joins the legs into one route along the distance flown", () => {
    const legs = routeLegs(home, [wp(40, -86.99, 100), wp(40, -86.98, 100)]);
    const p = routeProfile(legs, 200, flat(150), null);
    expect(p.status).toBe("ok");
    // No sample twice where legs meet; distance only grows.
    for (let k = 1; k < p.points.length; k++) expect(p.points[k].s).toBeGreaterThan(p.points[k - 1].s);
    expect(p.waypoints.map((w) => w.index)).toEqual([-1, 0, 1]);
    expect(p.waypoints[2].s).toBeCloseTo(p.length, 6);
    // Relative 100 over home 200 = 300 m AMSL over 150 m ground.
    expect(heightAboveGround(p).at(-1)).toBeCloseTo(150, 6);
  });

  it("follows the ground on a Terrain leg and says when the ground isn't known", () => {
    const legs = routeLegs(home, [wp(40, -86.99, 100), wp(40, -86.98, 60, 10)]);
    const ridge = (_lat: number, lon: number) => (lon > -86.986 ? 400 : 150);
    const p = routeProfile(legs, 200, ridge, null);
    const agl = heightAboveGround(p);
    expect(agl.at(-1)).toBeCloseTo(60, 6); // the waypoint's height above the ground
    expect(routeProfile(legs, 200, () => "loading", null).status).toBe("loading");
    const missing = routeProfile(legs, 200, () => "missing", null);
    expect(missing.status).toBe("missing");
    // The straight Relative leg still has its altitude; the Terrain leg has none.
    expect(missing.points.filter((q) => q.leg === 0).at(-1)!.alt).toBeCloseTo(300, 6);
    expect(missing.points.at(-1)!.alt).toBeNull();
  });

  it("takes a plane's small descents straight away (ALT_SLOPE_MIN)", () => {
    const legs = routeLegs(home, [wp(40, -86.99, 100), wp(40, -86.98, 90)]);
    const plane = routeProfile(legs, 200, flat(0), 15);
    const mid = plane.points.find((q) => q.leg === 1 && q.s > legs[1].s0 + 100)!;
    expect(mid.alt).toBeCloseTo(290, 6);
    const copter = routeProfile(legs, 200, flat(0), null);
    expect(copter.points.find((q) => q.leg === 1 && q.s > legs[1].s0 + 100)!.alt).toBeGreaterThan(290);
  });

  it("draws a plane's small descent taken at once as a step, and no false descent in its angles", () => {
    const legs = routeLegs(home, [wp(40, -86.99, 100), wp(40, -86.98, 90)]);
    const p = routeProfile(legs, 200, flat(0), 15);
    // Leg 1 starts with its own point at the lower altitude, where leg 0 ends.
    const first = p.points.findIndex((q) => q.leg === 1);
    expect(p.points[first].s).toBe(p.points[first - 1].s);
    expect([p.points[first - 1].alt, p.points[first].alt]).toEqual([300, 290]);
    const a = climbAngles(p);
    p.points.forEach((q, k) => {
      if (q.leg === 1) expect(a[k]).toBeCloseTo(0, 9);
    });
  });

  it("draws ground still loading from what's known nearby, else between known samples; missing ground stays a gap", () => {
    const legs = routeLegs(home, [wp(40, -86.99, 100, 10)]);
    const n = legs[0].samples.length;
    // Ground known at the ends only: 100 m at home, 200 m at the waypoint.
    const ends = (lat: number, lon: number) => {
      const k = legs[0].samples.findIndex((q) => q.lat === lat && q.lon === lon);
      return k === 0 ? 100 : k === n - 1 ? 200 : ("loading" as const);
    };
    const p = routeProfile(legs, 100, ends, null);
    expect(p.status).toBe("loading");
    const mid = p.points[Math.floor(n / 2)];
    expect(mid.ground).toBeCloseTo(100 + (100 * mid.s) / p.length, 6);
    expect(mid.alt).not.toBeNull(); // the Terrain leg is drawn meanwhile
    // A nearby known height wins over the line between the ends.
    expect(routeProfile(legs, 100, ends, null, () => 150).points[Math.floor(n / 2)].ground).toBe(150);
    const missing = routeProfile(legs, 100, (lat, lon) => (ends(lat, lon) === "loading" ? "missing" : ends(lat, lon)), null);
    expect(missing.points[Math.floor(n / 2)].ground).toBeNull();
  });

  it("works out climb angles within each leg, none on a takeoff leg", () => {
    // ~852 m leg climbing 100 m: atan(100 / 852) ≈ 6.7°.
    const legs = routeLegs(home, [wp(40, -86.99, 100, 3, 22), wp(40, -86.98, 200)]);
    const p = routeProfile(legs, 200, flat(0), null);
    const a = climbAngles(p);
    p.points.forEach((q, k) => {
      if (q.leg === 0 && k > 0) expect(a[k]).toBeNull();
    });
    const climbs = a.filter((v, k) => v !== null && p.points[k].leg === 1) as number[];
    expect(climbs.length).toBeGreaterThan(0);
    for (const v of climbs) expect(v).toBeCloseTo((Math.atan2(100, legs[1].samples.at(-1)!.s) * 180) / Math.PI, 3);
  });

  it("measures from home: distance, elevation angle, and turns at the waypoints", () => {
    const legs = routeLegs(home, [wp(40, -86.99, 100), wp(40.01, -86.99, 100)]);
    const p = routeProfile(legs, 200, flat(200), null);
    expect(distanceFromHome(p)[0]).toBe(0);
    const elev = elevationFromHome(p, 0);
    expect(elev[0]).toBeNull();
    const d = distanceFromHome(p).at(-1)!;
    expect(elev.at(-1)).toBeCloseTo((Math.atan2(100, d) * 180) / Math.PI, 6);
    // East, then north: a left turn of ~90°.
    expect(p.waypoints[1].turn).toBeCloseTo(-90, 0);
    expect(p.waypoints[0].turn).toBeNull();
    expect(p.waypoints[2].turn).toBeNull();
  });
});

describe("graphs", () => {
  it("draws the clearance and ground lines on Height above terrain, plane limits on the angle graph", () => {
    const p = routeProfile(routeLegs(home, [wp(40, -86.99, 100)]), 200, flat(150), null);
    expect(buildGraph("agl", p, null).refs.map((r) => r.label)).toEqual(["Clearance", "Ground"]);
    const limits = { climb: { deg: 20, source: "PTCH_LIM_MAX_DEG" }, descend: { deg: 15, source: "PTCH_LIM_MIN_DEG" } };
    expect(buildGraph("angle", p, limits).refs.map((r) => r.y)).toEqual([0, 20, -15]);
    expect(buildGraph("turn", p, null).bars).toEqual([]);
  });

  it("draws the clearance line over the terrain on Altitude and terrain, under the flown line", () => {
    const p = routeProfile(routeLegs(home, [wp(40, -86.99, 100)]), 200, flat(150), null);
    const g = buildGraph("alt", p, null, { m: 30, text: "30 m" });
    expect(g.series.map((s) => s.name)).toEqual(["Terrain", "Clearance", "Flown"]);
    expect(g.series[1].dashed).toBe(true);
    expect(g.series[1].values.every((v) => v === 180)).toBe(true);
    expect(g.series[g.markSeries!].name).toBe("Flown");
    // Caution 0 (SYSTEM > Settings): no line, as on Height above terrain.
    expect(buildGraph("alt", p, null, { m: 0, text: "0 m" }).series.map((s) => s.name)).toEqual(["Terrain", "Flown"]);
  });

  it("says the altitude graphs assume terrain following, as a warning when the vehicle has it off", () => {
    expect(terrainAssumption("agl", false, null)).toBeNull(); // no Terrain waypoints
    expect(terrainAssumption("homeDist", true, null)).toBeNull(); // not from the altitude
    for (const k of ["agl", "alt", "angle", "homeElev"] as const) expect(terrainAssumption(k, true, null)?.warn).toBe(false);
    expect(terrainAssumption("agl", true, { plane: true })).toMatchObject({ warn: true, text: expect.stringContaining("TERRAIN_ENABLE = 0") });
  });

  it("picks round tick values", () => {
    expect(niceTicks(0, 10, 5)).toEqual([0, 2, 4, 6, 8, 10]);
    expect(niceTicks(-7, 33, 4)).toEqual([0, 10, 20, 30]);
    // Few ticks asked for over an awkward range: still more than one.
    expect(niceTicks(-30, 40, 3)).toEqual([-20, 0, 20, 40]);
  });
});

describe("routeLegs: loiter circles", () => {
  const R = 300;
  const circle = (index: number, it: MissionItem, direction: "cw" | "ccw" = "cw"): RadiusCircle =>
    ({ index, lat: it.x, lon: it.y, radius: R, kind: "loiter", fromParam: false, direction });
  // 0 a loiter ~1.7 km east of home, 1 a waypoint north of it.
  const items = [wp(40, -86.98, 100, 3, 18), wp(40.02, -86.98, 100)];

  it("ends the leg in on the circle, flies it once round, and leaves from there", () => {
    const legs = routeLegs(home, items, [], paths([circle(0, items[0])]));
    expect(legs.map((l) => [l.from, l.to, l.loiter])).toEqual([[-1, 0, undefined], [0, 0, 0], [0, 1, undefined]]);
    const [inn, lap, out] = legs;
    // Reaches the circle on its west side (toward home).
    expect(distanceM(40, -86.98, inn.b.lat, inn.b.lon)).toBeCloseTo(R, 0);
    expect(inn.b.lon).toBeLessThan(-86.98);
    expect(lap.samples.at(-1)!.s).toBeCloseTo(2 * Math.PI * R, 0);
    expect([out.a.lat, out.a.lon]).toEqual([lap.b.lat, lap.b.lon]);
    expect(lap.s0).toBeCloseTo(inn.samples.at(-1)!.s, 6);
    // The loiter's waypoint is where the leg in reaches it; the lap adds none.
    const p = routeProfile(legs, 200, flat(150), null);
    expect(p.waypoints.map((w) => w.index)).toEqual([-1, 0, 1]);
    for (let k = 1; k < p.points.length; k++) expect(p.points[k].s).toBeGreaterThan(p.points[k - 1].s);
  });

  it("a hill under the circle shows in the height above terrain", () => {
    // Ground at 280 m only on the circle's far (east) side: the legs never cross it.
    const hill = (lat: number, lon: number) => (lon > -86.98 + 0.003 && Math.abs(lat - 40) < 0.001 ? 280 : 150);
    // Past the climb out of home (its first leg).
    const lowest = (legs: ReturnType<typeof routeLegs>) => {
      const p = routeProfile(legs, 200, hill, null);
      return Math.min(...heightAboveGround(p).filter((v, k): v is number => v !== null && p.points[k].leg > 0));
    };
    expect(lowest(routeLegs(home, items))).toBeCloseTo(150, 0);
    expect(lowest(routeLegs(home, items, [], paths([circle(0, items[0])])))).toBeCloseTo(20, 0);
  });

  it("goes on round to the exit tangent point", () => {
    const exit = { lat: 40.0005, lon: -86.98 + 0.0035 }; // roughly east of the center
    const once = routeLegs(home, items, [], paths([circle(0, items[0])]))[1];
    const lap = routeLegs(home, items, [], paths([circle(0, items[0])], new Map([[0, exit]])))[1];
    // From the west side clockwise to the east: half a turn more.
    expect(lap.samples.at(-1)!.s / once.samples.at(-1)!.s).toBeCloseTo(1.5, 1);
  });

  it("LOITER_TO_ALT from a Terrain waypoint: arrives at that height over the ground where it was", () => {
    // Terrain 50 over 200 m ground (250 AMSL), then a Relative 200 LOITER_TO_ALT (400 AMSL) over 400 m ground.
    const toAlt = [wp(40, -86.99, 50, 10), wp(40, -86.98, 200, 3, 31)];
    const ground = (_lat: number, lon: number) => (lon < -86.985 ? 200 : 400);
    const p = routeProfile(routeLegs(home, toAlt, [], paths([circle(1, toAlt[1])])), 200, ground, null);
    const inn = p.points.filter((q) => q.leg === 1);
    expect(inn.at(-1)!.alt).toBeCloseTo(250, 6); // held, not 450
    const lap = p.points.filter((q) => q.leg === 2);
    expect(lap.at(-1)!.alt).toBeCloseTo(400, 6);
    expect(Math.min(...lap.map((q) => q.alt!))).toBeGreaterThan(249); // climbs from 250
  });

  it("a held approach with ground missing along it still has its altitude, and so does the lap", () => {
    // Relative 50 (250 m AMSL, home 200) to a Terrain LOITER_TO_ALT; no ground between the two.
    const toAlt = [wp(40, -86.99, 50), wp(40, -86.98, 100, 10, 31)];
    const legs = routeLegs(home, toAlt, [], paths([circle(1, toAlt[1])]));
    const ground = (_lat: number, lon: number) => (lon > -86.9895 && lon < -86.9835 ? ("missing" as const) : 150);
    const p = routeProfile(legs, 200, ground, null);
    const lap = p.points.filter((q) => q.leg === 2);
    expect(lap[0].alt).toBeCloseTo(250, 6);
    expect(lap.every((q) => q.alt !== null)).toBe(true);
  });

  it("LOITER_TO_ALT arrives at the altitude it comes from and changes it over the lap", () => {
    const toAlt = [wp(40, -86.99, 50), wp(40, -86.98, 150, 3, 31)];
    const legs = routeLegs(home, toAlt, [], paths([circle(1, toAlt[1])]));
    const p = routeProfile(legs, 200, flat(150), null);
    const lapPts = p.points.filter((q) => q.leg === 2);
    expect(p.points.filter((q) => q.leg === 1).at(-1)!.alt).toBeCloseTo(250, 6); // still Rel 50
    expect(lapPts.at(-1)!.alt).toBeCloseTo(350, 6);
  });
});

describe("routeMarks: the ground check's marks on the route", () => {
  const items = [wp(40, -86.98, 100, 3, 18), wp(40.02, -86.98, 100)];
  const circle = { index: 0, lat: 40, lon: -86.98, radius: 300, kind: "loiter" as const, fromParam: false, direction: "cw" as const };
  const p = routeProfile(routeLegs(home, items, [], paths([circle])), 200, flat(150), null);

  it("puts a leg's mark on that leg, nearest its lowest point, and a loiter's on its lap", () => {
    // Halfway along the leg out of the circle (from where the lap ends).
    const out = p.legs[2];
    const mid = { lat: (out.a.lat + out.b.lat) / 2, lon: (out.a.lon + out.b.lon) / 2 };
    const marks = new Map([
      [1, [{ level: "danger" as const, text: "", kind: "leg" as const, ...mid }]],
      [0, [{ level: "warn" as const, text: "", kind: "loiter" as const, lat: 40, lon: -86.98 + 0.0035 }]],
    ]);
    const r = routeMarks(p, marks);
    expect(r.map((m) => [m.index, p.legs[p.points[m.point].leg].loiter ?? null])).toEqual([[0, 0], [1, null]]);
    const onLeg = p.points[r[1].point];
    expect(distanceM(onLeg.lat, onLeg.lon, mid.lat, mid.lon)).toBeLessThan(30);
    const onLap = p.points[r[0].point];
    expect(onLap.lon).toBeGreaterThan(-86.98 + 0.003); // the circle's east side
  });

  it("leaves out marks with no place, and the altitude graphs carry them", () => {
    expect(routeMarks(p, new Map([[1, [{ level: "warn" as const, text: "", kind: "leg" as const }]]]))).toEqual([]);
    expect(buildGraph("agl", p, null).markSeries).toBe(0);
    expect(buildGraph("alt", p, null).series[buildGraph("alt", p, null).markSeries!].name).toBe("Flown");
    expect(buildGraph("angle", p, null).markSeries).toBeUndefined();
  });

  it("a mark at a leg's start is placed there (the point it shares with the leg before)", () => {
    const q = routeProfile(routeLegs(home, [wp(40, -86.99, 100), wp(40, -86.98, 100)]), 200, flat(150), null);
    const start = q.legs[1];
    const r = routeMarks(q, new Map([[1, [{ level: "danger" as const, text: "", kind: "leg" as const, lat: start.a.lat, lon: start.a.lon }]]]));
    expect(q.points[r[0].point].s).toBeCloseTo(start.s0, 6);
  });

  it("a mark at a leg's start, where the altitude steps, goes on the leg's own point", () => {
    // A plane's small descent taken at once: leg 1 keeps its first point, at leg 0's last.
    const q = routeProfile(routeLegs(home, [wp(40, -86.99, 100), wp(40, -86.98, 90)]), 200, flat(0), 15);
    const start = q.legs[1];
    const r = routeMarks(q, new Map([[1, [{ level: "danger" as const, text: "", kind: "leg" as const, lat: start.a.lat, lon: start.a.lon }]]]));
    expect(r).toHaveLength(1);
    expect(q.points[r[0].point]).toMatchObject({ leg: 1, alt: 290 });
  });

  it("a loiter's mark goes on its lap even where no lap point is near it (a big circle's sparse samples)", () => {
    // 150 m outside the circle's east side: farther than a leg mark may be.
    const lon = -86.98 + 450 / (111_320 * Math.cos((40 * Math.PI) / 180));
    const r = routeMarks(p, new Map([[0, [{ level: "warn" as const, text: "", kind: "loiter" as const, lat: 40, lon }]]]));
    expect(r).toHaveLength(1);
    expect(p.legs[p.points[r[0].point].leg].loiter).toBe(0);
  });

  it("a leg mark that names its leg's start goes on that leg only, wherever its point", () => {
    const out = p.legs[2];
    const far = { lat: 40.5, lon: -86.98 };
    const on = routeMarks(p, new Map([[1, [{ level: "danger" as const, text: "", kind: "leg" as const, ...far, start: { lat: out.a.lat, lon: out.a.lon } }]]]));
    expect(on).toHaveLength(1);
    expect(p.points[on[0].point].leg).toBe(2);
    const other = routeMarks(p, new Map([[1, [{ level: "danger" as const, text: "", kind: "leg" as const, lat: out.a.lat, lon: out.a.lon, start: { lat: 41, lon: -86 } }]]]));
    expect(other).toEqual([]);
  });

  it("a mark goes only on a pass of its leg that goes near it", () => {
    const far = new Map([[1, [{ level: "warn" as const, text: "", kind: "leg" as const, lat: 40.5, lon: -86.98 }]]]);
    expect(routeMarks(p, far)).toEqual([]);
  });

  it("measures across the antimeridian the short way round", () => {
    // A leg from 180° east: its samples past the seam read -179.9...
    const h = wp(0, 179.99, 0, 0);
    const q = routeProfile(routeLegs(h, [wp(0, 180, 100), wp(0, -179.98, 100)]), 0, flat(0), null);
    const r = routeMarks(q, new Map([[1, [{ level: "warn" as const, text: "", kind: "leg" as const, lat: 0, lon: 180 }]]]));
    const at = q.points[r[0].point];
    expect(Math.abs(Math.abs(at.lon) - 180)).toBeLessThan(0.001);
  });
});

describe("routeLegs: the leg back after an RTL", () => {
  it("takes a plane's small descent at once, as the ground check does", () => {
    const it0 = (lat: number, lon: number, z: number, frame = 3, command = 16): MissionItem => ({
      command, frame, param1: 0, param2: 0, param3: 0, param4: 0, x: lat, y: lon, z, autocontinue: true,
    });
    const legs = routeLegs(it0(40, -87, 200, 0), [it0(40, -86.99, 110), it0(0, 0, 0, 0, 20)], [], new Map(), { family: PLANE, param: () => undefined });
    expect(legs.find((l) => l.rtl)).toMatchObject({ slopeDrop: true });
  });
});
