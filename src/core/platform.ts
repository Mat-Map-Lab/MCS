// Which MCS this is: the desktop app (Tauri, Rust beside the UI) or the web planner (the GitHub
// Pages site, `npm run build:web`: the PLAN screen in a browser, no vehicle, src/web/ answering
// the commands that need neither). A build-time constant, so the desktop build drops web-only code.

/** The web planner: no vehicle link, no files on disk (the browser opens and saves them), open
 *  map sources only. */
export const WEB: boolean = __MCS_WEB__;

/** Where the desktop app is downloaded (said wherever the web planner leaves something out). */
export const DOWNLOAD_URL = "https://mat-map-lab.github.io/MCS/download";

/** The text of an error for something only the desktop app does. */
export const desktopOnly = (what: string) => `${what} needs the MCS desktop app (${DOWNLOAD_URL})`;
