// The Expected path's (expectedPath.ts) switch in Layers and its labels, the same on the 2D maps
// (map/ExpectedPathLayer.tsx) and in the 3D view. One setting per Map tab for all of them.
import { t } from "@lingui/core/macro";
import { type Units, formatQ } from "../../core/units";
import { LayerToggle } from "../map/MapControls";
import type { TightLoiter } from "./expectedPath";

/** Whether a Map tab shows the expected path, in 2D and 3D (saved before the 2D maps had it). */
export const EXPECTED_KEY = "map3d.expectedPath";

/** The expected path's color, map data: the same in every theme (scene3d.ts EXPECTED: its RGBA). */
export const EXPECTED_CSS = "#d933bf";

const expectedHelp = () =>
  t`An estimate of what the aircraft will fly of the mission, from its parameters: airspeed, turns (L1 navigation, bank limit), climbs and descents (TECS). Hypothetical performance, not a prediction to rely on: still air, and an aircraft that achieves what its parameters ask for. Climbs in steep turns may take a little longer than shown. Don't use it to judge terrain or obstacle clearance.`;

/** The switch in Layers; `off`: why there can't be a path (greyed out), or null. */
export function ExpectedPathToggle({ on, onChange, off }: { on: boolean; onChange: (on: boolean) => void; off: string | null }) {
  return (
    <LayerToggle
      label={t`Expected path`}
      swatch={EXPECTED_CSS}
      checked={on && off === null}
      disabled={off !== null}
      onChange={onChange}
      title={off === null ? expectedHelp() : `${off} ${expectedHelp()}`}
    />
  );
}

/** The label on a loiter too tight to fly, and its tooltip. */
export function tightLabel(tight: TightLoiter, units: Units): { text: string; title: string } {
  const item = tight.index + 1;
  const radius = formatQ("short", tight.radius, 0, units);
  const least = formatQ("short", tight.least, 0, units);
  const speed = formatQ("speed", tight.speed, 0, units);
  const bank = tight.bank.toFixed(0);
  return {
    text: t`Too tight: min ~${least}`,
    title: t`Item ${item}: a ${radius} circle is tighter than this aircraft turns: about ${least} at ${speed} and its ${bank}° bank limit, in still air. It may keep circling beside it and never go on with the mission, whatever the expected path shows after it.`,
  };
}
