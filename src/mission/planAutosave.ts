// The plan kept across restarts: the mission (with home), the geofence, the rally points, the
// survey areas and the map overlays, as one .mission file (crates/mcs-mission/src/missionfile.rs)
// that Rust keeps in %LOCALAPPDATA%\MCS\plan.mission (the web planner: the browser's storage,
// src/web/backend.ts). Restored at startup, saved a moment after each change. It is not the
// user's own file: keeping it doesn't mark a list saved.
import { api } from "../core/api";
import { getSetting, isSettingSaved, removeSettings } from "../core/settings";
import type { LockAttr, MapOverlay, MissionItem, PlanFile, PlanRestore, PlanRow } from "../core/types";
import { toast } from "../shell/toast";
import { overlayStore } from "./overlays";
import { docStore, restoreDoc } from "./planStore";
import { type LatLonPair, type Survey, type SurveySettings, defaultSettings } from "./survey";

/** At most one save this long after a change (a drag sends many changes). */
export const SAVE_DELAY_MS = 1000;

/** What the editor keeps with a row, without its UI-only ids (uid, poly). */
function toRow({ uid: _uid, poly: _poly, locks, survey, ...it }: MissionItem & { uid?: number; poly?: number; locks?: readonly LockAttr[]; survey?: number }): PlanRow {
  return { ...it, ...(locks?.length ? { locks: [...locks] } : {}), ...(survey !== undefined ? { survey } : {}) };
}

/** Name and notes of the kept plan (nothing edits them yet): written back as they came. */
let meta = { name: "", notes: "" };

/** The plan as it is now, as a .mission file holds it. */
export function toPlanFile(): PlanFile {
  const m = docStore("mission").get();
  return {
    ...meta,
    home: m.home && toRow(m.home),
    mission: m.items.map(toRow),
    fence: docStore("fence").get().items.map(toRow),
    rally: docStore("rally").get().items.map(toRow),
    surveys: m.surveys ?? [],
    overlays: overlayStore.get(),
  };
}

/** Put the kept plan back. A list that already has something in it (the vehicle's, read on a
 *  connect that came first; vehicleMission.ts) or was changed is left as it is. */
export function restorePlan(p: PlanFile) {
  meta = { name: p.name, notes: p.notes };
  const empty = (k: "mission" | "fence" | "rally") => {
    const s = docStore(k).get();
    return !s.dirty && s.items.length === 0 && !(s.surveys?.length);
  };
  if (empty("mission")) restoreDoc("mission", p.home, p.mission, p.surveys);
  if (empty("fence")) restoreDoc("fence", null, p.fence);
  if (empty("rally")) restoreDoc("rally", null, p.rally);
  if (!overlayStore.get().length) overlayStore.set(p.overlays);
}

// ---------------------------------------------------------------- settings of older versions
// Before .mission files, survey areas and map overlays were kept in settings (the mission wasn't
// kept at all). Read once into the plan, then removed; profile.test.ts lists them as retired.
const OLD_SURVEYS = "plan.surveys.v1";
const OLD_OVERLAYS = "map.overlays";

const isPair = (p: unknown): p is LatLonPair =>
  Array.isArray(p) && p.length === 2 && p.every((x) => typeof x === "number" && Number.isFinite(x)) && Math.abs(p[0]) <= 90;

/** A saved survey as it can be used (settings may carry anything): null if it can't. */
export function savedSurvey(v: unknown): Survey | null {
  if (!v || typeof v !== "object") return null;
  const o = v as Partial<Survey>;
  if (typeof o.id !== "number" || !Number.isSafeInteger(o.id) || o.id < 1 || o.id > 1e9 || !Array.isArray(o.area) || !o.area.every(isPair)) return null;
  const st = o.settings && typeof o.settings === "object" ? o.settings : {};
  const base = defaultSettings(100, 3);
  // Only known settings, each of its default's type.
  const settings = Object.fromEntries(
    Object.entries(base).map(([k, d]) => {
      const x = (st as Record<string, unknown>)[k];
      return [k, typeof x === typeof d || (k === "start" && (x === "auto" || [0, 1, 2, 3].includes(x as number))) ? x : d];
    }),
  ) as unknown as SurveySettings;
  return { id: o.id, name: typeof o.name === "string" ? o.name : `Survey ${o.id}`, area: o.area, settings };
}

const isOverlay = (o: unknown): o is MapOverlay => {
  const v = o as Partial<MapOverlay> | null;
  return !!v && typeof v.id === "number" && v.id >= 0 && Number.isSafeInteger(v.id) && typeof v.name === "string" && Array.isArray(v.shapes);
};

/** The plan from settings of an older MCS, if there is one; the settings are removed. */
export function planFromOldSettings(): PlanFile | null {
  if (!isSettingSaved(OLD_SURVEYS) && !isSettingSaved(OLD_OVERLAYS)) return null;
  const s = getSetting<unknown>(OLD_SURVEYS, []);
  const o = getSetting<unknown>(OLD_OVERLAYS, []);
  const ids = new Set<number>();
  const surveys = (Array.isArray(s) ? s : []).map(savedSurvey).filter((v): v is Survey => v !== null && !ids.has(v.id) && !!ids.add(v.id));
  const overlays = (Array.isArray(o) ? o : []).filter(isOverlay).map((v) => ({
    id: v.id,
    name: v.name,
    file: typeof v.file === "string" ? v.file : "",
    color: typeof v.color === "string" ? v.color : "#00e5ff",
    visible: v.visible !== false,
    shapes: v.shapes,
  }));
  removeSettings((k) => k === OLD_SURVEYS || k === OLD_OVERLAYS);
  return { name: "", notes: "", home: null, mission: [], fence: [], rally: [], surveys, overlays };
}

// ---------------------------------------------------------------- start
let started = false;

/** Restore the kept plan, then keep it after every change. Called once at startup; the UI
 *  doesn't wait for it. */
export async function startPlanAutosave() {
  if (started) return;
  started = true;
  let r: PlanRestore;
  try {
    r = await api.planRestore();
  } catch (e) {
    r = { plan: null, problem: `The plan from the last run couldn't be read: ${e}` };
  }
  const old = r.plan || r.problem ? null : planFromOldSettings();
  if (r.plan ?? old) restorePlan((r.plan ?? old)!);
  if (r.problem) toast(r.problem, { severity: "warn", ms: 15000 });

  // The settings just moved into the plan are saved at once; otherwise only after a change.
  let last = old ? "" : JSON.stringify(toPlanFile());
  let timer: ReturnType<typeof setTimeout> | null = null;
  let failed = false;
  const save = () => {
    timer = null;
    const plan = toPlanFile();
    const text = JSON.stringify(plan);
    if (text === last) return;
    last = text;
    api.planAutosave(plan).then(
      () => (failed = false),
      (e) => {
        last = ""; // try again on the next change
        if (failed) return; // said once until it works again
        failed = true;
        toast(`The plan couldn't be kept for the next run: ${e}`, { severity: "warn" });
      },
    );
  };
  const later = () => {
    timer ??= setTimeout(save, SAVE_DELAY_MS);
  };
  for (const k of ["mission", "fence", "rally"] as const) docStore(k).subscribe(later);
  overlayStore.subscribe(later);
  // Closing the window: what changed in the last second too.
  window.addEventListener("pagehide", () => {
    if (timer) clearTimeout(timer);
    save();
  });
  if (old) save();
}
