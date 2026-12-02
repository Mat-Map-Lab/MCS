/// <reference types="vite/client" />

// Build stamp (vite.config.ts `define`).
/** Full hash of the commit the build was made from; "" if git wasn't available. */
declare const __MCS_COMMIT__: string;
/** That commit's date, YYYY-MM-DD; "" if unknown. */
declare const __MCS_COMMIT_DATE__: string;
/** The build had uncommitted changes to tracked files. */
declare const __MCS_DIRTY__: boolean;
