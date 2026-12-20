// The plan's home, remembered for when the plan has none (a plan opened or read without one): where
// the 3D Flight Map starts with no vehicle (panels/map3d/planView.ts). Kept with the plan
// (planAutosave.ts).
import { getSetting, setSetting } from "../core/settings";
import { planStore } from "./planStore";

export const LAST_HOME_KEY = "plan.lastHome";

/** A home position: degrees, m AMSL. */
export interface HomePlace {
  lat: number;
  lon: number;
  alt: number;
}

/** The plan's home, or null when it isn't set (0, 0 is not set). */
export function planHome(): HomePlace | null {
  const h = planStore.get().home;
  return h && (h.x !== 0 || h.y !== 0) ? { lat: h.x, lon: h.y, alt: h.z } : null;
}

/** Remember the plan's home, if it has one. */
export function keepLastHome() {
  const h = planHome();
  const was = getSetting<HomePlace | null>(LAST_HOME_KEY, null);
  if (h && (!was || was.lat !== h.lat || was.lon !== h.lon || was.alt !== h.alt)) setSetting(LAST_HOME_KEY, h);
}
