// "Run this once the map's style is ready" for code that adds or changes layers.
//
// Don't use MapLibre's `map.isStyleLoaded()` for this: it is also false while any tiles are still
// downloading (e.g. right after the sectional overlay is switched on), and the "load" event it
// would then wait for fires only once, when the map is created. So a change made at that moment
// was never applied (seen: unticking "Sectional" left the chart on the map). Maps made by
// createBaseMap are tracked: ready from their first "load" on, after which changes apply at once.
import type { Map as MlMap } from "maplibre-gl";

/** Maps made by createBaseMap → whether their style has loaded. */
const state = new WeakMap<MlMap, { ready: boolean }>();

/** Called by createBaseMap right after creating a map (before anything else listens). */
export function trackStyleReady(map: MlMap) {
  const s = { ready: false };
  state.set(map, s);
  map.once("load", () => (s.ready = true));
}

/** Run `fn` now if the map's style is ready, else when it is. Returns a cancel function. */
export function onStyleReady(map: MlMap, fn: () => void): () => void {
  const s = state.get(map);
  // A map not made by createBaseMap: fall back to MapLibre's own (tile-dependent) check.
  if (s ? s.ready : map.isStyleLoaded()) {
    fn();
    return () => {};
  }
  map.once("load", fn);
  return () => {
    map.off("load", fn);
  };
}
