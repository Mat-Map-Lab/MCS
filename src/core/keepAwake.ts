// SYSTEM > Settings: "Prevent Windows from sleeping or locking while a vehicle is connected" (on by
// default; any vehicle counts, a simulator too). The choice is saved here and sent to Rust
// (mcs_vehicle::keep_awake), which holds a Windows power request only while it is on and a vehicle
// is connected. Sent at start (main.tsx) and on change.
import { api } from "./api";
import { getSetting, setSetting } from "./settings";

export const KEEP_AWAKE_KEY = "system.keepAwake";

/** On unless the user unticks it. */
export const KEEP_AWAKE_DEFAULT = true;

/** The saved choice. */
export const keepAwakeSetting = () => getSetting(KEEP_AWAKE_KEY, KEEP_AWAKE_DEFAULT);

/** Tell Rust the saved choice (at start). */
export function applyKeepAwake(): Promise<void> {
  return api.setKeepAwake(keepAwakeSetting());
}

/** The user's choice: saved, and in force straight away. */
export function setKeepAwake(on: boolean): Promise<void> {
  setSetting(KEEP_AWAKE_KEY, on);
  return api.setKeepAwake(on);
}
