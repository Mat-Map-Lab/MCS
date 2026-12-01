// The mission being edited on the PLAN screen, with undo/redo.
import { getSetting, useSetting } from "../core/settings";
import { createStore, useStore } from "../core/store";
import { vehicleStore } from "../core/telemetry";
import type { Mission, MissionItem } from "../core/types";
import { type Family, PLANE, commandDef, familyOf, getField, isPositional, setField } from "./catalogue";
import { wrapLon } from "./greatCircle";

export interface PlanItem extends MissionItem {
  /** Stable id for the UI (not sent anywhere). */
  uid: number;
}

export interface PlanState {
  home: MissionItem | null;
  items: PlanItem[];
  selected: number | null;
  /** Changed since last load/save/upload. */
  dirty: boolean;
}

let nextUid = 1;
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

export const planStore = createStore<PlanState>({ home: null, items: [], selected: null, dirty: false });

// ---------------------------------------------------------------- undo / redo
type Snapshot = Pick<PlanState, "home" | "items">;
const past: Snapshot[] = [];
const future: Snapshot[] = [];
const HISTORY = 200;
export const historyStore = createStore({ canUndo: false, canRedo: false });
const syncHistory = () => historyStore.set({ canUndo: past.length > 0, canRedo: future.length > 0 });

/** Save the current state for undo (call before a change; drags call it once at drag start). */
export function checkpoint() {
  const s = planStore.get();
  past.push({ home: s.home, items: s.items });
  if (past.length > HISTORY) past.shift();
  future.length = 0;
  syncHistory();
}

function apply(change: (s: PlanState) => Partial<PlanState>, record = true) {
  if (record) checkpoint();
  const s = planStore.get();
  planStore.set({ ...s, ...change(s), dirty: true });
}

export function undo() {
  const prev = past.pop();
  if (!prev) return;
  const s = planStore.get();
  future.push({ home: s.home, items: s.items });
  planStore.set({ ...s, ...prev, dirty: true });
  syncHistory();
}

export function redo() {
  const next = future.pop();
  if (!next) return;
  const s = planStore.get();
  past.push({ home: s.home, items: s.items });
  planStore.set({ ...s, ...next, dirty: true });
  syncHistory();
}

// ---------------------------------------------------------------- planning defaults
export const useDefaultAlt = () => useSetting<number>("plan.defaultAlt", 100);
export const useDefaultFrame = () => useSetting<number>("plan.defaultFrame", 3);
/** Acceptance radius (m) given to new waypoints; 0 = leave it to the autopilot's WP_RADIUS. */
export const useDefaultWpRadius = () => useSetting<number>("plan.defaultWpRadius", 0);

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

// ---------------------------------------------------------------- actions
/** A new waypoint with the planning defaults (altitude, frame, WP radius) as they are now. */
export function newWaypoint(lat: number, lon: number): MissionItem {
  return withCreationDefaults({
    command: 16,
    frame: getSetting("plan.defaultFrame", 3),
    param1: 0,
    param2: 0,
    param3: 0,
    param4: 0,
    x: lat,
    y: lon,
    z: getSetting("plan.defaultAlt", 100),
    autocontinue: true,
  });
}

export function loadMission(m: Mission, dirty = false) {
  checkpoint();
  planStore.set({ home: m.home && normalise(m.home), items: m.items.map(withUid), selected: null, dirty });
}

export function toMission(s: PlanState = planStore.get()): Mission {
  return { home: s.home, items: s.items.map(({ uid: _uid, ...it }) => it) };
}

export function markSaved() {
  planStore.set({ ...planStore.get(), dirty: false });
}

// ---------------------------------------------------------------- jump targets
/** Mission sequence number of items[0]: ArduPilot counts home as item 0, PX4 has no home item.
 *  (On ArduPilot this makes a jump target equal the row number shown in the table.) */
function firstSeq(): number {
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
    return { ...setField(it, "jumpTo", ni + off, family), uid: it.uid };
  });
  return changed ? out : after;
}

/** Like apply(), for changes that insert/remove/reorder items: keeps DO_JUMP targets right. */
function applyStructural(change: (s: PlanState) => Partial<PlanState>) {
  apply((s) => {
    const r = change(s);
    return r.items ? { ...r, items: keepJumpTargets(s.items, r.items) } : r;
  });
}

/** Insert after the selected item (or at the end) and select the new one. */
export function addItem(item: MissionItem, atEnd = true) {
  const s = planStore.get();
  const selIdx = s.items.findIndex((i) => i.uid === s.selected);
  insertItem(item, atEnd || selIdx < 0 ? s.items.length : selIdx + 1);
}

/** Insert at list position `index` (0 = first item after home) and select the new one. */
export function insertItem(item: MissionItem, index: number) {
  const added = withUid(item);
  applyStructural((s) => {
    const items = [...s.items];
    items.splice(Math.max(0, Math.min(index, items.length)), 0, added);
    return { items, selected: added.uid };
  });
}

export function updateItem(uid: number, fn: (it: MissionItem) => MissionItem, record = true) {
  apply((s) => ({ items: s.items.map((it) => (it.uid === uid ? { ...normalise(fn(it)), uid } : it)) }), record);
}

export function removeItem(uid: number) {
  applyStructural((s) => ({ items: s.items.filter((i) => i.uid !== uid), selected: s.selected === uid ? null : s.selected }));
}

export function moveItem(uid: number, delta: number) {
  applyStructural((s) => {
    const items = [...s.items];
    const i = items.findIndex((x) => x.uid === uid);
    const j = i + delta;
    if (i < 0 || j < 0 || j >= items.length) return {};
    [items[i], items[j]] = [items[j], items[i]];
    return { items };
  });
}

/** Items that carry an altitude, and so an altitude frame (not DO_JUMP etc.). */
export const hasAltitude = (it: MissionItem) => commandDef(it.command)?.hasAlt ?? true;

/** Give every altitude-carrying item the same frame (one undo step). The altitude numbers are
 *  kept as they are: only how they are interpreted (Rel / Abs / Ter) changes. */
export function setAllFrames(frame: number) {
  apply((s) => ({ items: s.items.map((it) => (hasAltitude(it) && it.frame !== frame ? { ...it, frame } : it)) }));
}

export function clearMission() {
  apply(() => ({ items: [], selected: null }));
}

export function setHome(lat: number, lon: number, alt?: number, record = true) {
  apply((s) => {
    const base = s.home ?? { command: 16, frame: 0, param1: 0, param2: 0, param3: 0, param4: 0, x: 0, y: 0, z: 0, autocontinue: true };
    return { home: { ...base, x: lat, y: wrapLon(lon), z: alt ?? base.z } };
  }, record);
}

export function select(uid: number | null) {
  planStore.set({ ...planStore.get(), selected: uid });
}
