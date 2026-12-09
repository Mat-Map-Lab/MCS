// The data folder map tiles and terrain come from: Mission Planner's (%ProgramData%\Mission
// Planner) or one the user picks on SYSTEM > Settings, laid out the same way
// (gmapcache\TileDBv3\<lang>\<Layer>\… and srtm\*.hgt, as MPDataFetcher packages them).
// The choice is a setting; the Rust side is told before the UI starts and on every change.
import { api } from "./api";
import { getSetting, setSetting } from "./settings";
import { createStore } from "./store";
import type { DataDirInfo } from "./types";

export interface DataDirSetting {
  source: "missionPlanner" | "custom";
  /** The custom folder (kept when switching back to Mission Planner's, so it isn't lost). */
  custom: string;
}

const KEY = "data.dir";
const DEFAULT: DataDirSetting = { source: "missionPlanner", custom: "" };

export interface DataDirState {
  /** What the Rust side reports for the folder in use (null until the first answer). */
  info: DataDirInfo | null;
  /** Tag for tile URLs, so maps and the WebView's cache never mix tiles from two folders
   *  ("" for Mission Planner's, so its tile URLs stay as they always were). */
  tileKey: string;
}

export function getDataDirSetting(): DataDirSetting {
  const s = getSetting<Partial<DataDirSetting> | null>(KEY, DEFAULT);
  return {
    source: s?.source === "custom" ? "custom" : "missionPlanner",
    custom: typeof s?.custom === "string" ? s.custom : "",
  };
}

/** The folder to use: a custom one only when chosen and filled in; otherwise Mission Planner's. */
export function dataDirFor(s: DataDirSetting): string | null {
  return s.source === "custom" && s.custom.trim() ? s.custom.trim() : null;
}

/** Short stable tag for a folder (FNV-1a, case-insensitive like Windows paths). */
function tileKeyFor(dir: string | null): string {
  if (!dir) return "";
  let h = 0x811c9dc5;
  for (const ch of dir.toLowerCase().replace(/[\\/]+$/, "")) {
    h ^= ch.charCodeAt(0);
    h = Math.imul(h, 0x01000193);
  }
  return (h >>> 0).toString(16);
}

export const dataDirStore = createStore<DataDirState>({
  info: null,
  tileKey: tileKeyFor(dataDirFor(getDataDirSetting())),
});

// Changes are sent one after another so a slow answer can't overwrite a newer choice.
let queue: Promise<unknown> = Promise.resolve();

/** Tell the Rust side which folder to use (the saved setting unless one is given). Maps reload
 *  their tiles only after it has switched, so they never fetch from the old folder. */
export function applyDataDir(s: DataDirSetting = getDataDirSetting()): Promise<DataDirInfo> {
  const dir = dataDirFor(s);
  const next = queue.then(() => api.setDataDir(dir));
  queue = next.catch(() => {});
  return next.then((info) => {
    dataDirStore.set({ info, tileKey: tileKeyFor(dir) });
    return info;
  });
}

export function setDataDirSetting(s: DataDirSetting): Promise<DataDirInfo> {
  setSetting<DataDirSetting>(KEY, s);
  return applyDataDir(s);
}
