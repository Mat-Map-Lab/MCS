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
/** The web planner build (`npm run build:web`, the GitHub Pages site): no Rust process, no
 *  vehicle; src/web/ answers the commands it can (src/core/platform.ts). */
declare const __MCS_WEB__: boolean;
/** MCS's version (package.json), for the web planner's About (the desktop app asks Tauri). */
declare const __MCS_VERSION__: string;
