// Which top-menu screen is shown, so code outside App can switch it (e.g. ⚙ > Units… opens
// CONFIG > System).
import { WEB } from "../core/platform";
import { setSetting } from "../core/settings";
import { createStore } from "../core/store";

/** The first screen: DATA, or PLAN in the web planner (which has no DATA). */
export const HOME_SCREEN = WEB ? "plan" : "data";

export const screenStore = createStore(HOME_SCREEN);

/** Show a CONFIG page (ids in ConfigView's PAGES). */
export function openConfigPage(page: string) {
  setSetting("config.page", page);
  screenStore.set("config");
}
