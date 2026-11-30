// MapLibre 6 runs tile decoding in a Web Worker that it normally finds next to its own script.
// Vite bundles MapLibre into our app script, so that relative lookup fails. Ship the
// (self-contained) worker as its own asset and tell MapLibre where it is. Import this module
// before creating any map.
import { setWorkerUrl } from "maplibre-gl";
import workerUrl from "maplibre-gl/dist/maplibre-gl-worker.mjs?url";

setWorkerUrl(workerUrl);
