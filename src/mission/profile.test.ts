// The mission's profile along its route (Mission Graph): legs from home, the altitude flown over
// the ground, and the values the graphs show.
import { describe, expect, it } from "vitest";
import type { MissionItem } from "../core/types";
import { buildGraph, niceTicks } from "../panels/graph/graphs";
import { climbAngles, distanceFromHome, elevationFromHome, heightAboveGround, routeLegs, routeProfile } from "./profile";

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

  it("picks round tick values", () => {
    expect(niceTicks(0, 10, 5)).toEqual([0, 2, 4, 6, 8, 10]);
    expect(niceTicks(-7, 33, 4)).toEqual([0, 10, 20, 30]);
    // Few ticks asked for over an awkward range: still more than one.
    expect(niceTicks(-30, 40, 3)).toEqual([-20, 0, 20, 40]);
  });
});
