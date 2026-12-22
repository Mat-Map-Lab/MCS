// SYSTEM > Settings > Mission planning: the terrain caution distance, how close to the ground (the
// terrain chosen under Map and terrain data) a leg may come before it is marked. Used by the mission table (a waypoint's Alt, a
// DO_JUMP's Jump to: yellow) and the Mission Graph's clearance line (mission/terrainLegs.ts
// useClearance); the only place it is edited.
import { t } from "@lingui/core/macro";
import { Trans } from "@lingui/react/macro";
import { UnitInput } from "../shell/UnitInput";
import { formatQ, unit, useUnits } from "../core/units";
import { CLEARANCE_M, CLEARANCE_MAX_M, setClearance, useClearance } from "../mission/terrainLegs";
import "./system.css";

export function MissionPlanningSetting() {
  const units = useUnits();
  const caution = useClearance();
  const max = formatQ("alt", CLEARANCE_MAX_M, 0, units);
  const standard = formatQ("alt", CLEARANCE_M, 0, units);
  return (
    <section className="system-section">
      <div className="system-head">
        <h3>
          <Trans>Mission planning</Trans>
        </h3>
      </div>
      <div className="system-units">
        <div className="system-unit-row">
          <span className="system-unit-label">
            <Trans>Terrain caution distance</Trans>
            <span className="muted small">
              <Trans>
                A leg that comes closer than this to the terrain (as chosen under Map and terrain data; SRTM includes buildings and trees, the Terrain Tiles are
                bare ground in places such as the US; never towers or wires) is marked yellow in the mission table, one that goes into it red. The Mission Graph
                draws its clearance line here. 0: only legs into the terrain are marked. Up to {max}.
              </Trans>
            </span>
          </span>
          <span className="system-caution">
            <UnitInput q="alt" value={caution} decimals={0} onChange={(m) => setClearance(m)} placeholder={standard} style={{ width: 80 }} />
            <span className="muted">{unit("alt", units).label}</span>
            <button disabled={caution === CLEARANCE_M} onClick={() => setClearance(null)} title={t`Back to the default caution distance`}>
              <Trans>Default ({standard})</Trans>
            </button>
          </span>
          <span />
        </div>
      </div>
    </section>
  );
}
