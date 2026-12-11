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

const style = document.createElement("style");
style.dataset.maplibre = "";
style.textContent = maplibreCss;
document.head.prepend(style);
