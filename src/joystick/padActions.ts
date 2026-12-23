// Joystick / gamepad buttons bound to Actions tab buttons (the button bank,
// layout/actionsBank.ts): what each does, and how it asks first. A pressed joystick button
// behaves as a click on that button, with the confirmation chosen for it on LAYOUT >
// Confirmations (a user's button: its own):
//   Click twice:      press the joystick button again within 3 s
//   Click, then hold: hold the joystick button for the hold time (letting go cancels)
//   Confirm window:   the window opens, answered with the mouse or keyboard
//   No confirmation:  at once
// A button can also set any one flight mode ("mode:<name>", listed from the vehicle's modes): at
// once, except RTL, which asks as set for RTL.
// "Allow while armed" is checked again just before it runs. Only for the vehicle the joystick
// drives, and only while it is on: turning it off drops whatever a button started. Only bank buttons that need no typed
// value can be on a joystick button (PAD_TYPES). Loaded on first use (joystick.ts, the Joystick panel).
import { t } from "@lingui/core/macro";
import { api } from "../core/api";
import { logMessage, vehicleStore } from "../core/telemetry";
import type { ModeInfo, VehicleState } from "../core/types";
import { type BankItem, bankItems } from "../layout/actionsBank";
import { controlsStore, pressButton, setSwitch, switchStore } from "../logic/engine";
import { ACTION_BY_KIND, type LogicControl } from "../logic/model";
import { shortCommandName } from "../mission/abbrev";
import { vehicleMissionStore } from "../mission/vehicleMission";
import { QUICK_MODES, type TileType, run } from "../panels/actions/actionTiles";
import { askInWindow } from "../shell/ConfirmButton";
import { joystickOffs, joystickStore } from "./joystick";
import { type ConfirmStyle, allowsArmed, getConfirmStyle } from "../shell/confirmStyles";
import { toast } from "../shell/toast";
import { rebootAutopilot } from "../vehicle/setupParams";

/** Bank buttons a joystick button can press (the others need a value typed or picked). */
export const PAD_TYPES = new Set<TileType>(["arm", "safety", "reboot", "mode", "wpPrev", "wpNext", "restartMission", "control"]);

/** The bank entries a joystick button can be bound to. */
export const padItems = (controls: LogicControl[] = controlsStore.get()): BankItem[] => bankItems(controls).filter((i) => PAD_TYPES.has(i.type));

/** A bound bank entry's name ("Arm / Disarm", "Quick mode 3", a user's button), or a note when it
 *  is gone (a deleted user button). */
export function padItemLabel(item: string, controls: LogicControl[] = controlsStore.get()): string {
  const mode = item.slice(5);
  if (item.startsWith("mode:") && !item.startsWith("mode:quick:")) return t({ message: `Mode ${mode}`, context: "a button that sets this flight mode" });
  return padItems(controls).find((i) => i.id === item)?.label ?? (item.startsWith("control:") ? t`Deleted button` : item);
}

interface PadAction {
  label: string;
  confirmLabel: string;
  style: ConfirmStyle;
  run: () => void;
}

const modeCache = new Map<string, Promise<ModeInfo[]>>();
function modesOf(v: VehicleState): Promise<ModeInfo[]> {
  const key = `${v.sysid}:${v.firmware}`;
  let p = modeCache.get(key);
  if (!p) {
    p = api
      .getModes(v.sysid)
      .then((m) => m ?? [])
      .catch(() => []);
    modeCache.set(key, p);
  }
  return p;
}

/** What `item` does for this vehicle now, or why it can't. */
export async function padAction(item: string, v: VehicleState): Promise<PadAction | string> {
  const style = (id: string) => getConfirmStyle(id);
  if (item === "arm") {
    const on = !v.armed;
    return {
      label: on ? t({ message: "Arm", context: "button: arm the vehicle" }) : t({ message: "Disarm", context: "button: disarm the vehicle" }),
      confirmLabel: on ? t`Arm?` : t`Disarm?`,
      style: style(on ? "arm" : "disarm"),
      run: () => void run(on ? t({ message: "Arm", context: "action" }) : t({ message: "Disarm", context: "action" }), api.arm(v.sysid, on, false)),
    };
  }
  if (item === "safety") {
    if (v.outputsActive === null) return t`the vehicle doesn't report a safety switch`;
    const live = !v.outputsActive;
    return {
      label: live ? t`Make servos live` : t`Safe the servos`,
      confirmLabel: live ? t`Make servos live?` : t`Safe the servos?`,
      style: style(live ? "servosLive" : "servosSafe"),
      run: () =>
        void run(live ? t`Servos active (safety off)` : t`Servos safed (safety on)`, api.sendCommand(v.sysid, 176, [128, live ? 0 : 1, 0, 0, 0, 0, 0])),
    };
  }
  if (item === "reboot") {
    return {
      label: t`Reboot Vehicle`,
      confirmLabel: t`Reboot now?`,
      style: style("rebootVehicle"),
      run: () =>
        void run(
          t`Reboot Vehicle`,
          rebootAutopilot(v.sysid).then(() => {}),
        ),
    };
  }
  if (item.startsWith("mode:")) {
    const m = item.slice(5);
    const name = m.startsWith("quick:") ? QUICK_MODES[v.firmware]?.[Number(m.slice(6))] : m;
    const mode = name ? (await modesOf(v)).find((x) => x.name.toLowerCase() === name.toLowerCase()) : undefined;
    const firmware = v.firmware;
    if (!mode) return name ? t`${firmware} has no ${name} mode` : t`${firmware} has no such mode`;
    if (mode.name === "RTL") return { label: "RTL", confirmLabel: "RTL?", style: style("rtl"), run: () => void run("RTL", api.rtl(v.sysid)) };
    return {
      label: mode.name,
      confirmLabel: `${mode.name}?`,
      style: { mode: "none", holdMs: 0 },
      run: () => {
        const modeName = mode.name;
        void run(t`Set mode ${modeName}`, api.setMode(v.sysid, mode.number));
      },
    };
  }
  if (item === "wpPrev" || item === "wpNext" || item === "restartMission") {
    const vm = vehicleMissionStore.get();
    const items = vm && vm.sysid === v.sysid ? vm.mission.items : [];
    if (!items.length) return t`no mission read from the vehicle`;
    const first = v.firmware === "Px4" ? 0 : 1;
    const cur = v.currentWp - first;
    const has = cur >= 0 && cur < items.length;
    const to = item === "restartMission" ? 0 : has ? cur + (item === "wpNext" ? 1 : -1) : item === "wpNext" ? 0 : -1;
    if (to < 0 || to >= items.length) return item === "wpPrev" ? t`already at the first item` : t`already at the last item`;
    const n = to + 1;
    const command = shortCommandName(items[to].command);
    const what = t`Set current to ${n} - ${command}`;
    const go = () => void run(what, api.setMissionCurrent(v.sysid, to + first));
    if (item === "restartMission") return { label: t`Restart Mission`, confirmLabel: t`Restart from 1?`, style: style("restartMission"), run: go };
    return { label: t`Set current to ${n} - ${command}`, confirmLabel: t`Set current to ${n} - ${command}?`, style: { mode: "none", holdMs: 0 }, run: go };
  }
  if (item.startsWith("control:")) {
    const c = controlsStore.get().find((x) => x.id === item.slice(8));
    if (!c) return t`its button / switch was deleted (SETTINGS > Buttons & Switches)`;
    // As ControlButton: it asks only when what it is about to do sends something to the vehicle.
    const next = c.type === "button" || !switchStore.get()[c.id] ? c.actions : c.offActions;
    const asks = c.confirm !== "none" && next.some((a) => ACTION_BY_KIND.get(a.kind)?.vehicle);
    return {
      label: c.name || t`(unnamed)`,
      confirmLabel: `${c.name}?`,
      style: { mode: asks ? c.confirm : "none", holdMs: c.holdMs, allowArmed: c.allowArmed },
      run: () => void (c.type === "button" ? pressButton(c.id) : setSwitch(c.id, "toggle")),
    };
  }
  return t`a joystick button can't press that button`;
}

const DOUBLE_MS = 3000;
/** Device buttons ("device|index") waiting for their second press (Click twice) or held (Click,
 *  then hold). */
const waiting = new Map<string, { item: string; until: number }>();
const holding = new Map<string, ReturnType<typeof setTimeout>>();
/** Buttons down now (a release while the action is still being worked out cancels it). */
const down = new Map<string, number>();
/** Confirm windows open, to close when it turns off. */
const asking = new Set<() => void>();
let pressCount = 0;

/** The joystick turned off: drop every hold, second press and confirm window (device buttons
 *  work only while it is on). */
export function cancelPadActions() {
  for (const timer of holding.values()) clearTimeout(timer);
  holding.clear();
  waiting.clear();
  down.clear();
  for (const close of [...asking]) close();
  asking.clear();
}

/** The vehicle the joystick drives, if it is on and that vehicle is the one shown. */
function drivenVehicle(): VehicleState | null {
  const active = joystickStore.get().active;
  const v = vehicleStore.get();
  return active !== null && v?.connected && v.sysid === active ? v : null;
}

function refuse(text: string, v?: VehicleState) {
  logMessage(text, 4, v?.sysid ?? 0);
  toast(text);
}

/** A device button (`button`: "device|index"; the device calls it `name`) bound to bank entry
 *  `item` went down or up (only while the joystick is on). */
export async function onPadButton(button: string, name: string, item: string, pressed: boolean, now = Date.now()): Promise<void> {
  if (!pressed) {
    down.delete(button);
    const timer = holding.get(button);
    if (timer !== undefined) {
      clearTimeout(timer);
      holding.delete(button);
      toast(t`${name} let go: cancelled`, { severity: "info" });
    }
    return;
  }
  // Buttons command the vehicle the sticks drive, never another one selected meanwhile.
  const v = drivenVehicle();
  if (!v) {
    const shown = vehicleStore.get();
    if (joystickStore.get().active !== null && shown?.connected) {
      const active = String(joystickStore.get().active);
      refuse(t`${name}: not done, the joystick drives vehicle ${active}, not the one selected`, shown);
    }
    return;
  }
  const press = ++pressCount;
  down.set(button, press);
  // A turn off (counted in joystick.ts's stopped handler, at once) while the action is worked out
  // drops the press, even when it is on again for the same vehicle by then.
  const epoch = joystickOffs();
  const a = await padAction(item, v);
  // Turned off (even if on again since), or another vehicle, while the action was being worked
  // out: nothing is done.
  if (epoch !== joystickOffs() || drivenVehicle()?.sysid !== v.sysid) return;
  const heldNow = down.get(button) === press;
  if (typeof a === "string") return refuse(t`${name}: not done, ${a}`, v);
  const label = a.label;
  const confirmLabel = a.confirmLabel;
  const act = () => {
    const now = drivenVehicle();
    if (!now || now.sysid !== v.sysid) return refuse(t`${label}: not done, the joystick is off or drives another vehicle now`, vehicleStore.get() ?? undefined);
    if (!allowsArmed(a.style) && now.armed) return refuse(t`${label}: not done, it works only while the vehicle is disarmed (SETTINGS › Confirmations)`, now);
    a.run();
  };
  if (!allowsArmed(a.style) && v.armed) return refuse(t`${label}: not done, it works only while the vehicle is disarmed (SETTINGS › Confirmations)`, v);
  const mode = a.style.onlyArmed && !v.armed ? "none" : a.style.mode;
  if (mode === "none") return act();
  if (mode === "double") {
    const w = waiting.get(button);
    if (w && w.item === item && now <= w.until) {
      waiting.delete(button);
      return act();
    }
    waiting.set(button, { item, until: now + DOUBLE_MS });
    toast(t`${confirmLabel} Press ${name} again`, { severity: "info", ms: DOUBLE_MS });
    return;
  }
  if (mode === "hold") {
    // Let go before the hold could even start: cancelled, as a release during the hold is.
    if (!heldNow) return void toast(t`${name} let go: cancelled`, { severity: "info" });
    clearTimeout(holding.get(button));
    const seconds = (a.style.holdMs / 1000).toFixed(1);
    toast(t`${confirmLabel} Keep holding ${name} for ${seconds} s`, { severity: "info", ms: a.style.holdMs });
    holding.set(
      button,
      setTimeout(() => {
        holding.delete(button);
        act();
      }, a.style.holdMs),
    );
    return;
  }
  const close = askInWindow(document, a.confirmLabel, a.label, () => {
    asking.delete(close);
    act();
  });
  asking.add(close);
}
