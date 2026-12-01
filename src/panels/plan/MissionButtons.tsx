// Read / Write (vehicle) and Load / Save (.waypoints file) for the mission being edited. Used by
// the PLAN Mission panel and the Waypoints panel's toolbar (so missions can be written from DATA).
import { open, save } from "@tauri-apps/plugin-dialog";
import { api } from "../../core/api";
import { useStore, useThrottledStore } from "../../core/store";
import { logMessage, vehicleStore } from "../../core/telemetry";
import { loadMission, markSaved, toMission } from "../../mission/planStore";
import { readFromVehicle, transferStore, writeToVehicle } from "../../mission/vehicleMission";
import { ConfirmButton } from "../../shell/ConfirmButton";

const FILTERS = [{ name: "Waypoint files", extensions: ["waypoints", "txt"] }];

/** Run an action; on failure log it and show a toast (in the window the click came from). */
export async function runMissionAction(what: string, fn: () => Promise<unknown>, doc: Document = document) {
  try {
    await fn();
  } catch (e) {
    logMessage(`${what} failed: ${e}`, 3);
    const el = doc.createElement("div");
    el.className = "toast";
    el.textContent = `${what} failed: ${e}`;
    doc.body.appendChild(el);
    setTimeout(() => el.remove(), 6000);
  }
}

export function MissionButtons(props: {
  /** Which groups to show (both by default). */
  show?: "vehicle" | "file" | "both";
  /** Compact labels for a toolbar. */
  compact?: boolean;
}) {
  const vehicle = useThrottledStore(vehicleStore, 500);
  const transfer = useStore(transferStore);
  const busy = transfer !== null;
  const show = props.show ?? "both";
  const c = props.compact;

  const read = (e: React.MouseEvent) =>
    runMissionAction("Read mission", async () => loadMission(await readFromVehicle(vehicle!.sysid)), e.currentTarget.ownerDocument);
  const write = () =>
    runMissionAction("Write mission", async () => {
      await writeToVehicle(vehicle!.sysid, toMission());
      markSaved();
    });
  const loadFile = (e: React.MouseEvent) =>
    runMissionAction("Load file", async () => {
      const path = await open({ filters: FILTERS, multiple: false, directory: false });
      if (typeof path !== "string") return;
      loadMission(await api.missionLoadFile(path));
      logMessage(`Loaded ${path}`);
    }, e.currentTarget.ownerDocument);
  const saveFile = (e: React.MouseEvent) =>
    runMissionAction("Save file", async () => {
      const path = await save({ filters: FILTERS, defaultPath: "mission.waypoints" });
      if (!path) return;
      await api.missionSaveFile(path, toMission());
      markSaved();
      logMessage(`Saved ${path}`);
    }, e.currentTarget.ownerDocument);

  return (
    <>
      {show !== "file" && (
        <>
          <button className="primary" disabled={!vehicle || busy} onClick={read} title={vehicle ? "Download the mission from the vehicle" : "Connect a vehicle to read its mission"}>
            ⇩ Read
          </button>
          <ConfirmButton
            label="⇧ Write"
            confirmLabel="Vehicle is ARMED — write?"
            needsConfirm={!!vehicle?.armed}
            className="primary"
            disabled={!vehicle || busy}
            title={vehicle ? "Upload this mission to the vehicle (replaces its mission)" : "Connect a vehicle to write the mission"}
            onConfirm={write}
          />
          {transfer && c && (
            <span className="muted" title={`${transfer.op} ${transfer.done}/${transfer.total}`}>
              {transfer.op === "download" ? "Reading" : "Writing"} {transfer.done}/{transfer.total}
            </span>
          )}
        </>
      )}
      {show !== "vehicle" && (
        <>
          <button onClick={loadFile} title="Open a .waypoints file">{c ? "Load" : "Load file…"}</button>
          <button onClick={saveFile} title="Save the mission to a .waypoints file">{c ? "Save" : "Save file…"}</button>
        </>
      )}
    </>
  );
}
