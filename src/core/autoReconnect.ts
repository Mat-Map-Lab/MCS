// SYSTEM > Settings: open a serial (USB) link again by itself after it drops, as when the autopilot
// reboots (on by default). Saved here and sent to Rust (mcs_vehicle::reconnect does the waiting) at
// start (main.tsx) and on change.
import { api } from "./api";
import { getSetting, setSetting } from "./settings";

export const AUTO_RECONNECT_KEY = "conn.autoReconnect";
export const AUTO_RECONNECT_DEFAULT = true;

/** Tell Rust the saved choice (at start). */
export function applyAutoReconnect(): Promise<void> {
  return api.setAutoReconnect(getSetting(AUTO_RECONNECT_KEY, AUTO_RECONNECT_DEFAULT));
}

/** The user's choice: saved, and in force straight away. */
export function setAutoReconnect(on: boolean): Promise<void> {
  setSetting(AUTO_RECONNECT_KEY, on);
  return api.setAutoReconnect(on);
}
