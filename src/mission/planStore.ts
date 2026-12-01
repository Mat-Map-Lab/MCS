// The mission being edited on the PLAN screen, with undo/redo.
import { getSetting, useSetting } from "../core/settings";
import { createStore, useStore } from "../core/store";
import { vehicleStore } from "../core/telemetry";
import type { Mission, MissionItem } from "../core/types";
import { type Family, PLANE, familyOf, isPositional } from "./catalogue";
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
export function newWaypoint(lat: number, lon: number): MissionItem {
  return {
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
  };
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

/** Insert after the selected item (or at the end) and select the new one. */
export function addItem(item: MissionItem, atEnd = true) {
  const added = withUid(item);
  apply((s) => {
    const items = [...s.items];
    const selIdx = s.items.findIndex((i) => i.uid === s.selected);
    const at = atEnd || selIdx < 0 ? items.length : selIdx + 1;
    items.splice(at, 0, added);
    return { items, selected: added.uid };
  });
}

export function updateItem(uid: number, fn: (it: MissionItem) => MissionItem, record = true) {
  apply((s) => ({ items: s.items.map((it) => (it.uid === uid ? { ...normalise(fn(it)), uid } : it)) }), record);
}

export function removeItem(uid: number) {
  apply((s) => ({ items: s.items.filter((i) => i.uid !== uid), selected: s.selected === uid ? null : s.selected }));
}

export function moveItem(uid: number, delta: number) {
  apply((s) => {
    const items = [...s.items];
    const i = items.findIndex((x) => x.uid === uid);
    const j = i + delta;
    if (i < 0 || j < 0 || j >= items.length) return {};
    [items[i], items[j]] = [items[j], items[i]];
    return { items };
  });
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
