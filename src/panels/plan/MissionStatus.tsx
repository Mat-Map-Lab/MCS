// The Mission panel's (WaypointTablePanel's) vehicle, editing and home controls for its toolbar,
// and its summary line: what the PLAN "Mission" side panel had before it was folded in.
import { plural, t } from "@lingui/core/macro";
import { Trans } from "@lingui/react/macro";
import { PLANNER } from "../../core/platform";
import { useStore, useThrottledStore } from "../../core/store";
import { vehicleStore } from "../../core/telemetry";
import type { MissionKind } from "../../core/types";
import { type Units, formatQ, useUnits } from "../../core/units";
import { FAMILIES, type Family } from "../../mission/catalog";
import { badPolygons, fenceShapes, fenceSummary } from "../../mission/fence";
import { totalDistance } from "../../mission/geo";
import { activePlanStore, clearMission, historyStore, redo, setHome, undo, useManualFamily, usePlanFamily } from "../../mission/planStore";
import { ConfirmButton } from "../../shell/ConfirmButton";

/** Mission length: meters shown as km (a mission is usually kilometers long), feet as miles. */
export function formatTotal(m: number, units: Units): string {
  if (units.dist === "m") return `${(m / 1000).toFixed(2)} km`;
  if (units.dist === "ft") return formatQ("dist", m, 0, { ...units, dist: "mi" });
  return formatQ("dist", m, 0, units);
}

/** The vehicle family the list is planned for: the connected vehicle's, or chosen here. */
export function PlanFor() {
  const vehicle = useThrottledStore(vehicleStore, 500);
  const { fromVehicle } = usePlanFamily();
  const [manualFamily, setManualFamily] = useManualFamily();
  if (fromVehicle && vehicle) {
    const sysid = vehicle.sysid;
    const firmware = vehicle.firmware;
    return (
      <span className="muted">
        <Trans>
          For{" "}
          <b>
            SYS {sysid} · {firmware}
          </b>
        </Trans>
      </span>
    );
  }
  return (
    <select
      value={manualFamily}
      onChange={(e) => setManualFamily(Number(e.target.value) as Family)}
      title={t`The vehicle type the list is planned for (the connected vehicle's when one is connected)`}
    >
      {FAMILIES.map((f) => (
        <option key={f.id} value={f.id}>
          {f.label}
        </option>
      ))}
    </select>
  );
}

/** Undo / Redo, Clear, and (mission, with a vehicle: not in the web planner) Use vehicle home. */
export function EditButtons({ mode }: { mode: MissionKind }) {
  const plan = useThrottledStore(activePlanStore, 100);
  const history = useStore(historyStore);
  const vehicle = useThrottledStore(vehicleStore, 500);
  return (
    <>
      <button onClick={() => undo()} disabled={!history.canUndo} title={t`Undo (Ctrl+Z)`}>
        ↶ <Trans>Undo</Trans>
      </button>
      <button onClick={() => redo()} disabled={!history.canRedo} title={t`Redo (Ctrl+Y)`}>
        ↷ <Trans>Redo</Trans>
      </button>
      <ConfirmButton
        label={t({ message: "Clear", context: "button: remove every item from the list" })}
        confirmId="missionClear"
        className="danger"
        onConfirm={() => clearMission()}
        disabled={!plan.items.length}
        title={
          mode === "mission"
            ? t`Remove every item from the mission (Undo brings it back)`
            : mode === "fence"
              ? t`Remove every item from the fence (Undo brings it back)`
              : t`Remove every item from the rally points (Undo brings it back)`
        }
      />
      {mode === "mission" && !PLANNER && (
        <button
          disabled={!vehicle?.home}
          onClick={() => vehicle?.home && setHome(vehicle.home.lat, vehicle.home.lon, vehicle.home.alt)}
          title={t`Set home to the vehicle's home position (or right-click the map: Set home here)`}
        >
          <Trans>Use vehicle home</Trans>
        </button>
      )}
    </>
  );
}

/** One line under the table: counts, length, the family planned for, fence problems, unsaved. */
export function MissionSummary({ mode }: { mode: MissionKind }) {
  const plan = useThrottledStore(activePlanStore, 100);
  const { family } = usePlanFamily();
  const units = useUnits();
  const fence = mode === "fence" ? fenceShapes(plan.items) : null;
  const tooSmall = fence ? badPolygons(fence).length : 0;
  const n = plan.items.length;
  const distance = formatTotal(totalDistance(plan.home, plan.items), units);
  const summary = fence ? fenceSummary(fence) : "";
  const familyLabel = FAMILIES.find((f) => f.id === family)?.label;
  return (
    <div className="wp-summary">
      {mode === "mission" && (
        <>
          <span>{plural(n, { one: "# item", other: "# items" })}</span>
          <span>
            <Trans>
              Distance <b>{distance}</b>
            </Trans>
          </span>
        </>
      )}
      {fence && (
        <span
          title={t`The vehicle only uses the fence when it is enabled (ArduPilot: FENCE_ENABLE, and FENCE_TYPE including polygon / circle; FENCE_ACTION sets what happens on a breach).`}
        >
          <Trans>
            Fence <b>{summary}</b>
          </Trans>
        </span>
      )}
      {tooSmall > 0 && (
        <span className="warn-text">{plural(tooSmall, { one: "# polygon has fewer than 3 corners", other: "# polygons have fewer than 3 corners" })}</span>
      )}
      {mode === "rally" && <span>{plural(n, { one: "# rally point", other: "# rally points" })}</span>}
      <span>
        <Trans>
          Planned for <b>{familyLabel}</b>
        </Trans>
      </span>
      {plan.dirty && (
        <span className="pill">
          <Trans>Unsaved changes</Trans>
        </span>
      )}
    </div>
  );
}
