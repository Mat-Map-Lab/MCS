// Whether terrain may be looked up, for what looks something up without a map. The desktop app:
// the network state Rust owns (core/network.ts, RFC #148) decides every download; here only the
// maps' old saved Online box (gone from the desktop) is handed over once. The web planner: its own saved box, which turns its
// terrain lookups on and off (web/terrain.ts).
import { api } from "./api";
import { backOnlineStore, migrateNetworkSettings } from "./network";
import { WEB } from "./platform";
import { getSetting } from "./settings";
import { createStore } from "./store";

/** The web planner's Terrain box (once the maps' Online box: the setting keeps its name). On
 *  the desktop only read once, to hand an "off" to Rust (migrateNetworkSettings). */
export const MAP_ONLINE_KEY = "map.online";

let saved: Promise<boolean> | null = null;
/** The saved Online box in force (the web: sent to its backend once; the desktop: the old setting
 *  handed to Rust). Terrain lookups wait for it (terrainLegs.ts useGroundLookup), so the PLAN
 *  ground check never downloads a square while offline. False if it couldn't be sent: asked again
 *  next time, and until then a lookup with the box off doesn't go out (mayLookUp). */
export function savedOnlineApplied(): Promise<boolean> {
  saved ??= (WEB ? api.setMapOnline(getSetting(MAP_ONLINE_KEY, true)) : migrateNetworkSettings()).then(
    () => true,
    () => {
      saved = null;
      return false;
    },
  );
  return saved;
}

/** Whether a terrain lookup may go to the backend now: once the saved Online box is in force, or
 *  with the box on (what the backend starts with). The desktop's Rust refuses downloads itself
 *  while offline. */
export async function mayLookUp(): Promise<boolean> {
  if (!WEB) {
    await savedOnlineApplied();
    return true;
  }
  return (await savedOnlineApplied()) || getSetting(MAP_ONLINE_KEY, true);
}

/** Bumped each time the maps go back online, once the backend downloads again (baseMap.tsx;
 *  the desktop: core/network.ts): lookups that found nothing while offline (terrainLegs.ts) ask
 *  again. */
export const mapsOnlineAgainStore = createStore(0);
backOnlineStore.subscribe(() => mapsOnlineAgainStore.update((n) => n + 1));
