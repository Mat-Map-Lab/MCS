import { beforeAll, describe, expect, it } from "vitest";
import type { MissionItem } from "../../core/types";
import { type Family, PLANE, catalogStore } from "../../mission/catalog";
import { missionJumps } from "../../mission/jumps";
import { routeLegs, routeProfile } from "../../mission/profile";
import { missionRadii } from "../../mission/radii";
import { flownVisits, loiterPaths } from "../../mission/terrainLegs";
import { COPTER } from "../../mission/catalog";
import { distanceM } from "../../core/fields";
import { bearingDeg } from "../../mission/geo";
import { TURN_HEIGHT_DEFAULT_M, flownLegs, flownPath, legNear, turnHeight } from "./flownPath";

const H = [41.86, -87.6];
const item = (command: number, dLat: number, dLon: number, z: number, p: Partial<MissionItem> = {}): MissionItem => ({
  command,
  frame: 0,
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
const home = item(16, 0, 0, 200);
const flat = () => 0;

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
      cmd(16, [pm("acceptRadius", 2)]),
      cmd(17, [pm("radius", 3)]),
      cmd(31, [pm("radius", 2), pm("exitTangent", 4)]),
      cmd(177, [pm("jumpTo", 1), pm("repeat", 2)], false),
    ],
  });
});

function path(items: MissionItem[], params: Record<string, number> = {}, ground: (lat: number, lon: number) => number = flat) {
  const param = (n: string) => params[n];
  const loiters = loiterPaths(items, PLANE, missionRadii(items, PLANE, param));
  const legs = routeLegs(home, items, missionJumps(home, items, PLANE, 1), loiters, { family: PLANE, param });
  return flownPath(routeProfile(legs, 200, ground, null), items, loiters, param);
}
const points = (p: number[][][]) => p.reduce((n, l) => n + l.length, 0);

describe("the 3D route", () => {
  it("draws a DO_JUMP loop once", () => {
    const loop = [item(16, 0.01, 0, 300), item(16, 0.01, 0.01, 300), item(16, 0, 0.01, 300)];
    // DO_JUMP to item 2 (1-based seq), 3 times: param1 target, param2 repeat.
    const jump: MissionItem = { ...item(177, 0, 0, 0), x: 0, y: 0, param1: 2, param2: 3 };
    const once = path(loop);
    const jumped = path([...loop, jump, item(16, -0.01, 0, 300)]);
    // The jump leg and the leg after it are new; the loop's legs aren't drawn again.
    expect(points(jumped)).toBeLessThan(points(once) * 2);
    const keys = new Set<string>();
    for (const l of jumped)
      for (let i = 1; i < l.length; i++) {
        const k = `${l[i - 1].join()}>${l[i].join()}`;
        expect(keys.has(k), k).toBe(false);
        keys.add(k);
      }
  });

  it("draws a spline flown again another way, though both curves share their middle; the same one once", () => {
    const line = (bend: number) => [0, 1, 2, 3, 4].map((k) => ({ lat: 40 + (k === 1 || k === 3 ? bend : 0), lon: -87 + k * 1e-3, s: k * 85 }));
    const end = (lon: number) => ({ lat: 40, lon, alt: 300, frame: 0 });
    const leg = (bend: number, s0: number) => ({ from: 0, to: 1, a: end(-87), b: end(-86.996), samples: line(bend), s0, sloped: true, slopeDrop: false });
    const draw = (...bends: number[]) =>
      flownPath(
        routeProfile(
          bends.map((b, i) => leg(b, i * 340)),
          200,
          flat,
          null,
        ),
        [],
        new Map(),
        () => undefined,
      ).flat();
    const once = draw(1e-3).length;
    expect(draw(1e-3, 1e-3)).toHaveLength(once);
    expect(draw(1e-3, -1e-3).some((p) => p[1] < 39.9995)).toBe(true);
  });

  it("draws a loiter circle at its altitude, once round", () => {
    // LOITER_UNLIM, radius 100 m (param3).
    const p = path([item(17, 0.02, 0, 300, { param3: 100 })]);
    const all = p.flat();
    const ring = all.filter((q) => q[2] === 300);
    expect(ring.length).toBeGreaterThan(20);
    const lat = (H[0] + 0.02) * (Math.PI / 180);
    const r = ring.map(([lon, la]) => Math.hypot((la - H[0] - 0.02) * 111_195, (lon - H[1]) * 111_195 * Math.cos(lat)));
    // Exactly on it: not where the ground was looked up (terrainLegs' ~11 m grid).
    for (const d of r) expect(Math.abs(d - 100)).toBeLessThan(0.5);
  });

  it("draws a straight leg straight (not on the ground lookup grid)", () => {
    const [line] = path([item(16, 0.0377, 0.0531, 300)]);
    const [lon0, lat0] = line[0];
    const [lon1, lat1] = line[line.length - 1];
    const k = Math.cos(lat0 * (Math.PI / 180));
    for (const [lon, lat] of line) {
      // Distance (m) off the line from the first point to the last.
      const cross = ((lon1 - lon0) * k * (lat - lat0) - (lat1 - lat0) * (lon - lon0) * k) / Math.hypot((lon1 - lon0) * k, lat1 - lat0);
      // Within the great circle's bow off a straight lat/lon line (~0.5 m here); the grid moved points ~8 m.
      expect(Math.abs(cross * 111_195)).toBeLessThan(2);
    }
  });

  it("a LOITER_TO_ALT climbs in as many turns as its height takes", () => {
    // From 300 m (the waypoint before) up to 1000 m; radius 100 m (param2).
    const items = [item(16, 0.02, 0, 300), item(31, 0.03, 0, 1000, { param2: 100 }), item(16, 0.03, 0.012, 1000)];
    const turnsOf = (p: number[][][]) => {
      const loop = p.flat().filter((q) => q[2] > 300.5 && q[2] < 999.5);
      // Each turn crosses north of the center once.
      let n = 0;
      const c = H[1];
      for (let i = 1; i < loop.length; i++) if (loop[i - 1][0] < c && loop[i][0] >= c && loop[i][1] > H[0] + 0.03) n++;
      return n;
    };
    // Until the rates are read: a turn per 500 ft (700 m: 5 turns).
    expect(Math.ceil(700 / TURN_HEIGHT_DEFAULT_M)).toBe(5);
    const byDefault = path(items);
    expect(turnsOf(byDefault)).toBeGreaterThanOrEqual(4);
    // 5 m/s at 25 m/s: a 628 m turn takes 25 s, 126 m a turn: 6 turns.
    const params = { TECS_CLMB_MAX: 5, TECS_SINK_MAX: 5, AIRSPEED_CRUISE: 25 };
    expect(turnHeight(100, true, (n) => params[n as keyof typeof params])).toBeCloseTo(125.66, 1);
    const fast = path(items, params);
    expect(points(fast)).toBeGreaterThan(points(byDefault));
    // Every turn on the circle, no jump between one point and the next (the turns meet exactly).
    // (A waypoint after it: the lap goes on round to where it leaves.)
    const all = fast.flat();
    for (let i = 1; i < all.length; i++) expect(distanceM(all[i][1], all[i][0], all[i - 1][1], all[i - 1][0])).toBeLessThan(35);
    for (const [lon, lat, alt] of all) if (alt > 300.5 && alt < 999.5) expect(distanceM(lat, lon, H[0] + 0.03, H[1])).toBeCloseTo(100, 0);
    // Ends at its altitude, climbing all the way.
    const alts = fast.flat().map((q) => q[2]);
    expect(Math.max(...alts)).toBeCloseTo(1000, 6);
  });

  it("a Terrain-frame LOITER_TO_ALT holds its height over the ground below each turn", () => {
    // Ground rising to the east (~0.6 m a meter); from 50 m over it up to 400 m over it.
    const ground = (_lat: number, lon: number) => 1000 + (lon - H[1]) * 50_000;
    const T = { frame: 10 };
    const items = [item(16, 0.02, 0, 50, T), item(31, 0.03, 0, 400, { ...T, param2: 100 }), item(16, 0.03, 0.012, 400, T)];
    const c = { lat: H[0] + 0.03, lon: H[1] };
    const turn = path(items, {}, ground)
      .flat()
      .filter(([lon, lat]) => Math.abs(distanceM(lat, lon, c.lat, c.lon) - 100) < 1);
    expect(turn.length).toBeGreaterThan(64);
    const over = turn.map(([lon, , alt]) => alt - ground(0, lon));
    // The ground lookup grid is ~11 m: a few meters off the slope.
    for (const h of over) expect(h).toBeGreaterThan(40);
    for (const h of over) expect(h).toBeLessThan(410);
    expect(over[over.length - 1]).toBeCloseTo(400, -1);
    // Above sea level the last turn rises and falls with the ground (±60 m), not a flat circle.
    const last = turn.filter((_, i) => over[i] > 395).map((q) => q[2]);
    expect(Math.max(...last) - Math.min(...last)).toBeGreaterThan(60);
  });

  it("a Terrain-frame LOITER_TO_ALT's turns are counted from its height over the ground", () => {
    // Ground rising 3 m a meter to the north across the circle, level beyond it: joined at the
    // south, left at the east ~300 m higher. From 50 m to 400 m over the ground is 3 turns of
    // 500 ft (then on to the exit), not the 5 its change of altitude takes.
    const ground = (lat: number) => 1000 + Math.max(-100, Math.min(100, (lat - H[0] - 0.03) * 111_195)) * 3;
    const T = { frame: 10 };
    const items = [item(16, 0.02, 0, 50, T), item(31, 0.03, 0, 400, { ...T, param2: 100 }), item(16, 0.03, 0.012, 400, T)];
    const on = path(items, {}, ground)
      .flat()
      .filter(([lon, lat]) => Math.abs(distanceM(lat, lon, H[0] + 0.03, H[1]) - 100) < 1);
    let flown = 0;
    for (let i = 1; i < on.length; i++) flown += distanceM(on[i][1], on[i][0], on[i - 1][1], on[i - 1][0]);
    const turns = flown / (2 * Math.PI * 100);
    expect(turns).toBeGreaterThan(2.9);
    expect(turns).toBeLessThan(4);
  });

  it("uses TRIM_ARSPD_CM before AIRSPEED_CRUISE existed, the default while a value is missing", () => {
    const p = (o: Record<string, number>) => (n: string) => o[n];
    expect(turnHeight(100, false, p({ TECS_SINK_MAX: 4, TRIM_ARSPD_CM: 2000 }))).toBeCloseTo((4 * 2 * Math.PI * 100) / 20, 6);
    expect(turnHeight(100, true, p({ AIRSPEED_CRUISE: 22 }))).toBe(TURN_HEIGHT_DEFAULT_M);
  });
});

describe("joining and leaving a plane's loiter (ArduPlane)", () => {
  // Waypoint 2 km south, LOITER_UNLIM (radius 200 m, clockwise) at home + 2 km north, waypoint
  // 2 km east of it. The path in from the south, out to the east.
  const items = [item(16, -0.018, 0, 300), item(17, 0, 0, 300, { param3: 200 }), item(16, 0, 0.024, 300)];
  const c = { lat: H[0], lon: H[1] };
  const visits = (family: Family = PLANE) =>
    flownVisits(
      home,
      items,
      [],
      loiterPaths(
        items,
        family,
        missionRadii(items, family, () => undefined),
      ),
    );
  /** Angle (degrees) at point p between the center and q: 90 where the line p→q touches the circle. */
  const angleAt = (p: { lat: number; lon: number }, q: { lat: number; lon: number }) => {
    const toC = bearingDeg(p.lat, p.lon, c.lat, c.lon);
    const toQ = bearingDeg(p.lat, p.lon, q.lat, q.lon);
    return Math.abs(((toQ - toC + 540) % 360) - 180);
  };

  it("joins where it reaches the circle flying at the center, leaves where its heading points at the next waypoint", () => {
    const [, into, out] = visits();
    expect(distanceM(c.lat, c.lon, into.b.lat, into.b.lon)).toBeCloseTo(200, 0);
    // From the south: the circle's south point, on the line in toward the center.
    expect(into.b.lon).toBeCloseTo(c.lon, 6);
    expect(into.b.lat).toBeLessThan(c.lat);
    // "Exit tangent" 0: on the line from the center to the waypoint east (the circle's east point).
    expect(out.a.lat).toBeCloseTo(c.lat, 4);
    expect(out.a.lon).toBeGreaterThan(c.lon);
    expect(distanceM(c.lat, c.lon, out.a.lat, out.a.lon)).toBeCloseTo(200, 0);
  });

  it("'Exit tangent' 1: leaves on the tangent toward the next waypoint", () => {
    const tangent = items.map((it) => (it.command === 17 ? { ...it, command: 31, param2: 200, param3: 0, param4: 1 } : it));
    const [, , out] = flownVisits(
      home,
      tangent,
      [],
      loiterPaths(
        tangent,
        PLANE,
        missionRadii(tangent, PLANE, () => undefined),
      ),
    );
    expect(angleAt(out.a, out.b)).toBeCloseTo(90, 0);
    // Clockwise, toward the waypoint east: its north side.
    expect(out.a.lat).toBeGreaterThan(c.lat);
  });

  it("a copter doesn't: its LOITER_UNLIM holds at the point (no circle)", () => {
    const [, into, out] = visits(COPTER);
    expect(into.b).toEqual(expect.objectContaining({ lat: c.lat, lon: c.lon }));
    expect(out.a).toEqual(expect.objectContaining({ lat: into.b.lat, lon: into.b.lon }));
  });
});

describe("flownLegs, legNear (picking a leg)", () => {
  const legsOf = (items: MissionItem[]) => {
    const param = () => undefined;
    const loiters = loiterPaths(items, PLANE, missionRadii(items, PLANE, param));
    const legs = routeLegs(home, items, missionJumps(home, items, PLANE, 1), loiters, { family: PLANE, param });
    return flownLegs(routeProfile(legs, 200, flat, null), loiters);
  };
  // North up, 1 px per 0.0001 degree.
  const toScreen = ([lon, lat]: number[]): [number, number] => [(lon - H[1]) * 1e4, -(lat - H[0]) * 1e4];

  it("has each leg once, by the item it goes to, without loiter laps and jumps", () => {
    const items = [item(16, 0.01, 0, 300), item(17, 0.01, 0.02, 300, { param3: 100 }), item(177, 0, 0, 0, { param1: 1, param2: 1 }), item(16, 0, 0.02, 300)];
    const ends = legsOf(items).map((l) => l.end);
    expect([...new Set(ends)].sort()).toEqual([0, 1, 3]);
  });

  it("picks the nearest leg within reach, and the point of it there", () => {
    const legs = legsOf([item(16, 0.01, 0, 300), item(16, 0.01, 0.02, 400)]);
    expect(legNear(legs, toScreen, 3, -50, 6)?.end).toBe(0);
    const hit = legNear(legs, toScreen, 100, -103, 6)!;
    expect(hit.end).toBe(1);
    expect(hit.at[0]).toBeCloseTo(H[1] + 0.01, 3);
    expect(hit.at[2]).toBeGreaterThan(330);
    expect(hit.at[2]).toBeLessThan(370);
    expect(legNear(legs, toScreen, 100, -50, 6)).toBeNull();
    expect(legNear(legs, () => null, 100, -100, 6)).toBeNull();
  });
});
