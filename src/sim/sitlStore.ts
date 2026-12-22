// SITL state for the SIMULATE screen, fed by `sitl-event`s from the backend.
import { t } from "@lingui/core/macro";
import { onEvent } from "../core/events";
import { api } from "../core/api";
import { createStore } from "../core/store";
import { logMessage } from "../core/telemetry";

export interface SitlState {
  running: boolean;
  starting: boolean;
  message: string;
  progress: number | null;
  log: string[];
}

export const sitlStore = createStore<SitlState>({ running: false, starting: false, message: "", progress: null, log: [] });

function push(line: string, patch: Partial<SitlState> = {}) {
  sitlStore.update((s) => ({ ...s, ...patch, log: [...s.log, `${new Date().toLocaleTimeString()}  ${line}`].slice(-200) }));
}

let started = false;
export async function startSitlEvents() {
  if (started) return;
  started = true;
  await onEvent("sitl-event", (ev) => {
    if (ev.kind === "status") {
      const s = sitlStore.get();
      // Download progress arrives many times a second: update in place instead of logging each.
      if (ev.progress !== null && ev.message === s.message) sitlStore.set({ ...s, progress: ev.progress });
      else push(ev.message, { message: ev.message, progress: ev.progress });
    } else if (ev.kind === "started") {
      const pid = ev.pid;
      push(t`Simulator started (pid ${pid})`, { running: true });
      push(ev.command);
    } else {
      const message = ev.message;
      push(t`Simulator ended: ${message}`, { running: false, starting: false, progress: null });
      logMessage(t`SITL: ${message}`, 4);
    }
  });
  try {
    const st = await api.sitlStatus();
    sitlStore.update((s) => ({ ...s, running: st.running }));
  } catch {
    /* backend not ready */
  }
}

export function sitlLog(line: string, patch: Partial<SitlState> = {}) {
  push(line, patch);
}
