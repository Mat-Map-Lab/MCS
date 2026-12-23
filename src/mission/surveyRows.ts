// A survey in the mission is one block of rows (a group node in the table): its waypoints and
// camera commands, made from its area and settings, never edited one by one. Each row carries the
// survey's id (`survey`, UI only like `poly`). After every mission edit `normalizeSurveyRows`
// keeps each block whole and as its survey makes it: rows inserted inside a block go after it,
// a block reordered or partly deleted is made again, and a survey whose settings changed (or
// whose block now comes after another waypoint, for a start "nearest the waypoint before it")
// gets its new rows where the block is. Row uids are kept in order, so selection and DO_JUMP
// targets follow. A survey is part of the mission while it exists (`surveysInMission`): it goes in
// as soon as it has a path, and goes when its rows are deleted. No store: planStore runs both
// inside each edit (the same undo step).
import type { MissionItem } from "../core/types";
import { type Family, catalogStore, isPositional } from "./catalog";
import type { PlanItem, PlanState } from "./planStore";
import { distanceM } from "../core/fields";
import { type LatLonPair, type Survey, type SurveyStart, isGrid, surveyItems, surveyPath } from "./survey";

/** What the rows of one survey are made with: a waypoint with the plan's creation defaults, and
 *  a new row (normalized, with a new uid) for an item. */
export interface RowMaker {
  family: Family;
  waypoint: (lat: number, lon: number) => MissionItem;
  row: (it: MissionItem, uid?: number) => PlanItem;
}

/** The survey's rows as last made, by what they were made from (the point flown from before it
 *  and the vehicle family): a survey not changed and not moved isn't made again on every edit. */
const made = new WeakMap<Survey, { key: string; items: MissionItem[] }>();

/** The mission items survey `v` makes when flown from `from` (empty: no path, see surveyPath). */
export function surveyRowItems(v: Survey, from: LatLonPair | null, mk: Pick<RowMaker, "family" | "waypoint">): MissionItem[] {
  // Camera commands take their distance through the command list: rows made before it is loaded
  // aren't kept once it is (planStore doesn't add a survey to the mission before it is).
  const key = `${from?.join(",") ?? ""}|${mk.family}|${catalogStore.get() !== null}`;
  const hit = made.get(v);
  if (hit && hit.key === key) return hit.items;
  const items = surveyItems(surveyPath(v.area, v.settings, from, v.circle).points, v.settings, mk.family, mk.waypoint);
  made.set(v, { key, items });
  return items;
}

const sameItem = (a: MissionItem, b: MissionItem) =>
  a.command === b.command &&
  a.frame === b.frame &&
  a.x === b.x &&
  a.y === b.y &&
  a.z === b.z &&
  a.param1 === b.param1 &&
  a.param2 === b.param2 &&
  a.param3 === b.param3 &&
  a.param4 === b.param4 &&
  a.autocontinue === b.autocontinue;

/** Home as the first point flown from, when it is on the map. */
const homePoint = (home: MissionItem | null): LatLonPair | null => (home && (home.x !== 0 || home.y !== 0) ? [home.x, home.y] : null);

/** The point flown from just before position `at` of the mission: the waypoint before it, or home. */
export function pointBefore(s: Pick<PlanState, "home" | "items">, at: number): LatLonPair | null {
  for (let i = Math.min(at, s.items.length) - 1; i >= 0; i--) {
    const it = s.items[i];
    if (isPositional(it)) return [it.x, it.y];
  }
  return homePoint(s.home);
}

/** Where a survey not in the mission goes: after the selected row (after its block, for a
 *  survey's row), else at the end. */
export function insertAt(s: Pick<PlanState, "items" | "selected">): number {
  const sel = s.items.findIndex((i) => i.uid === s.selected);
  if (sel < 0) return s.items.length;
  const g = s.items[sel].survey;
  let at = sel + 1;
  while (g !== undefined && at < s.items.length && s.items[at].survey === g) at++;
  return at;
}

/**
 * Every survey as part of the mission, after an edit from `prev` to `next`: a survey whose rows
 * the edit took away (deleted, cleared) is deleted with them, and one not in the mission that has
 * a path now goes in (after the selected row, else at the end), selected. Not before the command
 * list is in: the camera commands' distance goes through it. Returns `{}` when nothing changes.
 */
export function surveysInMission(prev: PlanState, next: PlanState, mk: RowMaker): Partial<PlanState> {
  if (!prev.surveys?.length && !next.surveys?.length) return {};
  const ids = (items: readonly PlanItem[]) => new Set(items.flatMap((i) => (i.survey === undefined ? [] : [i.survey])));
  const had = ids(prev.items);
  const has = ids(next.items);
  const out: Partial<PlanState> = {};
  let surveys = next.surveys ?? [];
  const gone = surveys.filter((v) => had.has(v.id) && !has.has(v.id));
  if (gone.length) {
    surveys = surveys.filter((v) => !gone.includes(v));
    out.surveys = surveys.length ? surveys : undefined;
  }
  if (catalogStore.get() === null) return out;
  let items = next.items;
  for (const v of surveys) {
    if (has.has(v.id)) continue;
    const at = insertAt({ items, selected: out.selected ?? next.selected });
    const made = surveyRowItems(v, pointBefore({ home: next.home, items }, at), mk).map((w) => ({ ...mk.row(w), survey: v.id }));
    if (!made.length) continue;
    items = [...items.slice(0, at), ...made, ...items.slice(at)];
    out.items = items;
    out.selected = made[0].uid;
    out.selection = made.map((i) => i.uid);
  }
  return out;
}

/** The rows of each survey in the mission, in list order. */
export function surveyBlocks(items: readonly PlanItem[]): Map<number, PlanItem[]> {
  const out = new Map<number, PlanItem[]>();
  for (const it of items) if (it.survey !== undefined) (out.get(it.survey) ?? out.set(it.survey, []).get(it.survey)!).push(it);
  return out;
}

/**
 * The mission's items with every survey block whole, in place (where its first row is) and as its
 * survey makes it now. Rows of a survey that no longer exists become plain rows. A survey with no
 * path (fewer than 3 corners, too many waypoints) keeps the rows it has. Returns `items` itself
 * when nothing changes.
 */
export function normalizeSurveyRows(home: MissionItem | null, items: PlanItem[], surveys: readonly Survey[] | undefined, mk: RowMaker): PlanItem[] {
  if (!items.some((it) => it.survey !== undefined)) return items;
  const byId = new Map((surveys ?? []).map((v) => [v.id, v]));
  const blocks = surveyBlocks(items);
  const out: PlanItem[] = [];
  const placed = new Set<number>();
  let from = homePoint(home);
  const flown = (it: MissionItem) => {
    if (isPositional(it)) from = [it.x, it.y];
  };
  for (const it of items) {
    const v = it.survey === undefined ? undefined : byId.get(it.survey);
    if (!v) {
      const plain = it.survey === undefined ? it : (({ survey: _s, ...rest }) => rest)(it);
      out.push(plain);
      flown(plain);
      continue;
    }
    if (placed.has(v.id)) continue;
    placed.add(v.id);
    const old = blocks.get(v.id)!;
    // No path now (fewer than 3 corners, too many waypoints): its last waypoints stay where they
    // are, with the altitude, frame and camera it has now.
    const kept = old.filter(isPositional).map((r): LatLonPair => [r.x, r.y]);
    const made = surveyRowItems(v, from, mk);
    const want = made.length ? made : kept.length ? surveyItems(kept, v.settings, mk.family, mk.waypoint) : [];
    const rows = !want.length ? old : want.map((w, k) => (old[k] && sameItem(old[k], w) ? old[k] : { ...mk.row(w, old[k]?.uid), survey: v.id }));
    for (const r of rows) {
      out.push(r);
      flown(r);
    }
  }
  return out.length === items.length && out.every((it, i) => it === items[i]) ? items : out;
}

/** `uids` with every survey block they touch taken whole (a survey is selected, moved and
 *  deleted as one row). */
export function withWholeBlocks(items: readonly PlanItem[], uids: readonly number[]): number[] {
  const pick = new Set(uids);
  const groups = new Set<number>();
  for (const it of items) if (it.survey !== undefined && pick.has(it.uid)) groups.add(it.survey);
  if (!groups.size) return [...uids];
  for (const it of items) if (it.survey !== undefined && groups.has(it.survey)) pick.add(it.uid);
  return items.filter((it) => pick.has(it.uid)).map((it) => it.uid);
}

/** One way to fly survey `v` for the shortest route (mission/route.ts): where it is entered and
 *  left, the length flown inside it, and the start corner that flies it that way (null: rings and
 *  spirals, which join where they are nearest the point before, and a sector search, which starts
 *  at its center). */
export interface SurveyWay {
  entry: { lat: number; lon: number };
  exit: { lat: number; lon: number };
  length: number;
  start: SurveyStart | null;
}

/** Most ways tried for rings (entries spread around the outer ring). */
const RING_WAYS = 8;
const ways = new WeakMap<Survey, SurveyWay[]>();

/** The ways survey `v` can be flown: lines, crosshatch and zigzag from each start corner (only the
 *  one set, when one is), rings entered at up to RING_WAYS corners of the first ring, a spiral from near as many corners
 *  of the area, a sector search its one way. Empty: no path. */
export function surveyWays(v: Survey): SurveyWay[] {
  const hit = ways.get(v);
  if (hit) return hit;
  const way = (points: LatLonPair[], start: SurveyStart | null): SurveyWay | null => {
    if (!points.length) return null;
    let length = 0;
    for (let i = 1; i < points.length; i++) length += distanceM(points[i - 1][0], points[i - 1][1], points[i][0], points[i][1]);
    const [a, b] = [points[0], points[points.length - 1]];
    return { entry: { lat: a[0], lon: a[1] }, exit: { lat: b[0], lon: b[1] }, length, start };
  };
  const s = v.settings;
  let out: (SurveyWay | null)[];
  if (s.pattern === "concentric") {
    const pts = surveyPath(v.area, s, null, v.circle).points;
    // The first ring: up to where it closes.
    const end = pts.findIndex((p, i) => i > 0 && p[0] === pts[0][0] && p[1] === pts[0][1]);
    const ring = pts.slice(0, end > 0 ? end : pts.length);
    const step = Math.max(1, ring.length / RING_WAYS);
    out = [];
    for (let k = 0; k < ring.length && out.length < RING_WAYS; k += step) out.push(way(surveyPath(v.area, s, ring[Math.floor(k)], v.circle).points, null));
  } else if (s.pattern === "spiral") {
    const step = Math.max(1, v.area.length / RING_WAYS);
    out = [];
    for (let k = 0; k < v.area.length && out.length < RING_WAYS; k += step) out.push(way(surveyPath(v.area, s, v.area[Math.floor(k)], v.circle).points, null));
  } else if (!isGrid(s.pattern)) {
    out = [way(surveyPath(v.area, s, null, v.circle).points, null)];
  } else {
    const starts: SurveyStart[] = s.start === "auto" ? [0, 1, 2, 3] : [s.start];
    out = starts.map((c) => way(surveyPath(v.area, { ...s, start: c }, null, v.circle).points, c));
  }
  const list = out.filter((w): w is SurveyWay => w !== null);
  ways.set(v, list);
  return list;
}
