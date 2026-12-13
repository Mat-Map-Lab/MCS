// Surveys in the mission: their waypoints go in as a block, follow every change to the survey in
// place, come back with it on undo, and are left alone once detached.
import { beforeEach, describe, expect, it } from "vitest";
import type { MissionItem } from "../core/types";
import { startApp } from "../test/harness";
import type { LatLonPair } from "./survey";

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
const wp = (n: number): MissionItem => ({ command: 16, frame: 3, param1: 0, param2: 0, param3: 0, param4: 0, x: LAT0 - 0.01, y: LON0 + n / 1000, z: n, autocontinue: true });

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
      { id: 206, name: "DO_SET_CAM_TRIGG_DIST", description: "", kind: "mission", vehicles: ALL, hasLocation: false, hasAlt: false,
        params: [{ field: "distance", slot: 1, vehicles: ALL, choices: [] }] },
      { id: 177, name: "DO_JUMP", description: "", kind: "mission", vehicles: ALL, hasLocation: false, hasAlt: false,
        params: [{ field: "jumpTo", slot: 1, vehicles: ALL, choices: [] }, { field: "repeat", slot: 2, vehicles: ALL, choices: [] }] },
    ],
  });
  ps.loadMission({ home: null, items: [wp(1), wp(2), wp(3)] }, false, "mission");
});

/** A survey of SQUARE at 50 m spacing and 60 m altitude, put in the mission after row `afterRow` (1-based). */
function addSurvey(afterRow: number) {
  const id = ss.newSurvey(SQUARE);
  ss.updateSurvey(id, { settings: { spacing: 50, alt: 60 } });
  ps.select(items()[afterRow - 1].uid, "mission");
  ss.addSurveyToMission(id);
  return id;
}

describe("a survey in the mission", () => {
  it("goes in after the selected row, and is tied to the rows it made", () => {
    const id = addSurvey(1);
    // 5 lines × 2 waypoints between rows 1 and 2.
    expect(alts()).toEqual([1, ...Array(10).fill(60), 2, 3]);
    expect(ss.linkedRows(survey(id)).rows).toHaveLength(10);
    expect(ps.planStore.get().dirty).toBe(true);
  });

  it("replaces its rows where they are when a setting changes; undo takes both back", () => {
    const id = addSurvey(1);
    ss.updateSurvey(id, { settings: { spacing: 100, camDist: 10 } });
    // 3 lines, the camera on after the first waypoint and off at the end.
    expect(items().map((i) => i.command)).toEqual([16, 16, 206, 16, 16, 16, 16, 16, 206, 16, 16]);
    expect(alts()[0]).toBe(1);
    expect(alts().slice(-2)).toEqual([2, 3]);
    ps.undo("mission");
    expect(alts()).toEqual([1, ...Array(10).fill(60), 2, 3]);
    expect(survey(id).settings.spacing).toBe(50);
    expect(ss.linkedRows(survey(id)).rows).toHaveLength(10);
    ps.redo("mission");
    expect(survey(id).settings.spacing).toBe(100);
    expect(items()).toHaveLength(11);
  });

  it("keeps a DO_JUMP after it pointing at the same row", async () => {
    const { getField, PLANE } = await import("./catalog");
    // Row 4 jumps back to row 3 (alt 3).
    ps.loadMission({ home: null, items: [wp(1), wp(2), wp(3), { ...wp(0), command: 177, param1: 3, x: 0, y: 0, z: 0 }] }, false, "mission");
    const id = addSurvey(1);
    const target = () => getField(items().find((i) => i.command === 177)!, "jumpTo", PLANE);
    expect(target()).toBe(13); // rows 2-11 the survey; alt 3 is row 13
    ss.updateSurvey(id, { settings: { spacing: 100 } });
    expect(target()).toBe(9);
  });

  it("moves its rows with a corner drag: one undo step, waypoints made at the end", () => {
    const id = addSurvey(3);
    const before = items().length;
    ps.checkpoint("mission");
    ss.moveCorner(id, 2, ...pt(400, 200), { record: false, regen: false });
    expect(items()).toHaveLength(before); // not yet
    ss.moveCorner(id, 2, ...pt(400, 400), { record: false, regen: false });
    ss.regenerateSurvey(id, false);
    expect(items().length).toBeGreaterThan(before);
    ps.undo("mission");
    expect(items()).toHaveLength(before);
    expect(survey(id).area[2]).toEqual(SQUARE[2]);
  });

  it("detached, its rows stay as they are when it changes", () => {
    const id = addSurvey(1);
    ss.detachSurvey(id);
    ss.updateSurvey(id, { settings: { spacing: 100 } });
    expect(items()).toHaveLength(13);
    // And it can go in again, as a second block.
    ss.addSurveyToMission(id);
    expect(items()).toHaveLength(19);
  });

  it("deleting it takes its rows away; undo brings both back", () => {
    const id = addSurvey(1);
    ss.removeSurvey(id);
    expect(alts()).toEqual([1, 2, 3]);
    expect(ss.getSurvey(id)).toBeUndefined();
    ps.undo("mission");
    expect(items()).toHaveLength(13);
    expect(ss.linkedRows(survey(id)).rows).toHaveLength(10);
  });

  it("keeps its rows while it has no path, and isn't tied to rows of a mission loaded since", () => {
    const id = addSurvey(1);
    ss.removeCorner(id, 3); // a triangle: still a path
    const n = items().length;
    ss.removeCorner(id, 2); // two corners: no path, rows kept
    expect(items()).toHaveLength(n);
    ps.loadMission({ home: null, items: [wp(1)] }, false, "mission");
    expect(survey(id).uids).toEqual([]);
    expect(ss.getSurveys()).toHaveLength(1);
  });

  it("edits not in the mission yet don't mark it unsaved", () => {
    ps.markSaved("mission");
    const id = ss.newSurvey(SQUARE);
    ss.updateSurvey(id, { settings: { spacing: 80 } });
    expect(ps.planStore.get().dirty).toBe(false);
  });
});

describe("areas to start from", () => {
  it("lists the fence's polygons and the KML overlays' polygons, without a repeated closing point", () => {
    const fence = ss.fenceAreas([
      ...SQUARE.map(([lat, lon]) => ({ ...wp(0), command: 5001, param1: 4, x: lat, y: lon, uid: 0, poly: 7 })),
    ]);
    expect(fence).toHaveLength(1);
    expect(fence[0].area).toHaveLength(4);
    const kml = ss.overlayAreas([{ id: 1, name: "Fields", shapes: [{ type: "polygon", name: "North", outer: [...SQUARE, SQUARE[0]], holes: [] }, { type: "line", name: "", points: [] }] }]);
    expect(kml.map((k) => [k.label, k.area.length])).toEqual([["Fields: North", 4]]);
  });
});
