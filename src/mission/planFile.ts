// The plan as one .mission file (crates/mcs-mission/src/missionfile.rs): the mission (with
// home), the geofence, the rally points, the survey areas, the runways, the map overlays and the
// ground stations (Antenna LOS). Here: what such a file holds, putting one into the editor, and the file
// the plan is linked to (opened from or last saved to: Save writes there). The buttons are panels/plan/MissionButtons.tsx; the copy
// kept across restarts is mission/planAutosave.ts.
import { plural, t } from "@lingui/core/macro";
import { api } from "../core/api";
import { vehicleStore } from "../core/telemetry";
import { getSetting, setSetting } from "../core/settings";
import { createStore } from "../core/store";
import { logMessage } from "../core/telemetry";
import type { ExportFormat, LockAttr, MissionItem, MissionKind, PlanFile, PlanRow, QgcFamily } from "../core/types";
import { COPTER, PLANE, ROVER } from "./catalog";
import { gcsStore, replaceGcs } from "./gcs";
import { overlayStore } from "./overlays";
import { KINDS, currentFamily, docStore, markSavedAt, planMetaStore, requestPlanFit, restoreDoc, savePoint, toMission } from "./planStore";

// ---------------------------------------------------------------- the linked file
const FILE_KEY = "plan.file";
/** The .mission file the plan was opened from or last saved to (null: none yet). This
 *  computer's, kept across restarts. */
export const planFileStore = createStore<string | null>(getSetting<string | null>(FILE_KEY, null));
planFileStore.subscribe(() => setSetting(FILE_KEY, planFileStore.get()));

/** "field3.mission" for "C:\plans\field3.mission". */
export const fileName = (path: string) => path.split(/[\\/]/).pop() || path;

// ---------------------------------------------------------------- the plan as a file
/** What the editor keeps with a row, without its UI-only ids (uid, poly). */
function toRow({
  uid: _uid,
  poly: _poly,
  locks,
  survey,
  runway,
  tangentEntry,
  entryPoint,
  ...it
}: MissionItem & {
  uid?: number;
  poly?: number;
  locks?: readonly LockAttr[];
  survey?: number;
  runway?: number;
  tangentEntry?: boolean;
  entryPoint?: boolean;
}): PlanRow {
  return {
    ...it,
    ...(locks?.length ? { locks: [...locks] } : {}),
    ...(survey !== undefined ? { survey } : {}),
    ...(runway !== undefined ? { runway } : {}),
    ...(tangentEntry ? { tangentEntry } : {}),
    ...(entryPoint ? { entryPoint } : {}),
  };
}

/** Writes of the plan's files, one at a time in the order asked: an older plan's write never lands
 *  over a newer one (Save clicked twice). Each takes the plan as it was when asked (a plan opened
 *  while it waits isn't written to the other plan's file). */
let writes: Promise<unknown> = Promise.resolve();
function inOrder<T>(write: () => Promise<T>): Promise<T> {
  const run = writes.then(write);
  writes = run.catch(() => undefined);
  return run;
}

/** Bumped each time a plan file replaces the plan: a save that finishes after that is about a
 *  plan no longer in the editor. */
let generation = 0;

/** The plan as it is now, as a .mission file holds it. */
export function toPlanFile(): PlanFile {
  const m = docStore("mission").get();
  return {
    ...planMetaStore.get(),
    home: m.home && toRow(m.home),
    mission: m.items.map(toRow),
    fence: docStore("fence").get().items.map(toRow),
    rally: docStore("rally").get().items.map(toRow),
    surveys: m.surveys ?? [],
    overlays: overlayStore.get(),
    gcs: gcsStore.get(),
    ...(m.runways?.length ? { runways: m.runways } : {}),
  };
}

/** Put a plan into the editor, none of its lists marked changed. `history`: "keep" for a file
 *  the user opened (undo takes each list back), "clear" for the plan kept from the last run.
 *  `only` picks which lists to replace (all by default); the overlays and ground stations are
 *  replaced with the mission's. */
export function applyPlanFile(p: PlanFile, history: "clear" | "keep", only: (k: MissionKind) => boolean = () => true) {
  generation++;
  if (only("mission")) {
    restoreDoc("mission", p.home, p.mission, p.surveys, history, p.runways);
    overlayStore.set(p.overlays);
    replaceGcs(p.gcs);
  }
  planMetaStore.set({ name: p.name, notes: p.notes });
  if (only("fence")) restoreDoc("fence", null, p.fence, undefined, history);
  if (only("rally")) restoreDoc("rally", null, p.rally, undefined, history);
}

const count = (p: PlanFile) =>
  [
    plural(p.mission.length, { one: "# mission item", other: "# mission items" }),
    plural(p.fence.length, { one: "# fence item", other: "# fence items" }),
    plural(p.rally.length, { one: "# rally item", other: "# rally items" }),
    plural(p.surveys.length, { one: "# survey", other: "# surveys" }),
    plural(p.overlays.length, { one: "# overlay", other: "# overlays" }),
  ].join(t({ message: ", ", comment: "Separator between the items of a list" }));

/** A .mission file the user opened: it replaces the whole plan (one undo step per list), and
 *  Save writes back to it. */
export function openPlan(p: PlanFile, path: string) {
  applyPlanFile(p, "keep");
  planFileStore.set(path);
  requestPlanFit();
  const what = count(p);
  logMessage(t`Opened ${path}: ${what}`);
}

/** Save the whole plan to a .mission file, which becomes the plan's file; every list is saved. */
export async function savePlan(path: string) {
  const p = toPlanFile();
  const at = KINDS.map((k) => savePoint(k.id));
  const g = generation;
  return inOrder(async () => {
    await api.planSaveFile(path, p);
    const what = count(p);
    // Another plan was opened while this was written: it isn't this file's, nor saved.
    if (g !== generation) {
      logMessage(t`Saved the plan to ${path}: ${what} (another plan has been opened since)`);
      return;
    }
    KINDS.forEach((k, i) => markSavedAt(k.id, at[i]));
    planFileStore.set(path);
    logMessage(t`Saved the plan to ${path}: ${what}`);
  });
}

/** A QGroundControl .plan file the user opened: it replaces the whole plan like a .mission file,
 *  but isn't the plan's file (Save asks for a .mission file). Returns what didn't come over. */
export function importQgcPlan(p: PlanFile, warnings: string[], path: string): string[] {
  applyPlanFile(p, "keep");
  planFileStore.set(null);
  requestPlanFit();
  const what = count(p);
  logMessage(t`Imported ${path}: ${what}`);
  for (const w of warnings) logMessage(`${fileName(path)}: ${w}`, 4);
  return warnings;
}

// ---------------------------------------------------------------- export
/** What a .plan file is written for: the planning family, and PX4 when the vehicle is one. */
function qgcVehicle() {
  const fam = currentFamily();
  const family: QgcFamily = fam === PLANE ? "plane" : fam === COPTER ? "copter" : fam === ROVER ? "rover" : "sub";
  return { family, px4: vehicleStore.get()?.firmware === "Px4" };
}

/** Export the plan as a QGroundControl .plan or a Google Earth .kml file (the lists stay
 *  unsaved: these files can't be opened as the same plan). Returns what the format couldn't hold. */
export async function exportPlan(format: ExportFormat, path: string): Promise<string[]> {
  const p = toPlanFile();
  const vehicle = qgcVehicle();
  return inOrder(async () => {
    const warnings = await api.planExport(path, p, format, vehicle);
    logMessage(t`Exported the plan to ${path}`);
    for (const w of warnings) logMessage(`${fileName(path)}: ${w}`, 4);
    return warnings;
  });
}
/** Extensions of the Mission Planner set: each list in its own QGC WPL 110 file (with home). The
 *  ArduPilot / Mission Planner docs name none for fence and rally files; these are the ones in
 *  common use. */
export const SET_EXTENSIONS: Record<MissionKind, string> = { mission: "waypoints", fence: "fence", rally: "rally" };

/** The three files of a set named like `path` ("field3.waypoints" → field3.waypoints,
 *  field3.fence, field3.rally), in KINDS order. */
export function setPaths(path: string): Record<MissionKind, string> {
  const base = path.replace(/\.(waypoints|txt|fence|rally|mission)$/i, "");
  return { mission: `${base}.${SET_EXTENSIONS.mission}`, fence: `${base}.${SET_EXTENSIONS.fence}`, rally: `${base}.${SET_EXTENSIONS.rally}` };
}

/** What .waypoints files written with the mission leave out, said like the other exports' losses
 *  (convert.rs `waypoints_losses`): the plan's ground stations and runways. */
function waypointsLosses(): string[] {
  return [
    ...(gcsStore.get().points.length ? [t`Ground stations (Antenna LOS) aren't in .waypoints files.`] : []),
    ...(docStore("mission").get().runways?.length ? [t`Runways aren't in .waypoints files.`] : []),
  ];
}

/** Export every list as Mission Planner files (all three, an empty list too, so no older file of
 *  the set is left beside them). Surveys become plain rows; locks and overlays aren't in them.
 *  Returns what the files couldn't hold (the ground stations). */
export async function exportMissionPlannerSet(path: string): Promise<string[]> {
  const paths = setPaths(path);
  // Each list as it is now: one written while another is being written still matches its file.
  const lists = KINDS.map((k) => ({ kind: k.id, at: savePoint(k.id), mission: toMission(k.id) }));
  const warnings = waypointsLosses();
  return inOrder(async () => {
    for (const l of lists) await api.missionSaveFile(paths[l.kind], l.mission);
    for (const l of lists) markSavedAt(l.kind, l.at);
    const files = KINDS.map((k) => paths[k.id]).join(", ");
    logMessage(t`Exported for Mission Planner: ${files}`);
    for (const w of warnings) logMessage(`${fileName(paths.mission)}: ${w}`, 4);
    return warnings;
  });
}

/** Export one list as a .waypoints file (Mission Planner's format); what it couldn't hold (the
 *  mission's: the ground stations). */
export async function exportList(kind: MissionKind, path: string): Promise<string[]> {
  const at = savePoint(kind);
  const mission = toMission(kind);
  const warnings = kind === "mission" ? waypointsLosses() : [];
  return inOrder(async () => {
    await api.missionSaveFile(path, mission);
    markSavedAt(kind, at);
    logMessage(
      kind === "mission" ? t`Exported the mission to ${path}` : kind === "fence" ? t`Exported the fence to ${path}` : t`Exported the rally points to ${path}`,
    );
    for (const w of warnings) logMessage(`${fileName(path)}: ${w}`, 4);
    return warnings;
  });
}
