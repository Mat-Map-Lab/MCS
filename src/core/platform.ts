// Which MCS this is: the desktop app (Tauri, Rust beside the UI), the web planner (the GitHub
// Pages site, `npm run build:web`: the PLAN screen in a browser, no vehicle, src/web/ answering
// the commands that need neither) or the web demo (`npm run build:demo`: the web planner's
// browser side plus a pretend vehicle, src/demo/). Build-time constants, so each build drops the
// others' code.

/** In a browser (the web planner or the web demo): no Rust process, no files on disk (the browser
 *  opens and saves them), open map sources only. */
export const WEB: boolean = __MCS_WEB__;

/** The web demo: a browser build whose vehicle is pretend (src/demo/vehicle.ts). */
export const DEMO: boolean = __MCS_DEMO__;

/** The web planner: a browser build with no vehicle at all (PLAN and Settings only). */
export const PLANNER: boolean = WEB && !DEMO;

/** Where the desktop app is downloaded (said wherever the web planner leaves something out). */
export const DOWNLOAD_URL = "https://mat-map-lab.github.io/MCS/download";

/** The text of an error for something only the desktop app does. */
export const desktopOnly = (what: string) => `${what} needs the MCS desktop app (${DOWNLOAD_URL})`;
