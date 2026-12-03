// PLAN "Mission" panel: Mission / Fence / Rally switch, read/write vehicle, load/save files,
// home, summary. (Defaults for new items are in the Waypoints panel's toolbar; fence drawing
// tools are in the PLAN map's toolbar.)
import { useStore, useThrottledStore } from "../../core/store";
import { vehicleStore } from "../../core/telemetry";
import { type Units, convert, formatQ, unit, useUnits } from "../../core/units";
import { FAMILIES, type Family } from "../../mission/catalogue";
import { badPolygons, fenceShapes, fenceSummary } from "../../mission/fence";
import { totalDistance } from "../../mission/geo";
import {
  activePlanStore,
  clearMission,
  historyStore,
  kindNoun,
  planStore,
  redo,
  setHome,
  undo,
  useManualFamily,
  usePlanFamily,
  usePlanMode,
} from "../../mission/planStore";
import { transferStore } from "../../mission/vehicleMission";
import { ConfirmButton } from "../../shell/ConfirmButton";
import { LoadKmlButton, MissionButtons } from "./MissionButtons";
import { overlayStore } from "../../mission/overlays";
import type { MissionKind } from "../../core/types";
import { PlanModeSwitch } from "./PlanModeSwitch";

/** Mission length: metres shown as km (a mission is usually kilometres long), feet as miles. */
function formatTotal(m: number, units: Units): string {
  if (units.dist === "m") return `${(m / 1000).toFixed(2)} km`;
  if (units.dist === "ft") return formatQ("dist", m, 0, { ...units, dist: "mi" });
  return formatQ("dist", m, 0, units);
}

export function PlanToolsPanel() {
  const mission = useThrottledStore(planStore, 100);
  const plan = useThrottledStore(activePlanStore, 100);
  const planMode = usePlanMode();
  const overlays = useStore(overlayStore);
  // In Overlay mode the panel shows the overlays; the list hooks below use the last list.
  const mode: MissionKind = planMode === "overlay" ? "mission" : planMode;
  const vehicle = useThrottledStore(vehicleStore, 500);
  const history = useStore(historyStore);
  const transfer = useStore(transferStore);
  const { family, fromVehicle } = usePlanFamily();
  const [manualFamily, setManualFamily] = useManualFamily();
  const units = useUnits();
  const altUnit = unit("alt", units).label;
  const altFactor = convert("alt", 1, units);
  const noun = kindNoun(mode);
  const fence = mode === "fence" ? fenceShapes(plan.items) : null;
  const tooSmall = fence ? badPolygons(fence).length : 0;

  if (planMode === "overlay") {
    return (
      <div className="plan-tools">
        <section>
          <PlanModeSwitch />
        </section>
        <section>
          <h4>Map overlays</h4>
          <div className="row">
            <LoadKmlButton />
          </div>
          <div className="summary">
            <span>Overlays</span><b>{overlays.length}</b>
            <span>Shown</span><b>{overlays.filter((o) => o.visible).length}</b>
          </div>
          <div className="muted small fence-note">
            KML shapes drawn on the DATA and PLAN maps as fixed lines, for reference. They can't be dragged or clicked
            and are never sent to the vehicle. Colour, show / hide and remove are in the Waypoints panel.
          </div>
        </section>
      </div>
    );
  }

  return (
    <div className="plan-tools">
      <section>
        <PlanModeSwitch />
      </section>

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
            <span>{transfer.op === "download" ? "Reading" : "Writing"} {kindNoun(transfer.kind)} {transfer.done}/{transfer.total}</span>
          </div>
        )}
        {!vehicle && <div className="muted">Connect a vehicle to read or write its {noun}.</div>}
      </section>

      <section>
        <h4>File</h4>
        <div className="row">
          <MissionButtons show="file" />
          <ConfirmButton label="Clear" confirmId="missionClear" className="danger" onConfirm={() => clearMission()} disabled={!plan.items.length}
            title={`Remove every item from the ${noun} being edited (Undo brings it back)`} />
        </div>
        <div className="row">
          <button onClick={() => undo()} disabled={!history.canUndo} title="Undo (Ctrl+Z)">↶ Undo</button>
          <button onClick={() => redo()} disabled={!history.canRedo} title="Redo (Ctrl+Y)">↷ Redo</button>
          {plan.dirty && <span className="pill">Unsaved changes</span>}
        </div>
      </section>

      <section>
        <h4>Home</h4>
        <div className="row">
          <span className="mono">
            {mission.home ? `${mission.home.x.toFixed(7)}, ${mission.home.y.toFixed(7)}  ${(mission.home.z * altFactor).toFixed(1)} ${altUnit}` : "not set"}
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
          {mode === "mission" && (
            <>
              <span>Items</span><b>{plan.items.length}</b>
              <span>Distance</span><b>{formatTotal(totalDistance(plan.home, plan.items), units)}</b>
            </>
          )}
          {fence && (
            <>
              <span>Fence</span><b>{fenceSummary(fence)}</b>
              {tooSmall > 0 && (
                <><span>Problem</span><b className="warn-text">{tooSmall} polygon{tooSmall === 1 ? " has" : "s have"} fewer than 3 corners</b></>
              )}
            </>
          )}
          {mode === "rally" && (
            <>
              <span>Rally points</span><b>{plan.items.length}</b>
            </>
          )}
          <span>Planned for</span><b>{FAMILIES.find((f) => f.id === family)?.label}</b>
        </div>
        {mode === "fence" && (
          <div className="muted small fence-note">
            The vehicle only uses the fence when it is enabled (ArduPilot: FENCE_ENABLE, and FENCE_TYPE including
            polygon / circle; FENCE_ACTION sets what happens on a breach).
          </div>
        )}
      </section>
    </div>
  );
}
