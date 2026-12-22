// A map's readiness marker, for scripts and the end-to-end tests (e2e/): `data-ready` on its
// container once the style is loaded and the visible tiles are drawn, "error" when a source failed
// since it last started loading. Removed while the base map loads again (a pan, another map type).
// Data drawn over it (GeoJSON: the vehicle, its track, the plan) doesn't count: it changes many
// times a second while a vehicle moves, and the map would never be idle, so readiness is checked on
// every frame too, not only on MapLibre's "idle", and source by source: MapLibre's isStyleLoaded()
// and areTilesLoaded() wait for the GeoJSON too, which on a slow PC is always loading. Shipped in
// every build: it costs an attribute and opens nothing.

/** A MapLibre data event: which source it is about (none: the style). */
interface DataEvent {
  sourceId?: string;
}

/** The part of a MapLibre map this needs (a fake one in tests). */
export interface ReadyEvents {
  on(type: "idle" | "render" | "style.load" | "dataloading" | "error", listener: (e: DataEvent) => void): unknown;
  getSource(id: string): { type: string } | undefined;
  isSourceLoaded(id: string): boolean | void;
}

export function markMapReady(map: ReadyEvents, el: HTMLElement) {
  let failed = false;
  let style = false;
  /** The sources that count (every source says it is loading when it is added). */
  const sources = new Set<string>();
  const loaded = (id: string) => !map.getSource(id) || !!map.isSourceLoaded(id);
  const check = () => {
    if (style && [...sources].every(loaded)) el.setAttribute("data-ready", failed ? "error" : "true");
  };
  map.on("dataloading", (e) => {
    if (e?.sourceId) {
      if (map.getSource(e.sourceId)?.type === "geojson") return;
      sources.add(e.sourceId);
    } else style = false; // a new style
    el.removeAttribute("data-ready");
    failed = false;
  });
  map.on("style.load", () => {
    style = true;
  });
  map.on("error", () => {
    failed = true;
  });
  map.on("idle", check);
  map.on("render", () => {
    if (!el.hasAttribute("data-ready")) check();
  });
}
