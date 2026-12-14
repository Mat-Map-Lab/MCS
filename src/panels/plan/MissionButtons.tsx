// Read / Write (vehicle) and Load / Save (.waypoints file) for whichever list is being edited
// (mission, fence or rally points), plus KML import. Used by the Mission panel's toolbar (so
// they also work from the DATA screen).
import { open, save } from "@tauri-apps/plugin-dialog";
import { api } from "../../core/api";
import { PLANNER } from "../../core/platform";
import { useStore, useThrottledStore } from "../../core/store";
import { logMessage, vehicleStore } from "../../core/telemetry";
import type { Mission, MissionKind } from "../../core/types";
import { kindOf } from "../../mission/catalog";
import { loadKml } from "../../mission/kmlImport";
import { docStore, kindNoun, loadMission, markSaved, requestPlanFit, setPlanMode, toMission, usePlanMode } from "../../mission/planStore";
import { readFromVehicle, transferStore, writeToVehicle } from "../../mission/vehicleMission";
import { ConfirmButton } from "../../shell/ConfirmButton";
import { toast } from "../../shell/toast";

const FILTERS = [{ name: "Waypoint files", extensions: ["waypoints", "txt"] }];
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
  // Overlay mode has no vehicle list: only Load KML applies (the list hooks below still need a
  // kind). Survey mode edits the mission (its surveys make mission waypoints).
  const overlay = planMode === "overlay";
  const mode: MissionKind = overlay || planMode === "survey" ? "mission" : planMode;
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
  const progressTitle = transfer
    ? `${transfer.op === "download" ? "Reading" : "Writing"} ${kindNoun(transfer.kind)} ${transfer.done}/${transfer.total}`
    : null;

  const read = (e: React.MouseEvent) =>
    runMissionAction(`Read ${noun}`, async () => loadMission(await readFromVehicle(vehicle!.sysid, mode), false, mode), e.currentTarget.ownerDocument);
  const write = () =>
    runMissionAction(`Write ${noun}`, async () => {
      await writeToVehicle(vehicle!.sysid, toMission(mode), mode);
      markSaved(mode);
    });
  const loadFile = (e: React.MouseEvent) =>
    runMissionAction("Load file", async () => {
      const path = await open({ filters: FILTERS, multiple: false, directory: false });
      if (typeof path !== "string") return;
      loadWaypointsFile(await api.missionLoadFile(path), mode, path);
    }, e.currentTarget.ownerDocument);
  const saveFile = (e: React.MouseEvent) =>
    runMissionAction("Save file", async () => {
      const path = await save({ filters: FILTERS, defaultPath: DEFAULT_NAME[mode] });
      if (!path) return;
      await api.missionSaveFile(path, toMission(mode));
      markSaved(mode);
      logMessage(`Saved ${noun} to ${path}`);
    }, e.currentTarget.ownerDocument);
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
          <button onClick={loadFile} title={`Open a .waypoints file (mission, fence or rally points: each goes to its own list)`}>
            {c ? "Load" : "Load file…"}
          </button>
          <button onClick={saveFile} title={`Save the ${noun} to a .waypoints file (Mission Planner format)`}>
            {c ? "Save" : "Save file…"}
          </button>
          <LoadKmlButton compact={c} />
        </>
      )}
    </>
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
