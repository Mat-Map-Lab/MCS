// Google / Bing map tiles: their tile servers are not offered for use by other programs, so MCS
// downloads missing ones only when the user turns that on (SYSTEM > Settings; setting
// `map.commercialTiles`, off by default) and never when the PC's policy locks it off (registry,
// read by Rust: mcs_map::tiles::commercial_locked_by_policy). Tiles already in the cache are
// shown, and a Google / Bing source is offered in the map menus only when the cache has its tiles
// or downloads are on (mapTypes.ts shownMapTypes). The Rust side enforces it; this keeps the UI's
// view of it.
import { api } from "../../core/api";
import { applyDataDir } from "../../core/dataDir";
import { getSetting, setSetting } from "../../core/settings";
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

/** Tell Rust the saved choice (each map does on start; cheap and idempotent). */
export function applyCommercialTiles(): Promise<TilePolicy> {
  return api.setCommercialTiles(getSetting(COMMERCIAL_TILES_KEY, false)).then((p) => {
    adopt(p);
    return p;
  });
}

/** The user's choice (SYSTEM > Settings). Returns the policy in force (off when locked). Turning
 *  downloads off asks Rust again which layers the cache holds, so sources downloaded meanwhile
 *  stay in the menus. */
export function setCommercialTiles(enabled: boolean): Promise<TilePolicy> {
  setSetting(COMMERCIAL_TILES_KEY, enabled);
  return api.setCommercialTiles(enabled).then(async (p) => {
    if (!p.commercialDownloads) await applyDataDir().catch(() => {});
    adopt(p);
    return p;
  });
}
