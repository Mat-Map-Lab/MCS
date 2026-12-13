// The PLAN screen's surveys: areas covered by a pattern of waypoints (mission/survey.ts). A survey
// stays editable after its waypoints are in the mission: it remembers the rows it made (uids), and
// changing its area or settings replaces those rows where they are, as one undo step. Detach
// leaves the rows as plain waypoints. Surveys live in the mission document (PlanState.surveys),
// so undo / redo takes a survey back with its waypoints; areas and settings are also kept in
// settings, so they survive a restart (no longer tied to rows: the mission isn't kept).
import { getSetting, setSetting } from "../core/settings";
import { createStore } from "../core/store";
import type { KmlShape } from "../core/types";
import { isPositional } from "./catalog";
import { fenceShapes } from "./fence";
import { type PlanItem, type PlanState, currentFamily, editMission, newPlanItems, newWaypoint, planStore } from "./planStore";
import { type LatLonPair, type Survey, type SurveySettings, defaultSettings, surveyItems, surveyPath } from "./survey";

const KEY = "plan.surveys.v1";

const surveysOf = (s: PlanState = planStore.get()): Survey[] => s.surveys ?? [];
export const getSurveys = () => surveysOf();
export const getSurvey = (id: number | null) => (id === null ? undefined : surveysOf().find((v) => v.id === id));

// ---------------------------------------------------------------- saved
/** Kept in settings without their rows (the mission isn't kept across a restart). */
const saved = getSetting<Omit<Survey, "uids">[]>(KEY, []);
if (Array.isArray(saved) && saved.length && !planStore.get().surveys) {
  planStore.set({
    ...planStore.get(),
    surveys: saved.map((v) => ({ ...v, settings: { ...defaultSettings(v.settings?.alt ?? 100, v.settings?.frame ?? 3), ...v.settings }, uids: [] })),
  });
}
let lastSaved = planStore.get().surveys;
planStore.subscribe(() => {
  const now = planStore.get().surveys;
  if (now === lastSaved) return;
  lastSaved = now;
  setSetting(KEY, (now ?? []).map(({ uids: _uids, ...v }) => v));
});

// ---------------------------------------------------------------- selection / drawing
/** The survey the editor and map work on (UI only). */
export const surveySelStore = createStore<number | null>(surveysOf()[0]?.id ?? null);
/** The survey new map clicks add corners to (null = the next click starts a new survey). */
export const surveyDrawingStore = createStore<number | null>(null);
export const selectSurvey = (id: number | null) => surveySelStore.set(id);
// A survey taken away (delete, undo of its creation) stops being selected / drawn.
planStore.subscribe(() => {
  const ids = new Set(surveysOf().map((v) => v.id));
  if (surveySelStore.get() !== null && !ids.has(surveySelStore.get()!)) surveySelStore.set(surveysOf()[0]?.id ?? null);
  if (surveyDrawingStore.get() !== null && !ids.has(surveyDrawingStore.get()!)) surveyDrawingStore.set(null);
});

// ---------------------------------------------------------------- the rows a survey made
/** The survey's rows still in the mission, in list order, and where the first one is. */
export function linkedRows(v: Survey, items: PlanItem[] = planStore.get().items): { at: number; rows: PlanItem[] } {
  if (!v.uids.length) return { at: -1, rows: [] };
  const mine = new Set(v.uids);
  const at = items.findIndex((i) => mine.has(i.uid));
  return { at, rows: items.filter((i) => mine.has(i.uid)) };
}

/** The point flown from just before position `at` of the mission (skipping rows in `skip`):
 *  the waypoint before it, or home. */
function pointBefore(s: PlanState, at: number, skip: Set<number>): LatLonPair | null {
  for (let i = Math.min(at, s.items.length) - 1; i >= 0; i--) {
    const it = s.items[i];
    if (!skip.has(it.uid) && isPositional(it)) return [it.x, it.y];
  }
  return s.home && (s.home.x !== 0 || s.home.y !== 0) ? [s.home.x, s.home.y] : null;
}

/** Where a survey not in the mission would go: after the selected row, else at the end. */
function insertAt(s: PlanState): number {
  const sel = s.items.findIndex((i) => i.uid === s.selected);
  return sel < 0 ? s.items.length : sel + 1;
}

/** The survey's path as it would be flown where it is (in the mission) or would go. */
export function pathOf(v: Survey, s: PlanState = planStore.get()) {
  const { at } = linkedRows(v, s.items);
  return surveyPath(v.area, v.settings, pointBefore(s, at >= 0 ? at : insertAt(s), new Set(v.uids)));
}

const itemsFor = (v: Survey, s: PlanState) => surveyItems(pathOf(v, s).points, v.settings, currentFamily(), newWaypoint);

/** The mission with survey `v`'s rows replaced by what it makes now (where its first row is).
 *  A survey whose rows are all gone (deleted by hand) is no longer tied to any. */
function regenerate(s: PlanState, v: Survey): Pick<PlanState, "items" | "surveys" | "selected" | "selection"> {
  const { at, rows } = linkedRows(v, s.items);
  if (!rows.length) return { items: s.items, surveys: replace(s, { ...v, uids: [] }), selected: s.selected, selection: s.selection };
  const mine = new Set(v.uids);
  const before = s.items.slice(0, at).filter((i) => !mine.has(i.uid));
  const after = s.items.slice(at).filter((i) => !mine.has(i.uid));
  const made = newPlanItems(itemsFor(v, s));
  // No path now (a corner taken away leaving two, a spacing too fine): the rows stay as they
  // were until it has one again; the editor says why.
  if (!made.length) return { items: s.items, surveys: replace(s, v), selected: s.selected, selection: s.selection };
  return {
    items: [...before, ...made, ...after],
    surveys: replace(s, { ...v, uids: made.map((i) => i.uid) }),
    // Rows that were replaced can't stay selected.
    selected: s.selected !== null && mine.has(s.selected) ? null : s.selected,
    selection: s.selection.filter((u) => !mine.has(u)),
  };
}

const replace = (s: PlanState, v: Survey): Survey[] => surveysOf(s).map((x) => (x.id === v.id ? v : x));

// ---------------------------------------------------------------- edits (each one undo step)
let nextName = 1;
const newId = () => Math.max(0, ...surveysOf().map((v) => v.id)) + 1;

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
    uids: [],
  };
  editMission((s) => ({ surveys: [...surveysOf(s), v] }));
  selectSurvey(id);
  return id;
}

/**
 * Change a survey's name, area or settings. Its waypoints in the mission follow (`regen`; a drag
 * passes false until it ends). `record` false adds to the last undo step (a drag's later moves).
 */
export function updateSurvey(id: number, patch: { name?: string; area?: LatLonPair[]; settings?: Partial<SurveySettings> }, opts: { record?: boolean; regen?: boolean } = {}) {
  editMission((s) => {
    const v = surveysOf(s).find((x) => x.id === id);
    if (!v) return {};
    const next: Survey = { ...v, ...(patch.name !== undefined ? { name: patch.name } : {}), ...(patch.area ? { area: patch.area } : {}), settings: { ...v.settings, ...patch.settings } };
    return opts.regen === false ? { surveys: replace(s, next) } : regenerate(s, next);
  }, opts.record ?? true);
}

/** Make the survey's waypoints again from what it is now (the end of a drag). */
export function regenerateSurvey(id: number, record = true) {
  editMission((s) => {
    const v = surveysOf(s).find((x) => x.id === id);
    return v ? regenerate(s, v) : {};
  }, record);
}

/** Put a survey's waypoints in the mission: after the selected row, or at the end. */
export function addSurveyToMission(id: number) {
  editMission((s) => {
    const v = surveysOf(s).find((x) => x.id === id);
    if (!v || linkedRows(v, s.items).rows.length) return {};
    const made = newPlanItems(itemsFor(v, s));
    if (!made.length) return {};
    const at = insertAt(s);
    return {
      items: [...s.items.slice(0, at), ...made, ...s.items.slice(at)],
      surveys: replace(s, { ...v, uids: made.map((i) => i.uid) }),
      selected: made[made.length - 1].uid,
      selection: made.map((i) => i.uid),
    };
  });
}

/** Leave the survey's waypoints in the mission as plain rows: changing the survey no longer touches them. */
export function detachSurvey(id: number) {
  editMission((s) => {
    const v = surveysOf(s).find((x) => x.id === id);
    return v && v.uids.length ? { surveys: replace(s, { ...v, uids: [] }) } : {};
  });
}

/** Delete a survey and the waypoints it made (one undo step). */
export function removeSurvey(id: number) {
  editMission((s) => {
    const v = surveysOf(s).find((x) => x.id === id);
    if (!v) return {};
    const mine = new Set(v.uids);
    return {
      surveys: surveysOf(s).filter((x) => x.id !== id),
      ...(mine.size ? {
        items: s.items.filter((i) => !mine.has(i.uid)),
        selected: s.selected !== null && mine.has(s.selected) ? null : s.selected,
        selection: s.selection.filter((u) => !mine.has(u)),
      } : {}),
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

/** Move corner `i`; a drag records once (`record` on its first move) and makes the waypoints at its end (`regen`). */
export function moveCorner(id: number, i: number, lat: number, lon: number, opts: { record?: boolean; regen?: boolean } = {}) {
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
  return fenceShapes(items).polygons
    .filter((p) => p.vertices.length >= 3)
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
