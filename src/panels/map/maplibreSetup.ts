// MapLibre 6 runs tile decoding in a Web Worker that it normally finds next to its own script.
// Vite bundles MapLibre into our app script, so that relative lookup fails. Ship the
// (self-contained) worker as its own asset and tell MapLibre where it is. Import this module
// before creating any map.
import { setWorkerUrl } from "maplibre-gl";
import workerUrl from "maplibre-gl/dist/maplibre-gl-worker.mjs?url";
// MapLibre's CSS goes first in the page, before styles.css: our rules for its elements (.map-canvas
// fills the panel, the controls' places and colors) override its own by coming after them. The maps
// load with import() (panels/registry), and a plain CSS import would add it after styles.css.
import maplibreCss from "maplibre-gl/dist/maplibre-gl.css?inline";

setWorkerUrl(workerUrl);

/** MapLibre's CSS first in `doc`'s head, once. Also in a pop-out window's document: Dockview copies
 *  the page's styles when it opens, maybe before this module loaded (createBaseMap). */
export function ensureMaplibreCss(doc: Document) {
  if (doc.head.querySelector("style[data-maplibre]")) return;
  const style = doc.createElement("style");
  style.dataset.maplibre = "";
  style.textContent = maplibreCss;
  doc.head.prepend(style);
}

ensureMaplibreCss(document);
