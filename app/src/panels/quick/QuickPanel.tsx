// "Quick" tab: big readouts, like Mission Planner's. Click ✎ to choose what each box shows and
// how many columns there are; the choice is saved.
import { useState } from "react";
import { FIELDS, FIELD_BY_ID, fieldUnit, formatField } from "../../core/fields";
import { useSetting } from "../../core/settings";
import { useThrottledStore } from "../../core/store";
import { vehicleStore } from "../../core/telemetry";
import { useUnitSystem } from "../../core/units";

const DEFAULT_FIELDS = ["altRel", "groundspeed", "wpDist", "yaw", "climb", "distHome"];
const COLORS = ["#e8e05a", "#6fd3ff", "#ff9a5a", "#9cff6f", "#ff7ad9", "#c9a6ff"];

export function QuickPanel() {
  const v = useThrottledStore(vehicleStore, 100);
  const [units] = useUnitSystem();
  const [fieldIds, setFieldIds] = useSetting<string[]>("quick.fields", DEFAULT_FIELDS);
  const [columns, setColumns] = useSetting<number>("quick.columns", 2);
  const [editing, setEditing] = useState(false);

  const setField = (i: number, id: string) => {
    const next = [...fieldIds];
    next[i] = id;
    setFieldIds(next);
  };

  return (
    <div className="quick-panel">
      <div className="panel-toolbar">
        <button className={editing ? "active" : ""} onClick={() => setEditing(!editing)} title="Customise">
          ✎
        </button>
        {editing && (
          <>
            <label>
              Columns{" "}
              <select value={columns} onChange={(e) => setColumns(Number(e.target.value))}>
                {[1, 2, 3, 4].map((n) => <option key={n}>{n}</option>)}
              </select>
            </label>
            <button onClick={() => setFieldIds([...fieldIds, "altRel"])}>+ Add</button>
            <button onClick={() => setFieldIds(DEFAULT_FIELDS)}>Reset</button>
          </>
        )}
      </div>
      <div className="quick-grid" style={{ gridTemplateColumns: `repeat(${columns}, 1fr)` }}>
        {fieldIds.map((id, i) => {
          const f = FIELD_BY_ID.get(id) ?? FIELDS[0];
          return (
            <div className="quick-cell" key={i}>
              {editing ? (
                <div className="quick-edit">
                  <select value={f.id} onChange={(e) => setField(i, e.target.value)}>
                    {FIELDS.map((o) => <option key={o.id} value={o.id}>{o.label}</option>)}
                  </select>
                  <button onClick={() => setFieldIds(fieldIds.filter((_, j) => j !== i))} title="Remove">✕</button>
                </div>
              ) : (
                <div className="quick-label">
                  {f.label} {fieldUnit(f, units) && <span>({fieldUnit(f, units)})</span>}
                </div>
              )}
              <div className="quick-value" style={{ color: COLORS[i % COLORS.length] }}>
                {formatField(f, v, units)}
              </div>
            </div>
          );
        })}
      </div>
    </div>
  );
}
