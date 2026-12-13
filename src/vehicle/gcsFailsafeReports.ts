// The vehicles' own word on their GCS failsafe (VEHICLE > Failsafes' GCS lane), from their status
// texts. Kept here rather than read from the message log: the log keeps earlier links' messages
// (a vehicle reusing a system id would inherit them), and clearing it or its cap would drop the
// only "on" report while the vehicle is still in failsafe. A report holds for the link it came on.
import { onEvent } from "../core/events";
import { createStore } from "../core/store";
import { linkStore } from "../core/telemetry";

// From ArduPilot's source (master, checked 2026-12): Copter announce_failsafe "GCS Failsafe" /
// "GCS Failsafe - <action>" / "GCS + Battery Failsafe - …"; Plane "GCS Failsafe On: switched to
// <mode>" ("GCS Failsafe On: <mode>" in 4.5); Rover "GCS Failsafe"; Sub "MYGCS: heartbeat lost".
// All four clear with "GCS Failsafe Cleared"; Plane 4.5 with "GCS Failsafe Off" (seen from a Cube
// Orange on ArduPlane 4.5.7).
export const GCS_FS_ON = /^(GCS( \+ Battery)? Failsafe(?! (Cleared|Off))|MYGCS: heartbeat lost)/;
export const GCS_FS_OFF = /^GCS Failsafe (Cleared|Off)/;

export interface GcsFailsafeReport {
  on: boolean;
  /** The vehicle's text. */
  text: string;
  /** The link it came on (LinkStatus.link). */
  link: number;
}

/** The latest report per vehicle system id. */
export const gcsFailsafeStore = createStore<ReadonlyMap<number, GcsFailsafeReport>>(new Map());

/** Keep a vehicle status text if it reports the GCS failsafe on or cleared. */
export function noteStatusText(sysid: number, text: string, link = linkStore.get().link) {
  const on = GCS_FS_ON.test(text) ? true : GCS_FS_OFF.test(text) ? false : null;
  if (on === null) return;
  gcsFailsafeStore.update((m) => new Map(m).set(sysid, { on, text, link }));
}

/** Vehicle `sysid`'s report on this link (none from an earlier link). */
export function gcsFailsafeReport(sysid: number, reports = gcsFailsafeStore.get(), link = linkStore.get().link): GcsFailsafeReport | undefined {
  const r = reports.get(sysid);
  return r && r.link === link ? r : undefined;
}

let started = false;
/** Listen for the vehicles' status texts (from main.tsx, beside the telemetry listeners). */
export async function startGcsFailsafeReports() {
  if (started) return;
  started = true;
  await onEvent("status-text", (s) => noteStatusText(s.sysid, s.text));
}
