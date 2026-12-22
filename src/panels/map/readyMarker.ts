// A map's readiness marker, for scripts and the end-to-end tests (e2e/): `data-ready` on its
// container once the style is loaded and the visible tiles are drawn (MapLibre's "idle"), "error"
// when a source failed since it last started loading. Removed while it loads again (a pan, another
// map type). Shipped in every build: it costs an attribute and opens nothing.

/** The part of a MapLibre map this needs (a fake one in tests). */
export interface ReadyEvents {
  on(type: "idle" | "dataloading" | "error", listener: () => void): unknown;
}

export function markMapReady(map: ReadyEvents, el: HTMLElement) {
  let failed = false;
  map.on("dataloading", () => el.removeAttribute("data-ready"));
  map.on("error", () => {
    failed = true;
  });
  map.on("idle", () => {
    el.setAttribute("data-ready", failed ? "error" : "true");
    failed = false;
  });
}
