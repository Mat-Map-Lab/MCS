// Read / Write (vehicle) for whichever list is being edited (mission, fence or rally points), and
// the plan's files: Load (a .mission file: the whole plan; a .waypoints file: the lists in it),
// Save / Save as (.mission, mission/planFile.ts), Export (Mission Planner's .waypoints files),
// Load KML. Used by the Mission panel's toolbar (so they also work from the DATA screen).
import { plural, t } from "@lingui/core/macro";
import { Trans } from "@lingui/react/macro";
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
import { docStore, editsNoList, loadMission, markSavedAt, requestPlanFit, savePoint, setPlanMode, toMission, usePlanMode } from "../../mission/planStore";
import { readFromVehicle, showInPlan, transferStore, writeToVehicle } from "../../mission/vehicleMission";
import { ConfirmButton } from "../../shell/ConfirmButton";
import { toast } from "../../shell/toast";

const PLAN_EXTENSIONS = ["mission", "plan", "waypoints", "txt", "fence", "rally"];
/** Flight logs: their mission (DataFlash), or the lists transferred (telemetry). PC only. */
const LOG_EXTENSIONS = ["bin", "log", "tlog"];
const openFilters = () => [
  { name: t`Plans and waypoint files`, extensions: PLANNER ? PLAN_EXTENSIONS : [...PLAN_EXTENSIONS, ...LOG_EXTENSIONS] },
  { name: t`MCS plan`, extensions: ["mission"] },
  { name: t`QGroundControl plan`, extensions: ["plan"] },
  { name: t`Waypoint files (Mission Planner)`, extensions: ["waypoints", "txt", "fence", "rally"] },
  ...(PLANNER ? [] : [{ name: t`Flight logs (the mission in them)`, extensions: LOG_EXTENSIONS }]),
];
const planFilters = () => [{ name: t`MCS plan`, extensions: ["mission"] }];
const waypointFilters = () => [{ name: t`Waypoint files`, extensions: ["waypoints", "txt"] }];

/** One of three texts, by list: whole sentences, so each reads right in every language. */
const byKind = (kind: MissionKind, texts: Record<MissionKind, string>) => texts[kind];
const DEFAULT_NAME: Record<MissionKind, string> = { mission: "mission.waypoints", fence: "fence.waypoints", rally: "rally.waypoints" };

/** Run an action (`what`: its name as shown); on failure log it and show a toast (in the window
 *  the click came from). */
export async function runMissionAction(what: string, fn: () => Promise<unknown>, doc: Document = document) {
  try {
    await fn();
  } catch (e) {
    const error = String(e);
    const text = t`${what} failed: ${error}`;
    logMessage(text, 3);
    toast(text, { doc });
  }
}

/**
 * Load a .waypoints file. Mission Planner saves missions, fences and rally points in the same
 * format, so the items are sorted by what they are: each kind found replaces that list (a fence
 * file loaded in Mission mode lands in the fence, and the view switches to it).
 */
function loadWaypointsFile(m: Mission, mode: MissionKind, path: string) {
  const lists: Record<MissionKind, Mission["items"]> = { mission: [], fence: [], rally: [] };
  for (const it of m.items) lists[kindOf(it.command)].push(it);
  const found = (Object.keys(lists) as MissionKind[]).filter((k) => lists[k].length > 0);
  // An empty file (or only home) clears the current list.
  const targets = found.length ? found : [mode];
  for (const k of targets) loadMission({ home: k === "mission" ? m.home : null, items: lists[k] }, false, k);
  // The home line of a fence/rally file is Mission Planner's home: keep the mission's own.
  if (!targets.includes(mode)) setPlanMode(targets[0]);
  requestPlanFit();
  const what = targets
    .map((k) =>
      byKind(k, {
        mission: plural(lists[k].length, { one: "# mission item", other: "# mission items" }),
        fence: plural(lists[k].length, { one: "# fence item", other: "# fence items" }),
        rally: plural(lists[k].length, { one: "# rally item", other: "# rally items" }),
      }),
    )
    .join(t({ message: ", ", comment: "Separator between the items of a list" }));
  logMessage(t`Loaded ${path}: ${what}`);
}

/** The Read / Write buttons' tooltip while a transfer runs. */
function transferTitle(op: "download" | "upload", kind: MissionKind, done: number, total: number): string {
  if (op === "download")
    return byKind(kind, {
      mission: t`Reading mission ${done}/${total}`,
      fence: t`Reading fence ${done}/${total}`,
      rally: t`Reading rally points ${done}/${total}`,
    });
  return byKind(kind, {
    mission: t`Writing mission ${done}/${total}`,
    fence: t`Writing fence ${done}/${total}`,
    rally: t`Writing rally points ${done}/${total}`,
  });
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
  const mode: MissionKind = editsNoList(planMode) || planMode === "survey" || planMode === "runway" ? "mission" : planMode;
  const busy = transfer !== null;
  // The web planner has no vehicle: files only.
  const show = PLANNER ? (props.show === "vehicle" ? "none" : "file") : (props.show ?? "both");
  const c = props.compact;
  const empty = useStore(docStore(mode)).items.length === 0;
  // Transfer progress fills the Read / Write button from the left instead of adding text next
  // to it, so nothing in the toolbar moves while it runs (the numbers are in the tooltip).
  const progressFill = (op: "download" | "upload"): React.CSSProperties | undefined => {
    if (!transfer || transfer.op !== op) return undefined;
    const pct = transfer.total ? Math.round((100 * transfer.done) / transfer.total) : 0;
    return { backgroundImage: `linear-gradient(to right, rgba(140,198,63,0.55) ${pct}%, transparent ${pct}%)` };
  };
  const progressTitle = transfer ? transferTitle(transfer.op, transfer.kind, transfer.done, transfer.total) : null;

  const read = (e: React.MouseEvent) => {
    const doc = e.currentTarget.ownerDocument;
    const sysid = vehicle!.sysid;
    return runMissionAction(
      byKind(mode, { mission: t`Read mission`, fence: t`Read fence`, rally: t`Read rally points` }),
      async () => showInPlan(sysid, await readFromVehicle(sysid, mode), mode, doc),
      doc,
    );
  };
  // Which of the two write buttons runs: that one shows the progress.
  const [writingFast, setWritingFast] = useState(false);
  const write = (fast: boolean) => {
    setWritingFast(fast);
    return runMissionAction(byKind(mode, { mission: t`Write mission`, fence: t`Write fence`, rally: t`Write rally points` }), async () => {
      const at = savePoint(mode);
      await writeToVehicle(vehicle!.sysid, toMission(mode), mode, fast);
      markSavedAt(mode, at);
    });
  };
  const linked = useStore(planFileStore);
  // In a browser a file opened (or a name kept from an earlier visit) can't be written back:
  // Save asks, as Save as does, unless the save picker gave this page that very file. Asked
  // again when Save runs (opening a file of that name since drops it without a re-render).
  const writable = (path: string | null) => (path && (!WEB || canWriteBack(path)) ? path : null);
  const planFile = writable(linked);
  const loadFile = (e: React.MouseEvent) => {
    const doc = e.currentTarget.ownerDocument;
    return runMissionAction(
      t`Load file`,
      async () => {
        const path = await open({ filters: openFilters(), multiple: false, directory: false });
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
    const path = await save({ filters: planFilters(), defaultPath: linked ? fileName(linked) : "plan.mission" });
    if (path) await savePlan(path);
  };
  const saveFile = (e: React.MouseEvent) =>
    runMissionAction(
      t({ message: "Save", context: "action: save the plan" }),
      () => {
        const to = writable(planFileStore.get());
        return to ? savePlan(to) : saveAs();
      },
      e.currentTarget.ownerDocument,
    );
  const saveFileAs = (e: React.MouseEvent) => runMissionAction(t`Save as`, saveAs, e.currentTarget.ownerDocument);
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
            title={
              progressTitle ??
              (vehicle
                ? byKind(mode, {
                    mission: t`Download the mission from the vehicle`,
                    fence: t`Download the fence from the vehicle`,
                    rally: t`Download the rally points from the vehicle`,
                  })
                : byKind(mode, {
                    mission: t`Connect a vehicle to read its mission`,
                    fence: t`Connect a vehicle to read its fence`,
                    rally: t`Connect a vehicle to read its rally points`,
                  }))
            }
          >
            ⇩ <Trans context="button: read from the vehicle">Read</Trans>
          </button>
          <ConfirmButton
            confirmId="missionWriteArmed"
            armed={!!vehicle?.armed}
            label={`⇧ ${t({ message: "Write", context: "button: write to the vehicle" })}`}
            confirmLabel={t`ARMED: write?`}
            needsConfirm={!!vehicle?.armed}
            className="primary"
            disabled={!vehicle || busy}
            title={
              progressTitle ??
              (vehicle
                ? empty
                  ? byKind(mode, {
                      mission: t`Upload this mission to the vehicle (replaces its mission; empty = clears it)`,
                      fence: t`Upload this fence to the vehicle (replaces its fence; empty = clears it)`,
                      rally: t`Upload these rally points to the vehicle (replaces its rally points; empty = clears them)`,
                    })
                  : byKind(mode, {
                      mission: t`Upload this mission to the vehicle (replaces its mission)`,
                      fence: t`Upload this fence to the vehicle (replaces its fence)`,
                      rally: t`Upload these rally points to the vehicle (replaces its rally points)`,
                    })
                : byKind(mode, {
                    mission: t`Connect a vehicle to write the mission`,
                    fence: t`Connect a vehicle to write the fence`,
                    rally: t`Connect a vehicle to write the rally points`,
                  }))
            }
            onConfirm={() => write(false)}
            style={writingFast ? undefined : progressFill("upload")}
          />
          <ConfirmButton
            confirmId="missionWriteArmed"
            armed={!!vehicle?.armed}
            label={`⇧ ${t({ message: "Write Fast", context: "button: write to the vehicle" })}`}
            confirmLabel={t`ARMED: write?`}
            needsConfirm={!!vehicle?.armed}
            disabled={!vehicle || busy}
            title={
              progressTitle ??
              (vehicle
                ? t`Write for a slow or poor radio link: sends several items at a time instead of waiting for the vehicle to ask for each one. Like Write, it replaces what is on the vehicle (empty = clears it) and is done only when the vehicle confirms.`
                : byKind(mode, {
                    mission: t`Connect a vehicle to write the mission`,
                    fence: t`Connect a vehicle to write the fence`,
                    rally: t`Connect a vehicle to write the rally points`,
                  }))
            }
            onConfirm={() => write(true)}
            style={writingFast ? progressFill("upload") : undefined}
          />
        </>
      )}
      {show !== "vehicle" && (
        <>
          <button
            onClick={loadFile}
            title={
              PLANNER
                ? t`Open a .mission file (the whole plan), a QGroundControl .plan file, a .waypoints file (mission, fence or rally points: each goes to its own list)`
                : t`Open a .mission file (the whole plan), a QGroundControl .plan file, a .waypoints file (mission, fence or rally points: each goes to its own list), or a flight log (.bin, .tlog: the mission in it)`
            }
          >
            {c ? t({ message: "Load", context: "button: open a plan file" }) : t`Load file…`}
          </button>
          <button
            onClick={saveFile}
            title={
              planFile
                ? t`Save the whole plan (mission, fence, rally points, surveys, overlays) to ${planFile}`
                : t`Save the whole plan (mission, fence, rally points, surveys, overlays) to a .mission file`
            }
          >
            <Trans context="button: save the plan">Save</Trans>
          </button>
          <button onClick={saveFileAs} title={t`Save the whole plan to another .mission file, which Save then writes to`}>
            {c ? t`Save as` : t`Save as…`}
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
  const run = (e: React.MouseEvent, what: string, fn: () => Promise<unknown>) => {
    const doc = e.currentTarget.ownerDocument;
    setAt(null);
    void runMissionAction(what, fn, doc);
  };
  const exportOne = (doc: Document) => async () => {
    const path = await save({ filters: waypointFilters(), defaultPath: DEFAULT_NAME[kind] });
    if (path) showLosses(await exportList(kind, path), doc);
  };
  const exportAs = (format: ExportFormat, ext: string, doc: Document) => async () => {
    const plan = planFileStore.get();
    const base = plan ? fileName(plan).replace(/\.mission$/i, "") : "plan";
    const path = await save({
      filters: [{ name: format === "qgc" ? t`QGroundControl plan` : "Google Earth", extensions: [ext] }],
      defaultPath: `${base}.${ext}`,
    });
    if (path) showLosses(await exportPlan(format, path), doc);
  };
  const exportSet = (doc: Document) => async () => {
    const plan = planFileStore.get();
    const path = await save({ filters: waypointFilters(), defaultPath: plan ? fileName(plan).replace(/\.mission$/i, ".waypoints") : "mission.waypoints" });
    if (!path) return;
    // The save dialog asked about the file picked; the set's other files are written too.
    const others = Object.values(setPaths(path)).filter((p) => p !== path);
    const there = await api.planFilesExisting(others);
    const files = there.map(fileName).join(t({ message: " and ", comment: "Between two file names" }));
    if (
      there.length &&
      !(await ask(plural(there.length, { one: `${files} already exists. Replace it?`, other: `${files} already exist. Replace them?` }), {
        title: t({ message: "Export", context: "dialog title: export the plan" }),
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
        title={t`Save Mission Planner .waypoints files (surveys become plain waypoints; locks and overlays aren't in them)`}
      >
        <Trans context="button: export the plan">Export</Trans> ▾
      </button>
      {at && (
        <div className="settings-menu file-export-menu" style={{ left: at.left, top: at.top ?? "auto", bottom: at.bottom ?? "auto" }}>
          <button
            className="settings-item"
            onClick={(e) =>
              run(
                e,
                byKind(kind, { mission: t`Export mission`, fence: t`Export fence`, rally: t`Export rally points` }),
                exportOne(e.currentTarget.ownerDocument),
              )
            }
            title={byKind(kind, {
              mission: t`The mission only, as one .waypoints file`,
              fence: t`The fence only, as one .waypoints file`,
              rally: t`The rally points only, as one .waypoints file`,
            })}
          >
            {byKind(kind, {
              mission: t`This list (mission) as .waypoints…`,
              fence: t`This list (fence) as .waypoints…`,
              rally: t`This list (rally points) as .waypoints…`,
            })}
          </button>
          <button
            className="settings-item"
            onClick={(e) => run(e, t`Export for Mission Planner`, exportSet(e.currentTarget.ownerDocument))}
            title={t`Mission, fence and rally points as three files with one name: .waypoints, .fence, .rally`}
          >
            <Trans>Mission Planner set (.waypoints, .fence, .rally)…</Trans>
          </button>
          <button
            className="settings-item"
            onClick={(e) => run(e, t`Export for QGroundControl`, exportAs("qgc", "plan", e.currentTarget.ownerDocument))}
            title={t`Mission, fence and rally points in one QGroundControl .plan file`}
          >
            <Trans>QGroundControl plan (.plan)…</Trans>
          </button>
          <button
            className="settings-item"
            onClick={(e) => run(e, t`Export to Google Earth`, exportAs("kml", "kml", e.currentTarget.ownerDocument))}
            title={t`The mission's path, the fence and the rally points, to look at in Google Earth (on the ground: no altitudes)`}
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
        runMissionAction(t`Load KML`, () => loadKml(doc), doc);
      }}
      title={t`Open a Google Earth .kml / .kmz file and load it as a fence inclusion zone, a fence exclusion zone, or a map overlay`}
    >
      {compact ? t`Load KML` : t`Load KML…`}
    </button>
  );
}
