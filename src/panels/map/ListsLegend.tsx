// The map's legend for the mission lists (listGroups.ts): which line is what is on the vehicle and
// which is the plan, shown whenever either is drawn, with how they compare, their homes included
// (mission/homeMatch.ts): live, since the vehicle sets its home again as it arms.
import { t } from "@lingui/core/macro";
import { Trans } from "@lingui/react/macro";
import { useSyncExternalStore } from "react";
import { useStoreValue } from "../../core/store";
import { selectedSysidStore, snapshotStore } from "../../core/telemetry";
import { subscribeUnits } from "../../core/units";
import { planStore } from "../../mission/planStore";
import type { HomeMatch } from "../../mission/homeMatch";
import { homeMatchNow, vehicleMissionStore } from "../../mission/vehicleMission";
import type { ListsLegendState } from "./listGroups";
import { MISSION_COLORS } from "./listLayers";

const HOME_SOURCES = [snapshotStore, selectedSysidStore, planStore, vehicleMissionStore];
const subscribeHome = (fn: () => void) => {
  const off = [...HOME_SOURCES.map((s) => s.subscribe(fn)), subscribeUnits(fn)];
  return () => off.forEach((u) => u());
};
/** The match as text, so telemetry draws it again only when it changes. */
const homeNow = () => JSON.stringify(homeMatchNow());

function HomeNote({ heightsFromPlan }: { heightsFromPlan: boolean }) {
  const home = JSON.parse(useSyncExternalStore(subscribeHome, homeNow)) as HomeMatch;
  if (home.is === "noPlan") return null;
  if (home.is === "same")
    return (
      <div className="legend-note">
        <Trans>Home matches</Trans>
      </div>
    );
  const title = t`Relative altitudes are measured from the vehicle's home, which it sets again as it arms. Use vehicle home (MISSION, the Mission panel) puts the plan's there.`;
  if (home.is !== "off")
    return (
      <div className="legend-note warn" title={title}>
        {heightsFromPlan ? <Trans>No vehicle home yet: heights from the plan's home</Trans> : <Trans>No vehicle home yet</Trans>}
      </div>
    );
  const { distance, height } = home;
  return (
    <div className="legend-note warn" title={title}>
      {home.higher ? (
        <Trans>
          Vehicle home {distance} away, {height} higher
        </Trans>
      ) : (
        <Trans>
          Vehicle home {distance} away, {height} lower
        </Trans>
      )}
    </div>
  );
}

/** `planSolid`: the plan's line stays solid beside the vehicle's (the 3D view while editing).
 *  `heightsFromPlan`: the vehicle's mission is drawn above the plan's home (drawnVehicleMission). */
export function ListsLegend({
  state,
  planSolid = false,
  heightsFromPlan = false,
}: {
  state: ListsLegendState;
  planSolid?: boolean;
  heightsFromPlan?: boolean;
}) {
  const hasMission = useStoreValue(planStore, (p) => p.items.length > 0);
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
      {((state.note && hasMission) || heightsFromPlan) && <HomeNote heightsFromPlan={heightsFromPlan} />}
    </div>
  );
}
