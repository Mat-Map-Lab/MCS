// The map's legend for the mission lists (listGroups.ts): which line is what is on the vehicle and
// which is the plan, shown whenever either is drawn, with how they compare.
import type { ListsLegendState } from "./listGroups";
import { MISSION_COLORS } from "./listLayers";

export function ListsLegend({ state }: { state: ListsLegendState }) {
  if (!state.vehicle && !state.plan) return null;
  return (
    <div className="map-lists-legend" role="note" aria-label="Mission legend">
      {state.vehicle && (
        <div className="legend-row" title="The mission, geofence and rally points as read from the selected vehicle">
          <span className="legend-line" style={{ borderTopColor: MISSION_COLORS.vehicle }} />
          On vehicle
        </div>
      )}
      {state.plan && (
        <div className="legend-row" title="The plan being edited (MISSION, the Mission panel); Write sends it to the vehicle">
          <span className={`legend-line${state.both ? " dashed" : ""}`} style={{ borderTopColor: MISSION_COLORS.plan }} />
          Plan
        </div>
      )}
      {state.note && <div className="legend-note">{state.note}</div>}
    </div>
  );
}
