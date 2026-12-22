// The vehicle's onboard logs, listed and downloaded with MAVLink's log messages (Rust does the
// protocol: mcs_vehicle::log_download; several times faster than MAVFTP). Behind the "Download via
// MAVLink" window of DATA > Log Playback and REVIEW (VehicleLogsButton.tsx). Kept outside React:
// a download goes on with the window closed, and both pages show the same one.
import { t } from "@lingui/core/macro";
import { api } from "../core/api";
import { onEvent } from "../core/events";
import { LAST_LOG_DIR_KEY, dirOf } from "../core/logPicker";
import { setSetting } from "../core/settings";
import { createStore } from "../core/store";
import { linkStore, selectedSysidStore } from "../core/telemetry";
import { tlogFolderStore } from "../core/tlog";
import type { VehicleLog } from "../core/types";
import { openLogForBoth } from "../logReview/reviewStore";
import { screenStore } from "../shell/navigation";
import { setScreenHidden } from "../shell/screens";

export interface LogTransfer {
  id: number;
  done: number;
  total: number;
  /** When this log started (ms, `performance.now()`), for the speed. */
  started: number;
  /** This log's number in the batch (1-based), and how many there are. */
  index: number;
  count: number;
}

export interface VehicleLogsState {
  /** The vehicle and link (`LinkStatus.link`) the list came from. */
  sysid: number | null;
  link: number | null;
  /** The latest first; null: not listed yet. */
  logs: VehicleLog[] | null;
  listing: boolean;
  error: string | null;
  transfer: LogTransfer | null;
  /** Where each log downloaded from this list was saved, by its number. */
  saved: Record<number, string>;
}

const EMPTY: VehicleLogsState = { sysid: null, link: null, logs: null, listing: false, error: null, transfer: null, saved: {} };
export const vehicleLogsStore = createStore<VehicleLogsState>(EMPTY);
const update = (p: Partial<VehicleLogsState>) => vehicleLogsStore.set({ ...vehicleLogsStore.get(), ...p });

/** Whether the list shown is the selected vehicle's, on the link open now. */
export function isCurrent(s: VehicleLogsState): boolean {
  return s.logs !== null && s.sysid === selectedSysidStore.get() && s.link === linkStore.get().link;
}

/** List the selected vehicle's logs. */
export async function listLogs(): Promise<void> {
  const sysid = selectedSysidStore.get();
  const { link } = linkStore.get();
  const cur = vehicleLogsStore.get();
  if (sysid === null || cur.listing || cur.transfer) return;
  const same = isCurrent(cur);
  vehicleLogsStore.set({ ...EMPTY, sysid, link, listing: true, logs: same ? cur.logs : null, saved: same ? cur.saved : {} });
  try {
    update({ logs: await api.vehicleLogs(sysid, link), listing: false });
  } catch (e) {
    update({ listing: false, error: String(e) === "cancelled" ? null : String(e) });
  }
}

/** Set by Cancel: no more logs of the batch start. */
let stopped = false;

export interface LogsResult {
  saved: string[];
  /** "Log 12: why" for what failed; a cancel isn't a failure. */
  failed: string[];
}

/** Download `logs` of the list shown, one after the other (none if it is another vehicle's or link's
 * list). */
export async function downloadLogs(logs: VehicleLog[]): Promise<LogsResult> {
  const r: LogsResult = { saved: [], failed: [] };
  const cur = vehicleLogsStore.get();
  const { sysid, link, transfer, listing } = cur;
  if (sysid === null || link === null || transfer || listing || !isCurrent(cur)) return r;
  stopped = false;
  try {
    for (const [i, log] of logs.entries()) {
      update({ transfer: { id: log.id, done: 0, total: log.size, started: performance.now(), index: i + 1, count: logs.length } });
      try {
        const path = await api.vehicleLogDownload(sysid, link, log, tlogFolderStore.get()?.dir ?? null);
        r.saved.push(path);
        update({ saved: { ...vehicleLogsStore.get().saved, [log.id]: path } });
        // Open log (on every log page) starts there next.
        setSetting(LAST_LOG_DIR_KEY, dirOf(path));
      } catch (e) {
        if (String(e) === "cancelled") break;
        const id = log.id;
        const error = String(e);
        r.failed.push(t`Log ${id}: ${error}`);
        // Armed, or the link gone: the others would fail alike.
        if (/armed|the link changed|not connected/.test(String(e))) break;
      }
      if (stopped) break;
    }
  } finally {
    update({ transfer: null });
  }
  return r;
}

export function cancelLogs(): Promise<unknown> {
  stopped = true;
  return api.vehicleLogsCancel();
}

/** Whether MCS can open the log (PX4's .ulg it can't). */
export const canOpen = (path: string) => path.toLowerCase().endsWith(".bin");

/** Show a downloaded log on REVIEW (and, with no vehicle connected, have it ready on Log Playback). */
export function reviewLog(path: string) {
  setScreenHidden("logReview", false);
  screenStore.set("logReview");
  void openLogForBoth(path);
}

let started = false;
/** Follow `vehicle-log-progress` (once). */
export function startVehicleLogs() {
  if (started) return;
  started = true;
  void onEvent("vehicle-log-progress", (p) => {
    const cur = vehicleLogsStore.get().transfer;
    if (cur?.id === p.id) update({ transfer: { ...cur, done: p.done, total: p.total } });
  });
}
