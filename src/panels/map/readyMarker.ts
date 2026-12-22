// A map's readiness marker, for scripts and the end-to-end tests (e2e/): `data-ready` on its
// container once the style is loaded and the visible tiles are drawn, "error" when a source failed
// since it last started loading. Removed while the base map loads again (a pan, another map type).
// Data drawn over it (GeoJSON: the vehicle, its track, the plan) doesn't count: it changes many
// times a second while a vehicle moves, and the map would never be idle, so readiness is checked on
// every frame too, not only on MapLibre's "idle". Shipped in every build: it costs an attribute and
// opens nothing.

/** A MapLibre data event: which source it is about (none: the style). */
interface DataEvent {
  sourceId?: string;
}

/** The part of a MapLibre map this needs (a fake one in tests). */
export interface ReadyEvents {
  on(type: "idle" | "render" | "dataloading" | "error", listener: (e: DataEvent) => void): unknown;
  getSource(id: string): { type: string } | undefined;
  isStyleLoaded(): boolean | void;
  areTilesLoaded(): boolean;
}

export function markMapReady(map: ReadyEvents, el: HTMLElement) {
  let failed = false;
  const check = () => {
    if (map.isStyleLoaded() && map.areTilesLoaded()) el.setAttribute("data-ready", failed ? "error" : "true");
  };
  map.on("dataloading", (e) => {
    if (e?.sourceId && map.getSource(e.sourceId)?.type === "geojson") return;
    el.removeAttribute("data-ready");
    failed = false;
  });
  map.on("error", () => {
    failed = true;
  });
  map.on("idle", check);
  map.on("render", () => {
    if (!el.hasAttribute("data-ready")) check();
  });
}
