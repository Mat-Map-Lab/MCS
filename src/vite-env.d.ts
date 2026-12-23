/// <reference types="vite/client" />

// Build stamp (vite.config.ts `define`).
/** Full hash of the commit the build was made from; "" if git wasn't available. */
declare const __MCS_COMMIT__: string;
/** That commit's date, YYYY-MM-DD; "" if unknown. */
declare const __MCS_COMMIT_DATE__: string;
/** The build had uncommitted changes to tracked files. */
declare const __MCS_DIRTY__: boolean;
/** ArduPilot commits of the SITL simulators bundled with this build; [] if none are bundled. */
declare const __MCS_SITL_COMMITS__: string[];
/** A browser build (the web planner, `npm run build:web`, or the web demo, `npm run build:demo`):
 *  no Rust process; src/web/ answers the commands it can (src/core/platform.ts). */
declare const __MCS_WEB__: boolean;
/** The web demo build (`npm run build:demo`): a browser build with a pretend vehicle (src/demo/). */
declare const __MCS_DEMO__: boolean;
/** MCS's version (package.json, where Tauri takes it from too): the window title, the web planner's About. */
declare const __MCS_VERSION__: string;

/** A Lingui catalog, compiled by @lingui/vite-plugin when imported (src/core/i18n.ts). */
declare module "*.po" {
  export const messages: Record<string, unknown>;
}

/** hls.js's smaller build (no subtitles or alternate audio, which the Video panel doesn't show): the
 *  package has types for the full build only. */
declare module "hls.js/light" {
  export { default } from "hls.js";
}
