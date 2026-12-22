// The 3D Flight Map's Antenna LOS layer in its Layers panel under "On this map": the switch, and
// while it is on, why the check failed or that there is no ground station to check from. The
// ground stations, the radio and the findings are the plan's, in PLAN > GCS (mission/gcs.ts,
// panels/plan/GcsPanel.tsx); hovering the path shows each station's line there. The model:
// antennaLos.ts.
import { t } from "@lingui/core/macro";
import { LayerToggle } from "../map/MapControls";
import { LOS_CSS, OVERLAP_CSS } from "./antennaLos";

/** The path's scale: seen by two or more, clear, Fresnel zone obstructed, terrain blocked. */
const SWATCH = `linear-gradient(90deg, ${OVERLAP_CSS} 0 25%, ${LOS_CSS.clear} 25% 50%, ${LOS_CSS.fresnel} 50% 75%, ${LOS_CSS.blocked} 75%)`;

export function AntennaLosSection({
  shown,
  setShown,
  noStation,
  error,
}: {
  shown: boolean;
  setShown: (on: boolean) => void;
  /** No ground station to check from (home not known, none placed). */
  noStation: boolean;
  /** Why the check failed (Rust's text), or null. */
  error: string | null;
}) {
  const toggle = (
    <LayerToggle
      label={t`Antenna LOS`}
      swatch={SWATCH}
      checked={shown}
      onChange={setShown}
      title={t`Line of sight from the plan's ground stations (MISSION > GCS), by the best line any of them has: the mission path purple where two or more see it clearly (a window to hand the link over in), green where one does, yellow where the Fresnel zone is obstructed, red where terrain blocks it. Hover the path to see each ground station's line there.`}
    />
  );
  const note = !shown ? null : noStation ? t`No ground station yet: home isn't known and none is placed (MISSION > GCS)` : error;
  if (!note) return toggle;
  return (
    <>
      {toggle}
      <div className="layers-sub" role="group" aria-label={t`Antenna LOS`}>
        <span className={noStation ? "layers-los-now" : "layers-los-error"}>{note}</span>
      </div>
    </>
  );
}
