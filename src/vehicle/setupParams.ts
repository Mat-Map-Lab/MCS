// What every VEHICLE setup page shares, framework-free: writing one parameter straight away (as Mission
// Planner's setup pages do, not held for "Write Params"), and the parameters written since the
// last reboot that only take effect after one.
import { createStore } from "../core/store";
import { vehicleStore } from "../core/telemetry";
import { discardPending, fromAutopilot, metaFor, paramStore, writeParamNow } from "./paramStore";

/** The parameters can be written: they came from the autopilot of the vehicle connected now. */
export function canWrite(): boolean {
  return fromAutopilot(paramStore.get(), vehicleStore.get());
}

/** A parameter's value as read from the vehicle (undefined: not in its list). */
export const paramValue = (name: string): number | undefined => paramStore.get().byName.get(name)?.value;

/**
 * Write one parameter now. Asks first (`confirm`) while the vehicle is armed or when the value
 * is outside the documented range; returns false if the user said no. Throws if the vehicle
 * didn't take it. An unwritten edit of the same parameter (Full Parameter Tree) is dropped: this
 * value replaces it. A parameter documented as needing a reboot is noted in `rebootStore`.
 */
export async function writeSetupParam(name: string, value: number, confirm: (text: string) => Promise<boolean>): Promise<boolean> {
  const s = paramStore.get();
  if (!canWrite() || s.sysid === null) throw new Error("Vehicle not connected");
  const warnings: string[] = [];
  const meta = metaFor(name);
  const range = meta?.range;
  if (range && (value < range[0] || value > range[1])) warnings.push(`${value} is outside ${range[0]} … ${range[1]}.`);
  if (vehicleStore.get()?.armed) warnings.push("The vehicle is ARMED.");
  if (warnings.length && !(await confirm(`Set ${name} to ${value}?\n\n${warnings.join("\n")}`))) return false;
  discardPending(name);
  const before = s.byName.get(name)?.value;
  await writeParamNow(s.sysid, name, value);
  if (before !== value && (meta?.rebootRequired || REBOOT_NEEDED.some((re) => re.test(name)))) noteReboot(s.sysid, name);
  return true;
}

/** Written parameters that take effect only after a reboot, though their docs may not say so
 *  (or there are no docs): battery monitor type and pins, compass priorities and use, stick channels (RCMAP). */
const REBOOT_NEEDED = [/^BATT[2-9A-G]?_(MONITOR|VOLT_PIN|CURR_PIN)$/, /^COMPASS_PRIO\d_ID$/, /^RCMAP_(ROLL|PITCH|THROTTLE|YAW)$/, /^COMPASS_(USE\d?|ENABLE)$/];

export interface RebootNeeded {
  sysid: number;
  /** Why: parameter names, or a calibration ("Compass calibration"). */
  reasons: string[];
}

/** What waits for a reboot of the shown vehicle (null: nothing). */
export const rebootStore = createStore<RebootNeeded | null>(null);

/** Note that `reason` takes effect only after vehicle `sysid` reboots. */
export function noteReboot(sysid: number, reason: string) {
  rebootStore.update((r) => {
    const reasons = r?.sysid === sysid ? r.reasons : [];
    return { sysid, reasons: reasons.includes(reason) ? reasons : [...reasons, reason] };
  });
}

/** The vehicle rebooted (or another one is shown): nothing waits any more. */
export const clearReboot = () => rebootStore.set(null);
