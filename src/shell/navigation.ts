// Which top-menu screen is shown, so code outside App can switch it (e.g. ⚙ > Units… opens
// CONFIG > Planner).
import { setSetting } from "../core/settings";
import { createStore } from "../core/store";

export const screenStore = createStore("data");

/** Show a CONFIG page (ids in ConfigView's PAGES). */
export function openConfigPage(page: string) {
  setSetting("config.page", page);
  screenStore.set("config");
}
