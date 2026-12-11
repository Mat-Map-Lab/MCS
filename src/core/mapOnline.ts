// The maps' Online box, for what looks something up without a map: the saved box applied at
// start, and the maps going back online.
import { api } from "./api";
import { getSetting } from "./settings";
import { createStore } from "./store";

/** The maps' Online box (a setting; terrain downloads follow it too). */
export const MAP_ONLINE_KEY = "map.online";

let saved: Promise<boolean> | null = null;
/** The saved Online box, sent to the backend once (it starts online, and a map's controls send
 *  the box only when they are up). Terrain lookups wait for it (terrainLegs.ts useGroundLookup),
 *  so the PLAN ground check never downloads a square while the box is off. False if it couldn't be
 *  sent: asked again next time, and until then a lookup with the box off doesn't go out
 *  (mayLookUp). */
export function savedOnlineApplied(): Promise<boolean> {
  saved ??= api.setMapOnline(getSetting(MAP_ONLINE_KEY, true)).then(
    () => true,
    () => {
      saved = null;
      return false;
    },
  );
  return saved;
}

/** Whether a terrain lookup may go to the backend now: once the saved Online box is in force, or
 *  with the box on (what the backend starts with). */
export async function mayLookUp(): Promise<boolean> {
  return (await savedOnlineApplied()) || getSetting(MAP_ONLINE_KEY, true);
}

/** Bumped each time the maps' Online box is turned on, once the backend downloads again
 *  (baseMap.tsx): lookups that found nothing while offline (terrainLegs.ts) ask again. */
export const mapsOnlineAgainStore = createStore(0);
