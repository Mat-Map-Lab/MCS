// "Status" tab: every known telemetry value in a compact table (Mission Planner's Status tab).
import { Trans } from "@lingui/react/macro";
import { FIELDS, fieldUnit, formatField } from "../../core/fields";
import { useThrottledStore } from "../../core/store";
import { vehicleStore } from "../../core/telemetry";
import { useUnits } from "../../core/units";

export function StatusPanel() {
  const v = useThrottledStore(vehicleStore, 250);
  const units = useUnits();
  if (!v)
    return (
      <div className="panel-empty">
        <Trans>No vehicle connected.</Trans>
      </div>
    );
  return (
    <div className="status-panel">
      {FIELDS.map((f) => (
        <div className="status-row" key={f.id}>
          <span className="status-label">{f.label}</span>
          <span className="status-value">{formatField(f, v, units)}</span>
          <span className="status-unit">{fieldUnit(f, units)}</span>
        </div>
      ))}
    </div>
  );
}
