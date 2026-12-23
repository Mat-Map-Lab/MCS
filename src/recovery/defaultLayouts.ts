// "Reload with default layouts" on the recovery page: forgets what is most likely to make MCS's page
// crash again as it opens. MCS opens on FLIGHT, so screens the user made are kept: they load only
// when shown.
import { removeSettings } from "../core/settings";

/** MAP_KEYS.threeD (panels/map/mapModes.ts, not imported: it brings the maps along). */
const MAP_3D = "omniMap.3d";

/** The built-in screens' workspaces (shell/screens.ts, not imported: it reads the saved screens, which
 *  may be what is broken). recovery.test.tsx compares the two. */
export const BUILT_IN_WORKSPACES = ["flightData", "plan", "logReview", "sim"];

/** The built-in screens' saved layouts forgotten, and every map back in 2D. */
export function forgetLayouts() {
  const layouts = BUILT_IN_WORKSPACES.map((id) => `layout.${id}.v`);
  removeSettings((k) => k === MAP_3D || k.startsWith(`${MAP_3D}@`) || layouts.some((l) => k.startsWith(l)));
}
