// How much memory loaded SRTM squares may take (SETTINGS > General > Map and terrain data). Rust
// keeps the squares (crates/mcs-map/src/srtm.rs) and drops the least recently used over the limit;
// the setting is sent before the UI starts and on every change. The Terrain overlay's and the
// Terrain Tiles' own caches have fixed limits.
import { api } from "./api";
import { getSetting, setSetting } from "./settings";
import { createStore } from "./store";

const KEY = "terrain.memoryMb";

/** The limits offered, MB (a 1" square takes 25). */
export const TERRAIN_MEMORY_MB = [100, 200, 400, 800, 1600] as const;
/** As `DEFAULT_CACHE_BYTES` in srtm.rs. */
export const DEFAULT_TERRAIN_MEMORY_MB = 200;

/** The saved limit; the default when it isn't one of those offered. */
export function getTerrainMemory(): number {
  const mb = getSetting<number>(KEY, DEFAULT_TERRAIN_MEMORY_MB);
  return TERRAIN_MEMORY_MB.some((m) => m === mb) ? mb : DEFAULT_TERRAIN_MEMORY_MB;
}

export const terrainMemoryStore = createStore<number>(getTerrainMemory());

// Changes are sent one after another so a slow answer can't overwrite a newer choice.
let queue: Promise<unknown> = Promise.resolve();

/** Tell the Rust side the limit (the saved one unless one is given). */
export function applyTerrainMemory(mb: number = getTerrainMemory()): Promise<void> {
  const next = queue.then(() => api.setTerrainMemory(mb));
  queue = next.catch(() => {});
  return next;
}

export function setTerrainMemory(mb: number): Promise<void> {
  setSetting<number>(KEY, mb);
  terrainMemoryStore.set(mb);
  return applyTerrainMemory(mb);
}
