// After the main window's page was reloaded because its renderer died (src-tauri page_crash.rs):
// say so, or the user only sees MCS start over and doesn't know why their screen changed.
import { t } from "@lingui/core/macro";
import { api } from "../core/api";
import type { PageCrash, PageCrashReason } from "../core/types";
import { toast } from "./toast";

/** The reason in words (WebView2's COREWEBVIEW2_PROCESS_FAILED_REASON). */
export function reasonText(r: PageCrashReason): string {
  switch (r) {
    case "outOfMemory":
      return t({ message: "out of memory", context: "why the MCS window's page stopped" });
    case "crashed":
      return t({ message: "crashed", context: "why the MCS window's page stopped" });
    case "terminated":
      return t({ message: "terminated", context: "why the MCS window's page stopped" });
    case "unresponsive":
      return t({ message: "not responding", context: "why the MCS window's page stopped" });
    case "launchFailed":
      return t({ message: "failed to start", context: "why the MCS window's page stopped" });
    case "profileDeleted":
      return t({ message: "its data folder was deleted", context: "why the MCS window's page stopped" });
    case "unexpected":
      return t({ message: "unexpected error", context: "why the MCS window's page stopped" });
  }
}

/** What the toast says. */
export function pageCrashText(c: PageCrash): string {
  const why = c.reason ? reasonText(c.reason) : null;
  const n = c.inARow;
  const what = why ? t`The MCS window stopped working (${why}) and was reloaded.` : t`The MCS window stopped working and was reloaded.`;
  const again = n > 1 ? ` ${t`It has happened ${n} times in a row: each reload waits longer.`}` : "";
  return `${what}${again} ${t`The vehicle link kept running. Details are in the System Log.`}`;
}

/** Ask Rust whether this page is a reload after a crash, and say so. */
export async function showPageCrashNote(): Promise<void> {
  const c = await api.takePageCrash().catch(() => null);
  if (c) toast(pageCrashText(c), { severity: "warn", ms: 20000 });
}
