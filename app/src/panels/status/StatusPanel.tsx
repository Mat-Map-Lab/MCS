// "Status" tab: every known telemetry value in a compact table (Mission Planner's Status tab).
import { FIELDS, fieldUnit, formatField } from "../../core/fields";
import { useThrottledStore } from "../../core/store";
import { vehicleStore } from "../../core/telemetry";
import { useUnitSystem } from "../../core/units";

export function StatusPanel() {
  const v = useThrottledStore(vehicleStore, 250);
  const [units] = useUnitSystem();
  if (!v) return <div className="panel-empty">No vehicle connected.</div>;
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
