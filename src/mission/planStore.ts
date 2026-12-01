// What is being edited on the PLAN screen (and the DATA screen's Waypoints tab): three separate
// documents, one per vehicle list (mission, geofence, rally points), each with its own items,
// selection, unsaved flag and undo history. The "plan mode" picks which one the table and map
// edit; every action works on the active document unless given a kind.
import { getSetting, setSetting, useSetting } from "../core/settings";
import { createStore, useStore } from "../core/store";
import { vehicleStore } from "../core/telemetry";
import type { Mission, MissionItem, MissionKind } from "../core/types";
import { type Family, PLANE, commandDef, familyOf, getField, isPositional, setField } from "./catalogue";
import { wrapLon } from "./greatCircle";

export interface PlanItem extends MissionItem {
  /** Stable id for the UI (not sent anywhere). */
  uid: number;
  /** Fence polygons: the polygon this vertex belongs to (UI only; on the vehicle a polygon is
   *  a run of vertices whose P1 is the vertex count, which `normaliseFence` keeps right). */
  poly?: number;
}

export interface PlanState {
  /** Home: only the mission document has one. */
  home: MissionItem | null;
  items: PlanItem[];
  selected: number | null;
  /** Changed since last load/save/upload. */
  dirty: boolean;
}

export const KINDS: { id: MissionKind; label: string; noun: string }[] = [
  { id: "mission", label: "Mission", noun: "mission" },
  { id: "fence", label: "Fence", noun: "fence" },
  { id: "rally", label: "Rally", noun: "rally points" },
];
export const kindNoun = (k: MissionKind) => KINDS.find((x) => x.id === k)!.noun;

let nextUid = 1;
let nextPoly = 1;
const withUid = (it: MissionItem): PlanItem => ({ ...normalise(it), uid: nextUid++ });

/** Frames whose x/y are latitude/longitude (same list as `is_global` in mission.rs). */
const GLOBAL_FRAMES = new Set([0, 3, 5, 6, 10, 11]);

/**
 * Keep longitude in -180..180. Clicking a repeated copy of the world on the map gives e.g. 218,
 * which would overflow MAVLink's 1e7-scaled int32 on upload.
 */
function normalise<T extends MissionItem>(it: T): T {
  if (!GLOBAL_FRAMES.has(it.frame) || !isPositional(it)) return it;
  const y = wrapLon(it.y);
  return y === it.y ? it : { ...it, y };
}

// ---------------------------------------------------------------- documents
interface Snapshot {
  home: MissionItem | null;
  items: PlanItem[];
}
interface Doc {
  store: ReturnType<typeof createStore<PlanState>>;
  past: Snapshot[];
  future: Snapshot[];
}
const makeDoc = (): Doc => ({
  store: createStore<PlanState>({ home: null, items: [], selected: null, dirty: false }),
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
/** What the PLAN table and map show: one of the vehicle lists, or the map overlays (KML lines
 *  shown for reference; not a vehicle list, see mission/overlays.ts). */
export type PlanMode = MissionKind | "overlay";
const MODE_KEY = "plan.mode";
const savedMode = getSetting<PlanMode>(MODE_KEY, "mission");
/** Which document the table and map edit. Shared by PLAN and DATA, and remembered. */
export const planModeStore = createStore<PlanMode>(savedMode === "overlay" || docs[savedMode] ? savedMode : "mission");
/** The list actions work on: the mode's list, or in Overlay mode the list last edited. */
let lastList: MissionKind = savedMode === "overlay" || !docs[savedMode] ? "mission" : savedMode;
const active = (): MissionKind => lastList;
export const usePlanMode = () => useStore(planModeStore);
/** The vehicle list being edited, or null in Overlay mode. */
export const editingKind = (): MissionKind | null => (planModeStore.get() === "overlay" ? null : lastList);

export function setPlanMode(mode: PlanMode) {
  if (mode === planModeStore.get()) return;
  setSetting(MODE_KEY, mode);
  if (mode !== "overlay") lastList = mode;
  planModeStore.set(mode);
  syncActive();
  syncHistory();
}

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

/** Save the current state for undo (call before a change; drags call it once at drag start). */
export function checkpoint(kind: MissionKind = active()) {
  const d = docs[kind];
  const s = d.store.get();
  d.past.push({ home: s.home, items: s.items });
  if (d.past.length > HISTORY) d.past.shift();
  d.future.length = 0;
  syncHistory();
}

/** Every change goes through here: fence polygons are kept consistent (vertex counts). */
function apply(kind: MissionKind, change: (s: PlanState) => Partial<PlanState>, record = true) {
  if (record) checkpoint(kind);
  const store = docs[kind].store;
  const s = store.get();
  const next = { ...s, ...change(s), dirty: true };
  if (kind === "fence" && next.items !== s.items) next.items = normaliseFence(next.items);
  store.set(next);
}

export function undo(kind: MissionKind = active()) {
  const d = docs[kind];
  const prev = d.past.pop();
  if (!prev) return;
  const s = d.store.get();
  d.future.push({ home: s.home, items: s.items });
  d.store.set({ ...s, ...prev, dirty: true });
  syncHistory();
}

export function redo(kind: MissionKind = active()) {
  const d = docs[kind];
  const next = d.future.pop();
  if (!next) return;
  const s = d.store.get();
  d.past.push({ home: s.home, items: s.items });
  d.store.set({ ...s, ...next, dirty: true });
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

/** Family of the connected vehicle if known, otherwise the user's choice. */
export function currentFamily(): Family {
  const v = vehicleStore.get();
  return (v && familyOf(v.firmware)) || getSetting<Family>("plan.family", PLANE);
}

export function usePlanFamily(): { family: Family; fromVehicle: boolean } {
  const v = useStore(vehicleStore);
  const [manual] = useManualFamily();
  const fromVehicle = v ? familyOf(v.firmware) : null;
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
/** Replace a document's contents (from a vehicle or file). Fence polygons are recognised from
 *  their vertex counts. */
export function loadMission(m: Mission, dirty = false, kind: MissionKind = active()) {
  checkpoint(kind);
  const items = m.items.map(withUid);
  const store = docs[kind].store;
  store.set({
    home: kind === "mission" ? m.home && normalise(m.home) : null,
    items: kind === "fence" ? normaliseFence(assignPolygons(items)) : items,
    selected: null,
    dirty,
  });
}

/** A document as sent to the vehicle or written to a file. Fence and rally files carry the
 *  mission's home too (Mission Planner writes a home line in every .waypoints file); uploads
 *  ignore it for those lists. */
export function toMission(kind: MissionKind = active()): Mission {
  const s = docs[kind].store.get();
  const items = kind === "fence" ? normaliseFence(s.items) : s.items;
  return { home: docs.mission.store.get().home, items: items.map(({ uid: _uid, poly: _poly, ...it }) => it) };
}

export function markSaved(kind: MissionKind = active()) {
  const store = docs[kind].store;
  store.set({ ...store.get(), dirty: false });
}

// ---------------------------------------------------------------- jump targets
/** Mission sequence number of items[0]: ArduPilot counts home as item 0, PX4 has no home item.
 *  (On ArduPilot this makes a jump target equal the row number shown in the table.) */
export function firstSeq(): number {
  return vehicleStore.get()?.firmware === "Px4" ? 0 : 1;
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
    if (target === undefined) return it;
    const oldIdx = target - off;
    if (!Number.isInteger(oldIdx) || oldIdx < 0 || oldIdx >= before.length) return it;
    let ni: number | undefined;
    for (let k = oldIdx; k < before.length && ni === undefined; k++) ni = newIndex.get(before[k].uid);
    for (let k = oldIdx - 1; k >= 0 && ni === undefined; k--) ni = newIndex.get(before[k].uid);
    if (ni === undefined || ni + off === target) return it;
    changed = true;
    return { ...setField(it, "jumpTo", ni + off, family), uid: it.uid, poly: it.poly };
  });
  return changed ? out : after;
}

/** Like apply(), for changes that insert/remove/reorder items: keeps DO_JUMP targets right. */
function applyStructural(kind: MissionKind, change: (s: PlanState) => Partial<PlanState>) {
  apply(kind, (s) => {
    const r = change(s);
    return r.items && kind === "mission" ? { ...r, items: keepJumpTargets(s.items, r.items) } : r;
  });
}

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
export function normaliseFence(items: PlanItem[]): PlanItem[] {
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
    if (at < 0) for (let k = items.length - 1; k >= 0; k--) if (items[k].poly === poly) { at = k; break; }
    // Same type as the polygon it joins.
    const first = items.find((i) => i.poly === poly);
    if (first) v.command = first.command;
    items.splice(at < 0 ? items.length : at + 1, 0, v);
    return { items, selected: v.uid };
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
export function setFenceType(uid: number, command: number, change: (it: MissionItem, command: number) => MissionItem) {
  apply("fence", (s) => {
    const row = s.items.find((i) => i.uid === uid);
    if (!row) return {};
    const toVertex = command === CMD.POLY_IN || command === CMD.POLY_OUT;
    if (isVertex(row) && toVertex) {
      return { items: s.items.map((it) => (it.poly === row.poly ? { ...it, command } : it)) };
    }
    return {
      items: s.items.map((it) =>
        it.uid === uid ? { ...change(it, command), uid, poly: toVertex ? nextPoly++ : undefined } : it,
      ),
    };
  });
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
  apply("fence", (s) => ({ items: s.items.filter((i) => i.poly !== row.poly), selected: null }));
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
    return { items, selected: added.uid };
  });
}

export function updateItem(uid: number, fn: (it: MissionItem) => MissionItem, record = true, kind: MissionKind = active()) {
  apply(kind, (s) => ({ items: s.items.map((it) => (it.uid === uid ? { ...normalise(fn(it)), uid, poly: it.poly } : it)) }), record);
}

export function removeItem(uid: number, kind: MissionKind = active()) {
  applyStructural(kind, (s) => ({ items: s.items.filter((i) => i.uid !== uid), selected: s.selected === uid ? null : s.selected }));
}

export function moveItem(uid: number, delta: number, kind: MissionKind = active()) {
  applyStructural(kind, (s) => {
    const items = [...s.items];
    const i = items.findIndex((x) => x.uid === uid);
    const j = i + delta;
    if (i < 0 || j < 0 || j >= items.length) return {};
    [items[i], items[j]] = [items[j], items[i]];
    return { items };
  });
}

/** Items that carry an altitude, and so an altitude frame (not DO_JUMP, fence points etc.). */
export const hasAltitude = (it: MissionItem) => commandDef(it.command)?.hasAlt ?? true;

/** Give every altitude-carrying item the same frame (one undo step). The altitude numbers are
 *  kept as they are: only how they are interpreted (Rel / Abs / Ter) changes. */
export function setAllFrames(frame: number, kind: MissionKind = active()) {
  apply(kind, (s) => ({ items: s.items.map((it) => (hasAltitude(it) && it.frame !== frame ? { ...it, frame } : it)) }));
}

export function clearMission(kind: MissionKind = active()) {
  apply(kind, () => ({ items: [], selected: null }));
}

/** Home belongs to the mission document. */
export function setHome(lat: number, lon: number, alt?: number, record = true) {
  apply("mission", (s) => {
    const base = s.home ?? blank(16, 0, 0, 0, 0);
    return { home: { ...base, x: lat, y: wrapLon(lon), z: alt ?? base.z } };
  }, record);
}

export function select(uid: number | null, kind: MissionKind = active()) {
  const store = docs[kind].store;
  store.set({ ...store.get(), selected: uid });
}

/** Append several items as one undo step (imports). Vertices keep their `poly` ids. */
export function appendItems(items: (MissionItem & { poly?: number })[], kind: MissionKind = active()) {
  const added = items.map((it) => ({ ...withUid(it), poly: it.poly }));
  apply(kind, (s) => ({ items: [...s.items, ...added], selected: null }));
}
