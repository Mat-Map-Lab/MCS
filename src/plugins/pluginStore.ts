// Plugins: the list (SYSTEM > Plugins) and their runs (Plugin panels, SYSTEM > Plugins), fed by
// `plugin-progress` events. Kept outside the panels so a run carries on, and its page stays, when
// a panel moves, pops out or closes.
import { t } from "@lingui/core/macro";
import { api, PLUGIN_BASE } from "../core/api";
import { onEvent } from "../core/events";
import { createStore } from "../core/store";
import type { PluginInfo, PluginLineKind } from "../core/types";
import { toMission } from "../mission/planStore";

export interface PluginsState {
  loaded: boolean;
  list: PluginInfo[];
  /** MCS's own plugins folder. */
  folder: string;
  /** Why the list couldn't be read (else null). */
  error: string | null;
}

export const pluginsStore = createStore<PluginsState>({ loaded: false, list: [], folder: "", error: null });

/** Read the list again (manifests are read fresh: a plugin being developed shows its changes). */
export async function refreshPlugins() {
  listen();
  try {
    const [list, folder] = await Promise.all([api.pluginsList(), api.pluginsFolder()]);
    pluginsStore.set({ loaded: true, list, folder, error: null });
  } catch (e) {
    pluginsStore.update((s) => ({ ...s, loaded: true, error: String(e) }));
  }
}

export interface PluginLogLine {
  kind: PluginLineKind;
  line: string;
  /** Local time it arrived. */
  at: string;
}

export interface PluginRun {
  running: boolean;
  /** The latest line (or the last run's error). */
  status: string;
  failed: boolean;
  /** The page of the last good run (full URL), or null. */
  page: string | null;
  /** The last run's lines, newest last (at most LOG_LINES). */
  log: PluginLogLine[];
}

const LOG_LINES = 500;
export const NO_RUN: PluginRun = { running: false, status: "", failed: false, page: null, log: [] };

/** Runs by plugin id. */
export const runsStore = createStore<Record<string, PluginRun>>({});

function patch(id: string, f: (r: PluginRun) => PluginRun) {
  runsStore.update((all) => ({ ...all, [id]: f(all[id] ?? NO_RUN) }));
}

function addLine(id: string, kind: PluginLineKind, line: string) {
  const entry = { kind, line, at: new Date().toLocaleTimeString() };
  patch(id, (r) => ({ ...r, status: line, log: [...r.log, entry].slice(-LOG_LINES) }));
}

let listening = false;
function listen() {
  if (listening) return;
  listening = true;
  void onEvent("plugin-progress", (p) => addLine(p.plugin, p.kind, p.line));
}

let runs = 0;

/** Run plugin `id`, with the PLAN mission (unsaved edits included) when it reads one. */
export async function runPlugin(id: string) {
  listen();
  if (runsStore.get()[id]?.running) return;
  const info = pluginsStore.get().list.find((p) => p.manifest?.id === id);
  const needsMission = info?.manifest?.inputs.includes("mission") ?? true;
  patch(id, (r) => ({ ...r, running: true, failed: false, status: t({ message: "Starting", context: "plugin run status" }), log: [] }));
  try {
    const r = await api.pluginRun(id, needsMission ? toMission("mission") : null);
    runs += 1;
    const page = r.page ? `${PLUGIN_BASE}/${r.page}?run=${runs}` : null;
    const seconds = r.seconds.toFixed(1);
    patch(id, (s) => ({ ...s, running: false, failed: false, status: t`Done in ${seconds} s`, page: page ?? s.page }));
  } catch (e) {
    addLine(id, "mcs", String(e));
    patch(id, (s) => ({ ...s, running: false, failed: true, status: String(e) }));
  }
}

export function cancelPlugin(id: string) {
  void api.pluginCancel(id);
}
