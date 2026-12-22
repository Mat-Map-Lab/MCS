// Which MCS this is: the desktop app (Tauri, Rust beside the UI), the web planner (the GitHub
// Pages site, `npm run build:web`: the PLAN screen in a browser, no vehicle, src/web/ answering
// the commands that need neither) or the web demo (`npm run build:demo`: the web planner's
// browser side plus a pretend vehicle, src/demo/). Build-time constants, so each build drops the
// others' code.
import { t } from "@lingui/core/macro";

/** In a browser (the web planner or the web demo): no Rust process, no files on disk (the browser
 *  opens and saves them), open map sources only. */
export const WEB: boolean = __MCS_WEB__;

/** The web demo: a browser build whose vehicle is pretend (src/demo/vehicle.ts). */
export const DEMO: boolean = __MCS_DEMO__;

/** The web planner: a browser build with no vehicle at all (PLAN and Settings only). */
export const PLANNER: boolean = WEB && !DEMO;

/** The web planner opened on a phone: a touch screen (coarse pointer) that is narrow, or short
 *  when held sideways; checked once at load. It shows the phone shell (src/web/PhoneApp.tsx: map
 *  and a drawer) instead of the dock workspaces. A desktop with a mouse never gets it, however
 *  narrow the window (a vertical monitor with display scaling can be under 768 px). Never true in
 *  the desktop app. */
export const PHONE: boolean =
  PLANNER && typeof matchMedia === "function" && matchMedia("(pointer: coarse) and (max-width: 767px), (pointer: coarse) and (max-height: 500px)").matches;

/** A web browser showing another PC's MCS (SETTINGS > GCS Relay > Web browser): the desktop build,
 *  served by that MCS as remote.html, its Tauri calls carried over HTTP (src/remote/boot.ts). Set
 *  when the page starts (not a build constant: the desktop app and its browsers share one build).
 *  What changes MCS on that PC is refused there (src-tauri/src/remote/policy.rs); its pages say so. */
export const REMOTE: boolean = !WEB && typeof window !== "undefined" && (window as { __MCS_REMOTE__?: unknown }).__MCS_REMOTE__ != null;

/** A tag's tooltip for what is set on the MCS PC itself, not from a browser, in the UI's language. */
export const onThePc = () => t`Set on the MCS PC itself: this browser shows its screens`;

/** Where the desktop app is downloaded (said wherever the web planner leaves something out). */
export const DOWNLOAD_URL = "https://mat-map-lab.github.io/MCS/download";

/** The web demo's mark on a page, tab or setting it shows but can't run (so the full app's
 *  features are still seen there), in the UI's language. */
export const notInDemo = () => t`Not available in the web demo`;

/** The text of an error for something only the desktop app does. */
export const desktopOnly = (what: string) => {
  const url = DOWNLOAD_URL;
  return t`${what} needs the MCS desktop app (${url})`;
};
