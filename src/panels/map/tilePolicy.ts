// Google / Bing map tiles: their tile servers are not offered for use by other programs, so MCS
// downloads missing ones only when the user turns that on (SYSTEM > Settings or Online services:
// the Google and Bing groups of the network settings, Rust's since RFC #148; off by default) and
// never when the PC's policy locks it off (registry, read by Rust: mcs_net::policy). Tiles already in the cache are
// shown, and a Google / Bing source is offered in the map menus only when the cache has its tiles
// or downloads are on (mapTypes.ts shownMapTypes). The Rust side enforces it; this keeps the UI's
// view of it.
import { api } from "../../core/api";
import { applyDataDir } from "../../core/dataDir";
import { getSetting, setSetting } from "../../core/settings";
import { migrateNetworkSettings, userChoseNetwork } from "../../core/network";
import { WEB } from "../../core/platform";
import { createStore } from "../../core/store";
import type { TilePolicy } from "../../core/types";

export const COMMERCIAL_TILES_KEY = "map.commercialTiles";

/** What Rust enforces now; null until it has answered. */
export const tilePolicyStore = createStore<TilePolicy | null>(null);

/** Bumped when Google / Bing downloads are turned on: maps point those layers at a new URL, so
 *  tiles that were missing (404) a moment ago are asked for again. */
export const commercialReloadStore = createStore(0);

function adopt(p: TilePolicy) {
  const was = tilePolicyStore.get()?.commercialDownloads ?? false;
  tilePolicyStore.set(p);
  if (p.commercialDownloads && !was) commercialReloadStore.update((n) => n + 1);
}

/** What Rust enforces (each map asks on start; cheap). The desktop app keeps the choice in Rust
 *  (the old UI setting is handed over once: migrateNetworkSettings); the web planner has no Google
 *  or Bing and answers from its saved setting. */
export function applyCommercialTiles(): Promise<TilePolicy> {
  const ask = WEB
    ? api.setCommercialTiles(getSetting(COMMERCIAL_TILES_KEY, false))
    : migrateNetworkSettings().then(() => api.tilePolicy());
  return ask.then((p) => {
    adopt(p);
    return p;
  });
}

/** Ask Rust again (after the Google or Bing group's setting changed on SYSTEM > Online services). */
export function refreshTilePolicy(): Promise<TilePolicy> {
  return api.tilePolicy().then((p) => {
    adopt(p);
    return p;
  });
}

/** The user's choice (SYSTEM > Settings). Returns the policy in force (off when locked). Turning
 *  downloads off asks Rust again which layers the cache holds, so sources downloaded meanwhile
 *  stay in the menus. */
export function setCommercialTiles(enabled: boolean): Promise<TilePolicy> {
  // The web planner keeps the choice; the desktop's is Rust's (its old copy goes).
  if (WEB) setSetting(COMMERCIAL_TILES_KEY, enabled);
  return userChoseNetwork()
    .then(() => api.setCommercialTiles(enabled))
    .then(async (p) => {
      if (!p.commercialDownloads) await applyDataDir().catch(() => {});
      adopt(p);
      return p;
    });
}
