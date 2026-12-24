// The plan kept across restarts: the mission (with home), the geofence, the rally points, the
// survey areas, the map overlays and the ground stations, as one .mission file (crates/mcs-mission/src/missionfile.rs)
// that Rust keeps in %LOCALAPPDATA%\MCS\plan.mission (the web planner: the browser's storage,
// src/web/backend.ts). Restored at startup, saved a moment after each change. It is not the
// user's own file: keeping it doesn't mark a list saved.
import { t } from "@lingui/core/macro";
import { api } from "../core/api";
import { WEB } from "../core/platform";
import { getSetting, isSettingSaved, removeSettings } from "../core/settings";
import type { MapOverlay, MissionKind, PlanFile, PlanRestore } from "../core/types";
import { screenStore } from "../shell/navigation";
import { toast } from "../shell/toast";
import { DEFAULT_GCS, OLD_ANTENNA_LOS, gcsStore } from "./gcs";
import { overlayStore } from "./overlays";
import { keepLastHome } from "./lastHome";
import { applyPlanFile, openPlan, toPlanFile } from "./planFile";
import { docStore } from "./planStore";
import { type LatLonPair, type Survey, type SurveySettings, defaultSettings } from "./survey";

/** At most one save this long after a change (a drag sends many changes). */
export const SAVE_DELAY_MS = 1000;

/** Put the kept plan back. A list that already has something in it (the vehicle's, read on a
 *  connect that came first; vehicleMission.ts) or was changed is left as it is. */
export function restorePlan(p: PlanFile) {
  const empty = (k: MissionKind) => {
    const s = docStore(k).get();
    return (
      !s.dirty &&
      s.items.length === 0 &&
      !s.surveys?.length &&
      !s.runways?.length &&
      (k !== "mission" || (!overlayStore.get().length && isDefaultGcs(gcsStore.get())))
    );
  };
  applyPlanFile(p, "clear", empty);
}

// ---------------------------------------------------------------- settings of older versions
// Before .mission files, survey areas and map overlays were kept in settings (the mission wasn't
// kept at all); before plans had ground stations, the 3D Flight Map's Antenna LOS antenna was a
// setting too (mission/gcs.ts). Read once into the plan, then removed; profile.test.ts lists them
// as retired.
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

/** The plan from settings of an older MCS, if there is one (removed by `forgetOldSettings` once
 *  it is kept). */
export async function planFromOldSettings(): Promise<PlanFile | null> {
  if (!isSettingSaved(OLD_SURVEYS) && !isSettingSaved(OLD_OVERLAYS) && !isSettingSaved(OLD_ANTENNA_LOS)) return null;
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
  // Its reader only when there is one (not at startup otherwise).
  const gcs = (isSettingSaved(OLD_ANTENNA_LOS) && (await import("./gcsEdit")).gcsFromOldSetting(getSetting<unknown>(OLD_ANTENNA_LOS, null))) || DEFAULT_GCS;
  return { name: "", notes: "", home: null, mission: [], fence: [], rally: [], surveys, overlays, gcs };
}

/** The older settings, once a plan holding them is kept. */
function forgetOldSettings() {
  removeSettings((k) => k === OLD_SURVEYS || k === OLD_OVERLAYS || k === OLD_ANTENNA_LOS);
}

/** A value as text, object keys sorted: two records are the same when these are. */
function canonical(v: unknown): string {
  if (Array.isArray(v)) return `[${v.map(canonical).join(",")}]`;
  if (v && typeof v === "object") {
    const o = v as Record<string, unknown>;
    return `{${Object.keys(o)
      .sort()
      .filter((k) => o[k] !== undefined)
      .map((k) => `${JSON.stringify(k)}:${canonical(o[k])}`)
      .join(",")}}`;
  }
  return JSON.stringify(v) ?? "null";
}

/** Ground stations as a plan without any has them (home only, the plugin's radio). */
export const isDefaultGcs = (g: PlanFile["gcs"]) => canonical(g) === canonical(DEFAULT_GCS);

/** Whether `p` holds every survey and overlay of `old` as it is there, every field (a record of
 *  the same id with other settings, name or color doesn't count), and its ground stations. */
export function holdsOld(p: PlanFile, old: PlanFile): boolean {
  const has = new Set([...p.surveys.map((s) => `s${canonical(s)}`), ...p.overlays.map((o) => `o${canonical(o)}`)]);
  return (
    old.surveys.every((s) => has.has(`s${canonical(s)}`)) &&
    old.overlays.every((o) => has.has(`o${canonical(o)}`)) &&
    (isDefaultGcs(old.gcs) || canonical(p.gcs) === canonical(old.gcs))
  );
}

/** The older settings when the plan kept now won't hold them (a kept plan was there already, or
 *  MCS was started with a file): a .mission file of their own beside the kept plan, then removed.
 *  If that can't be written they stay, for the next run. */
async function keepOldAside(old: PlanFile) {
  try {
    const where = await api.planKeepAside(old);
    forgetOldSettings();
    toast(t`The survey areas, map overlays and Antenna LOS ground stations an older MCS kept in its settings were saved to ${where}: open it to use them.`, {
      severity: "info",
      ms: 20000,
    });
  } catch (e) {
    const error = String(e);
    toast(
      t`The survey areas, map overlays and Antenna LOS ground stations an older MCS kept in its settings couldn't be saved to a file of their own (${error}); they stay in the settings for the next run.`,
      { severity: "warn", ms: 15000 },
    );
  }
}

// ---------------------------------------------------------------- start
let started = false;

/** Open the .mission file MCS was started with, if any; whether one was opened. */
async function openStartupFile(): Promise<boolean> {
  let path: string | null = null;
  try {
    path = await api.planStartupFile();
    if (!path) return false;
    const f = await api.planLoadFile(path);
    if (f.kind !== "plan") throw new Error(t`not an MCS plan`);
    openPlan(f.plan, path);
    screenStore.set("plan");
    return true;
  } catch (e) {
    const error = String(e);
    toast(path ? t`${path} couldn't be opened: ${error}` : t`The file MCS was started with couldn't be opened: ${error}`, { severity: "warn", ms: 15000 });
    return false;
  }
}

/** Restore the kept plan, then keep it after every change. Called once at startup; the UI
 *  doesn't wait for it. */
export async function startPlanAutosave() {
  if (started) return;
  started = true;
  // The UI works while this waits: an edit made meanwhile is kept like any other.
  const before = JSON.stringify(toPlanFile());
  let r: PlanRestore;
  try {
    r = await api.planRestore();
  } catch (e) {
    const error = String(e);
    r = { plan: null, problem: t`The plan from the last run couldn't be read: ${error}` };
  }
  // Settings of an older MCS: moved into the plan when none was kept, and removed only once a
  // plan holding them is kept. If they can't be read (their reader didn't load) they stay as they
  // are, for the next run, and the plan is restored and kept as usual.
  let old: PlanFile | null = null;
  if (!r.problem) {
    try {
      old = await planFromOldSettings();
    } catch (e) {
      void api.systemLogWrite("warn", `settings of an older MCS not read into the plan, kept for the next run: ${e}`).catch(() => {});
    }
  }
  // After every wait above: an edit made during any of them is kept at once.
  const editedMeanwhile = JSON.stringify(toPlanFile()) !== before;
  // A kept plan holding them already (moved in by an earlier run whose removal didn't last):
  // removed now, so they can't come back over a later choice (ground stations set back to none).
  if (r.plan && old && holdsOld(r.plan, old)) {
    forgetOldSettings();
    old = null;
  }
  // The old Antenna LOS antenna joins a kept plan that has no ground stations of its own (it was
  // this PC's, as the kept plan is): no file of its own for it.
  let merged = false;
  if (r.plan && old && !isDefaultGcs(old.gcs) && isDefaultGcs(r.plan.gcs)) {
    r = { ...r, plan: { ...r.plan, gcs: old.gcs } };
    merged = true;
  }
  if (r.plan ?? old) restorePlan((r.plan ?? old)!);
  if (r.problem) toast(r.problem, { severity: "warn", ms: 15000 });
  // The plan as it is kept now, as the editor shows it ("": not kept as shown): every save is
  // compared with it, so whatever differs when saving starts (the old settings moved in, an
  // edit made at any point of the start, a file opened) is kept at once.
  let last = editedMeanwhile || merged || (old && !r.plan) ? "" : JSON.stringify(toPlanFile());
  // Started with a .mission file (double-clicked, Open with): it replaces the restored plan (undo
  // brings that back), on the PLAN screen.
  if (!WEB) await openStartupFile();
  // Old settings the editor doesn't hold now (a kept plan came first, or the file opened
  // replaced them) aren't lost with the next save: they get a file of their own. (The web
  // planner has no such file to open: they stay in its settings.)
  if (old && !holdsOld(toPlanFile(), old)) {
    if (!WEB) await keepOldAside(old);
    old = null;
  }

  let timer: ReturnType<typeof setTimeout> | null = null;
  let failed = false;
  // One save at a time: a change made while one runs is saved when it is done, so an older
  // plan never lands after a newer one.
  let saving = false;
  let again = false;
  const save = () => {
    timer = null;
    if (saving) {
      again = true;
      return;
    }
    keepLastHome();
    const plan = toPlanFile();
    const text = JSON.stringify(plan);
    if (text === last) return;
    saving = true;
    api
      .planAutosave(plan)
      .then(
        () => {
          last = text;
          failed = false;
          // Removed only when what was kept holds them (an edit could have taken them out).
          if (old && holdsOld(plan, old)) {
            forgetOldSettings();
            old = null;
          }
        },
        (e) => {
          if (failed) return; // said once until it works again (the next change tries again)
          failed = true;
          const error = String(e);
          toast(t`The plan couldn't be kept for the next run: ${error}`, { severity: "warn" });
        },
      )
      .finally(() => {
        saving = false;
        if (again) {
          again = false;
          save();
        }
      });
  };
  const later = () => {
    timer ??= setTimeout(save, SAVE_DELAY_MS);
  };
  for (const k of ["mission", "fence", "rally"] as const) docStore(k).subscribe(later);
  overlayStore.subscribe(later);
  gcsStore.subscribe(later);
  // Closing the window: what changed in the last second too.
  window.addEventListener("pagehide", () => {
    if (timer) clearTimeout(timer);
    save();
  });
  save();
}
