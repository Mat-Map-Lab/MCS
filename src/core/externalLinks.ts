// Links to outside pages (About, Report an issue, the maps' attributions) open in the system
// browser. While MCS is offline, or the administrator's policy sets the network (RFC #148), they
// don't: the address is copied for the user to open elsewhere. Every window installs the guard
// (main.tsx, pop-outs: shell/windowing.ts); code opens links only through openExternal.
import { t } from "@lingui/core/macro";
import { openUrl } from "@tauri-apps/plugin-opener";
import { linksBlocked } from "./network";
import { WEB } from "./platform";
import { toast } from "../shell/toast";

function offerCopy(url: string, doc: Document) {
  const done = () => toast(t`MCS is offline, so the link wasn't opened. Its address was copied: ${url}`, { severity: "info", doc, ms: 8000 });
  navigator.clipboard.writeText(url).then(done, () => toast(t`MCS is offline, so the link wasn't opened: ${url}`, { severity: "info", doc, ms: 10000 }));
}

/** Open an outside page in the system browser, or offer its address while offline. */
export function openExternal(url: string, doc: Document = document): Promise<void> {
  if (linksBlocked()) {
    offerCopy(url, doc);
    return Promise.resolve();
  }
  return openUrl(url);
}

/** Stop outside links in `win` while offline (the opener plugin would open them): their address
 *  is copied instead. Runs first (capture), so the plugin's own handler never sees the click. */
export function installLinkGuard(win: Window) {
  if (WEB) return;
  win.addEventListener(
    "click",
    (e) => {
      const a = (e.target as Element | null)?.closest?.("a[href]");
      const href = a?.getAttribute("href") ?? "";
      if (!/^https?:\/\//i.test(href) || !linksBlocked()) return;
      e.preventDefault();
      e.stopImmediatePropagation();
      offerCopy(href, win.document);
    },
    true,
  );
}
