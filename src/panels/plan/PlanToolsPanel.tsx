// PLAN "Mission" panel: read/write vehicle, load/save .waypoints, defaults, home, summary.
import { open, save } from "@tauri-apps/plugin-dialog";
import { useStore, useThrottledStore } from "../../core/store";
import { logMessage, vehicleStore } from "../../core/telemetry";
import { convert, unit, useUnitSystem } from "../../core/units";
import { api } from "../../core/api";
import { ALT_FRAMES, FAMILIES, type Family } from "../../mission/catalogue";
import { totalDistance } from "../../mission/geo";
import {
  clearMission,
  historyStore,
  loadMission,
  markSaved,
  planStore,
  redo,
  setHome,
  toMission,
  undo,
  useDefaultAlt,
  useDefaultFrame,
  useManualFamily,
  usePlanFamily,
} from "../../mission/planStore";
import { readFromVehicle, transferStore, writeToVehicle } from "../../mission/vehicleMission";
import { ConfirmButton } from "../../shell/ConfirmButton";

const FILTERS = [{ name: "Waypoint files", extensions: ["waypoints", "txt"] }];

async function run(what: string, fn: () => Promise<unknown>) {
  try {
    await fn();
  } catch (e) {
    logMessage(`${what} failed: ${e}`, 3);
    const el = document.createElement("div");
    el.className = "toast";
    el.textContent = `${what} failed: ${e}`;
    document.body.appendChild(el);
    setTimeout(() => el.remove(), 6000);
  }
}

export function PlanToolsPanel() {
  const plan = useThrottledStore(planStore, 100);
  const vehicle = useThrottledStore(vehicleStore, 500);
  const history = useStore(historyStore);
  const transfer = useStore(transferStore);
  const { family, fromVehicle } = usePlanFamily();
  const [manualFamily, setManualFamily] = useManualFamily();
  const [defaultAlt, setDefaultAlt] = useDefaultAlt();
  const [defaultFrame, setDefaultFrame] = useDefaultFrame();
  const [units] = useUnitSystem();
  const altUnit = unit("alt", units).label;
  const altFactor = convert("alt", 1, units);
  const busy = transfer !== null;
  const dist = totalDistance(plan.home, plan.items);

  const read = () =>
    run("Read mission", async () => {
      const m = await readFromVehicle(vehicle!.sysid);
      loadMission(m);
    });

  const write = () =>
    run("Write mission", async () => {
      await writeToVehicle(vehicle!.sysid, toMission());
      markSaved();
    });

  const loadFile = () =>
    run("Load file", async () => {
      const path = await open({ filters: FILTERS, multiple: false, directory: false });
      if (typeof path !== "string") return;
      loadMission(await api.missionLoadFile(path));
      logMessage(`Loaded ${path}`);
    });

  const saveFile = () =>
    run("Save file", async () => {
      const path = await save({ filters: FILTERS, defaultPath: "mission.waypoints" });
      if (!path) return;
      await api.missionSaveFile(path, toMission());
      markSaved();
      logMessage(`Saved ${path}`);
    });

  return (
    <div className="plan-tools">
      <section>
        <h4>Vehicle</h4>
        <div className="row">
          {fromVehicle && vehicle ? (
            <span>Planning for <b>SYS {vehicle.sysid} · {vehicle.firmware}</b></span>
          ) : (
            <label>
              Plan for{" "}
              <select value={manualFamily} onChange={(e) => setManualFamily(Number(e.target.value) as Family)}>
                {FAMILIES.map((f) => <option key={f.id} value={f.id}>{f.label}</option>)}
              </select>
            </label>
          )}
        </div>
        <div className="row">
          <button className="primary" disabled={!vehicle || busy} onClick={read} title="Download the mission from the vehicle">
            ⇩ Read
          </button>
          <ConfirmButton
            label="⇧ Write"
            confirmLabel="Vehicle is ARMED — write?"
            needsConfirm={!!vehicle?.armed}
            className="primary"
            disabled={!vehicle || busy}
            title="Upload this mission to the vehicle (replaces its mission)"
            onConfirm={write}
          />
        </div>
        {transfer && (
          <div className="progress" title={`${transfer.op} ${transfer.done}/${transfer.total}`}>
            <div className="progress-bar" style={{ width: `${transfer.total ? (100 * transfer.done) / transfer.total : 5}%` }} />
            <span>{transfer.op === "download" ? "Reading" : "Writing"} {transfer.done}/{transfer.total}</span>
          </div>
        )}
        {!vehicle && <div className="muted">Connect a vehicle to read or write its mission.</div>}
      </section>

      <section>
        <h4>File</h4>
        <div className="row">
          <button onClick={loadFile}>Load file…</button>
          <button onClick={saveFile}>Save file…</button>
          <ConfirmButton label="Clear" className="danger" onConfirm={clearMission} disabled={!plan.items.length} />
        </div>
        <div className="row">
          <button onClick={undo} disabled={!history.canUndo} title="Undo (Ctrl+Z)">↶ Undo</button>
          <button onClick={redo} disabled={!history.canRedo} title="Redo (Ctrl+Y)">↷ Redo</button>
          {plan.dirty && <span className="pill">Unsaved changes</span>}
        </div>
      </section>

      <section>
        <h4>New waypoints</h4>
        <div className="row">
          <label>
            Alt ({altUnit}){" "}
            <input
              type="number"
              style={{ width: 70 }}
              value={Number((defaultAlt * altFactor).toFixed(1))}
              onChange={(e) => {
                const v = Number(e.target.value);
                if (Number.isFinite(v)) setDefaultAlt(v / altFactor);
              }}
            />
          </label>
          <select value={defaultFrame} onChange={(e) => setDefaultFrame(Number(e.target.value))} title="Altitude reference">
            {ALT_FRAMES.map((f) => <option key={f.id} value={f.id}>{f.label}</option>)}
          </select>
        </div>
      </section>

      <section>
        <h4>Home</h4>
        <div className="row">
          <span className="mono">
            {plan.home ? `${plan.home.x.toFixed(7)}, ${plan.home.y.toFixed(7)}  ${(plan.home.z * altFactor).toFixed(1)} ${altUnit}` : "not set"}
          </span>
        </div>
        <div className="row">
          <button
            disabled={!vehicle?.home}
            onClick={() => vehicle?.home && setHome(vehicle.home.lat, vehicle.home.lon, vehicle.home.alt)}
            title="Use the vehicle's current home position"
          >
            Use vehicle home
          </button>
          <span className="muted">or right-click the map → Set home here</span>
        </div>
      </section>

      <section>
        <h4>Summary</h4>
        <div className="summary">
          <span>Items</span><b>{plan.items.length}</b>
          <span>Distance</span><b>{(dist / 1000).toFixed(2)} km</b>
          <span>Planned for</span><b>{FAMILIES.find((f) => f.id === family)?.label}</b>
        </div>
      </section>
    </div>
  );
}
