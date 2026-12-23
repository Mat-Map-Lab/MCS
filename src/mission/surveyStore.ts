// The PLAN screen's surveys: areas covered by a pattern of waypoints (mission/survey.ts). In the
// mission a survey is one block of rows, shown as one row in the table and as its path on the map
// (no marker per waypoint); its rows are made from its area and settings, so a change here makes
// them again where the block is, and rows can go before and after it but not inside it
// (mission/surveyRows.ts). A survey is part of the mission while it exists: it goes in as soon as
// it has a path, and deleting its row deletes it. Decompose (on its Mission table row) leaves its
// rows as plain, editable ones.
// Surveys live in the mission document (PlanState.surveys), so undo / redo takes a survey back
// with its rows, and they are kept with the plan across a restart (mission/planAutosave.ts).
import { t } from "@lingui/core/macro";
import { getSetting } from "../core/settings";
import { createStore } from "../core/store";
import type { KmlShape } from "../core/types";
import { fenceShapes } from "./fence";
import { type PlanItem, type PlanState, editMission, planModeStore, planStore, setPlanMode } from "./planStore";
import {
  type LatLonPair,
  type Survey,
  type SurveyCircle,
  type SurveySettings,
  DEFAULT_CIRCLE_SPACING,
  DEFAULT_RADIUS,
  circleArea,
  defaultSettings,
  radiusTo,
  surveyPath,
} from "./survey";
import { insertAt, pointBefore } from "./surveyRows";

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
/** The next click on the PLAN map or a 3D map's terrain is the center of this circular survey
 *  ("new": of a new one). Null: not picking. Esc on either map cancels. */
export const surveyPickStore = createStore<number | "new" | null>(null);
// One at a time: clicks are corners or a center. Leaving Survey mode ends a pick.
surveyDrawingStore.subscribe(() => surveyDrawingStore.get() !== null && surveyPickStore.set(null));
surveyPickStore.subscribe(() => surveyPickStore.get() !== null && surveyDrawingStore.set(null));
planModeStore.subscribe(() => planModeStore.get() !== "survey" && surveyPickStore.set(null));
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
  const pick = surveyPickStore.get();
  if (typeof pick === "number" && !ids.has(pick)) surveyPickStore.set(null);
  const draft = surveyDraftStore.get();
  if (draft && !ids.has(draft.id)) surveyDraftStore.set(null);
});

// ---------------------------------------------------------------- its rows in the mission
/** The survey's block of rows in the mission, and where it starts (-1: not in the mission). */
export function surveyRows(id: number, items: readonly PlanItem[] = planStore.get().items): { at: number; rows: PlanItem[] } {
  const at = items.findIndex((i) => i.survey === id);
  return { at, rows: at < 0 ? [] : items.filter((i) => i.survey === id) };
}
export const inMission = (id: number, items: readonly PlanItem[] = planStore.get().items) => items.some((i) => i.survey === id);

/** The survey's path as it is flown where it is (in the mission) or would go. */
export function pathOf(v: Survey, s: PlanState = planStore.get()) {
  const { at } = surveyRows(v.id, s.items);
  return surveyPath(v.area, v.settings, pointBefore(s, at >= 0 ? at : insertAt(s)), v.circle);
}

const replace = (s: PlanState, v: Survey): Survey[] => surveysOf(s).map((x) => (x.id === v.id ? v : x));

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
export function newSurvey(area: LatLonPair[] = [], name?: string, extra: { circle?: SurveyCircle; settings?: Partial<SurveySettings> } = {}): number {
  const id = newId();
  const taken = new Set(surveysOf().map((v) => v.name));
  while (taken.has(`Survey ${nextName}`)) nextName++;
  const v: Survey = {
    id,
    name: name ?? `Survey ${nextName}`,
    area,
    ...(extra.circle ? { circle: extra.circle } : {}),
    settings: { ...defaultSettings(getSetting("plan.defaultAlt", 100), getSetting("plan.defaultFrame", 3)), ...extra.settings },
  };
  editMission((s) => ({ surveys: [...surveysOf(s), v] }));
  selectSurvey(id);
  return id;
}

/** A new circular survey round a point (its radius is set in the editor or dragged). It starts as
 *  a sector search, the pattern made for a point; any other can be picked. */
export function newCircleSurvey(lat: number, lon: number): number {
  const circle = { lat, lon, radius: DEFAULT_RADIUS };
  return newSurvey(circleArea(circle), undefined, { circle, settings: { pattern: "sector", spacing: DEFAULT_CIRCLE_SPACING } });
}

/** A pick landed at `lat`, `lon`: the circle picked for moves there, or a new one is made. */
export function placeSurveyCenter(lat: number, lon: number) {
  const target = surveyPickStore.get();
  if (target === null) return;
  surveyPickStore.set(null);
  if (planModeStore.get() !== "survey") setPlanMode("survey");
  if (target === "new") newCircleSurvey(lat, lon);
  else updateSurvey(target, { circle: { lat, lon } });
}

/**
 * Change a survey's name, area, circle or settings. A circle's change makes its area again; it is
 * ignored for an area drawn by its corners. Its rows in the mission follow (made again where its
 * block is). `record` false adds to the last undo step (a drag's later moves, wheel ticks).
 */
export function updateSurvey(
  id: number,
  patch: { name?: string; area?: LatLonPair[]; circle?: Partial<SurveyCircle>; settings?: Partial<SurveySettings> },
  opts: { record?: boolean } = {},
) {
  editMission((s) => {
    const v = surveysOf(s).find((x) => x.id === id);
    if (!v) return {};
    const circle = v.circle && patch.circle ? { ...v.circle, ...patch.circle } : null;
    return {
      surveys: replace(s, {
        ...v,
        ...(patch.name !== undefined ? { name: patch.name } : {}),
        ...(circle ? { circle, area: circleArea(circle) } : patch.area && !v.circle ? { area: patch.area } : {}),
        settings: { ...v.settings, ...patch.settings },
      }),
    };
  }, opts.record ?? true);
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

/** The survey's area with handle `i` (a corner; of a circle: 0 its center, 1 its edge,
 *  `surveyHandles`) at a point; null when it has no such handle. */
function withHandle(v: Survey, i: number, lat: number, lon: number): { area: LatLonPair[]; circle?: SurveyCircle } | null {
  if (v.circle) {
    const circle = { ...v.circle, ...(i === 0 ? { lat, lon } : { radius: radiusTo(v.circle, [lat, lon]) }) };
    return { area: circleArea(circle), circle };
  }
  if (!v.area[i]) return null;
  return { area: v.area.map((p, k): LatLonPair => (k === i ? [lat, lon] : p)) };
}

/** Move a handle; `record` false adds to the last undo step. */
export function moveCorner(id: number, i: number, lat: number, lon: number, opts: { record?: boolean } = {}) {
  const v = getSurvey(id);
  const to = v && withHandle(v, i, lat, lon);
  if (to) updateSurvey(id, to, opts);
}

/** The survey being dragged as it will be when let go, while its path is too long to make the
 *  mission's rows again at every move (null: none). The maps and the editor show it instead of
 *  the one in the plan (`shownSurveys`). */
export const surveyDraftStore = createStore<Survey | null>(null);
/** Most waypoints whose rows follow a drag as it moves: the table, the ground check and the graph
 *  work through the whole mission after each change. */
const LIVE_POINTS = 150;

/** A handle dragged on a map (the caller made the undo step): the mission follows as it moves, or
 *  for a long path when it is let go (`dropHandle`). */
export function dragHandle(id: number, i: number, lat: number, lon: number) {
  const v = getSurvey(id);
  const to = v && withHandle(v, i, lat, lon);
  if (!to) return;
  const next = { ...v, ...to };
  if (surveyDraftStore.get() === null && Math.max(surveyRows(id).rows.length, pathOf(next).points.length) <= LIVE_POINTS)
    updateSurvey(id, to, { record: false });
  else surveyDraftStore.set(next);
}

/** The drag is over: what was dragged goes into the plan. */
export function dropHandle() {
  const d = surveyDraftStore.get();
  surveyDraftStore.set(null);
  if (d) updateSurvey(d.id, d.circle ? { circle: d.circle } : { area: d.area }, { record: false });
}

/** The surveys as they are shown: the one being dragged as it is now. */
export const shownSurveys = (surveys: readonly Survey[], draft: Survey | null = surveyDraftStore.get()): Survey[] =>
  surveys.map((v) => (draft && v.id === draft.id ? draft : v));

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
    .map((p, k) => {
      const number = k + 1;
      const corners = p.vertices.length;
      return {
        key: `fence:${p.key}`,
        label: p.inclusion ? t`Fence inclusion polygon ${number} (${corners} corners)` : t`Fence exclusion polygon ${number} (${corners} corners)`,
        area: p.vertices.map((v): LatLonPair => [v.lat, v.lon]),
      };
    });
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
      const number = k + 1;
      return { key: `kml:${o.id}:${k}`, label: `${o.name}: ${p.name || t`polygon ${number}`}`, area };
    });
  });
}
