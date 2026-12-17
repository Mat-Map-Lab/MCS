// The message channel between MCS and a plugin's page (in a sandboxed iframe: it has no storage
// and can't reach MCS, so MCS offers both, for that page only). Every message is
// `{ mcs: 1, type, … }`, sent with window.postMessage:
//
//   page → MCS  { type: "ready" }                     the page is listening; MCS answers "init"
//               { type: "save", data }                keep `data` (any JSON, ≤ 256 kB) for this plugin
//               { type: "subscribe", topics, hz }     topics "telemetry" | "mission" (each needs its
//                                                     permission); telemetry at hz (0.2-10, default 2)
//               { type: "service", data }             for the plugin's service (its `page` message)
//               { type: "overlay", id, geojson }      draw GeoJSON on the maps (null removes it)   [map]
//               { type: "marker", id, lat, lon, label?, draggable? }  a marker on the maps        [map]
//               { type: "removeMarker", id }                                                     [map]
//               { type: "command", id?, sysid?, kind, params?, mission? }  a vehicle command    [command]
//                                                     (kinds and params: PluginCommand; asks the user first
//                                                     unless they let this plugin send without asking)
//   MCS → page  { type: "init", theme, data, granted }  theme now, the data saved last time (or
//                                                     null), the permissions the user granted
//               { type: "theme", theme }              the user changed MCS's theme
//               { type: "telemetry", vehicles }       newest only, at the rate subscribed
//               { type: "mission", mission }          the PLAN mission when it changes (null: none)
//               { type: "service", data }             what the plugin's service sent its page
//               { type: "markerMoved", id, lat, lon } the user dragged one of the page's markers
//               { type: "refused", what, why }        a message was refused (e.g. no permission)
//               { type: "commandResult", id, what, ok, detail, mission }  what became of a command
//
// theme = { scheme: "dark" | "light", fontSize, colors: { bg, text, accent, … } } (core/theme.ts).
// Only messages from the iframe's own window are read. What a page draws is removed when the
// plugin's last page closes. Permissions are the same as a service's (SYSTEM > Plugins).
import { getSetting, setSetting } from "../core/settings";
import { themeStore, type Theme } from "../core/theme";
import { api } from "../core/api";
import { snapshotStore } from "../core/telemetry";
import type { PluginCommand, PluginPermission } from "../core/types";
import { planStore } from "../mission/planStore";
import { pluginsStore } from "./pluginStore";
import { addPage, applyMapChange, planMission } from "./pluginServices";

/** Largest `data` a page may keep (JSON text). */
export const MAX_PAGE_DATA = 256 * 1024;
/** Largest overlay or message for the service a page may send (JSON text), as for a service. */
export const MAX_PAGE_MESSAGE = 1 << 20;
const MIN_HZ = 0.2;
const MAX_HZ = 10;
const DEFAULT_HZ = 2;
const MISSION_DEBOUNCE_MS = 500;

export const pageDataKey = (pluginId: string) => `plugin.data.${pluginId}`;

function themeMessage(t: Theme) {
  return { scheme: t.scheme, fontSize: t.fontSize, colors: { ...t.colors } };
}

const granted = (pluginId: string): PluginPermission[] => pluginsStore.get().list.find((p) => p.manifest?.id === pluginId)?.granted ?? [];

const finite = (v: unknown): v is number => typeof v === "number" && Number.isFinite(v);
const sizeOf = (v: unknown) => JSON.stringify(v ?? null).length;

type Send = (target: Window, msg: object) => void;
const senders = new WeakMap<Window, Send>();

/** A postMessage whose messages come from `win`. A message's `source` is the window whose
 *  script called postMessage, not the window holding the iframe: from a pop-out (whose panels run
 *  in the main window's JavaScript) a plain call would come from the main window, and a page
 *  that checks `e.source === parent`, as docs/plugins.md tells it to, would drop it. A function
 *  made by `win`'s own Function constructor runs as `win`'s script. */
export function senderIn(win: Window): Send {
  let send = senders.get(win);
  if (!send) {
    const make = (win as Window & typeof globalThis).Function;
    send = new make("target", "msg", 'target.postMessage(msg, "*");') as Send;
    senders.set(win, send);
  }
  return send;
}

/** Connect `frame` (showing plugin `pluginId`'s page) to MCS. Returns the disconnect. */
export function connectPage(frame: HTMLIFrameElement, pluginId: string): () => void {
  const win = frame.ownerDocument.defaultView;
  if (!win) return () => {};
  // An opaque-origin (sandboxed) page can only be addressed as "*"; it is this iframe's window.
  const send = senderIn(win);
  const post = (msg: object) => {
    if (frame.contentWindow) send(frame.contentWindow, { mcs: 1, ...msg });
  };
  const refuse = (what: string, why: string) => {
    void api.systemLogWrite("warn", `plugin ${pluginId}: page's ${what} refused: ${why}`);
    post({ type: "refused", what, why });
  };
  const allowed = (what: string, perm: PluginPermission) => {
    if (granted(pluginId).includes(perm)) return true;
    refuse(what, `the "${perm}" permission is not granted (SETTINGS > Plugins)`);
    return false;
  };

  let stopTelemetry = () => {};
  let stopMission = () => {};
  const subscribe = (topics: unknown, hz: unknown) => {
    const list = Array.isArray(topics) ? topics : [];
    stopTelemetry();
    stopMission();
    if (list.includes("telemetry") && allowed("telemetry", "telemetry")) {
      const rate = Math.min(MAX_HZ, Math.max(MIN_HZ, finite(hz) ? hz : DEFAULT_HZ));
      let sent = -1;
      const timer = win.setInterval(() => {
        const s = snapshotStore.get();
        if (s.version === sent) return;
        sent = s.version;
        post({ type: "telemetry", vehicles: s.vehicles });
      }, 1000 / rate);
      stopTelemetry = () => win.clearInterval(timer);
    }
    if (list.includes("mission") && allowed("mission", "mission")) {
      post({ type: "mission", mission: planMission() });
      let timer: number | undefined;
      const unsub = planStore.subscribe(() => {
        win.clearTimeout(timer);
        timer = win.setTimeout(() => post({ type: "mission", mission: planMission() }), MISSION_DEBOUNCE_MS);
      });
      stopMission = () => {
        win.clearTimeout(timer);
        unsub();
      };
    }
    for (const t of list) if (t !== "telemetry" && t !== "mission") refuse("subscribe", `no topic "${String(t)}"`);
  };

  const onMessage = (e: MessageEvent) => {
    if (e.source !== frame.contentWindow || typeof e.data !== "object" || e.data === null || e.data.mcs !== 1) return;
    const m = e.data;
    switch (m.type) {
      case "ready":
        post({ type: "init", theme: themeMessage(themeStore.get()), data: getSetting<unknown>(pageDataKey(pluginId), null), granted: granted(pluginId) });
        break;
      case "save": {
        const text = JSON.stringify(m.data ?? null);
        if (text.length > MAX_PAGE_DATA) {
          void api.systemLogWrite("warn", `plugin ${pluginId}: page data not kept (${Math.round(text.length / 1024)} kB, over ${MAX_PAGE_DATA / 1024} kB)`);
          return;
        }
        setSetting(pageDataKey(pluginId), JSON.parse(text));
        break;
      }
      case "subscribe":
        subscribe(m.topics, m.hz);
        break;
      case "service":
        if (sizeOf(m.data) > MAX_PAGE_MESSAGE) return refuse("service", "over 1 MiB");
        api.pluginPageToService(pluginId, m.data ?? null).catch((err) => refuse("service", String(err)));
        break;
      case "overlay":
        if (!allowed("overlay", "map")) return;
        if (typeof m.id !== "string" || !m.id) return refuse("overlay", "no id");
        if (m.geojson != null && (typeof m.geojson !== "object" || sizeOf(m.geojson) > MAX_PAGE_MESSAGE)) {
          return refuse("overlay", "not a GeoJSON object of at most 1 MiB");
        }
        applyMapChange("page", { change: "overlay", plugin: pluginId, id: m.id, geojson: m.geojson ?? null });
        break;
      case "marker":
        if (!allowed("marker", "map")) return;
        if (typeof m.id !== "string" || !m.id || !finite(m.lat) || !finite(m.lon) || Math.abs(m.lat) > 90 || Math.abs(m.lon) > 180) {
          return refuse("marker", "needs an id, lat (±90) and lon (±180)");
        }
        applyMapChange("page", {
          change: "marker",
          plugin: pluginId,
          id: m.id,
          lat: m.lat,
          lon: m.lon,
          label: typeof m.label === "string" ? m.label.slice(0, 200) : "",
          draggable: m.draggable === true,
        });
        break;
      case "command": {
        const { mcs: _mcs, type: _type, ...command } = m;
        if (sizeOf(command) > MAX_PAGE_MESSAGE) return refuse("command", "over 1 MiB");
        // Rust checks it (permission, kind, params) and asks the user; its answer comes back.
        api
          .pluginPageCommand(pluginId, command as PluginCommand)
          .then((r) => post({ type: "commandResult", ...r }))
          .catch((err) => post({ type: "commandResult", id: command.id ?? null, what: String(command.kind), ok: false, detail: String(err), mission: null }));
        break;
      }
      case "removeMarker":
        if (!allowed("removeMarker", "map")) return;
        if (typeof m.id === "string") applyMapChange("page", { change: "removeMarker", plugin: pluginId, id: m.id });
        break;
    }
  };
  win.addEventListener("message", onMessage);
  const stopTheme = themeStore.subscribe(() => post({ type: "theme", theme: themeMessage(themeStore.get()) }));
  const dropPage = addPage(pluginId, post);
  return () => {
    win.removeEventListener("message", onMessage);
    stopTheme();
    stopTelemetry();
    stopMission();
    dropPage();
  };
}
