// Whether terrain may be looked up, for what looks something up without a map. The desktop app:
// the network state Rust owns (core/network.ts, RFC #148) decides every download; here only the
// maps' old saved Online box (now gone) is handed over once. The web planner always looks up.
import { backOnlineStore, migrateNetworkSettings } from "./network";
import { createStore } from "./store";

let saved: Promise<boolean> | null = null;
/** The desktop's old saved Online box handed to Rust (once; nothing to do on the web). Terrain
 *  lookups wait for it (terrainLegs.ts useGroundLookup), so the PLAN ground check never downloads
 *  a square on a PC that was offline before the update. False if it couldn't be handed over:
 *  tried again next time. */
export function savedOnlineApplied(): Promise<boolean> {
  saved ??= migrateNetworkSettings().then(
    () => true,
    () => {
      saved = null;
      return false;
    },
  );
  return saved;
}

/** Whether a terrain lookup may go to the backend now: once the old setting is handed over. Rust
 *  refuses downloads itself while offline. */
export async function mayLookUp(): Promise<boolean> {
  await savedOnlineApplied();
  return true;
}

/** Bumped each time the maps go back online, once the backend downloads again (baseMap.tsx;
 *  the desktop: core/network.ts): lookups that found nothing while offline (terrainLegs.ts) ask
 *  again. */
export const mapsOnlineAgainStore = createStore(0);
backOnlineStore.subscribe(() => mapsOnlineAgainStore.update((n) => n + 1));
