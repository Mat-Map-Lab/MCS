// Live data from the Rust core, exposed as stores. Started once from main.tsx.
import { t } from "@lingui/core/macro";
import { onEvent } from "./events";
import { api } from "./api";
import { createStore } from "./store";
import type { AdsbAircraft, LinkComponent, LinkStatus, Snapshot, VehicleState } from "./types";

export const snapshotStore = createStore<Snapshot>({ version: 0, link: 0, vehicles: [], components: [], playbackMs: null });
/** ADS-B traffic the vehicles' receivers heard in the last minute (twice a second from Rust). */
export const trafficStore = createStore<AdsbAircraft[]>([]);
/** System id of the vehicle the UI is showing (auto-selects the first one found). */
export const selectedSysidStore = createStore<number | null>(null);

/** A system / component on the link: what the connection bar's vehicle list picks. */
export interface ComponentId {
  sysid: number;
  compid: number;
}
/** The component picked in the connection bar (Mission Planner's sysid list): VEHICLE reads and
 *  writes its parameters. Defaults to the shown vehicle's autopilot, never to another component;
 *  picking a component of another vehicle shows that vehicle. Flight commands always go to the
 *  vehicle's autopilot, whatever is picked here. */
export const selectedComponentStore = createStore<ComponentId | null>(null);

export const sameComponent = (a: ComponentId | null | undefined, b: ComponentId | null | undefined) =>
  !!a && !!b && a.sysid === b.sysid && a.compid === b.compid;

/** "1-QUADROTOR", "1-ADSB": as Mission Planner lists them (without the port). */
export const componentLabel = (c: LinkComponent) => `${c.sysid}-${c.name}`;

/** The autopilot component of vehicle `sysid`, if it is on the link. */
export function autopilotOf(sysid: number | null | undefined): ComponentId | null {
  const v = snapshotStore.get().vehicles.find((x) => x.sysid === sysid);
  return v ? { sysid: v.sysid, compid: v.compid } : null;
}

/** Pick a component in the connection bar; a component of a vehicle on the link shows that vehicle. */
export function selectComponent(c: ComponentId) {
  selectedComponentStore.set({ sysid: c.sysid, compid: c.compid });
  if (snapshotStore.get().vehicles.some((v) => v.sysid === c.sysid)) selectedSysidStore.set(c.sysid);
}

/** The picked component, kept valid: gone from the link (or never picked) → the shown vehicle's
 *  autopilot; another vehicle shown (map click, first vehicle found) → that vehicle's autopilot. */
function refreshSelectedComponent() {
  const cur = selectedComponentStore.get();
  const sel = selectedSysidStore.get();
  const onLink = !!cur && snapshotStore.get().components.some((c) => sameComponent(c, cur));
  // A component of a system with no vehicle (an ADS-B receiver with its own system id) stays
  // picked while the HUD keeps showing the vehicle.
  const otherVehicle = !!cur && cur.sysid !== sel && snapshotStore.get().vehicles.some((v) => v.sysid === cur.sysid);
  if (onLink && !otherVehicle) return;
  const next = autopilotOf(sel);
  if (!sameComponent(next, cur) && (next || cur)) selectedComponentStore.set(next);
}
/** The selected vehicle's latest state, or null. */
export const vehicleStore = createStore<VehicleState | null>(null);
export const linkStore = createStore<LinkStatus>({ link: 0, connected: false, description: "", error: null, playback: false, reconnecting: false });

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
  refreshSelectedComponent();
}

selectedSysidStore.subscribe(refreshSelected);

let started = false;
export async function startTelemetry() {
  if (started) return;
  started = true;
  await onEvent("telemetry", (payload) => {
    snapshotStore.set(payload);
    refreshSelected();
  });
  await onEvent("status-text", (s) => {
    logMessage(s.text, s.severity, s.sysid, "vehicle");
  });
  // MCS's own messages about a vehicle (terrain it asked for that MCS can't send).
  await onEvent("gcs-message", (m) => logMessage(m.text, m.severity, m.sysid, "gcs"));
  await onEvent("command-ack", (a) => {
    logMessage(`${a.command}: ${a.result}`, a.accepted ? 6 : 4, a.sysid, "gcs");
  });
  await onEvent("link-status", (l) => {
    linkStore.set(l);
    const link = l.description;
    const error = l.error;
    if (error) logMessage(l.reconnecting ? t`Link lost (${link}): ${error}. Reconnecting when the port is back…` : t`Link lost (${link}): ${error}`, 2);
    else logMessage(l.connected ? t`Connected: ${link}` : t`Disconnected: ${link}`);
  });
  await onEvent("vehicle-found", (sysid) => logMessage(t`Vehicle found: system id ${sysid}`));

  await onEvent("adsb", (list) => trafficStore.set(list));
  // The core may already be connected (UI reload, auto-connect before listeners existed).
  try {
    linkStore.set(await api.linkStatus());
  } catch {
    /* backend not ready: events will update us */
  }
}
