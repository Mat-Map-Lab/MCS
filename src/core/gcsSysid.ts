// SYSTEM > Settings > Connection: the MAVLink system id MCS sends with (255 by default, as Mission
// Planner). Saved here and sent to Rust (mcs_vehicle::link::set_gcs_sysid) at start (main.tsx) and
// on change; an open link switches straight away.
import { api } from "./api";
import { getSetting, setSetting } from "./settings";

export const GCS_SYSID_KEY = "conn.gcsSysid";
export const GCS_SYSID_DEFAULT = 255;

/** A usable system id (1-255), or null. */
export function validGcsSysid(v: unknown): number | null {
  const n = Number(v);
  return Number.isInteger(n) && n >= 1 && n <= 255 ? n : null;
}

/** The saved id (the default when nothing usable is saved). */
export const savedGcsSysid = () => validGcsSysid(getSetting<unknown>(GCS_SYSID_KEY, GCS_SYSID_DEFAULT)) ?? GCS_SYSID_DEFAULT;

/** Tell Rust the saved id (at start). */
export function applyGcsSysid(): Promise<void> {
  return api.setGcsSysid(savedGcsSysid());
}

/** The user's choice: in force straight away, then saved (not saved when Rust refuses it). */
export async function setGcsSysid(id: number): Promise<void> {
  await api.setGcsSysid(id);
  setSetting(GCS_SYSID_KEY, id);
}
