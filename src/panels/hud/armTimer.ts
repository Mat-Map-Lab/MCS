// When the selected vehicle armed, so the HUD shows "ARMED" only for a few seconds afterwards.
// Tracked from the vehicle store (not while drawing), so it is right even if no HUD was on screen
// at the moment of arming. A vehicle that is already armed when it is first seen (connecting,
// or switching vehicles) counts as just armed.
import { vehicleStore } from "../../core/telemetry";

export const ARMED_SHOW_MS = 5000;

let sysid: number | null = null;
let armed = false;
let armedAt = 0;

function update() {
  const v = vehicleStore.get();
  if (!v) {
    sysid = null;
    armed = false;
    return;
  }
  if (v.sysid !== sysid) {
    sysid = v.sysid;
    armed = false;
  }
  if (v.armed && !armed) armedAt = Date.now();
  armed = v.armed;
}

vehicleStore.subscribe(update);
update();

/** When the selected vehicle armed (Date.now() ms), or null while it is disarmed. */
export function armedSince(): number | null {
  return armed ? armedAt : null;
}

/** True while "ARMED" should be on the HUD: armed, and armed less than ARMED_SHOW_MS ago. */
export function armedBannerVisible(now = Date.now()): boolean {
  return armed && now - armedAt < ARMED_SHOW_MS;
}
