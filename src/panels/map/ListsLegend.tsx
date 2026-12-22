// The map's legend for the mission lists (listGroups.ts): which line is what is on the vehicle and
// which is the plan, shown whenever either is drawn, with how they compare.
import { t } from "@lingui/core/macro";
import { Trans } from "@lingui/react/macro";
import type { ListsLegendState } from "./listGroups";
import { MISSION_COLORS } from "./listLayers";

/** `planSolid`: the plan's line stays solid beside the vehicle's (the 3D view while editing). */
export function ListsLegend({ state, planSolid = false }: { state: ListsLegendState; planSolid?: boolean }) {
  const dashed = state.both && !planSolid;
  if (!state.vehicle && !state.plan) return null;
  return (
    // Both drawn: the plan differs from what is on the vehicle (unwritten), outlined loud.
    <div className={`map-lists-legend${state.both ? " differs" : ""}`} role="note" aria-label={t`Mission legend`}>
      {state.vehicle && (
        <div className="legend-row" title={t`The mission, geofence and rally points as read from the selected vehicle`}>
          <span className="legend-line" style={{ borderTopColor: MISSION_COLORS.vehicle }} />
          <Trans>On vehicle</Trans>
        </div>
      )}
      {state.plan && (
        <div className="legend-row" title={t`The plan being edited (MISSION, the Mission panel); Write sends it to the vehicle`}>
          <span
            className={`legend-line${dashed ? " dashed" : ""}`}
            style={
              dashed
                ? { background: `linear-gradient(rgb(0 0 0 / 85%) 1.5px, ${MISSION_COLORS.plan} 1.5px 4.5px, rgb(0 0 0 / 85%) 4.5px)` }
                : { borderTopColor: MISSION_COLORS.plan }
            }
          />
          <Trans context="map legend: the mission plan being edited">Plan</Trans>
        </div>
      )}
      {state.note && <div className="legend-note">{state.note}</div>}
    </div>
  );
}
