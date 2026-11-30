// Live data from the Rust core, exposed as stores. Started once from main.tsx.
import { listen } from "@tauri-apps/api/event";
import { api } from "./api";
import { createStore } from "./store";
import type { CommandAck, LinkStatus, Snapshot, StatusText, VehicleState } from "./types";

export const snapshotStore = createStore<Snapshot>({ version: 0, vehicles: [] });
/** System id of the vehicle the UI is showing (auto-selects the first one found). */
export const selectedSysidStore = createStore<number | null>(null);
/** The selected vehicle's latest state, or null. */
export const vehicleStore = createStore<VehicleState | null>(null);
export const linkStore = createStore<LinkStatus>({ connected: false, description: "", error: null });

export type MessageSource = "vehicle" | "gcs";
export interface LogMessage {
  id: number;
  time: number;
  sysid: number;
  severity: number;
  text: string;
  source: MessageSource;
}
/** Newest first, capped. */
export const messagesStore = createStore<LogMessage[]>([]);
const MAX_MESSAGES = 1000;
let nextMessageId = 1;

export function logMessage(text: string, severity = 6, sysid = 0, source: MessageSource = "gcs") {
  const msg: LogMessage = { id: nextMessageId++, time: Date.now(), sysid, severity, text, source };
  messagesStore.update((list) => [msg, ...list].slice(0, MAX_MESSAGES));
}

function refreshSelected() {
  const snap = snapshotStore.get();
  let sel = selectedSysidStore.get();
  if (sel === null || !snap.vehicles.some((v) => v.sysid === sel)) {
    sel = snap.vehicles.length ? snap.vehicles[0].sysid : null;
    if (sel !== selectedSysidStore.get()) selectedSysidStore.set(sel);
  }
  vehicleStore.set(snap.vehicles.find((v) => v.sysid === sel) ?? null);
}

selectedSysidStore.subscribe(refreshSelected);

let started = false;
export async function startTelemetry() {
  if (started) return;
  started = true;
  await listen<Snapshot>("telemetry", (e) => {
    snapshotStore.set(e.payload);
    refreshSelected();
  });
  await listen<StatusText>("status-text", (e) => {
    const s = e.payload;
    logMessage(s.text, s.severity, s.sysid, "vehicle");
  });
  await listen<CommandAck>("command-ack", (e) => {
    const a = e.payload;
    logMessage(`${a.command}: ${a.result}`, a.accepted ? 6 : 4, a.sysid, "gcs");
  });
  await listen<LinkStatus>("link-status", (e) => {
    linkStore.set(e.payload);
    const l = e.payload;
    if (l.error) logMessage(`Link lost (${l.description}): ${l.error}`, 2);
    else logMessage(l.connected ? `Connected: ${l.description}` : `Disconnected: ${l.description}`);
  });
  await listen<number>("vehicle-found", (e) => logMessage(`Vehicle found: system id ${e.payload}`));
  // The core may already be connected (UI reload, auto-connect before listeners existed).
  try {
    linkStore.set(await api.linkStatus());
  } catch {
    /* backend not ready: events will update us */
  }
}
