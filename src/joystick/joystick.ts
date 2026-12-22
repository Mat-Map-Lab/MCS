// Joystick / gamepad control, the UI's side. Rust (mcs-joystick) reads the game controller and
// sends the sticks on its own thread; the UI keeps the user's setups (one per kind of vehicle,
// each axis and button on any device; setting `joystick.setups.v3`), gives Rust the setup for the
// vehicle shown with that vehicle's RC ranges (RCn_MIN / TRIM / MAX, read by name: MCS never reads
// the full list on its own), turns it on and off, says when it stopped by itself (Messages, a
// toast, a spoken alert), and carries out the Actions tab buttons a device button is bound to
// (padActions.ts, loaded on first use).
//
// Started once from main.tsx; small, because it is on the startup path.
import { t } from "@lingui/core/macro";
import { api } from "../core/api";
import { onEvent } from "../core/events";
import { REMOTE } from "../core/platform";
import { getSetting, setSetting, subscribeSetting, useSetting } from "../core/settings";
import { speak } from "../core/speech";
import { getSpokenAlerts } from "../core/spokenAlerts";
import { createStore, useStore } from "../core/store";
import { logMessage, vehicleStore } from "../core/telemetry";
import type { Firmware, JoystickConfig, JoystickEvent, JoystickPreset, ManualAxis, PadInfo, StopReason, VehicleState } from "../core/types";
import { toast } from "../shell/toast";
import { autopilotParamValue, paramStore, readParamsByName, singleParamStore } from "../vehicle/paramStore";

export const SETUPS_KEY = "joystick.setups.v3";
/** One setup per kind of vehicle; each axis and button names its device, so one setup can use a
 *  stick, rudder pedals and a throttle together. */
export type Setups = Partial<Record<JoystickPreset, JoystickConfig>>;

/** Which setup a firmware uses (null: no joystick for it yet). */
export function presetOf(firmware: Firmware | undefined): JoystickPreset | null {
  switch (firmware) {
    case "ArduPlane":
      return "plane";
    case "ArduCopter":
      return "copter";
    case "ArduRover":
      return "rover";
    case "ArduSub":
      return "sub";
    default:
      return null;
  }
}

// Getters: read when shown, in the language of the moment.
export const PRESET_LABEL: Record<JoystickPreset, string> = {
  get plane() {
    return t({ message: "Plane", context: "kind of vehicle" });
  },
  get copter() {
    return t({ message: "Copter", context: "kind of vehicle" });
  },
  get rover() {
    return t({ message: "Rover / Boat", context: "kind of vehicle" });
  },
  get sub() {
    return t({ message: "Sub", context: "kind of vehicle: submarine" });
  },
};

/** ArduSub's MANUAL_CONTROL axes. */
export const MANUAL_AXIS_LABEL: Record<ManualAxis, string> = {
  get x() {
    return t`Forward (x)`;
  },
  get y() {
    return t`Lateral (y)`;
  },
  get z() {
    return t`Vertical (z)`;
  },
  get r() {
    return t`Yaw (r)`;
  },
};

/** The game controllers on the PC (Rust's `devices` event; read once at start). */
export const devicesStore = createStore<PadInfo[]>([]);

/** A device's description, if it is plugged in. */
export const deviceInfo = (id: string): PadInfo | undefined => devicesStore.get().find((d) => d.id === id);

/** The setups MCS starts from, by kind of vehicle (asked of Rust once each; forgotten when the
 *  devices change, since the default depends on what is plugged in). */
const defaults = createStore<Setups>({});
const asking = new Set<JoystickPreset>();
export const FIRMWARE_OF: Record<JoystickPreset, Firmware> = { plane: "ArduPlane", copter: "ArduCopter", rover: "ArduRover", sub: "ArduSub" };
function askDefault(p: JoystickPreset) {
  if (defaults.get()[p] || asking.has(p)) return;
  asking.add(p);
  api
    .joystickPreset(FIRMWARE_OF[p])
    .then((c) => c && defaults.set({ ...defaults.get(), [p]: c }))
    .catch(() => {})
    .finally(() => asking.delete(p));
}

/** The user's setup for a kind of vehicle, else MCS's default for the devices plugged in (null
 *  until Rust answered). */
export function setupFor(p: JoystickPreset): JoystickConfig | null {
  const saved = getSetting<Setups>(SETUPS_KEY, {})[p];
  if (saved && wellFormed(saved)) return saved;
  askDefault(p);
  return defaults.get()[p] ?? null;
}

/** A saved setup MCS can read (a profile can import anything): one that isn't is ignored, so MCS
 *  starts from its default instead of failing. */
function wellFormed(c: JoystickConfig): boolean {
  return (
    typeof c === "object" &&
    c !== null &&
    Array.isArray(c.axes) &&
    Array.isArray(c.buttons) &&
    c.axes.every((b) => typeof b === "object" && b !== null && typeof b.target === "object" && b.target !== null)
  );
}

/** Whether the user changed the setup (else it is MCS's default). */
export const isSaved = (p: JoystickPreset): boolean => {
  const saved = getSetting<Setups>(SETUPS_KEY, {})[p];
  return !!saved && wellFormed(saved);
};

/** Same as setupFor, re-rendering when it is saved, the default arrives or devices change. */
export function useSetup(p: JoystickPreset): JoystickConfig | null {
  useStore(defaults);
  useStore(devicesStore);
  useSetting<Setups>(SETUPS_KEY, {});
  return setupFor(p);
}

/** Save a setup (ranges are the vehicle's, never saved). */
export function saveSetup(p: JoystickPreset, c: JoystickConfig) {
  const clean: JoystickConfig = { ...c, axes: c.axes.map(({ range: _, ...b }) => b) };
  setSetting<Setups>(SETUPS_KEY, { ...getSetting<Setups>(SETUPS_KEY, {}), [p]: clean });
}

/** Back to MCS's default for that kind of vehicle. */
export function resetSetup(p: JoystickPreset) {
  const all = { ...getSetting<Setups>(SETUPS_KEY, {}) };
  delete all[p];
  setSetting(SETUPS_KEY, all);
}

/** The devices a setup uses, each once. */
export function devicesOf(c: JoystickConfig): string[] {
  return [...new Set([...c.axes.map((b) => b.device), ...c.buttons.map((b) => b.device)])];
}

/** A device as the user knows it ("Xbox-style gamepad 1", a product name, else its id). */
export function deviceName(id: string): string {
  const n = Number(id.slice(7)) + 1;
  return deviceInfo(id)?.name ?? (id.startsWith("xinput:") ? t`Xbox-style gamepad ${n}` : id);
}

/** The vehicle's parameter that picks the flight mode channel (never put on the joystick:
 *  ardupilot.org/copter/docs/common-joystick.html). */
export const MODE_CHANNEL_PARAM: Partial<Record<JoystickPreset, string>> = { plane: "FLTMODE_CH", copter: "FLTMODE_CH", rover: "MODE_CH" };

/** The RC channels a setup drives. */
export const channelsOf = (c: JoystickConfig) => c.axes.flatMap((b) => (b.target.kind === "channel" ? [b.target.channel] : []));

/** Parameters the joystick needs or checks, for one kind of vehicle. */
export function paramsNeeded(p: JoystickPreset, c: JoystickConfig | null): string[] {
  const ranges = (c ? channelsOf(c) : []).flatMap((n) => [`RC${n}_MIN`, `RC${n}_TRIM`, `RC${n}_MAX`]);
  const common = ["MAV_GCS_SYSID", "MAV_GCS_SYSID_HI", "SYSID_MYGCS", "RC_OVERRIDE_TIME", "RC_OPTIONS"];
  const own = p === "sub" ? ["FS_PILOT_INPUT", "FS_PILOT_TIMEOUT"] : [MODE_CHANNEL_PARAM[p] ?? ""].filter(Boolean);
  return [...ranges, ...common, ...own];
}

/** The setup with the vehicle's RC ranges where they are known. */
export function withRanges(c: JoystickConfig, get: (name: string) => number | undefined = autopilotParamValue): JoystickConfig {
  return {
    ...c,
    axes: c.axes.map((b) => {
      const { range: _, ...rest } = b;
      if (b.target.kind !== "channel") return rest;
      const n = b.target.channel;
      const [min, trim, max] = [get(`RC${n}_MIN`), get(`RC${n}_TRIM`), get(`RC${n}_MAX`)];
      return min !== undefined && trim !== undefined && max !== undefined ? { ...rest, range: { min, trim, max } } : rest;
    }),
  };
}

export interface JoystickUiState {
  /** The vehicle the sticks go to (null: off). */
  active: number | null;
  /** The last time it stopped. */
  stopped: { reason: StopReason; detail: string } | null;
}
export const joystickStore = createStore<JoystickUiState>({ active: null, stopped: null });

/** How a stop reads in Messages, on screen and out loud (getters: in the language of the moment). */
export const STOP_TEXT: Record<StopReason, string> = {
  get user() {
    return t`turned off`;
  },
  get button() {
    return t`turned off by a joystick button`;
  },
  get padLost() {
    return t`the game controller was unplugged`;
  },
  get sendFailed() {
    return t`the vehicle link was lost`;
  },
  get configChanged() {
    return t`the setup changed`;
  },
  get fault() {
    return t`MCS's joystick loop failed`;
  },
};

/** The setup Rust has: the shown vehicle's, with its ranges (null: no vehicle or no joystick for it). */
function currentConfig(v: VehicleState | null): JoystickConfig | null {
  const p = presetOf(v?.firmware);
  const c = p ? setupFor(p) : null;
  return c ? withRanges(c) : null;
}

/** The setup last given to Rust (JSON). Rust takes every setup, a setup that isn't valid too (it
 *  then can't be turned on and says why; a different one turns it off), so this is what it has. */
let pushed = "";
function push() {
  if (REMOTE) return; // the joystick is the MCS PC's: set up there
  const c = currentConfig(vehicleStore.get());
  const json = JSON.stringify(c);
  if (json === pushed) return;
  pushed = json;
  api.joystickSetConfig(c).catch((e) => {
    const error = String(e);
    logMessage(t`Joystick setup isn't valid: ${error}`, 4);
  });
}

/** How many times it has turned off. Advanced in the `stopped` handler itself, before anything
 *  else runs: a device button press still being worked out compares it (padActions.ts). */
let offs = 0;
export const joystickOffs = (): number => offs;

/** Turn the joystick on for vehicle `sysid` (the one the user confirmed for; it must still be
 *  the one shown): reads what it needs, checks one copy of the setup, and gives Rust exactly that
 *  copy (Rust checks the device, the setup and that the sticks are at rest). Rejects with the
 *  reason; also when the vehicle or the setup changed meanwhile. */
export async function startJoystick(sysid: number): Promise<void> {
  const v = vehicleStore.get();
  if (!v?.connected) throw new Error(t`no vehicle connected`);
  if (v.sysid !== sysid) throw new Error(t`another vehicle is selected now: confirm again`);
  const p = presetOf(v.firmware);
  const firmware = v.firmware;
  if (!p) throw new Error(t`MCS can't drive ${firmware} with a joystick yet`);
  const c = setupFor(p);
  if (!c) throw new Error(t`the joystick setup isn't loaded yet`);
  // Keep the device it is turned on with, so a device plugged in later never changes the setup
  // while it is on.
  if (!isSaved(p)) saveSetup(p, c);
  const missing = paramsNeeded(p, c).filter((n) => autopilotParamValue(n) === undefined);
  if (missing.length) await readParamsByName(sysid, missing);
  // The reads took a while: the vehicle shown and the setup must still be the ones checked.
  const now = vehicleStore.get();
  if (now?.sysid !== sysid || !now.connected) throw new Error(t`the vehicle changed while MCS read its parameters`);
  if (JSON.stringify(setupFor(p)) !== JSON.stringify(c)) throw new Error(t`the setup changed while MCS read the parameters: try again`);
  // A mode channel MCS couldn't read can't be checked against the sticks (an unanswered read
  // looks like a missing parameter): refused, not assumed clear.
  const modeParam = MODE_CHANNEL_PARAM[p];
  if (modeParam && autopilotParamValue(modeParam) === undefined)
    throw new Error(t`the vehicle didn't send ${modeParam} (its flight mode channel), so MCS can't check the sticks stay off it: try again`);
  const { problems } = await import("./checks").then((m) => m.vehicleChecks(p, c, autopilotParamValue));
  const blocking = problems.find((x) => x.level === "error");
  if (blocking) throw new Error(blocking.text);
  const config = withRanges(c);
  await api.joystickStart(sysid, config);
  // Rust now has the started setup. An edit made while the start was on its way may have reached
  // Rust first and been replaced: send the setup shown now, which turns it off if it differs.
  pushed = JSON.stringify(config);
  push();
}

/** Turn it off (never asks: stopping must always work). */
export function stopJoystick(): Promise<void> {
  return api.joystickStop();
}

function onJoystickEvent(e: JoystickEvent) {
  if (e.kind === "started") {
    joystickStore.set({ active: e.sysid, stopped: null });
    const p = presetOf(vehicleStore.get()?.firmware);
    const c = p ? setupFor(p) : null;
    const names = c ? devicesOf(c).map(deviceName).join(" + ") : "";
    const devices = names || t`the game controller`;
    logMessage(names.includes(" + ") ? t`Joystick on: ${devices} drive the vehicle` : t`Joystick on: ${devices} drives the vehicle`, 5, e.sysid);
    return;
  }
  if (e.kind === "stopped") {
    offs++;
    joystickStore.set({ active: null, stopped: { reason: e.reason, detail: e.detail } });
    // Device buttons work only while it is on: whatever one started (a hold, a second press, a
    // confirm window) is dropped. Only if padActions was ever loaded.
    if (padActionsLoaded) void import("./padActions").then((m) => m.cancelPadActions());
    const bySelf = e.reason !== "user";
    const reason = STOP_TEXT[e.reason];
    const detail = e.detail;
    logMessage(bySelf && detail ? t`Joystick off: ${reason} (${detail})` : t`Joystick off: ${reason}`, bySelf ? 4 : 5, e.sysid);
    if (bySelf) {
      const why = STOP_TEXT[e.reason];
      toast(t`Joystick off: ${why}`, { severity: e.reason === "button" ? "info" : "bad" });
      const s = getSpokenAlerts();
      if (s.enabled && s.joystick) speak(t`Joystick off, ${why}`, "alert");
    }
    return;
  }
  if (e.kind === "devices") {
    setDevices(e.devices);
    return;
  }
  padActionsLoaded = true;
  void import("./padActions").then((m) => m.onPadButton(`${e.device}|${e.button}`, e.name, e.item, e.pressed));
}

function setDevices(devices: PadInfo[]) {
  if (JSON.stringify(devices) === JSON.stringify(devicesStore.get())) return;
  defaults.set({});
  devicesStore.set(devices);
}

let padActionsLoaded = false;
let started = false;
/** Listen to the joystick and keep Rust's setup current (main.tsx, once). */
export async function startJoystickEvents(): Promise<void> {
  if (started) return;
  started = true;
  vehicleStore.subscribe(push);
  paramStore.subscribe(push);
  singleParamStore.subscribe(push);
  defaults.subscribe(push);
  devicesStore.subscribe(push);
  subscribeSetting(SETUPS_KEY, push);
  await onEvent("joystick", onJoystickEvent);
  // After a reload Rust may still be sending: show it.
  const s = await api.joystickState();
  setDevices(s.devices);
  joystickStore.set({ active: s.active, stopped: s.lastStop ? { reason: s.lastStop[0], detail: s.lastStop[1] } : null });
  push();
}
