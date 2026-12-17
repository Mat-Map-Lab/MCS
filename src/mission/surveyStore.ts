// The PLAN screen's surveys: areas covered by a pattern of waypoints (mission/survey.ts). In the
// mission a survey is one block of rows, shown as one row in the table and as its path on the map
// (no marker per waypoint); its rows are made from its area and settings, so a change here makes
// them again where the block is, and rows can go before and after it but not inside it
// (mission/surveyRows.ts). Decompose (on its Mission table row) leaves its rows as plain, editable ones.
// Surveys live in the mission document (PlanState.surveys), so undo / redo takes a survey back
// with its rows, and they are kept with the plan across a restart (mission/planAutosave.ts).
import { getSetting } from "../core/settings";
import { createStore } from "../core/store";
import type { KmlShape } from "../core/types";
import { catalogStore, isPositional } from "./catalog";
import { fenceShapes } from "./fence";
import { type PlanItem, type PlanState, currentFamily, editMission, newPlanItems, newWaypoint, planStore } from "./planStore";
import { type LatLonPair, type Survey, type SurveySettings, defaultSettings, surveyPath } from "./survey";
import { surveyRowItems } from "./surveyRows";

const surveysOf = (s: PlanState = planStore.get()): Survey[] => s.surveys ?? [];
export const getSurveys = () => surveysOf();
export const getSurvey = (id: number | null) => (id === null ? undefined : surveysOf().find((v) => v.id === id));

/** Highest survey id (ids are kept in .mission files as unsigned 32-bit numbers). */
const MAX_ID = 1e9;

// ---------------------------------------------------------------- selection / drawing
/** The survey the editor and map work on (UI only). */
export const surveySelStore = createStore<number | null>(surveysOf()[0]?.id ?? null);
/** The survey new map clicks add corners to (null = the next click starts a new survey). */
export const surveyDrawingStore = createStore<number | null>(null);
/** Select a survey; one whose area was being drawn stops being drawn. */
export const selectSurvey = (id: number | null) => {
  if (surveyDrawingStore.get() !== id) surveyDrawingStore.set(null);
  surveySelStore.set(id);
};
// A survey taken away (delete, undo of its creation) stops being selected / drawn.
planStore.subscribe(() => {
  const ids = new Set(surveysOf().map((v) => v.id));
  if (surveySelStore.get() !== null && !ids.has(surveySelStore.get()!)) surveySelStore.set(surveysOf()[0]?.id ?? null);
  if (surveyDrawingStore.get() !== null && !ids.has(surveyDrawingStore.get()!)) surveyDrawingStore.set(null);
});

// ---------------------------------------------------------------- its rows in the mission
/** The survey's block of rows in the mission, and where it starts (-1: not in the mission). */
export function surveyRows(id: number, items: readonly PlanItem[] = planStore.get().items): { at: number; rows: PlanItem[] } {
  const at = items.findIndex((i) => i.survey === id);
  return { at, rows: at < 0 ? [] : items.filter((i) => i.survey === id) };
}
export const inMission = (id: number, items: readonly PlanItem[] = planStore.get().items) => items.some((i) => i.survey === id);

/** The point flown from just before position `at` of the mission: the waypoint before it, or home. */
function pointBefore(s: PlanState, at: number): LatLonPair | null {
  for (let i = Math.min(at, s.items.length) - 1; i >= 0; i--) {
    const it = s.items[i];
    if (isPositional(it)) return [it.x, it.y];
  }
  return s.home && (s.home.x !== 0 || s.home.y !== 0) ? [s.home.x, s.home.y] : null;
}

/** Where a survey not in the mission would go: after the selected row (after its block, for a
 *  survey's row), else at the end. */
function insertAt(s: PlanState): number {
  const sel = s.items.findIndex((i) => i.uid === s.selected);
  if (sel < 0) return s.items.length;
  const g = s.items[sel].survey;
  let at = sel + 1;
  while (g !== undefined && at < s.items.length && s.items[at].survey === g) at++;
  return at;
}

/** The survey's path as it is flown where it is (in the mission) or would go. */
export function pathOf(v: Survey, s: PlanState = planStore.get()) {
  const { at } = surveyRows(v.id, s.items);
  return surveyPath(v.area, v.settings, pointBefore(s, at >= 0 ? at : insertAt(s)));
}

const replace = (s: PlanState, v: Survey): Survey[] => surveysOf(s).map((x) => (x.id === v.id ? v : x));
const rowMaker = () => ({ family: currentFamily(), waypoint: newWaypoint });

// ---------------------------------------------------------------- edits (each one undo step)
let nextName = 1;
/** The next id, within 1..MAX_ID: past the highest, else the lowest free. */
const newId = () => {
  const ids = new Set(surveysOf().map((v) => v.id));
  const next = Math.max(0, ...ids) + 1;
  if (next <= MAX_ID) return next;
  let id = 1;
  while (ids.has(id)) id++;
  return id;
};

/** A new survey with this area (may be empty: drawn next) and the plan's altitude defaults. */
export function newSurvey(area: LatLonPair[] = [], name?: string): number {
  const id = newId();
  const taken = new Set(surveysOf().map((v) => v.name));
  while (taken.has(`Survey ${nextName}`)) nextName++;
  const v: Survey = {
    id,
    name: name ?? `Survey ${nextName}`,
    area,
    settings: defaultSettings(getSetting("plan.defaultAlt", 100), getSetting("plan.defaultFrame", 3)),
  };
  editMission((s) => ({ surveys: [...surveysOf(s), v] }));
  selectSurvey(id);
  return id;
}

/**
 * Change a survey's name, area or settings. Its rows in the mission follow (made again where its
 * block is). `record` false adds to the last undo step (a drag's later moves, wheel ticks).
 */
export function updateSurvey(id: number, patch: { name?: string; area?: LatLonPair[]; settings?: Partial<SurveySettings> }, opts: { record?: boolean } = {}) {
  editMission((s) => {
    const v = surveysOf(s).find((x) => x.id === id);
    if (!v) return {};
    return {
      surveys: replace(s, {
        ...v,
        ...(patch.name !== undefined ? { name: patch.name } : {}),
        ...(patch.area ? { area: patch.area } : {}),
        settings: { ...v.settings, ...patch.settings },
      }),
    };
  }, opts.record ?? true);
}

/** Put a survey in the mission, as one block: after the selected row, or at the end. Selects it. */
export function addSurveyToMission(id: number) {
  editMission((s) => {
    const v = surveysOf(s).find((x) => x.id === id);
    // Not before the command list is in: the camera commands' distance goes through it.
    if (!v || inMission(id, s.items) || catalogStore.get() === null) return {};
    const at = insertAt(s);
    const made = newPlanItems(surveyRowItems(v, pointBefore(s, at), rowMaker())).map((r) => ({ ...r, survey: id }));
    if (!made.length) return {};
    return {
      items: [...s.items.slice(0, at), ...made, ...s.items.slice(at)],
      selected: made[0].uid,
      selection: made.map((i) => i.uid),
    };
  });
}

/** Turn the survey into plain waypoints and commands, edited one by one like any other rows. The
 *  survey is done with (one undo step brings it back). */
export function convertSurvey(id: number) {
  editMission((s) => {
    if (!surveysOf(s).some((x) => x.id === id)) return {};
    return {
      surveys: surveysOf(s).filter((x) => x.id !== id),
      items: s.items.map((it) => (it.survey === id ? (({ survey: _s, ...rest }) => rest)(it) : it)),
    };
  });
}

/** Delete a survey and its rows in the mission (one undo step). */
export function removeSurvey(id: number) {
  editMission((s) => {
    if (!surveysOf(s).some((x) => x.id === id)) return {};
    const gone = new Set(s.items.filter((i) => i.survey === id).map((i) => i.uid));
    return {
      surveys: surveysOf(s).filter((x) => x.id !== id),
      ...(gone.size
        ? {
            items: s.items.filter((i) => !gone.has(i.uid)),
            selected: s.selected !== null && gone.has(s.selected) ? null : s.selected,
            selection: s.selection.filter((u) => !gone.has(u)),
          }
        : {}),
    };
  });
}

// ---------------------------------------------------------------- the area
const areaOf = (id: number) => getSurvey(id)?.area ?? [];

/** Add a corner (after corner `after`, or at the end). */
export function addCorner(id: number, lat: number, lon: number, after?: number) {
  const a = [...areaOf(id)];
  a.splice(after === undefined ? a.length : after + 1, 0, [lat, lon]);
  updateSurvey(id, { area: a });
}

/** Move corner `i`; a drag records once (`record` on its first move, false after). */
export function moveCorner(id: number, i: number, lat: number, lon: number, opts: { record?: boolean } = {}) {
  const a = [...areaOf(id)];
  if (!a[i]) return;
  a[i] = [lat, lon];
  updateSurvey(id, { area: a }, opts);
}

export function removeCorner(id: number, i: number) {
  const a = areaOf(id).filter((_, k) => k !== i);
  updateSurvey(id, { area: a });
}

// ---------------------------------------------------------------- areas to start from
export interface AreaSource {
  key: string;
  label: string;
  area: LatLonPair[];
}

/** The fence's polygons, as areas a survey can start from. */
export function fenceAreas(items: PlanItem[]): AreaSource[] {
  return fenceShapes(items)
    .polygons.filter((p) => p.vertices.length >= 3)
    .map((p, k) => ({
      key: `fence:${p.key}`,
      label: `Fence ${p.inclusion ? "inclusion" : "exclusion"} polygon ${k + 1} (${p.vertices.length} corners)`,
      area: p.vertices.map((v): LatLonPair => [v.lat, v.lon]),
    }));
}

/** The polygons of the KML overlays, as areas a survey can start from (outer boundary only). */
export function overlayAreas(overlays: { id: number; name: string; shapes: KmlShape[] }[]): AreaSource[] {
  return overlays.flatMap((o) => {
    const polys = o.shapes.filter((s): s is Extract<KmlShape, { type: "polygon" }> => s.type === "polygon");
    return polys.map((p, k) => {
      const area = p.outer.map(([lat, lon]): LatLonPair => [lat, lon]);
      // KML closes a ring by repeating its first point; a survey's last corner joins the first anyway.
      const [f, l] = [area[0], area[area.length - 1]];
      if (area.length > 1 && f[0] === l[0] && f[1] === l[1]) area.pop();
      return { key: `kml:${o.id}:${k}`, label: `${o.name}: ${p.name || `polygon ${k + 1}`}`, area };
    });
  });
}
