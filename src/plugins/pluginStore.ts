// Plugin runs (phase 0: AntennaLOS only), fed by `plugin-progress` events. Kept outside the
// panel so a run carries on, and its page stays, when the panel moves or pops out.
import { api, PLUGIN_BASE } from "../core/api";
import { onEvent } from "../core/events";
import { createStore } from "../core/store";
import { toMission } from "../mission/planStore";

export interface PluginRunState {
  running: boolean;
  /** The latest progress line (or the error of the last run). */
  status: string;
  failed: boolean;
  /** The page of the last good run (full URL), or null. */
  page: string | null;
}

export const antennaLosStore = createStore<PluginRunState>({ running: false, status: "", failed: false, page: null });

let listening = false;
function listen() {
  if (listening) return;
  listening = true;
  void onEvent("plugin-progress", (p) => {
    if (p.plugin === "antenna-los") antennaLosStore.update((s) => ({ ...s, status: p.line }));
  });
}

let runs = 0;

/** Run AntennaLOS on the PLAN mission (unsaved edits included). */
export async function runAntennaLos() {
  listen();
  if (antennaLosStore.get().running) return;
  antennaLosStore.update((s) => ({ ...s, running: true, failed: false, status: "Preparing" }));
  try {
    const r = await api.pluginAntennaLosRun(toMission("mission"));
    runs += 1;
    antennaLosStore.set({ running: false, failed: false, status: `Done in ${r.seconds.toFixed(1)} s`, page: `${PLUGIN_BASE}/${r.page}?run=${runs}` });
  } catch (e) {
    antennaLosStore.update((s) => ({ ...s, running: false, failed: true, status: String(e) }));
  }
}

export function cancelPlugin() {
  void api.pluginCancel();
}
