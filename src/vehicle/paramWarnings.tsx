// Parameter values MCS warns about in red wherever the parameter is edited (VEHICLE's setup pages,
// Full Parameter Tree, Param Groups): written out under it, not in a tooltip.
import { t } from "@lingui/core/macro";
import { vehicleStore } from "../core/telemetry";

/** FENCE_OPTIONS bit 0: no mode change after a fence breach until back inside the fence. */
const FENCE_NO_MODE_CHANGE = 1;

/**
 * Why this value is dangerous, or null.
 *
 * FENCE_OPTIONS bit 0 (issue #246), on by default on Plane: "Mode changes cannot be executed after
 * the fence breach unless the FENCE_OPTIONS bit 0 is set to 0 … the vehicle must return to within
 * the fence boundary in order to change modes" (Plane and Copter; Rover ignores the bit):
 * https://ardupilot.org/plane/docs/common-geofencing-landing-page.html
 */
export function paramWarning(name: string, value: number | undefined): string | null {
  if (name !== "FENCE_OPTIONS" || value === undefined || !(value & FENCE_NO_MODE_CHANGE)) return null;
  if (vehicleStore.get()?.firmware === "ArduRover") return null;
  const safe = value & ~FENCE_NO_MODE_CHANGE;
  return t`You will not have control of the aircraft after a fence breach: with this set to ${value}, every mode change is refused until the aircraft is back inside the fence. Setting it to ${safe} is strongly recommended.`;
}

/** The warning for the vehicle's value, else for the one about to be written: it stays until the
 *  vehicle has a safe value. */
export const editedParamWarning = (name: string, vehicleValue: number | undefined, edited: number | undefined) =>
  paramWarning(name, vehicleValue) ?? paramWarning(name, edited);

export function ParamWarning({ text }: { text: string | null }) {
  if (!text) return null;
  return (
    <div className="param-warning" role="alert">
      ⚠ {text}
    </div>
  );
}
