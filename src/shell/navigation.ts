// Which top-menu screen is shown, so code outside App can switch it (e.g. ⚙ > Units… opens
// SETTINGS > General).
import { PLANNER } from "../core/platform";
import { setSetting } from "../core/settings";
import { createStore } from "../core/store";

/** The first screen: DATA, or PLAN in the web planner (which has no DATA). */
export const HOME_SCREEN = PLANNER ? "plan" : "data";

export const screenStore = createStore(HOME_SCREEN);

/** The page VEHICLE shows first. */
export const VEHICLE_HOME = "preflight";

/** Show a VEHICLE page (ids in VehicleView's GROUPS). */
export function openVehiclePage(page: string) {
  setSetting("vehicle.page", page);
  screenStore.set("vehicle");
}

/** Show a SETTINGS page (ids in SystemView). */
export function openSystemPage(page: string) {
  setSetting("system.page", page);
  screenStore.set("system");
}
