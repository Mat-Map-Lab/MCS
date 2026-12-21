import { beforeAll, describe, expect, it } from "vitest";
import type { MissionItem } from "../../core/types";
import { distanceM } from "../../core/fields";
import { COPTER, PLANE, catalogStore } from "../../mission/catalog";
import { missionJumps } from "../../mission/jumps";
import { missionRadii } from "../../mission/radii";
import { loiterPaths } from "../../mission/terrainLegs";
import type { ParamState } from "../../vehicle/paramStore";
import { aircraftOf, expectedPath, expectedPathOff, paramsLoaded } from "./expectedPath";

const H = [41.86, -87.6];
const HOME = 200;
const item = (command: number, dLat: number, dLon: number, z: number, p: Partial<MissionItem> = {}): MissionItem => ({
  command,
  frame: 3,
  param1: 0,
  param2: 0,
  param3: 0,
  param4: 0,
  x: H[0] + dLat,
  y: H[1] + dLon,
  z,
  autocontinue: true,
  ...p,
});
const home = item(16, 0, 0, HOME, { frame: 0 });
const takeoff = (z: number) => item(22, 0, 0, z, { x: 0, y: 0 });

/** ArduPlane 4.7's defaults. */
const PARAMS: Record<string, number> = {
  AIRSPEED_CRUISE: 20,
  AIRSPEED_MIN: 12,
  AIRSPEED_MAX: 30,
  TECS_CLMB_MAX: 5,
  TECS_SINK_MAX: 5,
  TECS_SINK_MIN: 2,
  TECS_HDEM_TCONST: 3,
  PTCH_LIM_MAX_DEG: 20,
  PTCH_LIM_MIN_DEG: -25,
  ROLL_LIMIT_DEG: 45,
  NAVL1_PERIOD: 17,
  NAVL1_DAMPING: 0.75,
  WP_RADIUS: 90,
  WP_LOITER_RAD: 60,
  ALT_SLOPE_MIN: 15,
  ALT_SLOPE_MAXHGT: 5,
  CLIMB_SLOPE_HGT: 25,
  FLIGHT_OPTIONS: 0,
  RTL_ALTITUDE: 100,
};

// The commands used, as mission_commands.rs defines them (the catalog comes from Rust).
beforeAll(() => {
  const pm = (field: string, slot: 1 | 2 | 3 | 4) => ({ field, slot, vehicles: PLANE, choices: [] });
  const cmd = (id: number, params: ReturnType<typeof pm>[], hasLocation = true) => ({
    id,
    name: String(id),
    description: "",
    kind: "mission" as const,
    vehicles: PLANE,
    hasLocation,
    hasAlt: hasLocation,
    params,
  });
  catalogStore.set({
    fields: [],
    commands: [
      cmd(16, [pm("acceptRadius", 2), pm("passRadius", 3)]),
      cmd(17, [pm("radius", 3)]),
      cmd(18, [pm("turns", 1), pm("radius", 3), pm("exitTangent", 4)]),
      cmd(20, [], false),
      cmd(21, []),
      cmd(22, [pm("takeoffPitch", 1)], false),
      cmd(31, [pm("radius", 2), pm("exitTangent", 4)]),
      cmd(177, [pm("jumpTo", 1), pm("repeat", 2)], false),
      cmd(178, [pm("speedType", 1), pm("speed", 2)], false),
      cmd(195, []),
    ],
  });
});

function fly(items: MissionItem[], changed: Record<string, number> = {}, ground: (lat: number, lon: number) => number | null = () => HOME) {
  const p = { ...PARAMS, ...changed };
  const param = (n: string): number | undefined => p[n];
  const loiters = loiterPaths(items, PLANE, missionRadii(items, PLANE, param));
  return expectedPath({ home, items, jumps: missionJumps(home, items, PLANE, 1), loiters, param, ground })!;
}
/** Altitude above home where the line first comes within `m` of a point. */
function altNear(lines: number[][][], lat: number, lon: number, m: number): number {
  // Between the line's points too.
  for (const l of lines)
    for (let i = 1; i < l.length; i++) {
      const n = Math.max(1, Math.ceil(distanceM(l[i - 1][1], l[i - 1][0], l[i][1], l[i][0]) / 5));
      for (let k = 0; k <= n; k++) {
        const at = l[i - 1].map((v, j) => v + ((l[i][j] - v) * k) / n);
        if (distanceM(at[1], at[0], lat, lon) <= m) return at[2] - HOME;
      }
    }
  throw new Error("never there");
}

describe("a LOITER_TO_ALT", () => {
  // ~3.3 km north at 100 m, then ~4.4 km to a circle at `z`.
  const mission = (z: number, frame = 3) => [
    takeoff(100),
    item(16, 0.03, 0, 100, { frame }),
    item(31, 0.07, 0, z, { param2: 100, frame }),
    item(16, 0.07, 0.04, z, { frame }),
  ];
  const halfway = (z: number, p = {}) => altNear(fly(mission(z), p).lines, H[0] + 0.05, H[1], 20);
  const arriving = (z: number, p = {}) => altNear(fly(mission(z), p).lines, H[0] + 0.07, H[1], 150);

  it("climbs and descends on the way to it by default, finishing in the circle", () => {
    expect(halfway(300)).toBeGreaterThan(185);
    expect(halfway(300)).toBeLessThan(205);
    expect(halfway(40)).toBeGreaterThan(65);
    expect(halfway(40)).toBeLessThan(80);
    expect(arriving(300)).toBeGreaterThan(280);
  });

  it("FLIGHT_OPTIONS bit 14 climbs at once (descents still slope), ALT_SLOPE_MIN 0 does both at once", () => {
    const now = { FLIGHT_OPTIONS: 1 << 14 };
    expect(halfway(300, now)).toBeCloseTo(300, 0);
    expect(halfway(40, now)).toBeCloseTo(halfway(40), 0);
    expect(halfway(300, { ALT_SLOPE_MIN: 0 })).toBeCloseTo(300, 0);
    expect(halfway(40, { ALT_SLOPE_MIN: 0 })).toBeCloseTo(40, 0);
    // The name before 4.7.
    const { ALT_SLOPE_MIN: _, ...old } = PARAMS;
    expect(aircraftOf((n) => ({ ...old, GLIDE_SLOPE_MIN: 0 })[n])!.slopeMin).toBe(0);
  });

  it("circles up the rest when the leg is too steep, at TECS_CLMB_MAX, on its circle", () => {
    const lap = (p: object) => {
      const on = fly(mission(1500), p as Record<string, number>)
        .lines.flat()
        .filter((q) => distanceM(q[1], q[0], H[0] + 0.07, H[1]) < 125);
      let m = 0;
      for (let i = 1; i < on.length; i++) m += distanceM(on[i - 1][1], on[i - 1][0], on[i][1], on[i][0]);
      return { m, top: Math.max(...on.map((q) => q[2])) - HOME };
    };
    const slow = lap({ TECS_CLMB_MAX: 4 });
    const fast = lap({ TECS_CLMB_MAX: 6 });
    expect(slow.top).toBeGreaterThan(1494);
    expect(slow.m).toBeGreaterThan(fast.m * 1.3);
    expect(arriving(1500)).toBeLessThan(1300);
  });

  it("goes on to the next waypoint once lined up", () => {
    const all = fly(mission(300)).lines.flat();
    const end = all[all.length - 1];
    expect(distanceM(end[1], end[0], H[0] + 0.07, H[1] + 0.04)).toBeLessThan(91);
  });

  it("in the Terrain frame the height over the ground is blended, whatever FLIGHT_OPTIONS says", () => {
    const slope = (lat: number) => HOME + (lat - H[0]) * 2000;
    const r = fly(mission(300, 10), { FLIGHT_OPTIONS: 1 << 14 }, slope);
    const over = altNear(r.lines, H[0] + 0.05, H[1], 20) + HOME - slope(H[0] + 0.05);
    expect(over).toBeGreaterThan(185);
    expect(over).toBeLessThan(210);
    expect(r.ground.length).toBeGreaterThan(100);
    // No ground known: those legs aren't drawn at a guess.
    const blind = fly(mission(300, 10), {}, () => null).lines.flat();
    expect(Math.max(...blind.map((q) => q[1]))).toBeLessThan(H[0] + 0.03);
  });
});

describe("turns", () => {
  const corner = [takeoff(100), item(16, 0.03, 0, 100), item(16, 0.03, 0.04, 100)];
  const closest = (p: Record<string, number>) => {
    const all = fly(corner, p).lines.flat();
    return { north: Math.max(...all.map((q) => q[1])), min: Math.min(...all.map((q) => distanceM(q[1], q[0], H[0] + 0.03, H[1]))) };
  };

  it("are cut at WP_RADIUS and overshot when that is small", () => {
    expect(closest({ WP_RADIUS: 90 }).min).toBeGreaterThan(20);
    expect((closest({ WP_RADIUS: 5 }).north - H[0] - 0.03) * 111_195).toBeGreaterThan(20);
  });

  it("are wider with less bank and more speed", () => {
    const over = (p: Record<string, number>) => closest({ WP_RADIUS: 5, ...p }).north;
    expect(over({ ROLL_LIMIT_DEG: 20 })).toBeGreaterThan(over({}));
    expect(over({ AIRSPEED_CRUISE: 28 })).toBeGreaterThan(over({}));
  });

  it("DO_CHANGE_SPEED counts from the leg after it, within AIRSPEED_MIN and MAX", () => {
    const at = (speed: number) => {
      const items = [takeoff(100), item(178, 0, 0, 0, { x: 0, y: 0, param2: speed }), ...[item(16, 0.03, 0, 100, { param2: 5 }), item(16, 0.03, 0.04, 100)]];
      return Math.max(
        ...fly(items)
          .lines.flat()
          .map((q) => q[1]),
      );
    };
    expect(at(29)).toBeGreaterThan(at(20));
    expect(at(99)).toBeCloseTo(at(20), 8);
  });
});

it("lands at its point, and a mission ends there", () => {
  const all = fly([takeoff(100), item(16, 0.03, 0, 60), item(21, 0.02, 0, 0), item(16, 0.1, 0, 100)]).lines.flat();
  const end = all[all.length - 1];
  expect(end[2]).toBeCloseTo(HOME, 1);
  expect(distanceM(end[1], end[0], H[0] + 0.02, H[1])).toBeLessThan(60);
});

it("returns home at RTL_ALTITUDE, takes a jump once, doesn't fly to a region of interest", () => {
  const jump = item(177, 0, 0, 0, { x: 0, y: 0, param1: 2, param2: -1 });
  const all = fly([takeoff(100), item(16, 0.02, 0, 150), item(195, 1, 1, 0), item(16, 0.02, 0.02, 150), jump, item(20, 0, 0, 0, { x: 0, y: 0 })]).lines.flat();
  const end = all[all.length - 1];
  expect(end[2]).toBeCloseTo(HOME + 100, -1);
  expect(distanceM(end[1], end[0], H[0], H[1])).toBeLessThan(90);
  expect(Math.max(...all.map((q) => q[1]))).toBeLessThan(H[0] + 0.03);
});

it("no climb faster than TECS_CLMB_MAX or the pitch limit", () => {
  const steepest = (p: Record<string, number>) => {
    const [l] = fly([takeoff(400), item(16, 0.05, 0, 400)], p).lines;
    return Math.max(...l.slice(1).map((q, i) => (q[2] - l[i][2]) / Math.max(0.1, distanceM(l[i][1], l[i][0], q[1], q[0]))));
  };
  expect(steepest({})).toBeLessThan(5 / Math.sqrt(400 - 25) + 0.01);
  expect(steepest({ TECS_PITCH_MAX: 5 })).toBeLessThan(Math.tan((5 * Math.PI) / 180) + 0.01);
});

it("a long mission and a loiter that can't be flown both end, quickly", () => {
  const t = performance.now();
  const far = fly([takeoff(100), ...Array.from({ length: 100 }, (_, i) => item(16, 0.05 + i * 0.01, i % 2 ? 0.05 : 0, 100 + i * 20))]);
  // 10 m circle, 10° of bank.
  const tight = fly([takeoff(100), item(18, 0.03, 0, 100, { param1: 500, param3: 10 }), item(16, 0.06, 0, 100)], { ROLL_LIMIT_DEG: 10 });
  const ms = performance.now() - t;
  console.log(`expected path: ${ms.toFixed(0)} ms, ${far.lines.flat().length} + ${tight.lines.flat().length} points`);
  expect(far.lines.flat().length).toBeLessThan(10_000);
  expect(Math.max(...tight.lines.flat().map((q) => q[1]))).toBeGreaterThan(H[0] + 0.058);
  expect(ms).toBeLessThan(5000);
});

it("a circle too tight for the aircraft is left after a few turns, at any speed (it froze the app)", () => {
  // SITL's plane-jet, and faster.
  const jet = {
    ROLL_LIMIT_DEG: 70,
    NAVL1_PERIOD: 18,
    WP_RADIUS: 140,
    TECS_CLMB_MAX: 14,
    TECS_SINK_MAX: 16,
    AIRSPEED_MAX: 90,
    RLL2SRV_TCONST: 0.3,
    RLL2SRV_RMAX: 90,
  };
  let slowest = 0;
  for (const AIRSPEED_CRUISE of [22, 40, 55, 70, 85])
    for (const radius of [2, 10, 30, 1000])
      for (const NAVL1_PERIOD of [12, 18, 25])
        for (const command of [17, 18, 31]) {
          const r = command === 31 ? { param2: radius } : { param1: 3, param3: radius };
          const items = [item(16, 0.03, 0, 100), item(command, 0.07, 0, 300, r), item(16, 0.11, 0.02, 300)];
          const t = performance.now();
          const all = fly(items, { ...jet, AIRSPEED_CRUISE, NAVL1_PERIOD }).lines.flat();
          slowest = Math.max(slowest, performance.now() - t);
          const what = `${AIRSPEED_CRUISE} m/s, ${radius} m, L1 ${NAVL1_PERIOD}, command ${command}`;
          expect(all.length, what).toBeLessThan(1500);
          // And it went on to the last waypoint.
          expect(Math.max(...all.map((q) => q[1])), what).toBeGreaterThan(H[0] + 0.107);
        }
  console.log(`tight circles: slowest ${slowest.toFixed(0)} ms`);
  expect(slowest).toBeLessThan(1000);
  // 180 flights: about 2 s, more on a busy computer.
}, 20_000);

it("marks the loiters tighter than the bank limit allows at the speed flown there", () => {
  const speed = (v: number) => item(178, 0, 0, 0, { x: 0, y: 0, param2: v });
  const turns = (dLat: number, radius: number) => item(18, dLat, 0, 100, { param1: 1, param3: radius });
  // 45° of bank: 20 m/s needs 400 / 9.81 = 41 m, 28 m/s 80 m.
  const of = (items: MissionItem[], p = {}) => fly(items, p).tight.map((t) => [t.index, Math.round(t.least)]);
  expect(of([takeoff(100), turns(0.03, 10), turns(0.06, 40), turns(0.09, 42), speed(28), turns(0.12, 60), turns(0.15, -60), turns(0.18, 90)])).toEqual([
    [1, 41],
    [2, 41],
    [5, 80],
    [6, 80],
  ]);
  expect(of([takeoff(100), turns(0.03, 60)], { ROLL_LIMIT_DEG: 30 })).toEqual([[1, 71]]);
  const [t] = fly([takeoff(100), turns(0.03, 10)]).tight;
  expect(t.at).toEqual([H[1], H[0] + 0.03, HOME + 100]);
  // A 0 radius is WP_LOITER_RAD; the circle over home after a RETURN_TO_LAUNCH counts too.
  expect(of([takeoff(100), turns(0.03, 0), item(20, 0, 0, 0, { x: 0, y: 0 })], { WP_LOITER_RAD: 30 })).toEqual([
    [1, 41],
    [2, 41],
  ]);
});

it("is off for other vehicles and until the autopilot's parameters are loaded", () => {
  const a = aircraftOf((n) => PARAMS[n]);
  expect(expectedPathOff(PLANE, true, a)).toBeNull();
  expect(expectedPathOff(PLANE, false, null)).toMatch(/No parameters loaded/);
  expect(expectedPathOff(COPTER, true, a)).toMatch(/Only for ArduPlane/);
  expect(
    expectedPathOff(
      PLANE,
      true,
      aircraftOf(() => undefined),
    ),
  ).toMatch(/TECS/);
  const s = { sysid: 1, component: null, link: 0, byName: new Map([["X", {}]]) } as unknown as ParamState;
  expect(paramsLoaded(s, 1)).toBe(true);
  expect(paramsLoaded(s, 2)).toBe(false);
  expect(paramsLoaded({ ...s, component: "1-ADSB" }, 1)).toBe(false);
  expect(paramsLoaded({ ...s, byName: new Map() }, 1)).toBe(false);
});

it("a Terrain loiter follows the ground under the aircraft, not under the circle's center", () => {
  // Ground rising 5% to the east: 30 m from one side of the circle to the other.
  const ground = (_lat: number, lon: number) => HOME + (lon - H[1]) * 83_000 * 0.05;
  const loiter = item(18, 0.04, 0, 100, { frame: 10, param1: 2, param3: 300 });
  const { lines } = fly([takeoff(100), item(16, 0.02, 0, 100, { frame: 10 }), loiter, item(16, 0.07, 0, 100, { frame: 10 })], {}, ground);
  const circle = lines.flat().filter(([lon, lat]) => Math.abs(distanceM(lat, lon, loiter.x, loiter.y) - 305) < 25);
  expect(circle.length).toBeGreaterThan(20);
  const over = circle.map(([lon, lat, alt]) => alt - ground(lat, lon));
  // Within what the altitude lag (3 s) and the ground's lookup steps leave; 15 m off at the center's.
  expect(Math.min(...over)).toBeGreaterThan(92);
  expect(Math.max(...over)).toBeLessThan(108);
});
