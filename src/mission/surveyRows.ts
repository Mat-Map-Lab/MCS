// A survey in the mission is one block of rows (a group node in the table): its waypoints and
// camera commands, made from its area and settings, never edited one by one. Each row carries the
// survey's id (`survey`, UI only like `poly`). After every mission edit `normalizeSurveyRows`
// keeps each block whole and as its survey makes it: rows inserted inside a block go after it,
// a block reordered or partly deleted is made again, and a survey whose settings changed (or
// whose block now comes after another waypoint, for a start "nearest the waypoint before it")
// gets its new rows where the block is. Row uids are kept in order, so selection and DO_JUMP
// targets follow. No store: planStore runs it inside each edit (the same undo step).
import type { MissionItem } from "../core/types";
import { type Family, catalogStore, isPositional } from "./catalog";
import type { PlanItem } from "./planStore";
import { type LatLonPair, type Survey, surveyItems, surveyPath } from "./survey";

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
  const items = surveyItems(surveyPath(v.area, v.settings, from).points, v.settings, mk.family, mk.waypoint);
  made.set(v, { key, items });
  return items;
}

const sameItem = (a: MissionItem, b: MissionItem) =>
  a.command === b.command && a.frame === b.frame && a.x === b.x && a.y === b.y && a.z === b.z &&
  a.param1 === b.param1 && a.param2 === b.param2 && a.param3 === b.param3 && a.param4 === b.param4 && a.autocontinue === b.autocontinue;

/** Home as the first point flown from, when it is on the map. */
const homePoint = (home: MissionItem | null): LatLonPair | null => (home && (home.x !== 0 || home.y !== 0) ? [home.x, home.y] : null);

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
