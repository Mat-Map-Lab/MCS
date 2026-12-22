// Showing and hiding what a map draws of its own (the track, the mission, the fence…): the
// toggles under "On this map" in its Layers panel (MapControls.tsx). A data layer is the map's
// style layers whose ids start with one of its `layers` prefixes, plus its DOM markers, which are
// hidden by the class `hide-<id>` on the map's container (rules in styles.css, "Hidden data
// layers"). Framework-free; the setting is the list of hidden ids, so a layer added later starts
// shown, unless it is `off` (shown only once switched on: "+<id>" in the list).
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
  /** Hidden until switched on (the setting then holds "+<id>"). */
  off?: boolean;
}

/** The layers of `defs` hidden by the setting `list`. */
export function hiddenIn(defs: readonly DataLayer[], list: readonly string[]): Set<string> {
  return new Set(defs.filter((d) => (d.off ? !list.includes(`+${d.id}`) : list.includes(d.id))).map((d) => d.id));
}

/** The setting `list` with layer `id` shown or hidden. */
export function toggledIn(defs: readonly DataLayer[], list: readonly string[], id: string, show: boolean): string[] {
  const rest = list.filter((x) => x !== id && x !== `+${id}`);
  const off = defs.find((d) => d.id === id)?.off;
  return off ? (show ? [...rest, `+${id}`] : rest) : show ? rest : [...rest, id];
}

/** A saved list with old layer ids renamed (`rename`: old → new), or null if it has none. Saved
 *  settings keep working when a map's layers are renamed (pre-1.0: never lose a user's choice). */
export function renamedList(list: readonly string[], rename: Readonly<Record<string, string>>): string[] | null {
  if (!list.some((id) => id in rename)) return null;
  return [...new Set(list.map((id) => rename[id] ?? id))];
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
