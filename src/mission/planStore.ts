// What is being edited on the PLAN screen (and the DATA screen's Waypoints tab): three separate
// documents, one per vehicle list (mission, geofence, rally points), each with its own items,
// selection, unsaved flag and undo history. The "plan mode" picks which one the table and map
// edit; every action works on the active document unless given a kind.
import { plural, t } from "@lingui/core/macro";
import { api } from "../core/api";
import { getSetting, setSetting, useSetting } from "../core/settings";
import { createStore, useStore, useStoreValue } from "../core/store";
import { type ToastSeverity, toast } from "../shell/toast";
import { vehicleStore } from "../core/telemetry";
import type { MapOverlay, Mission, MissionItem, MissionKind, Runway, RunwayApproach } from "../core/types";
import { distanceM } from "../core/fields";
import { type Family, PLANE, commandDef, familyOf, getField, isPositional, setField } from "./catalog";
import { type GlidePath, type LegAttr, type LockAttr, type SolveEdit, type SolvePoint, type SolveResult, altOffsets, solve } from "./constraints";
import { FRAME_ABS, FRAME_REL, FRAME_TERRAIN } from "./geo";
import { wrapLon } from "./greatCircle";
import { type RunwayEnd, aimAlong, aimPoint, alongRunway, approachOf, endAt, onCenterline, runwayHeading, runwayLength, withApproach } from "./runwayGeo";
import { overlayStore } from "./overlays";
import { type LatLon, type Stop, shortestStops } from "./route";
import type { Survey } from "./survey";
import { type RowMaker, normalizeSurveyRows, surveyJumps, surveysInMission, surveyWays, withWholeBlocks } from "./surveyRows";
import { ASSUMED_PARAMS, loiterRadiusFlown, paramRadius } from "./fallbacks";
import { type EntryMaker, isMadeRow, normalizeEntries, takesTangentEntry, withEntries } from "./tangentEntry";
import { autopilotParamValue, paramStore, singleParamStore } from "../vehicle/paramStore";

export interface PlanItem extends MissionItem {
  /** Stable id for the UI (not sent anywhere). */
  uid: number;
  /** Fence polygons: the polygon this vertex belongs to (UI only; on the vehicle a polygon is
   *  a run of vertices whose P1 is the vertex count, which `normalizeFence` keeps right). */
  poly?: number;
  /** Mission: what is locked on this row (editor state: kept in .mission files, never sent or
   *  in .waypoints files). See mission/constraints.ts for what each means. */
  locks?: LockAttr[];
  /** Mission: the survey this row belongs to (kept in .mission files, never sent): its block of
   *  rows is made from the survey's settings and shown as one row (mission/surveyRows.ts). */
  survey?: number;
  /** Mission: the runway whose approach (extended centerline) this row is held on: a lock like
   *  `locks` (kept in .mission files, never sent). */
  runway?: number;
  /** Mission: a loiter flown into on a tangent; the editor keeps its `entryPoint` waypoint as the
   *  row before it (kept in .mission files, never sent: mission/tangentEntry.ts). */
  tangentEntry?: boolean;
  /** Mission: the waypoint the editor makes and keeps for the tangent-entry loiter after it. */
  entryPoint?: boolean;
}

/** Home, with the locks of its row (its bearing and climb angle to the first waypoint). */
export type PlanHome = MissionItem & { locks?: LockAttr[] };

export interface PlanState {
  /** Home: only the mission document has one. */
  home: PlanHome | null;
  items: PlanItem[];
  /** The row last clicked: new items go after it, and Shift+click selects the range from it. */
  selected: number | null;
  /** Every selected row (uids; includes `selected`). May name rows an undo took away: read it
   *  through `selectedUids`, which drops them and gives list order. */
  selection: number[];
  /** Changed since last load/save/upload. */
  dirty: boolean;
  /** Mission only: the survey areas and their settings (mission/surveyStore.ts); the rows a
   *  survey made carry its id. Kept with the items so undo / redo takes a survey and its
   *  waypoints back together. */
  surveys?: Survey[];
  /** Mission only: the runways (mission/runways.ts), with the items so undo / redo takes a
   *  runway and the waypoints held on its approach back together. Never sent. */
  runways?: Runway[];
}

export const KINDS: { id: MissionKind; label: string; noun: string }[] = [
  {
    id: "mission",
    get label() {
      return t({ message: "Command", context: "plan list: the mission (its commands)" });
    },
    get noun() {
      return t({ message: "mission", context: "plan list, in a sentence" });
    },
  },
  {
    id: "fence",
    get label() {
      return t({ message: "Fence", context: "plan list: the geofence" });
    },
    get noun() {
      return t({ message: "fence", context: "plan list, in a sentence" });
    },
  },
  {
    id: "rally",
    get label() {
      return t({ message: "Rally", context: "plan list: the rally points" });
    },
    get noun() {
      return t({ message: "rally points", context: "plan list, in a sentence" });
    },
  },
];
export const kindNoun = (k: MissionKind) => KINDS.find((x) => x.id === k)!.noun;

let nextUid = 1;
let nextPoly = 1;
const withUid = (it: MissionItem): PlanItem => ({ ...normalize(it), uid: nextUid++ });

/** Frames whose x/y are latitude/longitude (same list as `is_global` in mission.rs). */
const GLOBAL_FRAMES = new Set([0, 3, 5, 6, 10, 11]);

/**
 * Keep longitude in -180..180. Clicking a repeated copy of the world on the map gives e.g. 218,
 * which would overflow MAVLink's 1e7-scaled int32 on upload.
 */
function normalize<T extends MissionItem>(it: T): T {
  if (!GLOBAL_FRAMES.has(it.frame) || !isPositional(it)) return it;
  const y = wrapLon(it.y);
  return y === it.y ? it : { ...it, y };
}

// ---------------------------------------------------------------- documents
/** Selection of just `uid` (or nothing). */
const one = (uid: number | null): Pick<PlanState, "selected" | "selection"> => ({ selected: uid, selection: uid === null ? [] : [uid] });
/** Name and notes of the plan (a .mission file's; nothing edits them yet). */
export const planMetaStore = createStore({ name: "", notes: "" });
/** What a whole plan holds beside its lists: kept with the mission's undo step when a plan file
 *  replaces it all, so undo brings back the plan as it was. */
interface WholePlan {
  overlays: MapOverlay[];
  meta: { name: string; notes: string };
}
const wholePlan = (): WholePlan => ({ overlays: overlayStore.get(), meta: planMetaStore.get() });
const putWholePlan = (w: WholePlan) => {
  overlayStore.set(w.overlays);
  planMetaStore.set(w.meta);
};
interface Snapshot {
  home: PlanHome | null;
  items: PlanItem[];
  surveys?: Survey[];
  runways?: Runway[];
  whole?: WholePlan;
  /** The vehicle type planned for, when the step changed it (setManualFamily). */
  family?: Family;
}
const snapshot = (s: PlanState): Snapshot => ({ home: s.home, items: s.items, surveys: s.surveys, runways: s.runways });
interface Doc {
  store: ReturnType<typeof createStore<PlanState>>;
  past: Snapshot[];
  future: Snapshot[];
}
const makeDoc = (): Doc => ({
  store: createStore<PlanState>({ home: null, items: [], ...one(null), dirty: false }),
  past: [],
  future: [],
});
const docs: Record<MissionKind, Doc> = { mission: makeDoc(), fence: makeDoc(), rally: makeDoc() };

/** The mission document (also holds home). */
export const planStore = docs.mission.store;
export const fenceStore = docs.fence.store;
export const rallyStore = docs.rally.store;
export const docStore = (kind: MissionKind) => docs[kind].store;

// ---------------------------------------------------------------- mode
/** What the PLAN table and map show: one of the vehicle lists, the map overlays (KML lines
 *  shown for reference; not a vehicle list, see mission/overlays.ts), the survey areas (they
 *  make mission waypoints: survey mode edits the mission, see mission/surveyStore.ts), the
 *  runways (kept with the mission, whose waypoints they hold: mission/runways.ts), or the
 *  ground stations (Antenna LOS; not a vehicle list, see mission/gcs.ts). */
export type PlanMode = MissionKind | "overlay" | "survey" | "runway" | "gcs";
/** Modes that edit no vehicle list. */
export const editsNoList = (mode: PlanMode): mode is "overlay" | "gcs" => mode === "overlay" || mode === "gcs";
const MODE_KEY = "plan.mode";
const savedMode = getSetting<PlanMode>(MODE_KEY, "mission");
/** The vehicle list a mode edits: Survey and Runway edit the mission; Overlay and GCS none (null). */
const listOf = (mode: PlanMode): MissionKind | null =>
  editsNoList(mode) ? null : mode === "survey" || mode === "runway" ? "mission" : docs[mode] ? mode : null;
/** Which document the table and map edit. Shared by PLAN and DATA, and remembered. */
export const planModeStore = createStore<PlanMode>(editsNoList(savedMode) || listOf(savedMode) ? savedMode : "mission");
/** The list actions work on: the mode's list, or in Overlay / GCS mode the list last edited. */
let lastList: MissionKind = listOf(savedMode) ?? "mission";
const active = (): MissionKind => lastList;
export const usePlanMode = () => useStore(planModeStore);
/** The vehicle list being edited, or null in Overlay / GCS mode. */
export const editingKind = (): MissionKind | null => (editsNoList(planModeStore.get()) ? null : lastList);

export function setPlanMode(mode: PlanMode) {
  if (mode === planModeStore.get()) return;
  setSetting(MODE_KEY, mode);
  lastList = listOf(mode) ?? lastList;
  planModeStore.set(mode);
  syncActive();
  syncHistory();
}

/** "Fit the plan map to what is being edited" requests (e.g. after a file is loaded): the PLAN
 *  map subscribes and zooms as its Fit button does. */
export const planFitStore = createStore(0);
export const requestPlanFit = () => planFitStore.set(planFitStore.get() + 1);

/** Mirror of the active document, for views that show whichever one is being edited. */
export const activePlanStore = createStore<PlanState>(docs[active()].store.get());
const syncActive = () => activePlanStore.set(docs[active()].store.get());
for (const k of Object.keys(docs) as MissionKind[]) {
  docs[k].store.subscribe(() => {
    if (k === active()) syncActive();
  });
}

// ---------------------------------------------------------------- undo / redo
const HISTORY = 200;
/** Undo/redo availability for the active document. */
export const historyStore = createStore({ canUndo: false, canRedo: false });
const syncHistory = () => {
  const d = docs[active()];
  historyStore.set({ canUndo: d.past.length > 0, canRedo: d.future.length > 0 });
};

/** Save the current state for undo (call before a change; drags call it once at drag start).
 *  `whole`: the overlays, name and notes too (a plan file replacing them); `family`: the vehicle type
 *  planned for, before a change of it. */
export function checkpoint(kind: MissionKind = active(), whole = false, family?: Family) {
  const d = docs[kind];
  const s = d.store.get();
  d.past.push({ ...snapshot(s), ...(whole ? { whole: wholePlan() } : {}), ...(family === undefined ? {} : { family }) });
  if (d.past.length > HISTORY) d.past.shift();
  d.future.length = 0;
  syncHistory();
}

const LOITER_TURNS = 18;
const planeParam = (name: string) => autopilotParamValue(name) ?? ASSUMED_PARAMS[name];

/** The radius a plane loiters at by its own WP_LOITER_RAD (ArduPlane's default until it is read), m. */
export const planeLoiterRadius = () => Math.abs(paramRadius(LOITER_TURNS, "radius", PLANE, 0, planeParam) ?? ASSUMED_PARAMS.WP_LOITER_RAD);

/** How survey rows are made: the plan's waypoint defaults, the vehicle family and a plane's own
 *  loiter radius (ArduPlane's default until the vehicle's is read) as they are now. */
const rowMaker = (): RowMaker => ({
  family: currentFamily(),
  waypoint: newWaypoint,
  row: (it, uid) => ({ ...normalize(it), uid: uid ?? nextUid++ }),
  loiterRadius: planeLoiterRadius(),
});

/** How tangent entries are made: as survey rows, with the loiter radius the plane flies (its
 *  WP_LOITER_RAD for a radius of 0 or ±1 and every LOITER_TIME: fallbacks.ts; ArduPlane's default
 *  until the vehicle's is read). */
const entryMaker = (): EntryMaker => {
  const family = currentFamily();
  return {
    ...rowMaker(),
    radius: (it) => {
      const value = getField(it, "radius", family) ?? 0;
      const own = it.command === LOITER_TURNS && family === PLANE ? Math.sign(value) * loiterRadiusFlown(Math.abs(value)) : value;
      return paramRadius(it.command, "radius", family, value, planeParam) ?? own;
    },
  };
};

/** Every change goes through here: fence polygons are kept consistent (vertex counts), every
 *  survey is in the mission (in when it has a path, deleted with its rows), and each survey's
 *  block of mission rows whole and as its survey makes it (mission/surveyRows.ts). */
function apply(kind: MissionKind, change: (s: PlanState) => Partial<PlanState>, record = true) {
  if (record) checkpoint(kind);
  const store = docs[kind].store;
  const s = store.get();
  const next = { ...s, ...change(s), dirty: true };
  if (kind === "fence" && next.items !== s.items) next.items = normalizeFence(next.items);
  if (kind === "mission" && (next.items !== s.items || next.home !== s.home || next.surveys !== s.surveys)) {
    const sync = surveysInMission(s, next, rowMaker());
    // A survey put in moves the rows after it: DO_JUMPs follow them.
    if (sync.items) sync.items = keepJumpTargets(next.items, sync.items);
    Object.assign(next, sync);
    next.items = missionRows(next.home, next.items, next.surveys);
  }
  store.set(next);
}

/** The mission's rows as an edit leaves them: each survey's block whole and made from its
 *  settings (DO_JUMPs following the rows it moves), and the locks that can't hold dropped. */
function missionRows(home: PlanHome | null, items: PlanItem[], surveys: Survey[] | undefined): PlanItem[] {
  madeFor = { family: currentFamily(), radius: planeParam("WP_LOITER_RAD") };
  const made = normalizeEntries(home, normalizeSurveyRows(home, items, surveys, rowMaker()), entryMaker());
  // A block made again or put back together moves the rows after it: DO_JUMPs follow them; a
  // survey's own DO_JUMP goes back to its block's first row.
  const out = surveyJumps(made !== items ? keepJumpTargets(items, made) : items, currentFamily());
  return dropTerrainAngleLocks(home, dropSurveyLegLocks(dropRunwayTies(out)));
}

/** `it` held on runway `id`'s approach, or on none. */
export function withRunway<T extends PlanItem>(it: T, id: number | undefined): T {
  if (id !== undefined) return { ...it, runway: id };
  const { runway: _r, ...rest } = it;
  return rest as T;
}
/** A row with no position, or made by the editor (a survey's, a tangent entry's), isn't held on an approach. */
const dropRunwayTies = (items: PlanItem[]) =>
  items.some((it) => it.runway !== undefined && !canHold(it))
    ? items.map((it) => (it.runway !== undefined && !canHold(it) ? withRunway(it, undefined) : it))
    : items;
/** Whether a mission row can be held on a runway's approach. */
export const canHold = (it: PlanItem) => !isMadeRow(it) && isPositional(it);
/** A landing: LAND, VTOL_LAND. Held on a runway, it goes to the aim point there. */
const isLand = (it: Pick<PlanItem, "command">) => it.command === 21 || it.command === 85;
/** The runway end whose approach held row `it` is on: the nearer one; for a landing, whose aim point
 *  may be anywhere on the runway, the one it is flown to from the waypoint before it. */
export function heldEnd(r: Runway, items: readonly PlanItem[], it: PlanItem): RunwayEnd {
  const from = isLand(it)
    ? items
        .slice(
          0,
          items.findIndex((x) => x.uid === it.uid),
        )
        .filter((x) => isPositional(x) && !isLand(x))
        .at(-1)
    : undefined;
  const { x, y } = from ?? it;
  return endAt(r, x, y);
}

const LEG_LOCKS: readonly LockAttr[] = ["dist", "bearing", "aoc"];

/** The leg to item `i` starts or ends at a survey's waypoint (mission/surveyRows.ts). */
export function legTouchesSurvey(items: readonly PlanItem[], i: number): boolean {
  if (items[i] && isMadeRow(items[i])) return true;
  for (let k = i - 1; k >= 0; k--) if (isPositional(items[k])) return isMadeRow(items[k]);
  return false;
}

/** Survey rows take no locks, and neither do the legs into and out of a survey: a change to the
 *  survey (or what it is flown from) makes its waypoints again without solving round them. Any
 *  that an edit leaves there are removed, with a note. */
function dropSurveyLegLocks(items: PlanItem[]): PlanItem[] {
  const dropped: number[] = [];
  const out = items.map((it, i) => {
    if (!it.locks?.length || !isPositional(it)) return it;
    const keep = isMadeRow(it) ? [] : legTouchesSurvey(items, i) ? it.locks.filter((a) => !LEG_LOCKS.includes(a)) : it.locks;
    if (keep.length === it.locks.length) return it;
    dropped.push(i + 1);
    return { ...it, locks: keep.length ? keep : undefined };
  });
  if (!dropped.length) return items;
  const rows = dropped.join(", ");
  note(
    plural(dropped.length, {
      one: `A survey's waypoints are made from its settings, so the legs into and out of it can't be locked: unlocked row ${rows}.`,
      other: `A survey's waypoints are made from its settings, so the legs into and out of it can't be locked: unlocked rows ${rows}.`,
    }),
    "info",
  );
  return out;
}

/** Home as the vehicle reports it, filled into a plan that has none (vehicleMission.ts): not an
 *  edit (no undo step, the mission isn't marked changed), but surveys flown from home follow it. */
export function adoptVehicleHome(lat: number, lon: number, alt: number) {
  const s = docs.mission.store.get();
  const base = s.home ?? blank(16, 0, 0, 0, 0);
  const home = { ...base, x: lat, y: wrapLon(lon), z: alt };
  docs.mission.store.set({ ...s, home, items: missionRows(home, s.items, s.surveys) });
}

/** The vehicle and the loiter radius the mission's made rows (surveys, tangent entries) are for;
 *  null: not known (a plan from a file, an undo step). */
let madeFor: { family: Family; radius: number | undefined } | null = null;

/** The connected vehicle's type, or a plane's own loiter radius, read or changed: the rows made with
 *  them are made again, or the old one's places would be written to the vehicle. Not an edit (no undo
 *  step), but the mission is no longer the one saved or written. A lost link changes nothing. */
function followVehicle() {
  const v = vehicleStore.get();
  const known = v ? familyOf(v.firmware) : null;
  const radius = autopilotParamValue("WP_LOITER_RAD");
  const family = known ?? madeFor?.family ?? currentFamily();
  if (family === PLANE ? radius === undefined && (!madeFor || madeFor.family === PLANE) : !known) return;
  if (madeFor?.family === family && (family !== PLANE || radius === madeFor.radius)) return;
  const s = docs.mission.store.get();
  madeFor = { family, radius: planeParam("WP_LOITER_RAD") };
  if (!s.items.some((it) => it.tangentEntry) && !s.surveys?.length) return;
  const items = missionRows(s.home, s.items, s.surveys);
  const same = items.length === s.items.length && items.every((it, i) => it === s.items[i]);
  if (!same) docs.mission.store.set({ ...s, items, dirty: true });
}
paramStore.subscribe(followVehicle);
singleParamStore.subscribe(followVehicle);
vehicleStore.subscribe(followVehicle);

const terrainAngleNote = () => t`A leg with a Terrain end follows the ground, so its climb angle can't be set or locked.`;

/** A climb-angle lock on a leg with a Terrain end can't be held (constraints.ts `altOffsets`): when
 *  an edit makes one (a frame changed, rows reordered), it is removed, with a note. */
function dropTerrainAngleLocks(home: MissionItem | null, items: PlanItem[]): PlanItem[] {
  let prevFrame: number | null = homeOnMap(home) ? 0 : null;
  const dropped: number[] = [];
  const out = items.map((it, i) => {
    if (!isPositional(it)) return it;
    const terrain = prevFrame !== null && (prevFrame === FRAME_TERRAIN || it.frame === FRAME_TERRAIN);
    prevFrame = it.frame;
    if (!terrain || !locksOf(it).includes("aoc")) return it;
    dropped.push(i + 1);
    const locks = locksOf(it).filter((a) => a !== "aoc");
    return { ...it, locks: locks.length ? locks : undefined };
  });
  if (!dropped.length) return items;
  const rows = dropped.join(", ");
  note(
    plural(dropped.length, {
      one: `A leg with a Terrain end follows the ground, so its climb angle can't be set or locked: unlocked the climb angle on row ${rows}.`,
      other: `A leg with a Terrain end follows the ground, so its climb angle can't be set or locked: unlocked the climb angle on rows ${rows}.`,
    }),
    "info",
  );
  return out;
}

/** Bumped when a list's history jumps (undo, redo, a load), so an edit in progress that keeps
 *  adding to one undo step (mouse-wheel ticks) starts a new step instead of building on a value
 *  that was undone. */
let epoch = 0;
export const historyEpoch = () => epoch;

/** What an undo step holds beside its lists put back; its rows may be from before the vehicle or its
 *  loiter radius changed. */
function stepTaken(kind: MissionKind, whole?: WholePlan, family?: Family) {
  if (whole) putWholePlan(whole);
  if (family !== undefined) setSetting("plan.family", family);
  if (kind === "mission") {
    madeFor = null;
    followVehicle();
  }
}

export function undo(kind: MissionKind = active()) {
  const d = docs[kind];
  const prev = d.past.pop();
  if (!prev) return;
  epoch++;
  const s = d.store.get();
  const { whole, family, ...lists } = prev;
  d.future.push({ ...snapshot(s), ...(whole ? { whole: wholePlan() } : {}), ...(family === undefined ? {} : { family: manualFamily() }) });
  d.store.set({ ...s, ...lists, dirty: true });
  stepTaken(kind, whole, family);
  syncHistory();
}

export function redo(kind: MissionKind = active()) {
  const d = docs[kind];
  const next = d.future.pop();
  if (!next) return;
  epoch++;
  const s = d.store.get();
  const { whole, family, ...lists } = next;
  d.past.push({ ...snapshot(s), ...(whole ? { whole: wholePlan() } : {}), ...(family === undefined ? {} : { family: manualFamily() }) });
  d.store.set({ ...s, ...lists, dirty: true });
  stepTaken(kind, whole, family);
  syncHistory();
}

// ---------------------------------------------------------------- planning defaults
export const useDefaultAlt = () => useSetting<number>("plan.defaultAlt", 100);
export const useDefaultFrame = () => useSetting<number>("plan.defaultFrame", 3);
/** Acceptance radius (m) given to new waypoints; 0 = leave it to the autopilot's WP_RADIUS. */
export const useDefaultWpRadius = () => useSetting<number>("plan.defaultWpRadius", 0);
/** Radius (m) of new fence circles. */
export const useDefaultFenceRadius = () => useSetting<number>("plan.defaultFenceRadius", 100);

/** Defaults applied when an item is created or its command is chosen (never to existing items
 *  afterwards): the default WP radius, where the command has an acceptance radius (Plane). */
export function withCreationDefaults(item: MissionItem): MissionItem {
  const r = getSetting("plan.defaultWpRadius", 0);
  return r > 0 ? setField(item, "acceptRadius", r, currentFamily()) : item;
}
/** Vehicle family the plan is for, when no vehicle is connected. */
export const useManualFamily = () => useSetting<Family>("plan.family", PLANE);

const manualFamily = () => getSetting<Family>("plan.family", PLANE);

/** Plan for another vehicle type (no vehicle connected): the surveys and tangent entries are made again for it (a
 *  plane's loops and rings are loiters, others' waypoints), as one undo step. */
export function setManualFamily(family: Family) {
  const before = manualFamily();
  if (family === before) return;
  const s = docs.mission.store.get();
  const made = !!s.surveys?.length || s.items.some((it) => it.tangentEntry);
  if (made) checkpoint("mission", false, before);
  setSetting("plan.family", family);
  if (made) apply("mission", (s) => ({ items: [...s.items] }), false);
}

/** Family of the connected vehicle if known, otherwise the user's choice. */
export function currentFamily(): Family {
  const v = vehicleStore.get();
  return (v && familyOf(v.firmware)) || manualFamily();
}

export function usePlanFamily(): { family: Family; fromVehicle: boolean } {
  // Not useStore: the Mission table, the graph and the maps would render with every telemetry message.
  const fromVehicle = useStoreValue(vehicleStore, (v) => (v ? familyOf(v.firmware) : null));
  const [manual] = useManualFamily();
  return { family: fromVehicle ?? manual, fromVehicle: fromVehicle !== null };
}

// ---------------------------------------------------------------- new items
const blank = (command: number, frame: number, lat: number, lon: number, alt: number): MissionItem => ({
  command,
  frame,
  param1: 0,
  param2: 0,
  param3: 0,
  param4: 0,
  x: lat,
  y: lon,
  z: alt,
  autocontinue: true,
});

/** A new waypoint with the planning defaults (altitude, frame, WP radius) as they are now. */
export function newWaypoint(lat: number, lon: number): MissionItem {
  return withCreationDefaults(blank(16, getSetting("plan.defaultFrame", 3), lat, lon, getSetting("plan.defaultAlt", 100)));
}

/** A new rally point at the default altitude and frame. */
export function newRallyPoint(lat: number, lon: number): MissionItem {
  return blank(CMD.RALLY, getSetting("plan.defaultFrame", 3), lat, lon, getSetting("plan.defaultAlt", 100));
}

// ---------------------------------------------------------------- load / save
/** Replace a document's contents (from a vehicle or file). Fence polygons are recognized from
 *  their vertex counts. */
export function loadMission(m: Mission, dirty = false, kind: MissionKind = active()) {
  checkpoint(kind);
  epoch++;
  const items = m.items.map(withUid);
  const store = docs[kind].store;
  // The surveys were part of the mission it replaces: they go with it (undo brings them back).
  store.set({
    ...store.get(),
    ...(kind === "mission" ? { surveys: undefined } : {}),
    home: kind === "mission" ? m.home && normalize(m.home) : null,
    items: kind === "fence" ? normalizeFence(assignPolygons(items)) : items,
    ...one(null),
    dirty,
  });
}

/** A document as sent to the vehicle or written to a file. Fence and rally files carry the
 *  mission's home too (Mission Planner writes a home line in every .waypoints file); uploads
 *  ignore it for those lists. */
export function toMission(kind: MissionKind = active()): Mission {
  const s = docs[kind].store.get();
  const items = kind === "fence" ? normalizeFence(s.items) : s.items;
  const home = docs.mission.store.get().home;
  return {
    home: home && (({ locks: _locks, ...h }) => h)(home),
    items: items.map(({ uid: _uid, poly: _poly, locks: _locks, survey: _survey, runway: _runway, tangentEntry: _te, entryPoint: _ep, ...it }) => it),
  };
}

/** Replace a list with one from a plan (.mission) file, not marked changed. `history`: "clear"
 *  for the plan kept from the last run (mission/planAutosave.ts: its history starts empty),
 *  "keep" for a file the user opened (one undo step takes the list back, as `loadMission`). The
 *  rows keep their locks and survey tags; a survey's rows are not made again (the next edit of
 *  the mission does that). */
export function restoreDoc(
  kind: MissionKind,
  home: PlanHome | null,
  items: (MissionItem & Pick<PlanItem, "locks" | "survey" | "runway">)[],
  surveys?: Survey[],
  history: "clear" | "keep" = "clear",
  runways?: Runway[],
) {
  const d = docs[kind];
  // The mission's step holds the overlays, name and notes too (applyPlanFile replaces them).
  if (history === "keep") checkpoint(kind, kind === "mission");
  else {
    d.past.length = 0;
    d.future.length = 0;
  }
  epoch++;
  // A row held on a runway the plan doesn't have is held on none.
  const known = new Set(runways?.map((r) => r.id));
  const rows = items.map(withUid).map((it) => (it.runway !== undefined && !known.has(it.runway) ? withRunway(it, undefined) : it));
  d.store.set({
    ...d.store.get(),
    home: kind === "mission" ? home && normalize(home) : null,
    items: kind === "fence" ? normalizeFence(assignPolygons(rows)) : rows,
    ...(kind === "mission" ? { surveys: surveys?.length ? surveys : undefined, runways: runways?.length ? runways : undefined } : {}),
    ...one(null),
    dirty: false,
  });
  if (kind === "mission") madeFor = null;
  syncHistory();
}

export function markSaved(kind: MissionKind = active()) {
  const store = docs[kind].store;
  store.set({ ...store.get(), dirty: false });
}

/** What a list holds now (its rows, home and surveys; a selection isn't part of it), to tell
 *  after a save whether it changed meanwhile. */
export type SavePoint = { home: unknown; items: unknown; surveys: unknown };
export function savePoint(kind: MissionKind): SavePoint {
  const s = docs[kind].store.get();
  return { home: s.home, items: s.items, surveys: s.surveys };
}

/** Mark a list saved only if it still holds what it did at `at`: an edit made while its file
 *  was being written isn't in the file, so the list stays unsaved. */
export function markSavedAt(kind: MissionKind, at: SavePoint) {
  const now = savePoint(kind);
  if (now.home === at.home && now.items === at.items && now.surveys === at.surveys) markSaved(kind);
}

// ---------------------------------------------------------------- jump targets
/** The number a DO_JUMP target gives items[0]: always 1, the row number the table shows, as
 *  ArduPilot counts (home is item 0) on every vehicle. Rust renumbers for PX4, which has no home
 *  item, only where a mission moves to or from a PX4 vehicle or its log (mcs_mission::jumps_from_px4). */
export function firstSeq(): number {
  return 1;
}

/**
 * After items were inserted, removed or reordered, re-point every DO_JUMP (any command with a
 * "jumpTo" field) at the same item it targeted before. If that item was deleted, the jump goes
 * to the item that took its place (the next surviving one, else the previous one). Targets that
 * didn't point at an item to begin with are left alone.
 */
export function keepJumpTargets(before: PlanItem[], after: PlanItem[], family = currentFamily(), off = firstSeq()): PlanItem[] {
  const newIndex = new Map(after.map((it, i) => [it.uid, i]));
  let changed = false;
  const out = after.map((it) => {
    const target = getField(it, "jumpTo", family);
    // A survey's own DO_JUMP: surveyJumps points it at its block.
    if (target === undefined || it.survey !== undefined) return it;
    const oldIdx = target - off;
    if (!Number.isInteger(oldIdx) || oldIdx < 0 || oldIdx >= before.length) return it;
    let ni: number | undefined;
    for (let k = oldIdx; k < before.length && ni === undefined; k++) ni = newIndex.get(before[k].uid);
    for (let k = oldIdx - 1; k >= 0 && ni === undefined; k--) ni = newIndex.get(before[k].uid);
    if (ni === undefined || ni + off === target) return it;
    changed = true;
    return {
      ...setField(it, "jumpTo", ni + off, family),
      uid: it.uid,
      poly: it.poly,
      locks: it.locks,
      survey: it.survey,
      runway: it.runway,
      tangentEntry: it.tangentEntry,
      entryPoint: it.entryPoint,
    };
  });
  return changed ? out : after;
}

/** Like apply(), for changes that insert/remove/reorder items: keeps DO_JUMP targets right. */
function applyStructural(kind: MissionKind, change: (s: PlanState) => Partial<PlanState>, record = true) {
  apply(
    kind,
    (s) => {
      const r = change(s);
      return r.items && kind === "mission" ? { ...r, items: keepJumpTargets(s.items, r.items) } : r;
    },
    record,
  );
}

/** A change to the mission and its surveys (mission/surveyStore.ts), as one undo step unless
 *  `record` is false (the later moves of a drag). Rows inserted / removed keep DO_JUMP targets
 *  right. A change that leaves the rows and home as they were (a survey with no path yet, not in the mission)
 *  doesn't mark the mission unsaved. */
export function editMission(change: (s: PlanState) => Partial<PlanState>, record = true) {
  const before = docs.mission.store.get();
  applyStructural("mission", change, record);
  const after = docs.mission.store.get();
  if (after.items === before.items && after.home === before.home && after.dirty !== before.dirty) {
    docs.mission.store.set({ ...after, dirty: before.dirty });
  }
}

/** New mission rows (with their uids) for these items. */
export const newPlanItems = (items: MissionItem[]): PlanItem[] => items.map(withUid);

// ---------------------------------------------------------------- fence polygons
/** MAVLink fence commands. */
export const CMD = {
  RETURN: 5000,
  POLY_IN: 5001,
  POLY_OUT: 5002,
  CIRCLE_IN: 5003,
  CIRCLE_OUT: 5004,
  RALLY: 5100,
} as const;
export const isVertex = (it: MissionItem) => it.command === CMD.POLY_IN || it.command === CMD.POLY_OUT;
export const isCircle = (it: MissionItem) => it.command === CMD.CIRCLE_IN || it.command === CMD.CIRCLE_OUT;
export const isInclusion = (it: MissionItem) => it.command === CMD.POLY_IN || it.command === CMD.CIRCLE_IN;

/** Group loaded vertices into polygons: a run of same-type vertices, `P1` (vertex count) long. */
function assignPolygons(items: PlanItem[]): PlanItem[] {
  let poly = 0;
  let left = 0;
  let cmd = -1;
  return items.map((it) => {
    if (!isVertex(it)) {
      left = 0;
      return { ...it, poly: undefined };
    }
    if (left <= 0 || it.command !== cmd) {
      poly = nextPoly++;
      cmd = it.command;
      // A bad count (< 3) can't be trusted: then the run lasts until the type changes.
      left = Number.isInteger(it.param1) && it.param1 >= 3 ? it.param1 : Infinity;
    }
    left--;
    return { ...it, poly };
  });
}

/**
 * Keep every polygon's vertices together (in the order its first vertex appears) and set each
 * vertex's P1 to its polygon's vertex count, as the vehicle expects. Vertices without a polygon
 * start their own. A polygon whose vertices disagree on the type takes its first vertex's.
 */
export function normalizeFence(items: PlanItem[]): PlanItem[] {
  const byPoly = new Map<number, PlanItem[]>();
  const fixed = items.map((it) => (isVertex(it) && it.poly === undefined ? { ...it, poly: nextPoly++ } : it));
  for (const it of fixed) if (isVertex(it)) (byPoly.get(it.poly!) ?? byPoly.set(it.poly!, []).get(it.poly!)!).push(it);
  const out: PlanItem[] = [];
  const done = new Set<number>();
  for (const it of fixed) {
    if (!isVertex(it)) {
      out.push(it);
      continue;
    }
    if (done.has(it.poly!)) continue;
    done.add(it.poly!);
    const verts = byPoly.get(it.poly!)!;
    const command = verts[0].command;
    for (const v of verts) out.push(v.param1 === verts.length && v.command === command ? v : { ...v, param1: verts.length, command });
  }
  const same = out.length === items.length && out.every((it, i) => it === items[i]);
  return same ? items : out;
}

/** A new polygon id (for starting a polygon). */
export const newPolygonId = () => nextPoly++;

/** Fence vertex for polygon `poly`. */
export function newVertex(lat: number, lon: number, poly: number, inclusion: boolean): PlanItem {
  return { ...blank(inclusion ? CMD.POLY_IN : CMD.POLY_OUT, 0, lat, lon, 0), uid: nextUid++, poly };
}

/** Add a vertex to polygon `poly`: after vertex `afterUid`, or at the polygon's end. A new
 *  polygon starts at the end of the list. Selects the new vertex. */
export function addVertex(lat: number, lon: number, poly: number, inclusion: boolean, afterUid?: number) {
  const v = newVertex(lat, wrapLon(lon), poly, inclusion);
  apply("fence", (s) => {
    const items = [...s.items];
    let at = afterUid !== undefined ? items.findIndex((i) => i.uid === afterUid) : -1;
    if (at < 0)
      for (let k = items.length - 1; k >= 0; k--)
        if (items[k].poly === poly) {
          at = k;
          break;
        }
    // Same type as the polygon it joins.
    const first = items.find((i) => i.poly === poly);
    if (first) v.command = first.command;
    items.splice(at < 0 ? items.length : at + 1, 0, v);
    return { items, ...one(v.uid) };
  });
}

/** Add a fence circle (inclusion or exclusion) and select it. */
export function addCircle(lat: number, lon: number, radius: number, inclusion: boolean) {
  addItem({ ...blank(inclusion ? CMD.CIRCLE_IN : CMD.CIRCLE_OUT, 0, lat, lon, 0), param1: radius }, true, "fence");
}

/** Set the fence return point (there is only one: an existing one is moved). */
export function setReturnPoint(lat: number, lon: number) {
  const existing = fenceStore.get().items.find((i) => i.command === CMD.RETURN);
  if (existing) updateItem(existing.uid, (it) => ({ ...it, x: lat, y: lon }), true, "fence");
  else addItem(blank(CMD.RETURN, 0, lat, lon, 0), true, "fence");
}

/** Change a fence row's type. A vertex's whole polygon changes with it (inclusion ↔ exclusion);
 *  a vertex turned into anything else leaves its polygon. */
export function setFenceType(uid: number, command: number, change: (it: MissionItem, command: number) => MissionItem, record = true) {
  apply(
    "fence",
    (s) => {
      const row = s.items.find((i) => i.uid === uid);
      if (!row) return {};
      const toVertex = command === CMD.POLY_IN || command === CMD.POLY_OUT;
      if (isVertex(row) && toVertex) {
        return { items: s.items.map((it) => (it.poly === row.poly ? { ...it, command } : it)) };
      }
      return {
        items: s.items.map((it) => (it.uid === uid ? { ...change(it, command), uid, poly: toVertex ? nextPoly++ : undefined } : it)),
      };
    },
    record,
  );
}

/** Turn a polygon (by any of its vertices) into an inclusion or exclusion polygon. */
export function setPolygonInclusion(uid: number, inclusion: boolean) {
  const row = fenceStore.get().items.find((i) => i.uid === uid);
  if (row && isVertex(row)) setFenceType(uid, inclusion ? CMD.POLY_IN : CMD.POLY_OUT, (it) => it);
}

/** Delete the polygon `uid` belongs to. */
export function removePolygon(uid: number) {
  const row = fenceStore.get().items.find((i) => i.uid === uid);
  if (!row || row.poly === undefined) return removeItem(uid, "fence");
  apply("fence", (s) => ({ items: s.items.filter((i) => i.poly !== row.poly), ...one(null) }));
}

// ---------------------------------------------------------------- edits
/** Insert after the selected item (or at the end) and select the new one. */
export function addItem(item: MissionItem, atEnd = true, kind: MissionKind = active()) {
  const s = docs[kind].store.get();
  const selIdx = s.items.findIndex((i) => i.uid === s.selected);
  insertItem(item, atEnd || selIdx < 0 ? s.items.length : selIdx + 1, kind);
}

/** Insert at list position `index` (0 = first item after home) and select the new one. */
export function insertItem(item: MissionItem, index: number, kind: MissionKind = active()) {
  const added = withUid(item);
  applyStructural(kind, (s) => {
    const items = [...s.items];
    items.splice(Math.max(0, Math.min(index, items.length)), 0, added);
    return { items, ...one(added.uid) };
  });
}

export function updateItem(uid: number, fn: (it: MissionItem) => MissionItem, record = true, kind: MissionKind = active()) {
  const before = kind === "mission" ? docs.mission.store.get().items.find((it) => it.uid === uid) : undefined;
  // A waypoint held on a runway made a landing goes to its aim point.
  const landing = before?.runway !== undefined && !isLand(before) && isLand(fn(before));
  apply(
    kind,
    (s) => ({
      items: s.items.map((it) =>
        it.uid === uid
          ? {
              ...normalize(fn(it)),
              uid,
              poly: it.poly,
              locks: it.locks,
              survey: it.survey,
              runway: it.runway,
              tangentEntry: it.tangentEntry,
              entryPoint: it.entryPoint,
            }
          : it,
      ),
    }),
    record,
  );
  if (landing) landOnRunway(uid);
}

/** Fly mission loiters `uids` into on a tangent, or not: their entry waypoints are made (or taken
 *  away) with it (mission/tangentEntry.ts). One undo step; rows that can't take one are left. */
export function setTangentEntry(uids: readonly number[], on: boolean) {
  const pick = new Set(uids);
  const family = currentFamily();
  applyStructural("mission", (s) => ({
    items: s.items.map((it) => {
      if (!pick.has(it.uid) || !!it.tangentEntry === on || (on && !takesTangentEntry(it.command, family))) return it;
      const { tangentEntry: _t, ...rest } = it;
      return on ? { ...rest, tangentEntry: true } : rest;
    }),
  }));
  // The entries just made are selected with their loiters, as one row.
  const { store } = docs.mission;
  const s = store.get();
  const selection = withEntries(
    s.items,
    s.selection.filter((uid) => s.items.some((it) => it.uid === uid)),
  );
  if (selection.length !== s.selection.length) store.set({ ...s, selection });
}

export function removeItem(uid: number, kind: MissionKind = active()) {
  removeItems([uid], kind);
}

/** Delete several items (one undo step). */
export function removeItems(uids: number[], kind: MissionKind = active()) {
  const gone = new Set(wholeBlocks(kind, uids));
  if (!docs[kind].store.get().items.some((i) => gone.has(i.uid))) return;
  applyStructural(kind, (s) => ({
    items: s.items.filter((i) => !gone.has(i.uid)),
    selected: s.selected !== null && gone.has(s.selected) ? null : s.selected,
    selection: s.selection.filter((u) => !gone.has(u)),
  }));
}

/** Move `uids` (kept in their list order, together) so they sit before the item that is at list
 *  position `to` now (`to` = items.length: to the end). One undo step. */
export function moveItems(uids: number[], to: number, kind: MissionKind = active()) {
  const moving = new Set(wholeBlocks(kind, uids));
  const items = docs[kind].store.get().items;
  const moved = items.filter((i) => moving.has(i.uid));
  if (!moved.length) return;
  const rest = items.filter((i) => !moving.has(i.uid));
  // Items before `to` that stay put: that many come before the moved block.
  const at = items.slice(0, Math.max(0, Math.min(to, items.length))).filter((i) => !moving.has(i.uid)).length;
  const next = [...rest.slice(0, at), ...moved, ...rest.slice(at)];
  if (next.every((it, i) => it === items[i])) return;
  applyStructural(kind, () => ({ items: next }));
}

/** Reverse the order of the selected items, in the places they hold now (nothing with fewer
 *  than two selected: the whole list only when the user selected all of it). One undo step. */
export function reverseItems(kind: MissionKind = active()) {
  const s = docs[kind].store.get();
  const sel = new Set(selectedUids(s));
  // A survey's block is one row: reversed as a whole (its rows keep their order).
  const rows = listRows(s.items);
  const picked = rows.filter((r) => sel.has(r[0].uid));
  if (picked.length < 2) return;
  const reversed = [...picked].reverse();
  let k = 0;
  applyStructural(kind, () => ({ items: rows.flatMap((r) => (sel.has(r[0].uid) ? reversed[k++] : r)) }));
}

/** Swap the two selected items. */
/** Swap the two selected rows (a survey's block is one row). */
export function swapItems(kind: MissionKind = active()) {
  const s = docs[kind].store.get();
  const sel = new Set(selectedUids(s));
  const rows = listRows(s.items);
  const picked = rows.flatMap((r, k) => (sel.has(r[0].uid) ? [k] : []));
  if (picked.length !== 2) return;
  const [i, j] = picked;
  applyStructural(kind, () => {
    const out = [...rows];
    [out[i], out[j]] = [out[j], out[i]];
    return { items: out.flat() };
  });
}

/** The selected rows as one run of 3 or more rows in a row, each a waypoint or a survey (none
 *  without a position), with the fixed points the vehicle comes from and goes to next; null if
 *  the selection isn't one. `from` / `count`: the run's place in the items. */
export function routeRun(s: PlanState): { from: number; count: number; rows: PlanItem[][]; start: LatLon | null; end: LatLon | null } | null {
  const sel = new Set(s.selection);
  const all = listRows(s.items);
  const picked = all.flatMap((r, k) => (sel.has(r[0].uid) ? [k] : []));
  if (picked.length < 3 || picked[picked.length - 1] - picked[0] !== picked.length - 1) return null;
  const rows = picked.map((k) => all[k]);
  if (!rows.every((r) => r[0].survey !== undefined || isPositional(r[0]))) return null;
  const from = all.slice(0, picked[0]).reduce((n, r) => n + r.length, 0);
  const count = rows.reduce((n, r) => n + r.length, 0);
  const at = (it: MissionItem): LatLon => ({ lat: it.x, lon: it.y });
  const before = s.items.slice(0, from).filter(isPositional).pop();
  const after = s.items.slice(from + count).find(isPositional);
  const home = s.home && (s.home.x !== 0 || s.home.y !== 0) ? s.home : null;
  return { from, count, rows, start: before ? at(before) : home ? at(home) : null, end: after ? at(after) : null };
}

/** Length (m) of the path through these points (x lat, y lon). */
function pathM(pts: readonly { x: number; y: number }[]): number {
  let total = 0;
  for (let i = 1; i < pts.length; i++) total += distanceM(pts[i - 1].x, pts[i - 1].y, pts[i].x, pts[i].y);
  return total;
}

/** Length of the mission's path (m): home, then every item with a position. */
const missionLength = (home: PlanHome | null, items: readonly MissionItem[]) =>
  pathM([...(home && (home.x !== 0 || home.y !== 0) ? [home] : []), ...items.filter(isPositional)]);

/** Reorder the selected run (see routeRun) into the shortest path from the point before it to the
 *  point after it. A survey is one stop, flown from whichever start corner is shortest (its Start
 *  is set to that corner when "nearest" wouldn't pick it); the waypoints inside it aren't
 *  reordered. One undo step; a note says how much shorter (no units). */
export function shortestRoute(kind: MissionKind = active()) {
  const s = docs[kind].store.get();
  const run = kind === "mission" ? routeRun(s) : null;
  if (!run) return;
  const byId = new Map((s.surveys ?? []).map((v) => [v.id, v]));
  const surveyOf = (r: PlanItem[]) => (r[0].survey === undefined ? undefined : byId.get(r[0].survey));
  const stopWays = run.rows.map((r) => {
    const v = surveyOf(r);
    return v ? surveyWays(v) : [];
  });
  const stops: Stop[] = run.rows.map((r, k) => {
    if (stopWays[k].length) return stopWays[k];
    // A waypoint, or a survey with no path now (its rows as they are).
    const pts = r.filter(isPositional);
    const first = pts[0] ?? r[0];
    const last = pts[pts.length - 1] ?? r[0];
    return [{ entry: { lat: first.x, lon: first.y }, exit: { lat: last.x, lon: last.y }, length: 0 }];
  });
  const { order, way } = shortestStops(stops, run.start, run.end);
  const items = [...s.items.slice(0, run.from), ...order.flatMap((k) => run.rows[k]), ...s.items.slice(run.from + run.count)];
  // Two candidates: surveys left to start nearest the point before, and with the corners chosen.
  // Lengths are measured on the rows as they'd be made, so the note is true either way.
  const pinned = s.surveys?.map((v) => {
    const k = run.rows.findIndex((r) => surveyOf(r) === v);
    const start = k >= 0 ? stopWays[k][way[k]]?.start : null;
    return start == null || start === v.settings.start ? v : { ...v, settings: { ...v.settings, start } };
  });
  const was = missionLength(s.home, s.items);
  const options = [{ surveys: s.surveys, items }, ...(pinned?.some((v, i) => v !== s.surveys![i]) ? [{ surveys: pinned, items }] : [])].map((o) => ({
    ...o,
    length: missionLength(s.home, missionRows(s.home, o.items, o.surveys)),
  }));
  const best = options.reduce((a, o) => (o.length < a.length - 0.01 ? o : a));
  if (best.length >= was - 0.01) return note(t`Already the shortest order for these rows`, "info");
  // Shorter by a share of the run's own path (start → run → end).
  const xy = (p: LatLon | null) => (p ? [{ x: p.lat, y: p.lon }] : []);
  const runWas = pathM([...xy(run.start), ...s.items.slice(run.from, run.from + run.count).filter(isPositional), ...xy(run.end)]);
  applyStructural(kind, () => ({ items: best.items, ...(best.surveys !== s.surveys ? { surveys: best.surveys } : {}) }));
  const percent = Math.max(1, Math.round((100 * (was - best.length)) / Math.max(runWas, was - best.length)));
  note(t`Shortest order: the path is ${percent}% shorter`, "info");
}

/** Move a row one place up (delta -1) or down (+1). A survey's block is one row: it moves
 *  whole, and a row moves past a whole block. */
export function moveItem(uid: number, delta: number, kind: MissionKind = active()) {
  applyStructural(kind, (s) => {
    const rows = listRows(s.items);
    const i = rows.findIndex((r) => r.some((x) => x.uid === uid));
    const j = i + delta;
    if (i < 0 || j < 0 || j >= rows.length) return {};
    [rows[i], rows[j]] = [rows[j], rows[i]];
    return { items: rows.flat() };
  });
}

/** The list as the table shows it: one row per item, a survey's block as one, a tangent-entry
 *  loiter with its entry waypoint as one. */
export function listRows<T extends PlanItem>(items: readonly T[]): T[][] {
  const rows: T[][] = [];
  for (const it of items) {
    const last = rows[rows.length - 1];
    if (it.survey !== undefined && last?.[0].survey === it.survey) last.push(it);
    else if (it.tangentEntry && last?.length === 1 && last[0].entryPoint) last.push(it);
    else rows.push([it]);
  }
  return rows;
}

/** Mission: `uids` with the whole block of every survey they touch (a survey is one row), and each
 *  tangent-entry loiter's waypoint. */
const wholeBlocks = (kind: MissionKind, uids: number[]) => {
  if (kind !== "mission") return uids;
  const items = docs.mission.store.get().items;
  return withEntries(items, withWholeBlocks(items, uids));
};

/** Items that carry an altitude, and so an altitude frame (not DO_JUMP, fence points etc.). */
export const hasAltitude = (it: MissionItem) => commandDef(it.command)?.hasAlt ?? true;

/** Give every altitude-carrying item the same frame (one undo step). The altitude numbers are
 *  kept as they are: only how they are interpreted (Rel / Abs / Ter) changes. */
export function setAllFrames(frame: number, kind: MissionKind = active()) {
  apply(kind, (s) => ({
    items: s.items.map((it) => (hasAltitude(it) && it.frame !== frame ? { ...it, frame } : it)),
    // Surveys in the mission too: their rows are made with their own frame.
    ...(s.surveys?.length
      ? {
          surveys: s.surveys.map((v) =>
            v.settings.frame === frame || !s.items.some((it) => it.survey === v.id) ? v : { ...v, settings: { ...v.settings, frame } },
          ),
        }
      : {}),
  }));
}

export function clearMission(kind: MissionKind = active()) {
  apply(kind, () => ({ items: [], ...one(null) }));
}

/** Home belongs to the mission document. */
export function setHome(lat: number, lon: number, alt?: number, record = true) {
  apply(
    "mission",
    (s) => {
      const base = s.home ?? blank(16, 0, 0, 0, 0);
      return { home: { ...base, x: lat, y: wrapLon(lon), z: alt ?? base.z } };
    },
    record,
  );
}

/** "Set home here" on the map: home there, on the ground (groundHome). */
export function placeHome(lat: number, lon: number) {
  setHome(lat, lon);
  groundHome();
}

/** While a square downloads, ask again this often, this many times (~30 s). */
export const HOME_GROUND_RETRY_MS = 1500;
export const HOME_GROUND_TRIES = 20;
/** groundHome: a lookup is running; `homeGroundAgain`: home moved meanwhile, look again. */
let homeGroundBusy = false;
let homeGroundAgain = false;

/**
 * Home moved by the user (on the map, or its position typed): its altitude becomes the ground
 * height there (SRTM, m AMSL, downloading the square when the maps are online), as a home the
 * vehicle sets is. Relative altitudes and the ground checks are measured from it, so a home left
 * at 0 m would put every Relative waypoint that far below where it is meant to be. Part of the
 * move's undo step. Left as it is when the ground isn't known (offline, no data) or home moved
 * again before the answer; a typed home altitude stands until home is moved again. One lookup
 * at a time: moves during a drag are coalesced.
 */
export function groundHome() {
  if (homeGroundBusy) {
    homeGroundAgain = true;
    return;
  }
  homeGroundBusy = true;
  void (async () => {
    try {
      do {
        homeGroundAgain = false;
        const h = docs.mission.store.get().home;
        if (!h || (h.x === 0 && h.y === 0)) break;
        let t = await api.terrainAt(h.x, h.y, true, "mission");
        for (let n = 1; t.status === "downloading" && n < HOME_GROUND_TRIES && !homeGroundAgain; n++) {
          await new Promise((r) => setTimeout(r, HOME_GROUND_RETRY_MS));
          t = await api.terrainAt(h.x, h.y, true, "mission");
        }
        const now = docs.mission.store.get().home;
        if (!homeGroundAgain && t.elevation !== null && now && now.x === h.x && now.y === h.y && now.z !== t.elevation) setHome(h.x, h.y, t.elevation, false);
      } while (homeGroundAgain);
    } catch {
      // Not running in the app (tests) or the lookup failed: home keeps its altitude.
    } finally {
      homeGroundBusy = false;
    }
  })();
}

// ---------------------------------------------------------------- selection
/** The selected items' uids, in list order (rows an undo removed are left out). */
export function selectedUids(s: PlanState): number[] {
  const sel = new Set(s.selection);
  return s.items.filter((i) => sel.has(i.uid)).map((i) => i.uid);
}

/** A survey's block is selected whole (it is one row in the table and one path on the map). */
const setSelection = (kind: MissionKind, sel: Pick<PlanState, "selected" | "selection">) => {
  const store = docs[kind].store;
  const s = store.get();
  const selection = kind === "mission" ? withEntries(s.items, withWholeBlocks(s.items, sel.selection)) : sel.selection;
  store.set({ ...s, ...sel, selection });
};

/** A selection holds one list's items unless made across lists on purpose (Ctrl+click on the
 *  map, Box / Lasso: selectAcross): a plain selection in one list clears the others'. */
function clearOthers(kind: MissionKind) {
  for (const k of Object.keys(docs) as MissionKind[]) {
    if (k !== kind && docs[k].store.get().selection.length) setSelection(k, one(null));
  }
}

/** Select just `uid` (null: nothing in this list). */
export function select(uid: number | null, kind: MissionKind = active()) {
  if (uid !== null) clearOthers(kind);
  setSelection(kind, one(uid));
}

/** Ctrl+click: add `uid` to the selection, or take it out. */
export function toggleSelect(uid: number, kind: MissionKind = active()) {
  const s = docs[kind].store.get();
  const sel = selectedUids(s);
  if (!sel.includes(uid)) return setSelection(kind, { selected: uid, selection: [...sel, uid] });
  const gone = new Set(wholeBlocks(kind, [uid]));
  const left = sel.filter((u) => !gone.has(u));
  setSelection(kind, { selected: s.selected === uid ? (left[left.length - 1] ?? null) : s.selected, selection: left });
}

/** Shift+click: select the rows from the last clicked one to `uid` (Ctrl too: add them). */
export function selectRange(uid: number, add = false, kind: MissionKind = active()) {
  const s = docs[kind].store.get();
  const a = s.items.findIndex((i) => i.uid === s.selected);
  const b = s.items.findIndex((i) => i.uid === uid);
  // No row to range from: just this one (Ctrl too: added, the other lists' selections kept).
  if (a < 0 || b < 0) return add ? selectMany([uid], true, kind) : select(uid, kind);
  const range = s.items.slice(Math.min(a, b), Math.max(a, b) + 1).map((i) => i.uid);
  if (!add) clearOthers(kind);
  const selection = add ? [...new Set([...selectedUids(s), ...range])] : range;
  setSelection(kind, { selected: s.selected, selection });
}

/** Select these items (map box / lasso, Ctrl+A); `add` keeps what was selected already. */
export function selectMany(uids: number[], add = false, kind: MissionKind = active()) {
  if (!add) clearOthers(kind);
  const s = docs[kind].store.get();
  const selection = add ? [...new Set([...selectedUids(s), ...uids])] : uids;
  const selected = s.selected !== null && selection.includes(s.selected) ? s.selected : (selection[selection.length - 1] ?? null);
  setSelection(kind, { selected, selection });
}

/** Select items of several lists at once (the map's Box / Lasso); `add` keeps what was selected
 *  already, else every other list's selection is cleared. */
export function selectAcross(uids: Partial<Record<MissionKind, number[]>>, add = false) {
  for (const k of Object.keys(docs) as MissionKind[]) {
    const s = docs[k].store.get();
    const mine = uids[k] ?? [];
    const selection = add ? [...new Set([...selectedUids(s), ...mine])] : mine;
    if (!add || mine.length) setSelection(k, { selected: selection[selection.length - 1] ?? null, selection });
  }
}

/** How many items of each list are selected. */
export function selectedCounts(): Record<MissionKind, number> {
  const n = (k: MissionKind) => selectedUids(docs[k].store.get()).length;
  return { mission: n("mission"), fence: n("fence"), rally: n("rally") };
}

/** Delete the selected items of every list (each list's deletion is one undo step of its own). */
export function removeAllSelected() {
  for (const k of Object.keys(docs) as MissionKind[]) {
    const sel = selectedUids(docs[k].store.get());
    if (sel.length) removeItems(sel, k);
  }
}

/** Append several items as one undo step (imports). Vertices keep their `poly` ids. */
export function appendItems(items: (MissionItem & { poly?: number })[], kind: MissionKind = active()) {
  const added = items.map((it) => ({ ...withUid(it), poly: it.poly }));
  apply(kind, (s) => ({ items: [...s.items, ...added], ...one(null) }));
}

// ---------------------------------------------------------------- constraints (mission)
// Lock a waypoint's lat / lon / alt or a leg's distance / bearing / climb angle (the table's
// lock buttons); typed values and map drags are then solved (mission/constraints.ts) so every
// lock still holds and the rest moves as little as it can. Home is never moved by the solver,
// only by the user. Locks are editor state: not uploaded, not in .waypoints files (kept in .mission).
export type { LegAttr, LockAttr } from "./constraints";
/** A row of the mission table: an item (uid) or home. */
export type RowKey = number | "home";
const NO_LOCKS: readonly LockAttr[] = [];
export const locksOf = (it: { locks?: readonly LockAttr[] } | null | undefined): readonly LockAttr[] => it?.locks ?? NO_LOCKS;
/** Position locked: the point stays where it is when dragged. */
export const isPinned = (it: { locks?: readonly LockAttr[] } | null | undefined) => locksOf(it).includes("pos");

/** Mission legs lit in the waypoint table, for the map to light too: those of the selection and
 *  those under the mouse, each by the index of the item the leg goes to. */
export const litLegsStore = createStore<{ selected: number[]; hovered: number[] }>({ selected: [], hovered: [] });
/** The point under the Mission Graph's crosshair (null: not hovered), for the PLAN map's marker. */
export const graphCursorStore = createStore<{ lat: number; lon: number } | null>(null);
/** Why a typed value was refused, or what a command did: a toast. */
export const note = (text: string, severity: ToastSeverity = "warn") => toast(text, { severity });

const homeOnMap = (h: MissionItem | null): h is PlanHome => !!h && (h.x !== 0 || h.y !== 0);

/** What an approach's height at its aim point is measured from: the ground there, unless set. */
export const heightFrame = (a: RunwayApproach) => a.heightFrame ?? FRAME_TERRAIN;
/** The height above sea level (m) altitudes in `frame` start from at approach `a`'s aim point; null: not known. */
export const frameZero = (a: RunwayApproach, home: PlanHome | null, frame: number): number | null =>
  frame === FRAME_ABS ? 0 : frame === FRAME_REL ? (homeOnMap(home) ? home.z : null) : frame === FRAME_TERRAIN ? (a.ground ?? null) : null;

/** The glide path to `end` of runway `r` in row `it`'s altitude frame. Undefined with no angle, or
 *  where the two can't be compared: home or the ground at the aim point not known, a waypoint's
 *  altitude above the terrain. */
function glideFor(r: Runway, end: RunwayEnd, home: PlanHome | null, it: Pick<PlanItem, "frame">): GlidePath | undefined {
  const a = approachOf(r, end);
  if (a.angle === undefined || it.frame === FRAME_TERRAIN) return undefined;
  const tan = Math.tan((a.angle * Math.PI) / 180);
  const at = aimAlong(r, end);
  const height = a.height ?? 0;
  if (heightFrame(a) === it.frame) return { alt: height, tan, at };
  const from = frameZero(a, home, heightFrame(a));
  const zero = frameZero(a, home, it.frame);
  return from === null || zero === null ? undefined : { alt: from + height - zero, tan, at };
}

/** Where row `it` is to be on the glide path of the runway end it is held to (`heldEnd`): that end, its
 *  altitude there, and how far (m) before the aim point it is (negative: past it, where the path is
 *  level). Undefined: its altitude is free. */
export function glideAt(
  r: Runway,
  home: PlanHome | null,
  items: readonly PlanItem[],
  it: PlanItem,
): { end: RunwayEnd; alt: number; before: number } | undefined {
  const end = heldEnd(r, items, it);
  const g = glideFor(r, end, home, it);
  if (!g) return undefined;
  const before = (end === 0 ? 1 : -1) * (g.at - alongRunway(r, it.x, it.y));
  return { end, alt: g.alt + g.tan * Math.max(0, before), before };
}

/** The mission as the solver's points: home (fixed), then every positional item, as geo.ts
 *  draws the path. `keys[i]` is the row of point i. */
function solverPoints(s: Pick<PlanState, "home" | "items" | "runways">) {
  const points: SolvePoint[] = [];
  const keys: RowKey[] = [];
  const lines = new Map(s.runways?.map((r) => [r.id, { r, lat: r.lat, lon: r.lon, bearing: runwayHeading(r) }]));
  if (homeOnMap(s.home)) {
    points.push({ lat: s.home.x, lon: s.home.y, alt: s.home.z, frame: 0, locks: locksOf(s.home), fixed: true });
    keys.push("home");
  }
  for (const it of s.items) {
    if (!isPositional(it)) continue;
    // A survey's waypoints are made from its settings: the solver doesn't move them.
    const on = it.runway === undefined ? undefined : lines.get(it.runway);
    // Nearer one end or the other; a landing is on its own end's path wherever it is.
    const split = !on ? 0 : !isLand(it) ? runwayLength(on.r) / 2 : heldEnd(on.r, s.items, it) === 0 ? Infinity : -Infinity;
    const near = on && glideFor(on.r, 0, s.home, it);
    const far = on && glideFor(on.r, 1, s.home, it);
    const held = on && { lat: on.lat, lon: on.lon, bearing: on.bearing, glide: near || far ? { split, near, far } : undefined };
    points.push({
      lat: it.x,
      lon: it.y,
      alt: it.z,
      frame: it.frame,
      locks: it.locks,
      ...(isMadeRow(it) ? { fixed: true } : held ? { line: held } : {}),
    });
    keys.push(it.uid);
  }
  return { points, keys, homeAlt: homeOnMap(s.home) ? s.home.z : null };
}

/** Solve one edit on the mission and apply it (one undo step unless `record` is false).
 *  False when the row isn't on the path or the locks don't allow the edit (nothing changes). */
function solveMission(key: RowKey, edit: (point: number) => SolveEdit, record: boolean): boolean | "off-path" {
  const { points, keys, homeAlt } = solverPoints(docs.mission.store.get());
  const point = keys.indexOf(key);
  if (point < 0) return "off-path";
  const res = solve(points, homeAlt, edit(point));
  if (!res.ok) return false;
  const moved = movedRows(res, keys);
  if (!moved.size) return true;
  if (!record) dragUndoStep();
  apply(
    "mission",
    (s) => {
      const h = moved.get("home");
      return {
        // Home's altitude is its ground height: never solved.
        home: h && s.home ? normalize({ ...s.home, x: h.lat, y: h.lon }) : s.home,
        items: s.items.map((it) => movedTo(it, moved)),
      };
    },
    record,
  );
  return true;
}

type Moved = Map<RowKey, { lat: number; lon: number; alt: number }>;
/** The rows a solve moved, and where to. */
const movedRows = (res: SolveResult, keys: RowKey[]): Moved => new Map(res.moved.map((i) => [keys[i], res.points[i]]));
const movedTo = (it: PlanItem, moved: Moved): PlanItem => {
  const p = moved.get(it.uid);
  return p ? normalize({ ...it, x: p.lat, y: p.lon, z: p.alt }) : it;
};

const refusedNote = () => t`That conflicts with the locked values: unlock one of them first.`;
/** Why an edit of mission row `key`, or of the leg to it, was refused: names the runway whose
 *  approach holds either end, since no padlock shows that lock. */
function refusedAt(key: RowKey) {
  const { items, runways } = docs.mission.store.get();
  const path = items.filter(isPositional);
  const i = path.findIndex((it) => it.uid === key);
  const held = path[i]?.runway ?? path[i - 1]?.runway;
  const runwayName = runways?.find((r) => r.id === held)?.name;
  return runwayName === undefined
    ? refusedNote()
    : t`That conflicts with ${runwayName}'s approach or a locked value: take a waypoint off the approach or unlock a value first.`;
}

/** (`record` false: part of the same undo step as the edit before, e.g. mouse-wheel ticks.)
 *  A latitude, longitude or altitude typed into a mission row: set exactly (even over its own
 *  lock), the other waypoints follow their locks. False, with a note, when the locks don't
 *  allow it. Home's altitude is not a waypoint's: use setHome. */
export function editPoint(key: RowKey, values: { lat?: number; lon?: number; alt?: number }, record = true): boolean {
  const r = solveMission(key, (point) => ({ kind: "set", point, ...values }), record);
  // Home's position typed: its altitude follows the ground there.
  const homeMoved = key === "home" && (values.lat !== undefined || values.lon !== undefined);
  if (r === "off-path") {
    // `record` too: a wheel burst that passes through an unset home stays one undo step.
    if (key === "home") setHome(values.lat ?? planStore.get().home?.x ?? 0, values.lon ?? planStore.get().home?.y ?? 0, values.alt, record);
    else updateItem(key, (it) => ({ ...it, x: values.lat ?? it.x, y: values.lon ?? it.y, z: values.alt ?? it.z }), record, "mission");
    if (homeMoved) groundHome();
    return true;
  }
  if (!r) note(refusedAt(key));
  else if (homeMoved) groundHome();
  return r;
}

/** A leg value typed into a mission row (the leg from the previous waypoint to this one).
 *  Solved: the waypoint at the leg's far end moves
 *  (or, if it is locked, whatever the locks leave free). False, with a note, when it can't be. */
export function editLeg(key: RowKey, attr: LegAttr, value: number, record = true): boolean {
  if (attr === "dist" && !(value > 0)) return false;
  if (attr === "aoc" && !(Math.abs(value) < 89)) return false;
  if (attr === "aoc") {
    // Say why an angle can't be had here, rather than blaming the locks.
    const { points, keys, homeAlt } = solverPoints(docs.mission.store.get());
    const p = keys.indexOf(key);
    if (p > 0 && !altOffsets(points[p - 1], points[p], homeAlt)) {
      const terrain = points[p - 1].frame === FRAME_TERRAIN || points[p].frame === FRAME_TERRAIN;
      note(terrain ? terrainAngleNote() : t`Can't compare these altitude frames without home: set home first.`);
      return false;
    }
  }
  const v = attr === "bearing" ? ((value % 360) + 360) % 360 : value;
  const r = solveMission(key, (point) => ({ kind: "leg", point, attr, value: v }), record);
  if (r === true) return true;
  note(r === false ? refusedAt(key) : t`This row has no leg there.`);
  return false;
}

/** Map drags of mission markers: one undo step per drag that moved something (call at its
 *  start; the step is saved at the first change, so pressing on a locked waypoint leaves none). */
let dragUndoPending = false;
/** A mission marker is being dragged on the map: the mission can change every frame. */
export const pointDragStore = createStore(false);
export function beginPointDrag() {
  dragUndoPending = true;
  pointDragStore.set(true);
}
/** The drag ended (an undo step not taken by then is not taken). */
export function endPointDrag() {
  dragUndoPending = false;
  pointDragStore.set(false);
}
/** This drag's undo step was taken another way (a 3D map's altitude change in the same drag):
 *  none more for it. */
export function pointDragStepTaken() {
  dragUndoPending = false;
}
function dragUndoStep() {
  if (!dragUndoPending) return;
  dragUndoPending = false;
  checkpoint("mission");
}

/** A mission marker (or home) dragged to lat/lon. Like a rope: each move is solved from where
 *  the points are now, so locked legs pull their neighbors along. Where the locks stop it, the
 *  point stays at the last place it could be. */
export function dragPoint(key: RowKey, lat: number, lon: number) {
  const r = solveMission(key, (point) => ({ kind: "drag", point, lat, lon }), false);
  if (r !== "off-path") {
    if (r && key === "home") groundHome();
    return;
  }
  dragUndoStep();
  if (key === "home") setHome(lat, lon, undefined, false);
  else updateItem(key, (it) => ({ ...it, x: lat, y: lon }), false, "mission");
  if (key === "home") groundHome();
}

/** Lock or unlock `attr` on these mission rows (one undo step). Locks are not part of what is
 *  saved, so this doesn't mark the mission changed. */
export function setLock(keys: RowKey[], attr: LockAttr, on: boolean) {
  setLocks(keys, (locks) => (on ? (locks.includes(attr) ? locks : [...locks, attr]) : locks.filter((a) => a !== attr)));
}

/** Unlock everything on these mission rows, a runway's approach too (one undo step). */
export function clearLocks(keys: RowKey[]) {
  setLocks(keys, () => [], true);
}

function setLocks(keys: RowKey[], fn: (locks: readonly LockAttr[]) => readonly LockAttr[], untie = false) {
  const pick = new Set(keys);
  const store = docs.mission.store;
  const s = store.get();
  const change = <T extends { locks?: LockAttr[] }>(it: T): T => {
    const before = locksOf(it);
    const after = fn(before);
    if (after.length === before.length && after.every((a) => before.includes(a))) return it;
    return { ...it, locks: after.length ? [...after] : undefined };
  };
  const home = pick.has("home") && s.home ? change(s.home) : s.home;
  // A survey's rows take no locks, nor the legs into and out of it (Dist, Bearing, Angle): rows
  // selected with others keep only the locks that can hold.
  const items = s.items.map((row, i) => {
    if (!pick.has(row.uid) || isMadeRow(row)) return row;
    const it = untie && row.runway !== undefined ? withRunway(row, undefined) : row;
    if (!legTouchesSurvey(s.items, i)) return change(it);
    const keep = (locks: readonly LockAttr[]) => locks.filter((a) => !LEG_LOCKS.includes(a));
    const was = locksOf(it);
    const after = keep(fn(was));
    return after.length === was.length && after.every((a) => was.includes(a)) ? it : { ...it, locks: after.length ? [...after] : undefined };
  });
  if (home === s.home && items.every((it, i) => it === s.items[i])) return;
  checkpoint("mission");
  store.set({ ...s, home, items });
}

// ---------------------------------------------------------------- runways
// A mission row can be held on a runway's approach (its extended centerline): one more lock, solved
// with the others. The runways are edited in mission/runways.ts; what moves waypoints is here.

/** Set the runways and the rows as an edit of them leaves both (one undo step unless `record` is
 *  false). Neither is sent to the vehicle: the mission is marked changed only if a waypoint moved. */
function putRunways(runways: Runway[], items: PlanItem[], moved: Moved, record: boolean) {
  if (!record) dragUndoStep();
  const { dirty } = docs.mission.store.get();
  apply("mission", () => ({ runways: runways.length ? runways : undefined, items: moved.size ? items.map((it) => movedTo(it, moved)) : items }), record);
  if (!moved.size) docs.mission.store.set({ ...docs.mission.store.get(), dirty });
}

/** Add or change runway `next` (by its id). Moved or turned, the waypoints held on its approach go
 *  with it, each as far from the end it is nearer to as it was; the other locks still hold. False, and
 *  nothing changes, when they don't allow it (`quiet`: without a note), or it has no length. */
export function putRunway(next: Runway, record = true, quiet = false): boolean {
  if (!(runwayLength(next) >= 1)) return false;
  const s = docs.mission.store.get();
  const all = s.runways ?? [];
  const old = all.find((r) => r.id === next.id);
  // An aim point moved: the ground there is looked up again (mission/runways.ts).
  if (old)
    for (const end of [0, 1] as const) {
      const { ground } = approachOf(next, end);
      const was = aimPoint(old, end);
      const now = aimPoint(next, end);
      if (ground !== undefined && ground === approachOf(old, end).ground && Math.hypot(was.lat - now.lat, was.lon - now.lon) > 1e-9)
        next = withApproach(next, end, { ground: undefined });
    }
  const runways = old ? all.map((r) => (r === old ? next : r)) : [...all, next];
  const ends: (keyof Runway)[] = ["lat", "lon", "endLat", "endLon", "angle", "aim", "height", "heightFrame", "ground", "far"];
  let moved: Moved = new Map();
  if (old && ends.some((k) => old[k] !== next[k])) {
    const { points, keys, homeAlt } = solverPoints({ ...s, runways });
    const longer = runwayLength(next) - runwayLength(old);
    const targets = s.items
      .filter((it) => it.runway === next.id && canHold(it))
      .map((it) => {
        const point = keys.indexOf(it.uid);
        // A landing at the aim point goes with it; one moved off it by hand goes as the others do.
        const end = heldEnd(old, s.items, it);
        const aim = aimPoint(old, end);
        if (isLand(it) && distanceM(aim.lat, aim.lon, it.x, it.y) < 1) return { point, ...aimPoint(next, end) };
        return { point, ...onCenterline(next, alongRunway(old, it.x, it.y) + (endAt(old, it.x, it.y) === 1 ? longer : 0)) };
      });
    if (targets.length) {
      const res = solve(points, homeAlt, { kind: "move", targets });
      if (!res.ok) {
        if (!quiet) note(refusedNote());
        return false;
      }
      moved = movedRows(res, keys);
    }
  }
  putRunways(runways, s.items, moved, record);
  return true;
}

/** Put the waypoints held on a runway's glide path back on it, where something else moved it off
 *  them: home's altitude, their altitude frame. Part of the undo step before. */
export function settleGlide() {
  const s = docs.mission.store.get();
  const off = s.items.filter((it) => {
    const r = it.runway === undefined || !canHold(it) ? undefined : s.runways?.find((x) => x.id === it.runway);
    const g = r && glideAt(r, s.home, s.items, it);
    return g && Math.abs(it.z - g.alt) > GLIDE_OFF_M;
  });
  if (!off.length) return;
  const { points, keys, homeAlt } = solverPoints(s);
  const res = solve(points, homeAlt, { kind: "move", targets: off.map((it) => ({ point: keys.indexOf(it.uid), lat: it.x, lon: it.y })) });
  const moved = movedRows(res, keys);
  if (res.ok && moved.size) putRunways(s.runways ?? [], s.items, moved, false);
}
/** Closer to the glide path than this (m), a waypoint is on it. */
const GLIDE_OFF_M = 0.05;

/** Take a runway away; the waypoints held on its approach stay where they are, free (one undo step). */
export function removeRunway(id: number) {
  const s = docs.mission.store.get();
  if (!s.runways?.some((r) => r.id === id)) return;
  const items = s.items.some((it) => it.runway === id) ? s.items.map((it) => (it.runway === id ? withRunway(it, undefined) : it)) : s.items;
  putRunways(
    s.runways.filter((r) => r.id !== id),
    items,
    new Map(),
    true,
  );
}

/** Say why some waypoints held on runway `id` don't follow the approach angle to their end, if any don't. */
export function glideNote(id: number) {
  const { home, items, runways } = docs.mission.store.get();
  const r = runways?.find((x) => x.id === id);
  if (!r) return;
  const runwayName = r.name;
  const held = items
    .filter((it) => it.runway === id && canHold(it))
    .map((it) => ({ frame: it.frame, a: approachOf(r, heldEnd(r, items, it)) }))
    .filter(({ a }) => a.angle !== undefined);
  if (!homeOnMap(home) && held.some(({ frame, a }) => frame !== FRAME_TERRAIN && (frame === FRAME_REL) !== (heightFrame(a) === FRAME_REL)))
    note(t`Set home first: ${runwayName}'s approach angle can't be compared with these waypoints' altitudes without it.`);
  else if (held.some((it) => it.frame === FRAME_TERRAIN))
    note(t`Altitudes above terrain don't follow ${runwayName}'s approach angle: choose Rel or Abs for those waypoints.`);
}

/** Where held row `it` goes when it is put on runway `r`: a landing to its aim point, any other to the
 *  nearest point of the approach (from where it is). */
const heldTarget = (r: Runway, items: readonly PlanItem[], it: PlanItem) => (isLand(it) ? aimPoint(r, heldEnd(r, items, it)) : { lat: it.x, lon: it.y });

/** Send a landing held on a runway to its aim point, as part of the undo step before. */
function landOnRunway(uid: number) {
  const s = docs.mission.store.get();
  const it = s.items.find((x) => x.uid === uid);
  const r = s.runways?.find((x) => x.id === it?.runway);
  if (!it || !r || !canHold(it)) return;
  const { points, keys, homeAlt } = solverPoints(s);
  const res = solve(points, homeAlt, { kind: "move", targets: [{ point: keys.indexOf(uid), ...heldTarget(r, s.items, it) }] });
  if (!res.ok) return note(refusedNote());
  const moved = movedRows(res, keys);
  if (moved.size) putRunways(s.runways ?? [], s.items, moved, false);
}

/** Hold these mission rows on runway `id`'s approach, or on none (null): each goes to the nearest
 *  point of it that its other locks allow, a landing to the aim point. One undo step; false, with a note, when they allow none. */
export function holdOnApproach(uids: number[], id: number | null): boolean {
  const s = docs.mission.store.get();
  const r = s.runways?.find((x) => x.id === id);
  if (id !== null && !r) return false;
  const pick = new Set(uids);
  const want = id ?? undefined;
  const changed = s.items.filter((it) => pick.has(it.uid) && canHold(it) && it.runway !== want);
  if (!changed.length) return true;
  const which = new Set(changed.map((it) => it.uid));
  const items = s.items.map((it) => (which.has(it.uid) ? withRunway(it, want) : it));
  let moved: Moved = new Map();
  if (r) {
    const { points, keys, homeAlt } = solverPoints({ ...s, items });
    const res = solve(points, homeAlt, { kind: "move", targets: changed.map((it) => ({ point: keys.indexOf(it.uid), ...heldTarget(r, s.items, it) })) });
    if (!res.ok) {
      note(refusedNote());
      return false;
    }
    moved = movedRows(res, keys);
  }
  putRunways(s.runways ?? [], items, moved, true);
  if (id !== null) glideNote(id);
  return true;
}
