// Read / Write (vehicle) for whichever list is being edited (mission, fence or rally points), and
// the plan's files: Load (a .mission file: the whole plan; a .waypoints file: the lists in it),
// Save / Save as (.mission, mission/planFile.ts), Export (Mission Planner's .waypoints files),
// Load KML. Used by the Mission panel's toolbar (so they also work from the DATA screen).
import { useEffect, useRef, useState } from "react";
import { ask, open, save } from "@tauri-apps/plugin-dialog";
import { api } from "../../core/api";
import { PLANNER, WEB } from "../../core/platform";
import { canWriteBack } from "../../web/files";
import { useStore, useThrottledStore } from "../../core/store";
import { logMessage, vehicleStore } from "../../core/telemetry";
import type { ExportFormat, Mission, MissionKind } from "../../core/types";
import { kindOf } from "../../mission/catalog";
import { loadKml } from "../../mission/kmlImport";
import { exportList, exportMissionPlannerSet, exportPlan, fileName, importQgcPlan, openPlan, planFileStore, savePlan, setPaths } from "../../mission/planFile";
import {
  docStore,
  editsNoList,
  kindNoun,
  loadMission,
  markSavedAt,
  requestPlanFit,
  savePoint,
  setPlanMode,
  toMission,
  usePlanMode,
} from "../../mission/planStore";
import { readFromVehicle, transferStore, writeToVehicle } from "../../mission/vehicleMission";
import { ConfirmButton } from "../../shell/ConfirmButton";
import { toast } from "../../shell/toast";

const PLAN_EXTENSIONS = ["mission", "plan", "waypoints", "txt", "fence", "rally"];
/** Flight logs: their mission (DataFlash), or the lists transferred (telemetry). PC only. */
const LOG_EXTENSIONS = ["bin", "log", "tlog"];
const OPEN_FILTERS = [
  { name: "Plans and waypoint files", extensions: PLANNER ? PLAN_EXTENSIONS : [...PLAN_EXTENSIONS, ...LOG_EXTENSIONS] },
  { name: "MCS plan", extensions: ["mission"] },
  { name: "QGroundControl plan", extensions: ["plan"] },
  { name: "Waypoint files (Mission Planner)", extensions: ["waypoints", "txt", "fence", "rally"] },
  ...(PLANNER ? [] : [{ name: "Flight logs (the mission in them)", extensions: LOG_EXTENSIONS }]),
];
const PLAN_FILTERS = [{ name: "MCS plan", extensions: ["mission"] }];
const WAYPOINT_FILTERS = [{ name: "Waypoint files", extensions: ["waypoints", "txt"] }];
const DEFAULT_NAME: Record<MissionKind, string> = { mission: "mission.waypoints", fence: "fence.waypoints", rally: "rally.waypoints" };

/** Run an action; on failure log it and show a toast (in the window the click came from). */
export async function runMissionAction(what: string, fn: () => Promise<unknown>, doc: Document = document) {
  try {
    await fn();
  } catch (e) {
    logMessage(`${what} failed: ${e}`, 3);
    toast(`${what} failed: ${e}`, { doc });
  }
}

/**
 * Load a .waypoints file. Mission Planner saves missions, fences and rally points in the same
 * format, so the items are sorted by what they are: each kind found replaces that list (a fence
 * file loaded in Mission mode lands in the fence, and the view switches to it).
 */
function loadWaypointsFile(m: Mission, mode: MissionKind, path: string) {
  const byKind: Record<MissionKind, Mission["items"]> = { mission: [], fence: [], rally: [] };
  for (const it of m.items) byKind[kindOf(it.command)].push(it);
  const found = (Object.keys(byKind) as MissionKind[]).filter((k) => byKind[k].length > 0);
  // An empty file (or only home) clears the current list.
  const targets = found.length ? found : [mode];
  for (const k of targets) loadMission({ home: k === "mission" ? m.home : null, items: byKind[k] }, false, k);
  // The home line of a fence/rally file is Mission Planner's home: keep the mission's own.
  if (!targets.includes(mode)) setPlanMode(targets[0]);
  requestPlanFit();
  const what = targets.map((k) => `${byKind[k].length} ${kindNoun(k)} item${byKind[k].length === 1 ? "" : "s"}`).join(", ");
  logMessage(`Loaded ${path}: ${what}`);
}

export function MissionButtons(props: {
  /** Which groups to show (both by default). */
  show?: "vehicle" | "file" | "both";
  /** Compact labels for a toolbar. */
  compact?: boolean;
}) {
  const vehicle = useThrottledStore(vehicleStore, 500);
  const transfer = useStore(transferStore);
  const planMode = usePlanMode();
  // Overlay and GCS mode have no vehicle list: only Load KML applies in Overlay (the list hooks
  // below still need a kind). Survey mode edits the mission (its surveys make mission waypoints).
  const overlay = planMode === "overlay";
  const mode: MissionKind = editsNoList(planMode) || planMode === "survey" ? "mission" : planMode;
  const busy = transfer !== null;
  // The web planner has no vehicle: files only.
  const show = PLANNER ? (props.show === "vehicle" ? "none" : "file") : (props.show ?? "both");
  const c = props.compact;
  const noun = kindNoun(mode);
  const empty = useStore(docStore(mode)).items.length === 0;
  // Transfer progress fills the Read / Write button from the left instead of adding text next
  // to it, so nothing in the toolbar moves while it runs (the numbers are in the tooltip).
  const progressFill = (op: "download" | "upload"): React.CSSProperties | undefined => {
    if (!transfer || transfer.op !== op) return undefined;
    const pct = transfer.total ? Math.round((100 * transfer.done) / transfer.total) : 0;
    return { backgroundImage: `linear-gradient(to right, rgba(140,198,63,0.55) ${pct}%, transparent ${pct}%)` };
  };
  const progressTitle = transfer ? `${transfer.op === "download" ? "Reading" : "Writing"} ${kindNoun(transfer.kind)} ${transfer.done}/${transfer.total}` : null;

  const read = (e: React.MouseEvent) =>
    runMissionAction(`Read ${noun}`, async () => loadMission(await readFromVehicle(vehicle!.sysid, mode), false, mode), e.currentTarget.ownerDocument);
  const write = () =>
    runMissionAction(`Write ${noun}`, async () => {
      const at = savePoint(mode);
      await writeToVehicle(vehicle!.sysid, toMission(mode), mode);
      markSavedAt(mode, at);
    });
  const linked = useStore(planFileStore);
  // In a browser a file opened (or a name kept from an earlier visit) can't be written back:
  // Save asks, as Save as does, unless the save picker gave this page that very file. Asked
  // again when Save runs (opening a file of that name since drops it without a re-render).
  const writable = (path: string | null) => (path && (!WEB || canWriteBack(path)) ? path : null);
  const planFile = writable(linked);
  const loadFile = (e: React.MouseEvent) => {
    const doc = e.currentTarget.ownerDocument;
    return runMissionAction(
      "Load file",
      async () => {
        const path = await open({ filters: OPEN_FILTERS, multiple: false, directory: false });
        if (typeof path !== "string") return;
        const f = await api.planLoadFile(path);
        if (f.kind === "plan") openPlan(f.plan, path);
        else if (f.kind === "qgc") showLosses(importQgcPlan(f.plan, f.warnings, path), doc);
        else {
          loadWaypointsFile(f.mission, mode, path);
          if (f.kind === "log") showLosses(f.warnings, doc);
        }
      },
      doc,
    );
  };
  const saveAs = async () => {
    const path = await save({ filters: PLAN_FILTERS, defaultPath: linked ? fileName(linked) : "plan.mission" });
    if (path) await savePlan(path);
  };
  const saveFile = (e: React.MouseEvent) =>
    runMissionAction(
      "Save",
      () => {
        const to = writable(planFileStore.get());
        return to ? savePlan(to) : saveAs();
      },
      e.currentTarget.ownerDocument,
    );
  const saveFileAs = (e: React.MouseEvent) => runMissionAction("Save as", saveAs, e.currentTarget.ownerDocument);
  if (show === "none") return null;
  if (overlay) return show === "vehicle" ? null : <LoadKmlButton compact={c} />;

  return (
    <>
      {show !== "file" && (
        <>
          <button
            className="primary"
            disabled={!vehicle || busy}
            onClick={read}
            style={progressFill("download")}
            title={progressTitle ?? (vehicle ? `Download the ${noun} from the vehicle` : `Connect a vehicle to read its ${noun}`)}
          >
            ⇩ Read
          </button>
          <ConfirmButton
            confirmId="missionWriteArmed"
            armed={!!vehicle?.armed}
            label="⇧ Write"
            confirmLabel="ARMED: write?"
            needsConfirm={!!vehicle?.armed}
            className="primary"
            disabled={!vehicle || busy}
            title={
              progressTitle ??
              (vehicle
                ? `Upload this ${noun} to the vehicle (replaces its ${noun}${empty ? "; empty = clears it" : ""})`
                : `Connect a vehicle to write the ${noun}`)
            }
            onConfirm={write}
            style={progressFill("upload")}
          />
        </>
      )}
      {show !== "vehicle" && (
        <>
          <button
            onClick={loadFile}
            title={`Open a .mission file (the whole plan), a QGroundControl .plan file, a .waypoints file (mission, fence or rally points: each goes to its own list)${PLANNER ? "" : ", or a flight log (.bin, .tlog: the mission in it)"}`}
          >
            {c ? "Load" : "Load file…"}
          </button>
          <button
            onClick={saveFile}
            title={
              planFile
                ? `Save the whole plan (mission, fence, rally points, surveys, overlays) to ${planFile}`
                : "Save the whole plan (mission, fence, rally points, surveys, overlays) to a .mission file"
            }
          >
            Save
          </button>
          <button onClick={saveFileAs} title="Save the whole plan to another .mission file, which Save then writes to">
            {c ? "Save as" : "Save as…"}
          </button>
          <ExportMenu kind={mode} />
          <LoadKmlButton compact={c} />
        </>
      )}
    </>
  );
}

/** What a file format couldn't hold (a .plan file's survey, the overlays…): one toast, also in
 *  Messages. */
function showLosses(warnings: string[], doc: Document) {
  if (warnings.length) toast(warnings.join(" "), { severity: "warn", doc, ms: 12000 });
}

/** "Export ▾": other programs' files. One list as a .waypoints file, or all three as a set
 *  (.waypoints, .fence, .rally). The menu opens under the button, or over it near the window's
 *  bottom edge. */
export function ExportMenu({ kind }: { kind: MissionKind }) {
  const [at, setAt] = useState<{ left: number; top?: number; bottom?: number } | null>(null);
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!at) return;
    const doc = ref.current?.ownerDocument ?? document;
    const close = (e: MouseEvent) => {
      if (!ref.current?.contains(e.target as Node)) setAt(null);
    };
    const esc = (e: KeyboardEvent) => e.key === "Escape" && setAt(null);
    doc.addEventListener("mousedown", close);
    doc.addEventListener("keydown", esc);
    return () => {
      doc.removeEventListener("mousedown", close);
      doc.removeEventListener("keydown", esc);
    };
  }, [at]);
  const noun = kindNoun(kind);
  const run = (e: React.MouseEvent, what: string, fn: () => Promise<unknown>) => {
    const doc = e.currentTarget.ownerDocument;
    setAt(null);
    void runMissionAction(what, fn, doc);
  };
  const exportOne = (doc: Document) => async () => {
    const path = await save({ filters: WAYPOINT_FILTERS, defaultPath: DEFAULT_NAME[kind] });
    if (path) showLosses(await exportList(kind, path), doc);
  };
  const exportAs = (format: ExportFormat, ext: string, doc: Document) => async () => {
    const plan = planFileStore.get();
    const base = plan ? fileName(plan).replace(/\.mission$/i, "") : "plan";
    const path = await save({
      filters: [{ name: format === "qgc" ? "QGroundControl plan" : "Google Earth", extensions: [ext] }],
      defaultPath: `${base}.${ext}`,
    });
    if (path) showLosses(await exportPlan(format, path), doc);
  };
  const exportSet = (doc: Document) => async () => {
    const plan = planFileStore.get();
    const path = await save({ filters: WAYPOINT_FILTERS, defaultPath: plan ? fileName(plan).replace(/\.mission$/i, ".waypoints") : "mission.waypoints" });
    if (!path) return;
    // The save dialog asked about the file picked; the set's other files are written too.
    const others = Object.values(setPaths(path)).filter((p) => p !== path);
    const there = await api.planFilesExisting(others);
    if (
      there.length &&
      !(await ask(`${there.map(fileName).join(" and ")} already ${there.length === 1 ? "exists" : "exist"}. Replace ${there.length === 1 ? "it" : "them"}?`, {
        title: "Export",
        kind: "warning",
      }))
    )
      return;
    showLosses(await exportMissionPlannerSet(path), doc);
  };
  return (
    <div className="file-export" ref={ref}>
      <button
        onClick={(e) => {
          if (at) return setAt(null);
          const r = e.currentTarget.getBoundingClientRect();
          const win = e.currentTarget.ownerDocument.defaultView ?? window;
          setAt(r.bottom + 180 > win.innerHeight ? { left: r.left, bottom: win.innerHeight - r.top + 2 } : { left: r.left, top: r.bottom + 2 });
        }}
        title="Save Mission Planner .waypoints files (surveys become plain waypoints; locks and overlays aren't in them)"
      >
        Export ▾
      </button>
      {at && (
        <div className="settings-menu file-export-menu" style={{ left: at.left, top: at.top ?? "auto", bottom: at.bottom ?? "auto" }}>
          <button
            className="settings-item"
            onClick={(e) => run(e, `Export ${noun}`, exportOne(e.currentTarget.ownerDocument))}
            title={`The ${noun} only, as one .waypoints file`}
          >
            This list ({noun}) as .waypoints…
          </button>
          <button
            className="settings-item"
            onClick={(e) => run(e, "Export for Mission Planner", exportSet(e.currentTarget.ownerDocument))}
            title="Mission, fence and rally points as three files with one name: .waypoints, .fence, .rally"
          >
            Mission Planner set (.waypoints, .fence, .rally)…
          </button>
          <button
            className="settings-item"
            onClick={(e) => run(e, "Export for QGroundControl", exportAs("qgc", "plan", e.currentTarget.ownerDocument))}
            title="Mission, fence and rally points in one QGroundControl .plan file"
          >
            QGroundControl plan (.plan)…
          </button>
          <button
            className="settings-item"
            onClick={(e) => run(e, "Export to Google Earth", exportAs("kml", "kml", e.currentTarget.ownerDocument))}
            title="The mission's path, the fence and the rally points, to look at in Google Earth (on the ground: no altitudes)"
          >
            Google Earth (.kml)…
          </button>
        </div>
      )}
    </div>
  );
}

/** "Load KML": pick a .kml / .kmz, then load it as an inclusion zone, an exclusion zone (fence)
 *  or a map overlay (see mission/kmlImport.ts). */
export function LoadKmlButton({ compact }: { compact?: boolean }) {
  return (
    <button
      onClick={(e) => {
        const doc = e.currentTarget.ownerDocument;
        runMissionAction("Load KML", () => loadKml(doc), doc);
      }}
      title="Open a Google Earth .kml / .kmz file and load it as a fence inclusion zone, a fence exclusion zone, or a map overlay"
    >
      {compact ? "Load KML" : "Load KML…"}
    </button>
  );
}
