// A copter's spline legs: one curve for the maps, the Mission Graph and the ground check.
import { describe, expect, it } from "vitest";
import type { MissionItem } from "../core/types";
import { distanceM } from "../core/fields";
import { COPTER, PLANE } from "./catalog";
import { missionPath } from "./geo";
import { routeLegs } from "./profile";
import { type Pt, type SplineEnd, curveLonLat, curvesKey, pathCurves, splineCurve, splineStops } from "./spline";
import { type VehicleModel, legsOf } from "./terrainLegs";

const end = (lat: number, lon: number, spline = true, through = true): SplineEnd => ({ lat, lon, spline, through });
/** Heading (degrees, 0 north, 90 east) from p to q, on a local flat grid. */
const heading = (p: Pt, q: Pt) => {
  const deg = (Math.atan2((q.lon - p.lon) * Math.cos((p.lat * Math.PI) / 180), q.lat - p.lat) * 180) / Math.PI;
  return (deg + 360) % 360;
};
/** Meters from p to the nearest segment of a polyline (local flat grid). */
const toPolyline = (p: Pt, line: readonly Pt[]) => {
  const k = 111_320;
  const c = Math.cos((p.lat * Math.PI) / 180);
  const xy = (q: Pt) => [(q.lon - p.lon) * k * c, (q.lat - p.lat) * k];
  let d = Infinity;
  for (let i = 0; i + 1 < line.length; i++) {
    const [ax, ay] = xy(line[i]);
    const [bx, by] = xy(line[i + 1]);
    const dx = bx - ax;
    const dy = by - ay;
    const t = dx * dx + dy * dy ? Math.max(0, Math.min(1, -(ax * dx + ay * dy) / (dx * dx + dy * dy))) : 0;
    d = Math.min(d, Math.hypot(ax + t * dx, ay + t * dy));
  }
  return d;
};
const wp = (lat: number, lon: number, command = 16, param1 = 0): MissionItem => ({
  command, frame: 3, param1, param2: 0, param3: 0, param4: 0, x: lat, y: lon, z: 100, autocontinue: true,
});
const home: MissionItem = { ...wp(40, -87), frame: 0, z: 200 };

describe("splineCurve", () => {
  it("a straight leg, or a first point, has no curve; its ends are exactly the points", () => {
    expect(splineCurve([end(40, -87, false), end(40.01, -87, false)], 1)).toBeNull();
    expect(splineCurve([end(40, -87)], 0)).toBeNull();
    const c = splineCurve([end(40, -87, false, false), end(40.01, -87)], 1)!;
    expect([c[0], c[c.length - 1]]).toEqual([{ lat: 40, lon: -87 }, { lat: 40.01, lon: -87 }]);
  });

  it("from a stop to a stop it is the straight line", () => {
    const c = splineCurve([end(40, -87, false, false), end(40.01, -86.99)], 1)!;
    for (const p of c) expect(Math.abs((p.lat - 40) - (p.lon + 87) * 1)).toBeLessThan(1e-9);
  });

  it("after a straight leg it leaves along that leg; it arrives aimed at the next point", () => {
    // North to 1, spline east to 2, then straight south to 3.
    const ends = [end(40, -87, false, false), end(40.01, -87, false), end(40.01, -86.98), end(39.99, -86.98, false)];
    const c = splineCurve(ends, 2)!;
    // (Each step is ~30 m: its heading is within a few degrees of the curve's there.)
    expect(Math.min(heading(c[0], c[1]), 360 - heading(c[0], c[1]))).toBeLessThan(10); // still heading north
    expect(Math.abs(heading(c[c.length - 2], c[c.length - 1]) - 180)).toBeLessThan(10); // already heading south
    expect(Math.max(...c.map((p) => p.lat))).toBeGreaterThan(40.01 + 50 / 111_320); // bows out north
  });

  it("before another spline it arrives parallel to the line from its start to the point after", () => {
    const ends = [end(40, -87, false, false), end(40.01, -87), end(40.01, -86.98), end(40.02, -86.97)];
    const c = splineCurve(ends, 2)!;
    expect(heading(c[c.length - 2], c[c.length - 1])).toBeCloseTo(heading(ends[1], ends[3]), -1);
    // The next one leaves the way this one arrives.
    const d = splineCurve(ends, 3)!;
    expect(heading(d[0], d[1])).toBeCloseTo(heading(ends[1], ends[3]), -1);
  });

  it("a change between Terrain and other frames stops it there, as a delay does", () => {
    const ends = [end(40, -87, false, false), end(40.01, -87, false), { ...end(40.01, -86.98), terrain: true }, end(39.99, -86.98, false)];
    const c = splineCurve(ends, 2)!;
    for (const p of c) expect(p.lat).toBeCloseTo(40.01, 9); // straight: no vector at either end
  });

  it("a delay at the end stops it there: it arrives along the leg, not toward the next point", () => {
    const ends = [end(40, -87, false, false), end(40.01, -87, false), end(40.01, -86.98, true, false), end(39.99, -86.98, false)];
    const c = splineCurve(ends, 2)!;
    expect(heading(c[c.length - 2], c[c.length - 1])).not.toBeCloseTo(180, -1);
  });

  it("before a short leg both ends are scaled down so it doesn't swing far out", () => {
    // A long straight leg in, a short spline, then a long leg out the other way.
    const ends = [end(39.9, -87, false, false), end(40, -87, false), end(40, -86.9999), end(39.9, -86.9999, false)];
    const c = splineCurve(ends, 2)!;
    const out = Math.max(...c.map((p) => distanceM(40, -87, p.lat, p.lon)));
    expect(out).toBeLessThan(4 * distanceM(40, -87, 40, -86.9999));
  });
});

describe("one curve on the map and in the check", () => {
  // Home, north to 0, spline east to 1, spline south-east to 2, straight south to 3.
  const items = [wp(40.01, -87), wp(40.01, -86.98, 82), wp(40, -86.97, 82), wp(39.99, -86.97)];
  const copter: VehicleModel = { family: COPTER, param: () => undefined };

  it("the samples checked lie on the line drawn", () => {
    const curves = pathCurves(missionPath(home, items), items, true);
    expect([...curves.keys()]).toEqual([1, 2]);
    const legs = legsOf(home, items, true, [], new Map(), copter);
    for (const to of [1, 2]) {
      const drawn = curves.get(to)!;
      const checked = legs.find((w) => w.to === to)!.samples;
      for (const p of checked) {
        expect(toPolyline(p, drawn)).toBeLessThan(8); // on the drawn line, to the sample grid (~11 m)
      }
      expect(checked[0]).toMatchObject(drawn[0]);
      expect(checked[checked.length - 1]).toMatchObject(drawn[drawn.length - 1]);
    }
    // The Mission Graph walks the same samples.
    const route = routeLegs(home, items, [], new Map(), copter);
    for (const to of [1, 2]) expect(route.find((r) => r.to === to)!.samples).toEqual(legs.find((w) => w.to === to)!.samples);
  });

  it("a plane flies spline waypoints straight: no curves", () => {
    expect(pathCurves(missionPath(home, items), items, false).size).toBe(0);
    const legs = legsOf(home, items, true, [], new Map(), { family: PLANE, param: () => undefined });
    const s = legs.find((w) => w.to === 1)!.samples;
    for (const p of s) expect(p.lat).toBeCloseTo(40.01, 6);
  });
});

describe("splineStops: where a copter stops on its spline path for a frame change", () => {
  const frame = (it: MissionItem, f: number): MissionItem => ({ ...it, frame: f });
  // 0 W, 1 S (Rel), 2 S (Ter), 3 S (Ter), 4 W (Rel), 5 S (Abs), 6 S (Rel).
  const items = [
    wp(40.01, -87), wp(40.01, -86.99, 82), frame(wp(40.02, -86.99, 82), 10), frame(wp(40.03, -86.99, 82), 10),
    wp(40.03, -86.98), frame(wp(40.02, -86.98, 82), 0), wp(40.01, -86.98, 82),
  ];
  it("at each change between Terrain and not next to a spline leg; Absolute / Relative flies through", () => {
    expect([...splineStops(missionPath(home, items), items, true)].sort()).toEqual([1, 3]);
  });
  it("not with a delay there already (a stop on purpose), nor for a plane", () => {
    const held = items.map((it, i) => (i === 1 ? { ...it, param1: 5 } : it));
    expect([...splineStops(missionPath(home, held), held, true)]).toEqual([3]);
    expect(splineStops(missionPath(home, items), items, false).size).toBe(0);
  });
});

describe("a spline waypoint before a RETURN_TO_LAUNCH", () => {
  it("stops there (the RTL has no location to aim at), on the map and in the check", () => {
    const flown = [wp(40.01, -87), wp(40.01, -86.99, 82)];
    // Something after the RTL, which the map's list path would otherwise aim at.
    const items = [...flown, { ...wp(0, 0, 20), z: 0 }, wp(40.02, -86.98)];
    const copter: VehicleModel = { family: COPTER, param: () => undefined };
    expect(pathCurves(missionPath(home, items), items, true).get(1)).toEqual(pathCurves(missionPath(home, flown), flown, true).get(1));
    const toS = (its: MissionItem[]) => legsOf(home, its, true, [], new Map(), copter).find((w) => w.to === 1)!.samples;
    expect(toS(items)).toEqual(toS(flown));
    // Not the curve aimed on at the waypoint after it.
    const on = [...flown, wp(40.02, -86.98)];
    expect(toS(on)).not.toEqual(toS(flown));
  });

  it("changes the map's curve key when a command between two points becomes the RTL", () => {
    const speed = { ...wp(0, 0, 178), z: 0 };
    const items = [wp(40.01, -87), wp(40.01, -86.99, 82), speed, wp(40.02, -86.98)];
    const rtl = items.map((it) => (it === speed ? { ...it, command: 20 } : it));
    expect(curvesKey(missionPath(home, rtl), rtl, true)).not.toBe(curvesKey(missionPath(home, items), items, true));
    expect(pathCurves(missionPath(home, rtl), rtl, true).get(1)).not.toEqual(pathCurves(missionPath(home, items), items, true).get(1));
  });
});

describe("curveLonLat", () => {
  it("keeps longitudes continuous across the antimeridian", () => {
    expect(curveLonLat([{ lat: 0, lon: 179.9 }, { lat: 0, lon: -179.9 }, { lat: 0, lon: -179.8 }])).toEqual([[179.9, 0], [180.1, 0], [180.2, 0]]);
  });
});
