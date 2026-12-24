// Tangent entry (a loiter flown into along its circle: the waypoint MCS keeps before it) and the
// racetrack, loops, ring and spiral surveys (loiters entered that way and left on their tangent).
import { beforeEach, describe, expect, it } from "vitest";
import type { MissionItem } from "../core/types";
import { startApp } from "../test/harness";
import type { LatLonPair } from "./survey";

type PS = typeof import("./planStore");
type SS = typeof import("./surveyStore");
type TE = typeof import("./tangentEntry");
let ps: PS;
let ss: SS;
let te: TE;
let sv: typeof import("./survey");

// Meigs Field.
const LAT0 = 41.8586;
const LON0 = -87.6075;
const M = 111319.49;
const KX = M * Math.cos((LAT0 * Math.PI) / 180);
/** A point `e` m east and `n` m north of LAT0 / LON0. */
const pt = (e: number, n: number): LatLonPair => [LAT0 + n / M, LON0 + e / KX];
/** Meters east / north of LAT0 / LON0. */
const en = (lat: number, lon: number): [number, number] => [(lon - LON0) * KX, (lat - LAT0) * M];
const near = (a: number, b: number, tol = 0.5) => expect(Math.abs(a - b)).toBeLessThan(tol);

const item = (command: number, e: number, n: number, p: Partial<MissionItem> = {}): MissionItem => {
  const [x, y] = pt(e, n);
  return { command, frame: 3, param1: 0, param2: 0, param3: 0, param4: 0, x, y, z: 100, autocontinue: true, ...p };
};
const wp = (e: number, n: number) => item(16, e, n);
/** LOITER_TURNS, radius `r` (negative: counter-clockwise), left on its tangent when `exit`. */
const turns = (e: number, n: number, r: number, exit = false) => item(18, e, n, { param1: 1, param3: r, param4: exit ? 1 : 0 });

const items = () => ps.planStore.get().items;
const commands = () => items().map((i) => i.command);
/** Meters east / north of each row with a position (DO_JUMP: null). */
const places = () => items().map((i) => (i.x || i.y ? en(i.x, i.y) : null));

beforeEach(async () => {
  await startApp({ connected: false });
  ps = await import("./planStore");
  ss = await import("./surveyStore");
  te = await import("./tangentEntry");
  sv = await import("./survey");
  const { catalogStore, PLANE } = await import("./catalog");
  const ALL = 0xffff;
  const at = (field: string, slot: 1 | 2 | 3 | 4, vehicles = ALL) => ({ field, slot, vehicles, choices: [] });
  const cmd = (id: number, name: string, hasLocation: boolean, params: ReturnType<typeof at>[]) => ({
    id,
    name,
    description: "",
    kind: "mission" as const,
    vehicles: ALL,
    hasLocation,
    hasAlt: hasLocation,
    params,
  });
  // As mission_commands.rs maps them (a plane's).
  catalogStore.set({
    fields: [],
    commands: [
      cmd(16, "WAYPOINT", true, [at("acceptRadius", 2), at("passRadius", 3)]),
      cmd(17, "LOITER_UNLIM", true, [at("radius", 3, PLANE)]),
      cmd(18, "LOITER_TURNS", true, [at("turns", 1), at("radius", 3), at("exitTangent", 4, PLANE)]),
      cmd(19, "LOITER_TIME", true, [at("hold", 1), at("radius", 3, PLANE), at("exitTangent", 4, PLANE)]),
      cmd(31, "LOITER_TO_ALT", true, [at("radius", 2, PLANE), at("exitTangent", 4, PLANE)]),
      cmd(177, "DO_JUMP", false, [at("jumpTo", 1), at("repeat", 2)]),
      cmd(206, "DO_SET_CAM_TRIGG_DIST", false, [at("distance", 1)]),
    ],
  });
});

describe("tangentPoint", () => {
  it("between two circles the same way round: the leg on their outer tangent (the user's racetrack)", () => {
    // Leaving a clockwise 110 m circle in the east toward one in the west: entered at its south point.
    const [a, b] = [pt(1000, 0), pt(0, 0)];
    const p = te.tangentPoint({ lat: a[0], lon: a[1], radius: 110, hand: 1 }, { lat: b[0], lon: b[1], radius: 110, hand: 1 })!;
    const [e, n] = en(p.lat, p.lon);
    near(e, 0);
    near(n, -110);
  });

  it("from a point: on the circle, the leg touching it, arriving the circle's way round", () => {
    const c = pt(0, 0);
    const from = pt(800, 300);
    for (const hand of [1, -1] as const) {
      const p = te.tangentPoint({ lat: from[0], lon: from[1], radius: 0, hand: 1 }, { lat: c[0], lon: c[1], radius: 150, hand })!;
      const [x, y] = en(p.lat, p.lon);
      const [fx, fy] = en(from[0], from[1]);
      near(Math.hypot(x, y), 150);
      // The leg is square to the radius there…
      near((x - fx) * x + (y - fy) * y, 0, 1);
      // …and goes round the circle's way: clockwise has the center on its right.
      const crossZ = (x - fx) * -y - (y - fy) * -x;
      expect(Math.sign(crossZ)).toBe(-hand);
    }
  });

  it("none from inside the circle", () => {
    const c = pt(0, 0);
    const from = pt(50, 0);
    expect(te.tangentPoint({ lat: from[0], lon: from[1], radius: 0, hand: 1 }, { lat: c[0], lon: c[1], radius: 150, hand: 1 })).toBeNull();
  });
});

describe("a loiter flown into on a tangent", () => {
  beforeEach(() => {
    ps.loadMission({ home: null, items: [wp(800, 0), turns(0, 0, 100), wp(0, 600)] }, false, "mission");
  });
  const loiter = () => items().find((i) => i.command === 18)!;

  it("gets its waypoint before it, on the circle, the side its direction says", () => {
    ps.setTangentEntry([loiter().uid], true);
    expect(commands()).toEqual([16, 16, 18, 16]);
    expect(items()[1].entryPoint).toBe(true);
    const [e, n] = places()[1]!;
    near(Math.hypot(e, n), 100);
    // From the east, clockwise: entered on its south side.
    expect(n).toBeLessThan(0);
    // Counter-clockwise (a negative radius): the north side, the same waypoint row.
    const uid = items()[1].uid;
    ps.updateItem(loiter().uid, (it) => ({ ...it, param3: -100 }));
    expect(places()[1]![1]).toBeGreaterThan(0);
    expect(items()[1].uid).toBe(uid);
  });

  it("follows the radius and the loiter, reached half the radius early; is never uploaded with its marks", async () => {
    const { getField, PLANE } = await import("./catalog");
    ps.setTangentEntry([loiter().uid], true);
    expect(getField(items()[1], "acceptRadius", PLANE)).toBe(50);
    ps.updateItem(loiter().uid, (it) => ({ ...it, param3: 200 }));
    near(Math.hypot(...places()[1]!), 200);
    expect(getField(items()[1], "acceptRadius", PLANE)).toBe(100);
    expect(getField(items()[1], "passRadius", PLANE)).toBe(0);
    // Stored in whole meters up to 255.
    expect(getField(te.entryWaypoint(wp(0, 0), -600, PLANE), "acceptRadius", PLANE)).toBe(255);
    const [x, y] = pt(0, -300);
    ps.updateItem(loiter().uid, (it) => ({ ...it, x, y }));
    const [e, n] = places()[1]!;
    near(Math.hypot(e, n + 300), 200);
    const sent = ps.toMission("mission").items;
    expect(sent).toHaveLength(4);
    expect(sent.every((i) => !("entryPoint" in i) && !("tangentEntry" in i))).toBe(true);
  });

  it("is selected, moved and deleted with its loiter, as one row", () => {
    ps.setTangentEntry([loiter().uid], true);
    ps.select(loiter().uid, "mission");
    expect(ps.selectedUids(ps.planStore.get())).toEqual([items()[1].uid, items()[2].uid]);
    expect(ps.listRows(items()).map((r) => r.length)).toEqual([1, 2, 1]);
    // Moved first (no home here): nothing to enter from, no waypoint; moved back, it has one again.
    ps.moveItem(loiter().uid, -1);
    expect(commands()).toEqual([18, 16, 16]);
    ps.moveItem(loiter().uid, 1);
    expect(commands()).toEqual([16, 16, 18, 16]);
    ps.removeItem(loiter().uid);
    expect(commands()).toEqual([16, 16]);
    expect(items().some((i) => i.entryPoint)).toBe(false);
  });

  it("goes when it is turned off or the row stops being a loiter; undo brings it back", () => {
    ps.setTangentEntry([loiter().uid], true);
    ps.setTangentEntry([loiter().uid], false);
    expect(commands()).toEqual([16, 18, 16]);
    ps.undo("mission");
    expect(commands()).toEqual([16, 16, 18, 16]);
    ps.updateItem(loiter().uid, (it) => ({ ...it, command: 16 }));
    expect(commands()).toEqual([16, 16, 16]);
    expect(items().some((i) => i.tangentEntry || i.entryPoint)).toBe(false);
  });

  it("after a loiter left on its tangent, goes on the line tangent to both circles", () => {
    ps.loadMission({ home: null, items: [turns(1000, 0, 100, true), turns(0, 0, 100)] }, false, "mission");
    ps.setTangentEntry([items()[1].uid], true);
    const [e, n] = places()[1]!;
    near(e, 0);
    near(n, -100);
  });

  it("is at its loiter's altitude; a LOITER_TO_ALT takes none (the aircraft's climb parameters decide)", async () => {
    const { PLANE } = await import("./catalog");
    expect(te.takesTangentEntry(31, PLANE)).toBe(false);
    // One marked in a file (an earlier MCS) loses the mark and its waypoint at the next edit.
    const marked = { ...item(31, 0, 0, { param2: 100, z: 400 }), tangentEntry: true };
    ps.loadMission({ home: null, items: [wp(800, 0), marked, item(19, 0, 1000, { param3: 100, z: 250 })] }, false, "mission");
    ps.setTangentEntry([items()[1].uid, items()[2].uid], true);
    expect(commands()).toEqual([16, 31, 16, 19]);
    expect(items()[1].tangentEntry).toBeUndefined();
    expect(items()[2].z).toBe(250);
    // On the circle a plane flies for LOITER_TIME: WP_LOITER_RAD (its default 60 m here), not the item's radius.
    near(Math.hypot(places()[2]![0], places()[2]![1] - 1000), 60, 1);
  });

  it("has none while the point before is inside its circle", () => {
    ps.loadMission({ home: null, items: [wp(20, 0), turns(0, 0, 100)] }, false, "mission");
    ps.setTangentEntry([items()[1].uid], true);
    expect(commands()).toEqual([16, 18]);
    expect(items()[1].tangentEntry).toBe(true);
  });
});

describe("a racetrack", () => {
  /** A racetrack along a 1 km line west to east, 110 m turns, `laps` times round. */
  function addRacetrack(laps: number, turn: "cw" | "ccw" = "cw") {
    ps.loadMission({ home: null, items: [wp(-500, -500)] }, false, "mission");
    ps.select(items()[0].uid, "mission");
    const id = ss.newSurvey([], undefined, { line: { points: [pt(0, 0), pt(1000, 0)], width: 220 } });
    ss.updateSurvey(id, { settings: { pattern: "racetrack", laps, turn, alt: 120, start: 0 } });
    return id;
  }

  it("is a half-turn loiter at each end, each entered on its circle and left on its tangent", async () => {
    const { getField, PLANE } = await import("./catalog");
    addRacetrack(1);
    expect(commands()).toEqual([16, 16, 18, 16, 18, 16]);
    // A whole lap: back along the south side to where it began.
    near(places()[5]![0], 0);
    near(places()[5]![1], -110);
    const p = places();
    // Clockwise, flown west to east: in on the west circle's south side, east along the north.
    near(p[1]![0], 0);
    near(p[1]![1], -110);
    near(p[3]![0], 1000);
    near(p[3]![1], 110);
    // Its waypoints reached half a radius early, not flown past.
    for (const w of [items()[1], items()[3], items()[5]]) {
      expect(getField(w, "acceptRadius", PLANE)).toBe(55);
      expect(getField(w, "passRadius", PLANE)).toBe(0);
    }
    for (const l of [items()[2], items()[4]]) {
      expect(getField(l, "turns", PLANE)).toBe(0.5);
      expect(getField(l, "radius", PLANE)).toBe(110);
      expect(getField(l, "exitTangent", PLANE)).toBe(1);
      expect(l.z).toBe(120);
    }
  });

  it("along a bent line: the legs follow it the radius to either side, a waypoint at each bend", () => {
    ps.loadMission({ home: null, items: [wp(-500, -500)] }, false, "mission");
    ps.select(items()[0].uid, "mission");
    const id = ss.newSurvey([], undefined, { line: { points: [pt(0, 0), pt(500, 300), pt(1000, 0)], width: 220 } });
    ss.updateSurvey(id, { settings: { pattern: "racetrack", laps: 1, turn: "cw", alt: 120, start: 0 } });
    // In at A, half turn, the bend out (left of the way, north), in at B, half turn, the bend back, closing.
    expect(commands()).toEqual([16, 16, 18, 16, 16, 18, 16, 16]);
    const p = places();
    expect(p[3]![1]).toBeGreaterThan(300);
    expect(p[6]![1]).toBeLessThan(300);
    // Each bend waypoint 110 m off both stretches of the line (the bisector's distance).
    const off = (q: [number, number], [ax, ay]: number[], [bx, by]: number[]) =>
      Math.abs((bx - ax) * (q[1] - ay) - (by - ay) * (q[0] - ax)) / Math.hypot(bx - ax, by - ay);
    for (const q of [p[3]!, p[6]!]) {
      near(off(q, [0, 0], [500, 300]), 110);
      near(off(q, [500, 300], [1000, 0]), 110);
    }
    // B entered square to the line's last stretch, on its left going out.
    const [ex, ey] = p[4]!;
    near(Math.hypot(ex - 1000, ey), 110);
    near((ex - 1000) * 500 + ey * -300, 0, 1);
    expect(ey).toBeGreaterThan(0);
  });

  it("with a tangent entry: in along the first circle from the waypoint before, that loiter turning only to its exit", async () => {
    const { getField, PLANE } = await import("./catalog");
    const id = addRacetrack(2);
    ss.updateSurvey(id, { settings: { tangentEntry: true } });
    expect(commands()).toEqual([16, 16, 18, 16, 18, 16, 177]);
    // From 500 m south-west, clockwise: on the circle's west side, the leg in square to its radius.
    const [x, y] = places()[1]!;
    near(Math.hypot(x, y), 110);
    near((x + 500) * x + (y + 500) * y, 0, 1);
    expect(x).toBeLessThan(0);
    // Round to the north point, where it leaves: 54° of the circle.
    expect(getField(items()[2], "turns", PLANE)).toBe(0.15);
    expect(getField(items()[4], "turns", PLANE)).toBe(0.5);
    // Every lap after comes in at the loop's own entry, south of it, and jumps to that loiter.
    near(places()[5]![0], 0);
    near(places()[5]![1], -110);
    expect(getField(items()[6], "jumpTo", PLANE)).toBe(3);
    // Drawn: the half turn later laps fly round it (from the DO_JUMP), not only the first lap's 54°.
    const { missionRadii } = await import("./radii");
    const { missionJumps } = await import("./jumps");
    const { flownVisits, loiterArc, loiterPaths } = await import("./terrainLegs");
    const circles = missionRadii(items(), PLANE, () => undefined);
    const paths = loiterPaths(items(), PLANE, circles);
    const loiterA = paths.get(2)!;
    const arcLen = (arc: [number, number][]) => arc.slice(1).reduce((d, q, k) => d + Math.hypot((q[0] - arc[k][0]) * KX, (q[1] - arc[k][1]) * M), 0);
    near(arcLen(loiterArc(loiterA, flownVisits(null, items(), [], paths))!), (110 * 54 * Math.PI) / 180, 8);
    const jumps = missionJumps(null, items(), PLANE, 1);
    near(arcLen(loiterArc(loiterA, flownVisits(null, items(), jumps, paths))!), 110 * Math.PI, 3);
    // Off: in at the loop's entry, half a turn.
    ss.updateSurvey(id, { settings: { tangentEntry: false } });
    near(places()[1]![1], -110);
    expect(getField(items()[2], "turns", PLANE)).toBe(0.5);
  });

  it("with a tangent entry joined within 45° of its exit: in along the tangent onto the first leg's line, that loiter flown after each lap", async () => {
    const { getField, PLANE } = await import("./catalog");
    // From 1 km due west, clockwise: the circle is joined about 6° before its north point.
    ps.loadMission({ home: null, items: [wp(-1000, 0)] }, false, "mission");
    ps.select(items()[0].uid, "mission");
    const id = ss.newSurvey([], undefined, { line: { points: [pt(0, 0), pt(1000, 0)], width: 220 } });
    ss.updateSurvey(id, { settings: { pattern: "racetrack", laps: 1, turn: "cw", alt: 120, start: 0, tangentEntry: true } });
    // In along the tangent to where it meets the north leg's line, then along it, B, back along the
    // south, closing: no loiter at A on one lap.
    expect(commands()).toEqual([16, 16, 16, 18, 16]);
    const [x, y] = places()[1]!;
    near(y, 110);
    expect(x).toBeLessThan(0);
    expect(x).toBeGreaterThan(-15);
    // On the line in, tangent to the circle: 110 m from the center at its nearest.
    near(Math.abs(y * -1000 - x * 0 + 0) / Math.hypot(x + 1000, y), 110, 0.5);
    expect(getField(items()[1], "acceptRadius", PLANE)).toBe(55);
    // Two laps: A's half turn after the closing waypoint, then back to the leg after the start.
    ss.updateSurvey(id, { settings: { laps: 2 } });
    expect(commands()).toEqual([16, 16, 16, 18, 16, 18, 177]);
    expect(getField(items()[5], "turns", PLANE)).toBe(0.5);
    expect(getField(items()[6], "jumpTo", PLANE)).toBe(3);
    expect(getField(items()[6], "repeat", PLANE)).toBe(1);
    // A, just before the DO_JUMP, leaves on its tangent toward the leg the jump goes back to (the
    // autopilot looks for the next waypoint along the jump): its north point, not toward the end.
    const { missionTangents } = await import("./tangents");
    const { missionRadii } = await import("./radii");
    const exitA = missionTangents(
      items(),
      PLANE,
      missionRadii(items(), PLANE, () => undefined),
    ).find((t) => t.index === 5)!;
    const [lon0, lat0] = [items()[5].y, items()[5].x];
    near((exitA.from[0] - lon0) * 111320 * Math.cos((lat0 * Math.PI) / 180), 0, 1);
    near((exitA.from[1] - lat0) * 110574, 110, 2);
    // The DO_JUMP's line starts there, where the plane is when it jumps, not at A's center; A's
    // own exit-tangent line would be the same line, so there is none.
    const { extraLines } = await import("./extraLines");
    const { missionJumps } = await import("./jumps");
    const circles = missionRadii(items(), PLANE, () => undefined);
    const extra = extraLines(null, items(), PLANE, circles, missionJumps(null, items(), PLANE, 1), [], 1, true);
    const start = extra.jumpPts.get(6)![0];
    near(Math.hypot(start[0] - exitA.from[0], start[1] - exitA.from[1]) * M, 0, 1);
    expect(extra.lines.filter((l) => l.index === 5)).toHaveLength(0);
  });

  it("with a tangent entry joined just past its exit: no loiter round to it, in to where the line in meets the first leg", () => {
    // From the north-west, clockwise: the circle is touched about 8° past its north point, on the
    // inside half; a loiter there would go nearly all the way round.
    ps.loadMission({ home: null, items: [wp(-600, 200)] }, false, "mission");
    ps.select(items()[0].uid, "mission");
    const id = ss.newSurvey([], undefined, { line: { points: [pt(0, 0), pt(1000, 0)], width: 220 } });
    ss.updateSurvey(id, { settings: { pattern: "racetrack", laps: 1, turn: "cw", alt: 120, start: 0, tangentEntry: true } });
    // Where the line in crosses the north leg's line (not on round to the circle, back across it).
    expect(commands()).toEqual([16, 16, 16, 18, 16]);
    const [x, y] = places()[1]!;
    near(y, 110);
    expect(x).toBeGreaterThan(0);
    near(Math.abs((x + 600) * (0 - 200) - (y - 200) * (0 + 600)) / Math.hypot(x + 600, y - 200), 110, 0.5);
  });

  it("counter-clockwise: negative radii, the legs on the other side", async () => {
    const { getField, PLANE } = await import("./catalog");
    addRacetrack(1, "ccw");
    near(places()[1]![1], 110);
    expect(getField(items()[2], "radius", PLANE)).toBe(-110);
  });

  it("laps with a DO_JUMP after its closing waypoint, back to its first loiter: laps - 1 repeats", async () => {
    const { getField, PLANE } = await import("./catalog");
    addRacetrack(3);
    const jump = () => items().find((i) => i.command === 177)!;
    expect(commands()).toEqual([16, 16, 18, 16, 18, 16, 177]);
    expect(getField(jump(), "jumpTo", PLANE)).toBe(3);
    expect(getField(jump(), "repeat", PLANE)).toBe(2);
  });

  it("0 laps skips the DO_JUMP, as a DO_JUMP's repeat 0 does: once round, as 1", () => {
    addRacetrack(0);
    expect(commands()).toEqual([16, 16, 18, 16, 18, 16]);
  });

  it("forever: DO_JUMP repeat -1; its block still follows a move", async () => {
    const { getField, PLANE } = await import("./catalog");
    addRacetrack(-1);
    const jump = () => items().find((i) => i.command === 177)!;
    expect(getField(jump(), "repeat", PLANE)).toBe(-1);
    // The plain waypoint moved after the block: the block starts at row 1, its first loiter is row 2.
    ps.moveItem(items()[0].uid, 1);
    expect(items()[0].survey).toBeDefined();
    expect(getField(jump(), "jumpTo", PLANE)).toBe(2);
  });
});

describe("a racetrack's limits", () => {
  const add = (points: LatLonPair[], width: number, before: [number, number] = [-500, -500]) => {
    ps.loadMission({ home: null, items: [wp(...before)] }, false, "mission");
    ps.select(items()[0].uid, "mission");
    const id = ss.newSurvey([], undefined, { line: { points, width } });
    ss.updateSurvey(id, { settings: { pattern: "racetrack", laps: 1, turn: "cw", start: 0, tangentEntry: true } });
  };

  it("a bend too near an end for its turn radius: no path, and why", () => {
    const settings = { ...sv.defaultSettings(100, 3), pattern: "racetrack" as const, start: 0 as const };
    const line = { points: [pt(0, 0), pt(100, 0), pt(100, 100)], width: 300 };
    for (const turn of ["cw", "ccw"] as const) expect(sv.surveyPath([], { ...settings, turn }, null, undefined, line).problem).toMatch(/bends too sharply/);
    expect(sv.surveyPath([], settings, null, undefined, { ...line, points: [pt(0, 0), pt(1000, 0), pt(1000, 1000)] }).problem).toBeNull();
  });

  it("joined past its exit from close by: round the first loiter, not back to a point behind", () => {
    add([pt(0, 0), pt(10000, 0)], 2000, [560, 830]);
    expect(commands()).toEqual([16, 16, 18, 16, 18, 16]);
    near(places()[1]![0], 600, 3);
    near(places()[1]![1], 800, 3);
    // From farther out on that line: straight onto the first leg.
    add([pt(0, 0), pt(10000, 0)], 2000, [-200, 1400]);
    expect(commands()).toEqual([16, 16, 16, 18, 16]);
  });
});

describe("a tangent entry's waypoint", () => {
  const entry = () => items().find((i) => i.entryPoint)!;
  const load = (loiter: MissionItem) => {
    ps.loadMission({ home: null, items: [wp(-3000, 0), loiter] }, false, "mission");
    ps.setTangentEntry([items()[1].uid], true);
  };

  it("follows the plane's WP_LOITER_RAD once it is read", async () => {
    const { singleParamStore } = await import("../vehicle/paramStore");
    const { vehicleStore } = await import("../core/telemetry");
    load(item(19, 0, 0));
    near(Math.hypot(...en(entry().x, entry().y)), 60);
    const undo = ps.historyStore.get().canUndo;
    vehicleStore.set({ ...(vehicleStore.get() as object), connected: true, sysid: 7 } as ReturnType<typeof vehicleStore.get>);
    singleParamStore.set({ sysid: 7, values: new Map([["WP_LOITER_RAD", 150]]) });
    near(Math.hypot(...en(entry().x, entry().y)), 150);
    expect(ps.planStore.get().dirty).toBe(true);
    expect(ps.historyStore.get().canUndo).toBe(undo);
  });

  it("is made again for the connected vehicle's type; a lost link changes nothing", async () => {
    const { vehicleStore } = await import("../core/telemetry");
    const before = vehicleStore.get();
    load(turns(0, 0, 100));
    const link = (firmware: string, connected = true) =>
      vehicleStore.set({ ...(before as object), connected, sysid: 7, firmware } as ReturnType<typeof vehicleStore.get>);
    link("ArduCopter");
    expect(items().some((i) => i.entryPoint)).toBe(false);
    vehicleStore.set(null as unknown as ReturnType<typeof vehicleStore.get>);
    expect(items().some((i) => i.entryPoint)).toBe(false);
    link("ArduPlane");
    expect(items().some((i) => i.entryPoint)).toBe(true);
  });

  it("comes and goes with the vehicle type picked, which undo and redo put back too", async () => {
    const { COPTER, PLANE } = await import("./catalog");
    load(turns(0, 0, 100));
    ps.setManualFamily(COPTER);
    expect(items()).toHaveLength(2);
    ps.undo("mission");
    expect(ps.currentFamily()).toBe(PLANE);
    expect(items()).toHaveLength(3);
    ps.redo("mission");
    expect(ps.currentFamily()).toBe(COPTER);
    expect(items()).toHaveLength(2);
    ps.setManualFamily(PLANE);
    expect(items()).toHaveLength(3);
  });

  it("is selected with its loiter once made", () => {
    ps.loadMission({ home: null, items: [wp(-3000, 0), turns(0, 0, 100)] }, false, "mission");
    ps.select(items()[1].uid, "mission");
    ps.setTangentEntry([items()[1].uid], true);
    expect(ps.planStore.get().selection.sort()).toEqual([entry().uid, items()[2].uid].sort());
    ps.setTangentEntry([items()[2].uid], false);
    expect(ps.planStore.get().selection).toEqual([items()[1].uid]);
  });

  it("is on the circle a large LOITER_TURNS is kept at; picked alone, it takes its loiter along", () => {
    load(turns(0, 0, 257));
    near(Math.hypot(...en(entry().x, entry().y)), 250);
    ps.select(entry().uid, "mission");
    ps.removeAllSelected();
    expect(items()).toHaveLength(1);
  });
});

describe("loops of a plane", () => {
  function addLoops(points: LatLonPair[], settings: Partial<import("./survey").SurveySettings> = {}, width = 200) {
    ps.loadMission({ home: null, items: [wp(-900, -500)] }, false, "mission");
    ps.select(items()[0].uid, "mission");
    const id = ss.newSurvey([], undefined, { line: { points, width } });
    ss.updateSurvey(id, { settings: { pattern: "loops", loiterTurns: true, spacing: 300, turn: "cw", alt: 120, start: 0, ...settings } });
    return id;
  }
  const loiters = () => items().filter((i) => i.command === 18);
  const straight = [pt(0, 0), pt(600, 0)];

  it("are a waypoint on each circle and a loiter left on its tangent, then one straight on", async () => {
    const { getField, PLANE } = await import("./catalog");
    for (const turn of ["cw", "ccw"] as const) {
      addLoops(straight, { turn });
      expect(commands()).toEqual([16, 16, 18, 16, 18, 16, 18, 16]);
      const side = turn === "cw" ? 100 : -100;
      [0, 1, 2].forEach((k) => {
        const [e, n] = places()[1 + 2 * k]!;
        near(e, 300 * k);
        near(n, side);
        const l = items()[2 + 2 * k];
        near(places()[2 + 2 * k]![1], 0);
        expect(getField(l, "radius", PLANE)).toBe(side);
        expect(getField(l, "exitTangent", PLANE)).toBe(1);
        // Done just before the exit: its heading ends it, once round.
        expect(getField(l, "turns", PLANE)).toBe(0.95);
      });
      const [e, n] = places()[7]!;
      near(e, 700);
      near(n, side);
    }
  });

  it("around a bend: on the tangent between the circles, once round to where each is left", async () => {
    const { getField, PLANE } = await import("./catalog");
    for (const turn of ["cw", "ccw"] as const) {
      // 45° to the left at the second of three loops.
      addLoops([pt(0, 0), pt(300, 0), pt(513, 213)], { turn });
      const turns = loiters().map((l) => getField(l, "turns", PLANE)!);
      // A left turn leaves a clockwise circle 45° short of a whole one, a counter-clockwise one 45° past it.
      expect(turns[1]).toBeCloseTo(turn === "cw" ? 0.83 : 1, 2);
      const at = items().findIndex((i) => i.uid === loiters()[2].uid);
      const [[ex, ey], [cx, cy]] = [places()[at - 1]!, places()[at]!];
      near(Math.hypot(ex - cx, ey - cy), 100);
      // Square to the line there.
      near((ex - cx) * 212.13 + (ey - cy) * 212.13, 0, 300);
    }
  });

  it("follow a bend between loops with a waypoint on it", () => {
    addLoops([pt(0, 0), pt(505, 0), pt(505, 505)], { spacing: 1000 });
    expect(commands()).toEqual([16, 16, 18, 16, 16, 18, 16]);
    near(places()[3]![0], 405);
    near(places()[3]![1], 100);
  });

  it("take a tangent entry and the camera commands", () => {
    const id = addLoops(straight);
    ss.updateSurvey(id, { settings: { tangentEntry: true, camDist: 20 } });
    expect(commands()).toEqual([16, 16, 206, 18, 16, 18, 16, 18, 16, 206]);
    const [x, y] = places()[1]!;
    near(Math.hypot(x, y), 100);
    near((x + 900) * x + (y + 500) * y, 0, 1);
  });

  it("keep their rows while there is no path, and stay inside the edge margin", () => {
    const id = addLoops(straight, { margin: 20 });
    near(places()[1]![1], 80);
    const before = items();
    ss.updateSurvey(id, { settings: { margin: 500 } });
    expect(commands()).toEqual(before.map((i) => i.command));
  });

  it("are waypoints for other vehicles", async () => {
    const { COPTER } = await import("./catalog");
    const { setSetting } = await import("../core/settings");
    setSetting("plan.family", COPTER);
    addLoops(straight);
    expect(commands()).toEqual(Array(1 + 3 * 9).fill(16));
  });
});

describe("a plane's LOITER_TURNS of less than a turn", () => {
  /** In from the west, a loiter 100 m clockwise of `turns`, then a waypoint north of it. */
  async function plan(turns: number, family?: "copter") {
    const { setField, PLANE, COPTER } = await import("./catalog");
    const fam = family === "copter" ? COPTER : PLANE;
    const { missionRadii } = await import("./radii");
    const { flownVisits, loiterArc, loiterPaths } = await import("./terrainLegs");
    const item = (command: number, lat: number, lon: number): MissionItem => ({
      command,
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
    const home = item(16, 40, -87.01);
    const loiter = setField(setField(item(18, 40, -86.99), "turns", turns, fam), "radius", 100, fam);
    const items = [item(16, 40, -87), loiter, item(16, 40.01, -86.99)];
    const circles = missionRadii(items, fam, () => undefined);
    const loiters = loiterPaths(items, fam, circles);
    return { home, items, loiters, arc: loiterArc(loiters.get(1)!, flownVisits(home, items, [], loiters)) };
  }

  it("is drawn as the part flown: its turns, then on to where it leaves", async () => {
    // Joined on the west, 0.2 turns (72°) clockwise, then on to the north point: a quarter.
    const { distanceM } = await import("../core/fields");
    const { arc } = await plan(0.2);
    expect(arc).not.toBeNull();
    const [w, n] = [arc![0], arc![arc!.length - 1]];
    expect(distanceM(40, -86.99, w[1], w[0])).toBeCloseTo(100, 0);
    expect(w[0]).toBeLessThan(-86.99);
    expect(n[1]).toBeGreaterThan(40);
    expect(Math.abs(n[0] + 86.99)).toBeLessThan(1e-6);
  });

  it("the Mission Graph's route flies the same quarter", async () => {
    const { routeLegs } = await import("./profile");
    const { home, items, loiters } = await plan(0.2);
    const lap = routeLegs(home, items, [], loiters).find((l) => l.loiter === 1)!;
    expect(lap.samples[lap.samples.length - 1].s).toBeCloseTo((Math.PI / 2) * 100, -1);
  });

  it("ending just past its exit still leaves there, and the next leg starts where its arc ends", async () => {
    const { distanceM } = await import("../core/fields");
    const { arc } = await plan(0.26);
    const n = arc![arc!.length - 1];
    expect(distanceM(40, -86.99, n[1], n[0])).toBeCloseTo(100, 0);
    expect(Math.abs(n[0] + 86.99)).toBeLessThan(1e-6);
  });

  it("is left toward the way it goes on each time round a DO_JUMP", async () => {
    const { setField, PLANE } = await import("./catalog");
    const { missionRadii } = await import("./radii");
    const { missionJumps } = await import("./jumps");
    const { flownVisits, loiterPaths } = await import("./terrainLegs");
    const loop = [wp(-1000, 0), turns(0, 0, 100), setField(setField(item(177, 0, 0, { x: 0, y: 0 }), "jumpTo", 1, PLANE), "repeat", 1, PLANE), wp(1000, 0)];
    const paths = loiterPaths(
      loop,
      PLANE,
      missionRadii(loop, PLANE, () => undefined),
    );
    const visits = flownVisits(null, loop, missionJumps(null, loop, PLANE, 1), paths).filter((v) => v.to === 1);
    expect(visits).toHaveLength(2);
    near(en(visits[0].leave.lat, visits[0].leave.lon)[0], -100);
    near(en(visits[1].leave.lat, visits[1].leave.lon)[0], 100);
  });

  it("a DO_JUMP to no whole item is passed over", async () => {
    const { nextWaypoint } = await import("./tangents");
    const { PLANE } = await import("./catalog");
    const list = [turns(0, 0, 100), item(177, 0, 0, { param1: 1.5, param2: 1, x: 0, y: 0 }), wp(500, 0)];
    expect(nextWaypoint(list, 0, PLANE)).toBe(list[2]);
  });

  it("is the whole circle when its turns and the way on to its exit go round", async () => {
    // Half a turn ends on the east side: on round to the north is 1.25 turns.
    expect((await plan(0.5)).arc).toBeNull();
    expect((await plan(2)).arc).toBeNull();
    expect((await plan(0.2, "copter")).arc).toBeNull();
  });
});

describe("rings and spirals of a plane over a circle", () => {
  function addRound(radius: number, settings: Partial<import("./survey").SurveySettings>) {
    ps.loadMission({ home: null, items: [wp(-900, -500)] }, false, "mission");
    ps.select(items()[0].uid, "mission");
    const [lat, lon] = pt(0, 0);
    const circle = { lat, lon, radius };
    const id = ss.newSurvey(sv.circleArea(circle), undefined, { circle });
    ss.updateSurvey(id, { settings: { loiterTurns: true, alt: 120, spacing: 50, turn: "cw", rings: "inward", ...settings } });
    return id;
  }
  const loiters = () => items().filter((i) => i.command === 18);
  const radii = () => loiters().map((l) => l.param3);

  it("concentric: one loiter a ring round the center; tighter than WP_LOITER_RAD (60 m), waypoints", () => {
    addRound(250, { pattern: "concentric" });
    expect(radii()).toEqual([250, 200, 150, 100]);
    for (const l of loiters()) near(Math.hypot(...en(l.x, l.y)), 0);
    // The 50 m ring, after the last loiter and the waypoint it leaves toward.
    const at = items().findIndex((i) => i.uid === loiters()[3].uid);
    const inner = places().slice(at + 2);
    expect(inner.length).toBeGreaterThanOrEqual(8);
    for (const p of inner) near(Math.hypot(...p!), 50);
    // Outward, the waypoints come first; counter-clockwise, negative radii.
    addRound(250, { pattern: "concentric", rings: "outward", turn: "ccw" });
    expect(radii()).toEqual([-100, -150, -200, -250]);
    expect(commands().slice(1, 9)).toEqual(Array(8).fill(16));
  });

  it("spiral: half circles, each joined to the next in the same direction, never over the edge", () => {
    for (const turn of ["cw", "ccw"] as const)
      for (const rings of ["inward", "outward"] as const)
        for (const [radius, spacing] of [
          [250, 50],
          [237, 33],
          [900, 140],
        ]) {
          addRound(radius, { pattern: "spiral", turn, rings, spacing });
          const ls = loiters();
          expect(ls.length).toBeGreaterThan(3);
          ls.forEach((l, k) => {
            const r = Math.abs(l.param3);
            const [x, y] = en(l.x, l.y);
            // ArduPlane's whole meters, or tens of them.
            expect(r % (r > 255 ? 10 : 1)).toBe(0);
            expect(r).toBeGreaterThanOrEqual(60);
            if (!k) return;
            const [px, py] = en(ls[k - 1].x, ls[k - 1].y);
            // Touching from the inside: the centers as far apart as the radii differ.
            near(Math.hypot(x - px, y - py), Math.abs(r - Math.abs(ls[k - 1].param3)), 1);
            near(Math.abs(Math.abs(ls[k - 1].param3) - r), spacing / 2, radius > 255 ? 20.5 : 2.5);
          });
          // The far side of a half circle: where it begins or ends.
          for (const l of ls) expect(Math.abs(l.param3) + Math.hypot(...en(l.x, l.y))).toBeLessThanOrEqual(radius + 1);
        }
  });

  it("concentric: a straight leg touching the smaller ring joins each two, met and left at one place", () => {
    for (const turn of ["cw", "ccw"] as const)
      for (const rings of ["inward", "outward"] as const) {
        addRound(400, { pattern: "concentric", spacing: 80, turn, rings });
        const all = places();
        const at = items().flatMap((l, i) => (l.command === 18 ? [i] : []));
        expect(at.length).toBeGreaterThan(3);
        at.forEach((i, k) => {
          if (!k) return;
          const r = Math.abs(items()[i].param3);
          const [ex, ey] = all[i - 1]!;
          near(Math.hypot(ex, ey), r, 1);
          if (rings === "inward") {
            // Along the ring where the leg meets it, going its way round.
            const [px, py] = all[i - 2]!;
            near(((ex - px) * ex + (ey - py) * ey) / r, 0, 1);
            expect(Math.sign((ex - px) * ey - (ey - py) * ex)).toBe(turn === "cw" ? 1 : -1);
          } else {
            // Straight on from the ring before: no waypoint between its loiter and the next's entry.
            expect(i - at[k - 1]).toBe(2);
          }
        });
      }
  });

  it("each loiter leaves toward a waypoint on its tangent, reached at once", async () => {
    const { getField, PLANE } = await import("./catalog");
    for (const pattern of ["spiral", "concentric"] as const) {
      addRound(250, { pattern });
      const all = items();
      all.forEach((l, i) => {
        if (l.command !== 18) return;
        const [cx, cy] = en(l.x, l.y);
        const [x, y] = places()[i + 1]!;
        // Off the circle by the tangent's third of a radius.
        const ahead = Math.sqrt(Math.hypot(x - cx, y - cy) ** 2 - l.param3 ** 2);
        near(ahead, l.param3 / 3, 1);
        expect(getField(all[i + 1], "acceptRadius", PLANE)).toBeGreaterThan(ahead);
        expect(getField(l, "exitTangent", PLANE)).toBe(1);
      });
    }
  });

  it("wider than a loiter flies, or tighter once rounded: waypoints", () => {
    addRound(3000, { pattern: "concentric", spacing: 100 });
    // 3000 to 2600 m by waypoints, then every ring at its own radius.
    expect(radii().slice(0, 2)).toEqual([2500, 2400]);
    const widest = Math.max(
      ...places()
        .slice(1)
        .map((p) => (p ? Math.hypot(...p) : 0)),
    );
    expect(widest).toBeGreaterThan(2999);
    addRound(5000, { pattern: "spiral", spacing: 200 });
    expect(Math.max(...radii())).toBeLessThanOrEqual(2550);
    expect(
      Math.max(
        ...places()
          .slice(1)
          .map((p) => (p ? Math.hypot(...p) : 0)),
      ),
    ).toBeGreaterThan(4999);
    // 262.5 m is kept as 260 m.
    addRound(400, { pattern: "spiral", rings: "outward", spacing: 50, turnRadius: 261 });
    expect(Math.min(...radii())).toBeGreaterThanOrEqual(261);
  });

  it("a large ring's way out is still reached at once", async () => {
    const { getField, PLANE } = await import("./catalog");
    addRound(900, { pattern: "concentric", spacing: 100 });
    const l = items().findIndex((i) => i.command === 18);
    const ahead = Math.sqrt(Math.hypot(...places()[l + 1]!) ** 2 - 900 ** 2);
    expect(getField(items()[l + 1], "acceptRadius", PLANE)).toBeGreaterThan(ahead);
  });

  it("take a tangent entry", () => {
    for (const pattern of ["spiral", "concentric"] as const) {
      const id = addRound(250, { pattern });
      ss.updateSurvey(id, { settings: { tangentEntry: true } });
      const [x, y] = places()[1]!;
      near(Math.hypot(x, y), 250);
      near((x + 900) * x + (y + 500) * y, 0, 1);
    }
  });

  it("are waypoints where every ring is tight, over a polygon, and for other vehicles", async () => {
    addRound(50, { pattern: "spiral", spacing: 10 });
    expect(loiters()).toHaveLength(0);
    expect(items().length).toBeGreaterThan(10);
    const id = ss.newSurvey([pt(-300, -300), pt(300, -300), pt(300, 300), pt(-300, 300)]);
    ss.updateSurvey(id, { settings: { pattern: "concentric", loiterTurns: true, spacing: 50 } });
    expect(loiters()).toHaveLength(0);
    const { COPTER } = await import("./catalog");
    const { PLANE } = await import("./catalog");
    addRound(250, { pattern: "concentric" });
    // Choosing the vehicle type makes the surveys again for it.
    ps.setManualFamily(COPTER);
    expect(loiters()).toHaveLength(0);
    ps.setManualFamily(PLANE);
    expect(loiters()).toHaveLength(4);
  });
});

describe("the turns between a plane's lines", () => {
  /** Lines north and south over an area `width` wide, 600 m long, its north edge slanted. */
  function addLines(spacing: number, width: number, settings: Partial<import("./survey").SurveySettings> = {}) {
    ps.loadMission({ home: null, items: [wp(-900, -500)] }, false, "mission");
    ps.select(items()[0].uid, "mission");
    const id = ss.newSurvey([pt(0, 0), pt(width, 0), pt(width, 600 - width / 3), pt(0, 600)]);
    ss.updateSurvey(id, { settings: { pattern: "lines", loiterTurns: true, spacing, alt: 120, start: 0, ...settings } });
    return id;
  }
  const loiters = () => items().flatMap((l, i) => (l.command === 18 ? [i] : []));
  /** Each loiter with the waypoint it is met at and the next line's first, all in m. */
  const turns = () =>
    loiters().map((i) => {
      const all = places();
      return { c: all[i]!, r: items()[i].param3, met: all[i - 1]!, next: all[i + 1]!, end: all[i + 2]! };
    });

  it("half a circle as wide as the gap, back before the next line begins", () => {
    addLines(150, 600);
    expect(commands().slice(0, 6)).toEqual([16, 16, 16, 18, 16, 16]);
    expect(loiters()).toHaveLength(4);
    turns().forEach(({ c, r, met, next }, k) => {
      expect(Math.abs(r)).toBe(75);
      // North end first, flown west to east: a right turn, then a left one.
      expect(Math.sign(r)).toBe(k % 2 ? -1 : 1);
      near(met[0], 150 * k, 1);
      near(met[1], c[1], 1);
      near(c[0], 150 * k + 75, 1);
      // Past both lines' ends, the next one's by half the radius or more.
      expect(k % 2 ? next[1] - c[1] : c[1] - next[1]).toBeGreaterThan(37);
    });
  });

  it("a teardrop where the plane can't turn that tight: met on its tangent, touching the next line", () => {
    addLines(30, 150);
    expect(commands().slice(0, 7)).toEqual([16, 16, 16, 16, 18, 16, 16]);
    expect(loiters()).toHaveLength(5);
    const all = places();
    loiters().forEach((i, k) => {
      const { c, r, met, next } = turns()[k];
      expect(Math.abs(r)).toBe(60);
      near(Math.hypot(met[0] - c[0], met[1] - c[1]), 60, 1);
      near(c[0] + 60, next[0], 1);
      // The leg out to it runs along the circle there.
      const left = all[i - 2]!;
      near(((met[0] - left[0]) * (met[0] - c[0]) + (met[1] - left[1]) * (met[1] - c[1])) / 60, 0, 1);
      // Out to the side away from the next line.
      expect(met[0]).toBeLessThan(left[0]);
    });
  });

  it("are waypoints until Loiter turns is on; the survey's own radius goes before WP_LOITER_RAD", () => {
    const id = addLines(150, 600);
    ss.updateSurvey(id, { settings: { loiterTurns: false } });
    expect(commands()).toEqual(Array(1 + 2 * 5).fill(16));
    // Under half the gap: the half circle stays; over it: a teardrop that wide.
    ss.updateSurvey(id, { settings: { loiterTurns: true, turnRadius: 70 } });
    expect(turns().map((x) => Math.abs(x.r))).toEqual([75, 75, 75, 75]);
    ss.updateSurvey(id, { settings: { turnRadius: 90 } });
    expect(turns().map((x) => Math.abs(x.r))).toEqual([90, 90, 90, 90]);
    // Rings and loops too.
    const [lat, lon] = pt(0, 0);
    const circle = { lat, lon, radius: 250 };
    ps.loadMission({ home: null, items: [] }, false, "mission");
    const ring = ss.newSurvey(sv.circleArea(circle), undefined, { circle });
    ss.updateSurvey(ring, { settings: { pattern: "concentric", loiterTurns: true, spacing: 50, turnRadius: 120 } });
    expect(loiters()).toHaveLength(3);
    ss.updateSurvey(ring, { settings: { loiterTurns: false } });
    expect(loiters()).toHaveLength(0);
    ps.loadMission({ home: null, items: [] }, false, "mission");
    const loop = ss.newSurvey([], undefined, { line: { points: [pt(0, 0), pt(600, 0)], width: 200 } });
    ss.updateSurvey(loop, { settings: { pattern: "loops", spacing: 300 } });
    expect(loiters()).toHaveLength(0);
    expect(items()).toHaveLength(27);
  });

  it("with no path, keep their rows, at the altitude it has now", () => {
    const id = addLines(150, 600);
    const n = items().length;
    ss.updateSurvey(id, { settings: { spacing: 0.1 } });
    ss.updateSurvey(id, { settings: { alt: 45 } });
    expect(items()).toHaveLength(n);
    expect(
      items()
        .slice(1)
        .every((i) => i.z === 45),
    ).toBe(true);
  });

  it("keep every line, along a survey line too; corners where the lines are far apart or cross", async () => {
    // Along a bent line: its passes' bends stay.
    const id = ss.newSurvey([], undefined, { line: { points: [pt(0, 0), pt(500, 0), pt(900, 300)], width: 100 } });
    ss.updateSurvey(id, { settings: { pattern: "lines", loiterTurns: true, spacing: 50, start: 0 } });
    expect(commands()).toEqual([16, 16, 16, 16, 18, 16, 16, 16, 16, 18, 16, 16, 16]);
    addLines(300, 700);
    expect(loiters()).toHaveLength(0);
    expect(commands()).toEqual(Array(1 + 2 * 3).fill(16));
    addLines(150, 600, { pattern: "crosshatch", camDist: 20 });
    expect(commands().filter((c) => c === 206)).toHaveLength(2);
    const { COPTER } = await import("./catalog");
    ps.setManualFamily(COPTER);
    expect(loiters()).toHaveLength(0);
  });
});

describe("a figure 8", () => {
  /** A figure 8 along a line `length` m west to east, 110 m turns. */
  function addFigure8(laps: number, length = 1000, turn: "cw" | "ccw" = "cw") {
    ps.loadMission({ home: null, items: [wp(-500, -500)] }, false, "mission");
    ps.select(items()[0].uid, "mission");
    const id = ss.newSurvey([], undefined, { line: { points: [pt(0, 0), pt(length, 0)], width: 220 } });
    ss.updateSurvey(id, { settings: { pattern: "figure8", laps, turn, alt: 120, start: 0 } });
    return id;
  }

  it("turns its loiters opposite ways, its legs crossing between them", async () => {
    const { getField, PLANE } = await import("./catalog");
    addFigure8(1);
    expect(commands()).toEqual([16, 16, 18, 16, 18, 16]);
    expect(getField(items()[2], "radius", PLANE)).toBe(110);
    expect(getField(items()[4], "radius", PLANE)).toBe(-110);
    for (const l of [items()[2], items()[4]]) {
      // Round the far side, entry to exit: 180° + 2 asin(2r / 1000) = 205.4°, rounded down.
      expect(getField(l, "turns", PLANE)).toBe(0.57);
      expect(getField(l, "exitTangent", PLANE)).toBe(1);
    }
    // A entered on its south side, B too (the leg from A's north side crossing the middle).
    const p = places();
    near(Math.hypot(p[1]![0], p[1]![1]), 110);
    near(Math.hypot(p[3]![0] - 1000, p[3]![1]), 110);
    expect(p[1]![1]).toBeLessThan(-100);
    expect(p[3]![1]).toBeLessThan(-100);
    // The closing waypoint back on A's entry.
    near(p[5]![0], p[1]![0]);
    near(p[5]![1], p[1]![1]);
  });

  it("the other way round: mirrored", async () => {
    const { getField, PLANE } = await import("./catalog");
    addFigure8(1, 1000, "ccw");
    expect(getField(items()[2], "radius", PLANE)).toBe(-110);
    expect(getField(items()[4], "radius", PLANE)).toBe(110);
    expect(places()[1]![1]).toBeGreaterThan(100);
  });

  it("laps back to its first loiter; a tangent entry turns that loiter only to its exit", async () => {
    const { getField, PLANE } = await import("./catalog");
    const id = addFigure8(3);
    expect(commands()).toEqual([16, 16, 18, 16, 18, 16, 177]);
    expect(getField(items()[6], "jumpTo", PLANE)).toBe(3);
    expect(getField(items()[6], "repeat", PLANE)).toBe(2);
    ss.updateSurvey(id, { settings: { tangentEntry: true } });
    const turns = getField(items()[2], "turns", PLANE)!;
    expect(turns).toBeGreaterThan(0);
    expect(turns).toBeLessThanOrEqual(0.57);
    near(Math.hypot(places()[1]![0], places()[1]![1]), 110);
  });

  it("needs its ends more than the turn diameter apart", async () => {
    const { surveyPath, defaultSettings } = await import("./survey");
    const settings = { ...defaultSettings(100, 3), pattern: "figure8" as const };
    const short = surveyPath([], settings, null, undefined, { points: [pt(0, 0), pt(200, 0)], width: 220 });
    expect(short.problem).toMatch(/figure 8/);
    expect(surveyPath([], settings, null, undefined, { points: [pt(0, 0), pt(300, 0)], width: 220 }).problem).toBeNull();
    // In the mission: no loiters made.
    addFigure8(1, 200);
    expect(commands()).not.toContain(18);
  });
});
