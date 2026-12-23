// What every VEHICLE setup page shares, framework-free: writing one parameter straight away (as Mission
// Planner's setup pages do, not held for "Write Params"), and the parameters written since the
// last reboot that only take effect after one.
import { t } from "@lingui/core/macro";
import { api } from "../core/api";
import { createStore } from "../core/store";
import { vehicleStore } from "../core/telemetry";
import { copterCalPending } from "./escCal";
import { type ParamTarget, currentTarget, discardPending, fromAutopilot, isCurrentTarget, metaFor, paramStore, writeParamNow } from "./paramStore";

/** The parameters can be written: they came from the autopilot of the vehicle connected now. */
export function canWrite(): boolean {
  return fromAutopilot(paramStore.get(), vehicleStore.get());
}

/** A parameter's value as read from the vehicle (undefined: not in its list). */
export const paramValue = (name: string): number | undefined => paramStore.get().byName.get(name)?.value;

/**
 * Write one parameter now, to `target` (the list the change was made on; default the one shown).
 * Asks first (`confirm`) while the vehicle is armed or when the value is outside the documented
 * range; returns false if the user said no. Throws if the vehicle didn't take it, or if another
 * vehicle or parameter list is shown by the time it would be sent. An unwritten edit of the same
 * parameter (Full Parameter Tree) is dropped once the vehicle has taken this value (kept if it
 * didn't). A parameter documented as needing a reboot is noted in `rebootStore`.
 */
export async function writeSetupParam(
  name: string,
  value: number,
  confirm: (text: string) => Promise<boolean>,
  target: ParamTarget | null = currentTarget(),
): Promise<boolean> {
  if (!canWrite() || !target) throw new Error(t`Vehicle not connected`);
  if (!isCurrentTarget(target)) throw new Error(t`Another vehicle or parameter list is shown now: not written`);
  const warnings: string[] = [];
  const meta = metaFor(name);
  const range = meta?.range;
  if (range && (value < range[0] || value > range[1])) {
    const [low, high] = range;
    warnings.push(t`${value} is outside ${low} … ${high}.`);
  }
  if (vehicleStore.get()?.armed) warnings.push(t`The vehicle is ARMED.`);
  const question = t`Set ${name} to ${value}?`;
  if (warnings.length && !(await confirm(`${question}\n\n${warnings.join("\n")}`))) return false;
  // Asking took time: the vehicle or its list may have changed meanwhile.
  if (!canWrite() || !isCurrentTarget(target)) throw new Error(t`Another vehicle or parameter list is shown now: not written`);
  const before = paramStore.get().byName.get(name)?.value;
  await writeParamNow(target.sysid, name, value, target);
  if (isCurrentTarget(target)) discardPending(name);
  if (before !== value && (meta?.rebootRequired || REBOOT_NEEDED.some((re) => re.test(name)))) noteReboot(target.sysid, name);
  return true;
}

/** Written parameters that take effect only after a reboot, though their docs may not say so
 *  (or there are no docs): battery monitor type and pins, compass priorities and use, stick channels (RCMAP),
 *  the OSD type. */
const REBOOT_NEEDED = [
  /^BATT[2-9A-G]?_(MONITOR|VOLT_PIN|CURR_PIN)$/,
  /^COMPASS_PRIO\d_ID$/,
  /^RCMAP_(ROLL|PITCH|THROTTLE|YAW)$/,
  /^COMPASS_(USE\d?|ENABLE)$/,
  /^OSD_TYPE2?$/,
];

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

/**
 * Restart the autopilot (every reboot button). Refused while Copter's ESC calibration is set: that
 * start would run the motors at full throttle if the battery is connected. It is started by
 * powering the autopilot off and on (VEHICLE > ESC Calibration), never from here.
 */
export async function rebootAutopilot(sysid: number): Promise<string> {
  if (paramStore.get().sysid === sysid && canWrite() && copterCalPending(paramValue) !== null)
    throw new Error(t`ESC calibration is set: this restart could run the motors at full throttle. Cancel it on VEHICLE > ESC Calibration first`);
  const answer = await api.setupCommand(sysid, { kind: "reboot" });
  clearReboot();
  return answer;
}
