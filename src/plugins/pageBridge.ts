// The message channel between MCS and a plugin's page (in a sandboxed iframe: it has no storage
// and can't reach MCS, so MCS offers both, for that page only). Every message is
// `{ mcs: 1, type, … }`, sent with window.postMessage:
//
//   page → MCS  { mcs: 1, type: "ready" }           the page is listening; MCS answers "init"
//               { mcs: 1, type: "save", data }      keep `data` (any JSON, ≤ 256 kB) for this plugin
//   MCS → page  { mcs: 1, type: "init", theme, data }   theme now, and the data saved last time (or null)
//               { mcs: 1, type: "theme", theme }        the user changed MCS's theme
//
// theme = { scheme: "dark" | "light", fontSize, colors: { bg, text, accent, … } } (core/theme.ts).
// Only messages from the iframe's own window are read.
import { getSetting, setSetting } from "../core/settings";
import { themeStore, type Theme } from "../core/theme";
import { api } from "../core/api";

/** Largest `data` a page may keep (JSON text). */
export const MAX_PAGE_DATA = 256 * 1024;

export const pageDataKey = (pluginId: string) => `plugin.data.${pluginId}`;

function themeMessage(t: Theme) {
  return { scheme: t.scheme, fontSize: t.fontSize, colors: { ...t.colors } };
}

/** Connect `frame` (showing plugin `pluginId`'s page) to MCS. Returns the disconnect. */
export function connectPage(frame: HTMLIFrameElement, pluginId: string): () => void {
  const win = frame.ownerDocument.defaultView;
  if (!win) return () => {};
  // An opaque-origin (sandboxed) page can only be addressed as "*"; it is this iframe's window.
  const post = (msg: object) => frame.contentWindow?.postMessage({ mcs: 1, ...msg }, "*");
  const onMessage = (e: MessageEvent) => {
    if (e.source !== frame.contentWindow || typeof e.data !== "object" || e.data === null || e.data.mcs !== 1) return;
    if (e.data.type === "ready") {
      post({ type: "init", theme: themeMessage(themeStore.get()), data: getSetting<unknown>(pageDataKey(pluginId), null) });
    } else if (e.data.type === "save") {
      const text = JSON.stringify(e.data.data ?? null);
      if (text.length > MAX_PAGE_DATA) {
        void api.systemLogWrite("warn", `plugin ${pluginId}: page data not kept (${Math.round(text.length / 1024)} kB, over ${MAX_PAGE_DATA / 1024} kB)`);
        return;
      }
      setSetting(pageDataKey(pluginId), JSON.parse(text));
    }
  };
  win.addEventListener("message", onMessage);
  const stopTheme = themeStore.subscribe(() => post({ type: "theme", theme: themeMessage(themeStore.get()) }));
  return () => {
    win.removeEventListener("message", onMessage);
    stopTheme();
  };
}
