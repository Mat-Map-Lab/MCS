// The maps going back online, for what looked something up while they were offline.
import { createStore } from "./store";

/** Bumped each time the maps' Online box is turned on, once the backend downloads again
 *  (baseMap.tsx): lookups that found nothing while offline (terrainLegs.ts) ask again. */
export const mapsOnlineAgainStore = createStore(0);
