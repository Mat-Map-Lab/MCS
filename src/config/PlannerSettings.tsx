// CONFIG > Planner: settings of MCS itself (not the vehicle). For now the display units, chosen
// per quantity. They change only what is shown and typed in: missions, fences, rally points and
// everything else sent to the vehicle stay in its units (metres, m/s), and parameters are never
// converted.
import { type Quantity, UNIT_CHOICES, formatQ, resetUnits, setUnit, useUnits } from "../core/units";

const ROWS: { q: Quantity; label: string; hint: string; example: number; base: number }[] = [
  { q: "speed", label: "Speed", hint: "Air and ground speed, wind, mission speed changes", example: 25, base: 1 },
  { q: "alt", label: "Altitude", hint: "Altitudes on the HUD, readouts, mission / rally altitudes, SITL ground", example: 120, base: 0 },
  { q: "dist", label: "Distance", hint: "Distance to waypoint / home, mission legs and length, map measuring", example: 2500, base: 0 },
  { q: "short", label: "Radius / short distance", hint: "Loiter, acceptance and fence radii, crosstrack error, WP Radius", example: 60, base: 0 },
  { q: "vspeed", label: "Vertical speed", hint: "Climb / descent rate", example: 2.5, base: 1 },
];

export function PlannerSettings() {
  const units = useUnits();
  return (
    <div className="planner-settings">
      <h2>Planner</h2>
      <section>
        <div className="planner-head">
          <h3>Units</h3>
          <button onClick={resetUnits} title="Metres and metres per second everywhere">Reset to metric</button>
        </div>
        <p className="muted small">
          Used everywhere MCS shows or takes a value: DATA, PLAN, the HUD and the maps. What is sent to the vehicle
          (missions, fences, rally points, commands) is always in the vehicle's own units, metres and m/s, and
          parameters are never converted.
        </p>
        <div className="planner-units">
          {ROWS.map((r) => (
            <label key={r.q} className="planner-unit-row" title={r.hint}>
              <span className="planner-unit-label">
                {r.label}
                <span className="muted small">{r.hint}</span>
              </span>
              <select value={units[r.q]} onChange={(e) => setUnit(r.q, e.target.value)}>
                {UNIT_CHOICES[r.q].map((u) => <option key={u.id} value={u.id}>{u.name}</option>)}
              </select>
              <span className="planner-unit-example muted" title="Example">
                {formatQ(r.q, r.example, r.base, units)}
              </span>
            </label>
          ))}
        </div>
      </section>
    </div>
  );
}
