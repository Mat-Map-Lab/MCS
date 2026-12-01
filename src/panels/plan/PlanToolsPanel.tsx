// PLAN "Mission" panel: read/write vehicle, load/save .waypoints, home, summary. (Defaults for
// new waypoints, WP Radius and Default Alt, are in the Waypoints panel's toolbar.)
import { useStore, useThrottledStore } from "../../core/store";
import { vehicleStore } from "../../core/telemetry";
import { convert, unit, useUnitSystem } from "../../core/units";
import { FAMILIES, type Family } from "../../mission/catalogue";
import { totalDistance } from "../../mission/geo";
import {
  clearMission,
  historyStore,
  planStore,
  redo,
  setHome,
  undo,
  useManualFamily,
  usePlanFamily,
} from "../../mission/planStore";
import { transferStore } from "../../mission/vehicleMission";
import { ConfirmButton } from "../../shell/ConfirmButton";
import { MissionButtons } from "./MissionButtons";

export function PlanToolsPanel() {
  const plan = useThrottledStore(planStore, 100);
  const vehicle = useThrottledStore(vehicleStore, 500);
  const history = useStore(historyStore);
  const transfer = useStore(transferStore);
  const { family, fromVehicle } = usePlanFamily();
  const [manualFamily, setManualFamily] = useManualFamily();
  const [units] = useUnitSystem();
  const altUnit = unit("alt", units).label;
  const altFactor = convert("alt", 1, units);
  const dist = totalDistance(plan.home, plan.items);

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
          <MissionButtons show="vehicle" />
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
          <MissionButtons show="file" />
          <ConfirmButton label="Clear" className="danger" onConfirm={clearMission} disabled={!plan.items.length} />
        </div>
        <div className="row">
          <button onClick={undo} disabled={!history.canUndo} title="Undo (Ctrl+Z)">↶ Undo</button>
          <button onClick={redo} disabled={!history.canRedo} title="Redo (Ctrl+Y)">↷ Redo</button>
          {plan.dirty && <span className="pill">Unsaved changes</span>}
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
