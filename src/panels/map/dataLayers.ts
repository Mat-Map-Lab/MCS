// Showing and hiding what a map draws of its own (the track, the mission, the fence…): the
// toggles under "On this map" in its Layers panel (MapControls.tsx). A data layer is the map's
// style layers whose ids start with one of its `layers` prefixes, plus its DOM markers, which are
// hidden by the class `hide-<id>` on the map's container (rules in styles.css, "Hidden data
// layers"). Framework-free; the setting is the list of hidden ids, so a layer added later starts
// shown.
import type { Map as MlMap } from "maplibre-gl";
import { onStyleReady } from "./styleReady";

export interface DataLayer {
  id: string;
  label: string;
  /** Its line color, shown next to the label (the legend). */
  swatch?: string;
  title?: string;
  /** Prefixes of the ids of its style layers (none: markers only). */
  layers?: string[];
}

/** Whether a style layer belongs to a hidden data layer. */
export function isHiddenLayer(layerId: string, defs: readonly DataLayer[], hidden: ReadonlySet<string>): boolean {
  return defs.some((d) => hidden.has(d.id) && (d.layers ?? []).some((p) => layerId.startsWith(p)));
}

/** Shows and hides `defs` on `map` as `hidden` says, now and for style layers added later (an
 *  overlay adds its own when it first draws, or after the style is set again). Returns the stop
 *  function, which leaves the map as it is. */
export function applyHiddenLayers(map: MlMap, defs: readonly DataLayer[], hidden: ReadonlySet<string>): () => void {
  const container = map.getContainer();
  for (const d of defs) container.classList.toggle(`hide-${d.id}`, hidden.has(d.id));
  const owned = (id: string) => defs.some((d) => (d.layers ?? []).some((p) => id.startsWith(p)));
  const apply = () => {
    for (const id of map.getLayersOrder()) {
      if (!owned(id)) continue;
      const want = isHiddenLayer(id, defs, hidden) ? "none" : "visible";
      // Only when it differs: setting it fires "styledata" again.
      if ((map.getLayoutProperty(id, "visibility") ?? "visible") !== want) map.setLayoutProperty(id, "visibility", want);
    }
  };
  const cancel = onStyleReady(map, apply);
  map.on("styledata", apply);
  return () => {
    cancel();
    map.off("styledata", apply);
  };
}
