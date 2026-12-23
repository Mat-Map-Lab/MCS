// Surveys in the mission: one block of rows (one row in the table), made from the survey's
// settings wherever the block is; rows go before and after it, never inside; it moves, is
// selected and deleted whole, comes back with the survey on undo, and converts to plain rows.
import { beforeEach, describe, expect, it } from "vitest";
import type { MissionItem } from "../core/types";
import { startApp } from "../test/harness";
import { distanceM } from "../core/fields";
import { type LatLonPair, surveyHandles } from "./survey";

type PS = typeof import("./planStore");
type SS = typeof import("./surveyStore");
let ps: PS;
let ss: SS;

const LAT0 = 41.8586;
const LON0 = -87.6075;
const M = 111319.49;
const pt = (e: number, n: number): LatLonPair => [LAT0 + n / M, LON0 + e / (M * Math.cos((LAT0 * Math.PI) / 180))];
/** A 200 m square. */
const SQUARE = [pt(0, 0), pt(200, 0), pt(200, 200), pt(0, 200)];
const latLon = ([x, y]: LatLonPair) => ({ x, y });
const wp = (n: number): MissionItem => ({
  command: 16,
  frame: 3,
  param1: 0,
  param2: 0,
  param3: 0,
  param4: 0,
  x: LAT0 - 0.01,
  y: LON0 + n / 1000,
  z: n,
  autocontinue: true,
});

const items = () => ps.planStore.get().items;
const survey = (id: number) => ss.getSurvey(id)!;
/** Altitudes of the rows: the plain waypoints are 1, 2, 3…; survey rows are at the survey's altitude. */
const alts = () => items().map((i) => i.z);

beforeEach(async () => {
  await startApp({ connected: false });
  ps = await import("./planStore");
  ss = await import("./surveyStore");
  const { catalogStore } = await import("./catalog");
  const ALL = 0xffff;
  catalogStore.set({
    fields: [],
    commands: [
      { id: 16, name: "WAYPOINT", description: "", kind: "mission", vehicles: ALL, hasLocation: true, hasAlt: true, params: [] },
      {
        id: 206,
        name: "DO_SET_CAM_TRIGG_DIST",
        description: "",
        kind: "mission",
        vehicles: ALL,
        hasLocation: false,
        hasAlt: false,
        params: [{ field: "distance", slot: 1, vehicles: ALL, choices: [] }],
      },
      {
        id: 178,
        name: "DO_CHANGE_SPEED",
        description: "",
        kind: "mission",
        vehicles: ALL,
        hasLocation: false,
        hasAlt: false,
        params: [
          { field: "speedType", slot: 1, vehicles: ALL, choices: [] },
          { field: "speed", slot: 2, vehicles: ALL, choices: [] },
        ],
      },
      {
        id: 177,
        name: "DO_JUMP",
        description: "",
        kind: "mission",
        vehicles: ALL,
        hasLocation: false,
        hasAlt: false,
        params: [
          { field: "jumpTo", slot: 1, vehicles: ALL, choices: [] },
          { field: "repeat", slot: 2, vehicles: ALL, choices: [] },
        ],
      },
    ],
  });
  ps.loadMission({ home: null, items: [wp(1), wp(2), wp(3)] }, false, "mission");
});

/** A survey of SQUARE at 50 m spacing and 60 m altitude, made with row `afterRow` (1-based)
 *  selected: it goes in the mission after it. */
function addSurvey(afterRow: number) {
  ps.select(items()[afterRow - 1].uid, "mission");
  const id = ss.newSurvey(SQUARE);
  ss.updateSurvey(id, { settings: { spacing: 50, alt: 60 } });
  return id;
}

describe("a survey in the mission", () => {
  it("goes in as soon as it has a path, after the selected row as one block, selected", () => {
    const id = addSurvey(1);
    // 5 lines × 2 waypoints between rows 1 and 2.
    expect(alts()).toEqual([1, ...Array(10).fill(60), 2, 3]);
    expect(ss.surveyRows(id).rows).toHaveLength(10);
    expect(items().filter((i) => i.survey === id)).toHaveLength(10);
    expect(ps.selectedUids(ps.planStore.get())).toHaveLength(10);
    expect(ps.planStore.get().dirty).toBe(true);
  });

  it("is never uploaded with its survey id", () => {
    addSurvey(1);
    expect(ps.toMission("mission").items.every((i) => !("survey" in i) && !("uid" in i))).toBe(true);
  });

  it("makes its rows again where it is when a setting changes; undo takes both back", () => {
    const id = addSurvey(1);
    ss.updateSurvey(id, { settings: { spacing: 100, camDist: 10 } });
    // 3 lines, the camera on after the first waypoint and off at the end.
    expect(items().map((i) => i.command)).toEqual([16, 16, 206, 16, 16, 16, 16, 16, 206, 16, 16]);
    expect(alts()[0]).toBe(1);
    expect(alts().slice(-2)).toEqual([2, 3]);
    ps.undo("mission");
    expect(alts()).toEqual([1, ...Array(10).fill(60), 2, 3]);
    expect(survey(id).settings.spacing).toBe(50);
    ps.redo("mission");
    expect(survey(id).settings.spacing).toBe(100);
    expect(items()).toHaveLength(11);
  });

  it("keeps a DO_JUMP after it pointing at the same row, and one to its start", async () => {
    const { getField, PLANE } = await import("./catalog");
    // Row 4 jumps back to row 3 (alt 3).
    ps.loadMission({ home: null, items: [wp(1), wp(2), wp(3), { ...wp(0), command: 177, param1: 3, x: 0, y: 0, z: 0 }] }, false, "mission");
    const id = addSurvey(1);
    const target = () =>
      getField(
        items().find((i) => i.command === 177)!,
        "jumpTo",
        PLANE,
      );
    expect(target()).toBe(13); // rows 2-11 the survey; alt 3 is row 13
    ss.updateSurvey(id, { settings: { spacing: 100 } });
    expect(target()).toBe(9);
    // A jump to the survey's first row still goes there after a change.
    const jump = items().find((i) => i.command === 177)!;
    ps.updateItem(jump.uid, (it) => ({ ...it, param1: 2 }), true, "mission");
    ss.updateSurvey(id, { settings: { spacing: 50 } });
    expect(target()).toBe(2);
  });

  it("takes rows before and after it, never inside it", () => {
    const id = addSurvey(1);
    // Selected: the survey. A new waypoint goes after the whole block.
    ps.addItem(wp(9), false, "mission");
    expect(alts()).toEqual([1, ...Array(10).fill(60), 9, 2, 3]);
    // One put inside the block (as a drop could) ends up after it.
    ps.insertItem(wp(8), 4, "mission");
    expect(alts()).toEqual([1, ...Array(10).fill(60), 8, 9, 2, 3]);
    // Before it: after row 1.
    ps.select(items()[0].uid, "mission");
    ps.addItem(wp(7), false, "mission");
    expect(alts().slice(0, 3)).toEqual([1, 7, 60]);
    expect(ss.surveyRows(id).rows).toHaveLength(10);
  });

  it("moves as one row, and the rows round it move past it whole", () => {
    const id = addSurvey(1);
    const first = () => ss.surveyRows(id).rows[0].uid;
    ps.moveItem(first(), 1, "mission"); // down past row 2
    expect(alts()).toEqual([1, 2, ...Array(10).fill(60), 3]);
    ps.moveItem(first(), -1, "mission");
    ps.moveItem(first(), -1, "mission"); // up past row 1
    expect(alts()).toEqual([...Array(10).fill(60), 1, 2, 3]);
    ps.moveItem(items()[10].uid, -1, "mission"); // row 1 up past the survey
    expect(alts()).toEqual([1, ...Array(10).fill(60), 2, 3]);
    // Dragged by one of its rows: the whole block goes.
    ps.moveItems([first()], items().length, "mission");
    expect(alts()).toEqual([1, 2, 3, ...Array(10).fill(60)]);
  });

  it("is deleted, reversed and selected whole", () => {
    const id = addSurvey(1);
    const rows = ss.surveyRows(id).rows;
    ps.select(rows[3].uid, "mission");
    expect(ps.selectedUids(ps.planStore.get())).toHaveLength(10);
    ps.selectMany([items()[0].uid, rows[0].uid, items()[11].uid], false, "mission");
    ps.reverseItems("mission");
    expect(alts()).toEqual([2, ...Array(10).fill(60), 1, 3]);
    // Deleting one of its rows deletes the survey (it is part of the mission); undo brings it back.
    ps.removeItems([rows[5].uid], "mission");
    expect(alts()).toEqual([2, 1, 3]);
    expect(ss.getSurvey(id)).toBeUndefined();
    ps.undo("mission");
    expect(ss.surveyRows(id).rows).toHaveLength(10);
  });

  it("starts nearest the waypoint before it, wherever it is moved", () => {
    ps.loadMission(
      {
        home: null,
        items: [
          { ...wp(1), ...latLon(pt(-50, -50)) },
          { ...wp(2), ...latLon(pt(250, 250)) },
        ],
      },
      false,
      "mission",
    );
    const id = addSurvey(1);
    const start = () => ss.surveyRows(id).rows[0];
    const near = (p: LatLonPair) => Math.hypot(start().x - p[0], start().y - p[1]) < 30 / M;
    expect(near(pt(0, 0))).toBe(true);
    ps.moveItem(start().uid, 1, "mission"); // now after the waypoint at the far corner
    expect(near(pt(200, 200))).toBe(true);
  });

  it("moves its rows with a corner drag: one undo step", () => {
    const id = addSurvey(3);
    const before = items().length;
    ps.checkpoint("mission");
    ss.moveCorner(id, 2, ...pt(400, 200), { record: false });
    ss.moveCorner(id, 2, ...pt(400, 400), { record: false });
    expect(items().length).toBeGreaterThan(before);
    ps.undo("mission");
    expect(items()).toHaveLength(before);
    expect(survey(id).area[2]).toEqual(SQUARE[2]);
  });

  it("converted to waypoints, its rows are plain and stay; the survey is gone", () => {
    const id = addSurvey(1);
    ss.convertSurvey(id);
    expect(ss.getSurvey(id)).toBeUndefined();
    expect(items()).toHaveLength(13);
    expect(items().some((i) => i.survey !== undefined)).toBe(false);
    // Plain rows: one can be edited, deleted, and a row put between them.
    ps.removeItem(items()[3].uid, "mission");
    ps.insertItem(wp(9), 3, "mission");
    expect(alts().slice(0, 5)).toEqual([1, 60, 60, 9, 60]);
    ps.undo("mission");
    ps.undo("mission");
    ps.undo("mission");
    expect(ss.surveyRows(id).rows).toHaveLength(10);
  });

  it("deleting it takes its rows away; undo brings both back", () => {
    const id = addSurvey(1);
    ss.removeSurvey(id);
    expect(alts()).toEqual([1, 2, 3]);
    expect(ss.getSurvey(id)).toBeUndefined();
    ps.undo("mission");
    expect(items()).toHaveLength(13);
    expect(ss.surveyRows(id).rows).toHaveLength(10);
  });

  it("keeps its rows while it has no path, and goes with the mission when another is loaded", () => {
    const id = addSurvey(1);
    ss.removeCorner(id, 3); // a triangle: still a path
    const n = items().length;
    ss.removeCorner(id, 2); // two corners: no path, rows kept
    expect(items()).toHaveLength(n);
    ps.loadMission({ home: null, items: [wp(1)] }, false, "mission");
    expect(ss.getSurveys()).toHaveLength(0);
    ps.undo("mission");
    expect(items()).toHaveLength(n);
    expect(ss.inMission(id)).toBe(true);
  });

  it("without a path, keeps its last waypoints with the altitude and camera it has now", () => {
    const id = addSurvey(1);
    ss.removeCorner(id, 3);
    ss.removeCorner(id, 2); // two corners: no path
    const n = items().length;
    ss.updateSurvey(id, { settings: { alt: 40, camDist: 10 } });
    const rows = ss.surveyRows(id).rows;
    expect(rows.filter((r) => r.command === 16).every((r) => r.z === 40)).toBe(true);
    expect(rows.filter((r) => r.command === 206)).toHaveLength(2);
    expect(items()).toHaveLength(n + 2);
  });

  it("isn't added before the command list is in (the camera distance goes through it)", async () => {
    const { catalogStore } = await import("./catalog");
    const cat = catalogStore.get();
    catalogStore.set(null);
    const id = ss.newSurvey(SQUARE);
    expect(ss.inMission(id)).toBe(false);
    catalogStore.set(cat);
    ss.updateSurvey(id, { settings: { spacing: 50 } }); // the next edit puts it in
    expect(ss.inMission(id)).toBe(true);
  });

  it("goes in when its area gets a third corner, not before", () => {
    const id = ss.newSurvey();
    ss.addCorner(id, ...SQUARE[0]);
    ss.addCorner(id, ...SQUARE[1]);
    expect(ss.inMission(id)).toBe(false);
    ss.addCorner(id, ...SQUARE[2]);
    expect(ss.inMission(id)).toBe(true);
  });

  it("deleted with the Clear button's clear, with its rows", () => {
    const id = addSurvey(1);
    ps.clearMission("mission");
    expect(ss.getSurvey(id)).toBeUndefined();
  });

  it("takes no locks on its legs, nor on the legs into and out of it", () => {
    const id = addSurvey(1);
    const after = items()[11]; // row 2, after the survey
    ps.setLock([after.uid], "aoc", true);
    ps.setLock([after.uid], "pos", true);
    ss.updateSurvey(id, { settings: { alt: 70 } });
    expect(items().find((i) => i.uid === after.uid)!.locks).toEqual(["pos"]);
    expect(ps.legTouchesSurvey(items(), 11)).toBe(true);
    expect(ps.legTouchesSurvey(items(), 12)).toBe(false);
  });

  it("a lock set on several rows skips the leg out of a survey (and the survey's rows)", () => {
    const id = addSurvey(1);
    const [after, next] = [items()[11], items()[12]]; // rows 2 and 3, after the survey
    ps.setLock([after.uid, next.uid, ss.surveyRows(id).rows[0].uid], "dist", true);
    ps.setLock([after.uid, next.uid], "pos", true);
    const byUid = (u: number) => items().find((i) => i.uid === u)!;
    expect(byUid(after.uid).locks).toEqual(["pos"]);
    expect(byUid(next.uid).locks).toEqual(["dist", "pos"]);
    expect(ss.surveyRows(id).rows.every((r) => !r.locks)).toBe(true);
  });

  it("new ids stay within what a .mission file keeps", () => {
    const id = ss.newSurvey(SQUARE);
    const st = ps.planStore.get();
    ps.planStore.set({ ...st, surveys: st.surveys!.map((v) => (v.id === id ? { ...v, id: 1e9 } : v)) });
    const next = ss.newSurvey(SQUARE);
    expect(next).toBeGreaterThanOrEqual(1);
    expect(next).toBeLessThanOrEqual(1e9);
    expect(ss.getSurvey(next)).toBeDefined();
  });

  it("swaps with another row as one row", () => {
    const id = addSurvey(1);
    ps.selectMany([items()[0].uid, ss.surveyRows(id).rows[0].uid], false, "mission");
    ps.swapItems("mission");
    expect(alts()).toEqual([...Array(10).fill(60), 1, 2, 3]);
  });

  it("starts nearest a home the vehicle reports later", () => {
    ps.loadMission({ home: null, items: [] }, false, "mission");
    const id = ss.newSurvey(SQUARE);
    ss.updateSurvey(id, { settings: { spacing: 50 } });
    const far = pt(250, 250);
    ps.adoptVehicleHome(far[0], far[1], 180);
    const start = ss.surveyRows(id).rows[0];
    expect(Math.hypot(start.x - SQUARE[2][0], start.y - SQUARE[2][1])).toBeLessThan(30 / M);
    expect(ps.planStore.get().dirty).toBe(true); // from the add; adopting home isn't an edit
  });

  it("is one stop in the shortest order, flown from the corner that makes it shortest", () => {
    // Rows: 1 (just south of the square's SW corner), the survey, then 2 and 3 far east: best is
    // 1, survey, 2, 3 with the survey ending on its east side.
    ps.loadMission(
      {
        home: null,
        items: [
          { ...wp(1), ...latLon(pt(0, -20)) },
          { ...wp(3), ...latLon(pt(900, -20)) },
          { ...wp(2), ...latLon(pt(500, -20)) },
        ],
      },
      false,
      "mission",
    );
    const id = addSurvey(2); // 1, 3, survey, 2
    ps.selectMany([items()[0].uid, items()[1].uid, ss.surveyRows(id).rows[0].uid, items()[items().length - 1].uid], false, "mission");
    expect(ps.routeRun(ps.planStore.get())?.rows).toHaveLength(4);
    ps.shortestRoute("mission");
    expect(alts()).toEqual([1, ...Array(10).fill(60), 2, 3]);
    const rows = ss.surveyRows(id).rows;
    expect(rows[rows.length - 1].y).toBeGreaterThan(pt(150, 0)[1]); // leaves on the east side
    ps.undo("mission");
    expect(alts()).toEqual([1, 3, ...Array(10).fill(60), 2]);
  });

  it("follows Frame for every item", () => {
    const id = addSurvey(1);
    ps.setAllFrames(0, "mission");
    expect(survey(id).settings.frame).toBe(0);
    expect(items().every((i) => i.frame === 0)).toBe(true);
  });

  it("edits not in the mission yet (fewer than 3 corners) don't mark it unsaved", () => {
    ps.markSaved("mission");
    const id = ss.newSurvey(SQUARE.slice(0, 2));
    ss.updateSurvey(id, { settings: { spacing: 80 } });
    expect(ps.planStore.get().dirty).toBe(false);
  });
});

describe("a sector search round a point", () => {
  const center = () => survey(1).circle!;
  /** The survey's rows (the plan has other waypoints too). */
  const rows = () => items().filter((i) => i.survey !== undefined);

  it("starts where the map is clicked, as one undo step, and the pick ends", () => {
    ps.setPlanMode("survey");
    ss.surveyPickStore.set("new");
    ss.placeSurveyCenter(LAT0, LON0);
    expect(ss.surveyPickStore.get()).toBeNull();
    const v = ss.getSurveys()[0];
    expect(v.circle).toEqual({ lat: LAT0, lon: LON0, radius: 250 });
    expect(v.settings.pattern).toBe("sector");
    // Center, six spoke ends, center: every end on the edge.
    expect(rows()).toHaveLength(8);
    for (const i of [0, 7]) expect(distanceM(rows()[i].x, rows()[i].y, LAT0, LON0)).toBeLessThan(0.1);
    for (const it of rows().slice(1, 7)) expect(Math.abs(distanceM(it.x, it.y, LAT0, LON0) - 250)).toBeLessThan(1.5);
    ps.undo("mission");
    expect(ss.getSurveys()).toHaveLength(0);
    expect(rows()).toHaveLength(0);
  });

  it("follows its center and radius, typed, picked or dragged, never by its outline's corners", () => {
    ss.newCircleSurvey(LAT0, LON0);
    ss.updateSurvey(1, { circle: { radius: 400 } });
    expect(Math.abs(distanceM(rows()[1].x, rows()[1].y, LAT0, LON0) - 400)).toBeLessThan(2);
    const [, edge] = surveyHandles(survey(1));
    ss.moveCorner(1, 1, ...edge);
    expect(center().radius).toBe(400);
    ss.moveCorner(1, 1, ...pt(0, -150));
    expect(center()).toEqual({ lat: LAT0, lon: LON0, radius: 150 });
    const [lat, lon] = pt(500, 500);
    ss.moveCorner(1, 0, lat, lon);
    expect(center()).toEqual({ lat, lon, radius: 150 });
    ps.setPlanMode("survey");
    ss.surveyPickStore.set(1);
    ss.placeSurveyCenter(LAT0, LON0);
    expect(center()).toEqual({ lat: LAT0, lon: LON0, radius: 150 });
    const before = survey(1);
    ss.addCorner(1, lat, lon);
    ss.removeCorner(1, 0);
    expect(survey(1).area).toEqual(before.area);
    // Any pattern covers it.
    ss.updateSurvey(1, { settings: { pattern: "lines" } });
    expect(rows().length).toBeGreaterThan(10);
  });

  it("dragged with a short path: the mission follows; with a long one, only a draft until it is let go", () => {
    const id = ss.newCircleSurvey(LAT0, LON0);
    ps.checkpoint("mission");
    ss.dragHandle(id, 1, ...pt(300, 0));
    expect(center().radius).toBe(300);
    expect(ss.surveyDraftStore.get()).toBeNull();
    ss.dropHandle();
    ss.updateSurvey(id, { settings: { pattern: "spiral", spacing: 5 } });
    const before = items();
    expect(before.length).toBeGreaterThan(150);
    ps.checkpoint("mission");
    ss.dragHandle(id, 1, ...pt(320, 0));
    ss.dragHandle(id, 1, ...pt(350, 0));
    expect(items()).toBe(before);
    expect(center().radius).toBe(300);
    expect(ss.shownSurveys(ss.getSurveys())[0].circle!.radius).toBe(350);
    ss.dropHandle();
    expect(ss.surveyDraftStore.get()).toBeNull();
    expect(center().radius).toBe(350);
    expect(items()).not.toBe(before);
    ps.undo("mission");
    expect(center().radius).toBe(300);
  });

  it("a survey along a line: its points drawn, moved, inserted and deleted; its strip follows", () => {
    const id = ss.newLineSurvey([[LAT0, LON0]]);
    const rows = () => ss.surveyRows(id).rows;
    expect(rows()).toHaveLength(0);
    ss.addCorner(id, ...pt(500, 0));
    const v = () => ss.getSurvey(id)!;
    expect(rows().length).toBeGreaterThan(0);
    expect(v().area).toHaveLength(4);
    ss.addCorner(id, ...pt(250, 100), 0);
    expect(v().line!.points).toHaveLength(3);
    ss.dragHandle(id, 1, ...pt(250, 200));
    ss.dropHandle();
    expect(v().line!.points[1]).toEqual(pt(250, 200));
    const before = v().area;
    ss.updateSurvey(id, { line: { width: 60 } });
    expect(v().area).not.toEqual(before);
    ss.removeCorner(id, 1);
    expect(v().line).toEqual({ points: [[LAT0, LON0], pt(500, 0)], width: 60 });
  });

  it("sets the search speed once its first waypoint is reached", () => {
    const id = ss.newCircleSurvey(LAT0, LON0);
    ss.updateSurvey(id, { settings: { speed: 12, driftSpeed: 1 } });
    const its = ss.surveyRows(id).rows;
    expect(its.map((i) => i.command).slice(0, 3)).toEqual([16, 178, 16]);
    expect(its[1].param2).toBe(12);
    ss.updateSurvey(id, { settings: { pattern: "lines" } });
    expect(items().some((i) => i.command === 178)).toBe(false);
  });

  it("picks one thing at a time, and leaving Survey mode or deleting the survey ends a pick", () => {
    ps.setPlanMode("survey");
    const id = ss.newCircleSurvey(LAT0, LON0);
    ss.surveyDrawingStore.set(id);
    ss.surveyPickStore.set("new");
    expect(ss.surveyDrawingStore.get()).toBeNull();
    ps.setPlanMode("mission");
    expect(ss.surveyPickStore.get()).toBeNull();
    ps.setPlanMode("survey");
    ss.surveyPickStore.set(id);
    ss.removeSurvey(id);
    expect(ss.surveyPickStore.get()).toBeNull();
  });
});

describe("areas to start from", () => {
  it("lists the fence's polygons and the KML overlays' polygons, without a repeated closing point", () => {
    const fence = ss.fenceAreas([...SQUARE.map(([lat, lon]) => ({ ...wp(0), command: 5001, param1: 4, x: lat, y: lon, uid: 0, poly: 7 }))]);
    expect(fence).toHaveLength(1);
    expect(fence[0].area).toHaveLength(4);
    const kml = ss.overlayAreas([
      {
        id: 1,
        name: "Fields",
        shapes: [
          { type: "polygon", name: "North", outer: [...SQUARE, SQUARE[0]], holes: [] },
          { type: "line", name: "", points: [] },
        ],
      },
    ]);
    expect(kml.map((k) => [k.label, k.area.length])).toEqual([["Fields: North", 4]]);
  });
});
