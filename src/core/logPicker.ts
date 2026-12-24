// The file dialog behind Open log, on DATA > Log Playback and on REVIEW alike: it opens in
// the folder the last log was picked from (until there is one, the telemetry log folder), and
// remembers the folder of the log picked. Lazy: only those two pages import it.
import { t } from "@lingui/core/macro";
import { open } from "@tauri-apps/plugin-dialog";
import { getSetting, setSetting } from "./settings";
import { tlogFolderStore } from "./tlog";

/** The folder the last log was picked from (stored under its first, REVIEW-only name). */
export const LAST_LOG_DIR_KEY = "logReview.lastDir";

export const dirOf = (p: string) => p.replace(/[\\/][^\\/]*$/, "");

/** The folder the last log was picked from, or the telemetry log folder. */
export const lastLogDir = (): string | undefined => getSetting<string | undefined>(LAST_LOG_DIR_KEY, undefined) || tlogFolderStore.get()?.dir;

/** Ask for a flight log (.bin, .ulg or .tlog): its path, or null if the dialog was closed. */
export async function pickLog(): Promise<string | null> {
  const path = await open({
    title: t`Open a flight log`,
    multiple: false,
    directory: false,
    defaultPath: lastLogDir(),
    filters: [
      { name: t`Flight logs (.bin, .ulg, .tlog)`, extensions: ["bin", "ulg", "tlog"] },
      { name: t`DataFlash logs (.bin)`, extensions: ["bin"] },
      { name: t`PX4 logs (.ulg)`, extensions: ["ulg"] },
      { name: t`Telemetry logs (.tlog)`, extensions: ["tlog"] },
      { name: t`All files`, extensions: ["*"] },
    ],
  });
  if (typeof path !== "string") return null;
  setSetting(LAST_LOG_DIR_KEY, dirOf(path));
  return path;
}
