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
// "Allow while armed" is checked again just before it runs. Only bank buttons that need no typed
// value can be on a joystick button (PAD_TYPES). Loaded on first use (joystick.ts, the Joystick panel).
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
import { type ConfirmStyle, allowsArmed, getConfirmStyle } from "../shell/confirmStyles";
import { toast } from "../shell/toast";
import { clearReboot } from "../vehicle/setupParams";

/** Bank buttons a joystick button can press (the others need a value typed or picked). */
export const PAD_TYPES = new Set<TileType>(["arm", "safety", "reboot", "mode", "wpPrev", "wpNext", "restartMission", "control"]);

/** The bank entries a joystick button can be bound to. */
export const padItems = (controls: LogicControl[] = controlsStore.get()): BankItem[] => bankItems(controls).filter((i) => PAD_TYPES.has(i.type));

/** A bound bank entry's name ("Arm / Disarm", "Quick mode 3", a user's button), or a note when it
 *  is gone (a deleted user button). */
export function padItemLabel(item: string, controls: LogicControl[] = controlsStore.get()): string {
  if (item.startsWith("mode:") && !item.startsWith("mode:quick:")) return `Mode ${item.slice(5)}`;
  return padItems(controls).find((i) => i.id === item)?.label ?? (item.startsWith("control:") ? "Deleted button" : item);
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
    p = api.getModes(v.sysid).then((m) => m ?? []).catch(() => []);
    modeCache.set(key, p);
  }
  return p;
}

/** What `item` does for this vehicle now, or why it can't. */
export async function padAction(item: string, v: VehicleState): Promise<PadAction | string> {
  const style = (id: string) => getConfirmStyle(id);
  if (item === "arm") {
    const on = !v.armed;
    return { label: on ? "Arm" : "Disarm", confirmLabel: on ? "Arm?" : "Disarm?", style: style(on ? "arm" : "disarm"), run: () => void run(on ? "Arm" : "Disarm", api.arm(v.sysid, on, false)) };
  }
  if (item === "safety") {
    if (v.outputsActive === null) return "the vehicle doesn't report a safety switch";
    const live = !v.outputsActive;
    return {
      label: live ? "Make servos live" : "Safe the servos",
      confirmLabel: live ? "Make servos live?" : "Safe the servos?",
      style: style(live ? "servosLive" : "servosSafe"),
      run: () => void run(live ? "Servos active (safety off)" : "Servos safed (safety on)", api.sendCommand(v.sysid, 176, [128, live ? 0 : 1, 0, 0, 0, 0, 0])),
    };
  }
  if (item === "reboot") {
    return { label: "Reboot Vehicle", confirmLabel: "Reboot now?", style: style("rebootVehicle"), run: () => void run("Reboot Vehicle", api.setupCommand(v.sysid, { kind: "reboot" }).then(clearReboot)) };
  }
  if (item.startsWith("mode:")) {
    const m = item.slice(5);
    const name = m.startsWith("quick:") ? QUICK_MODES[v.firmware]?.[Number(m.slice(6))] : m;
    const mode = name ? (await modesOf(v)).find((x) => x.name.toLowerCase() === name.toLowerCase()) : undefined;
    if (!mode) return `${v.firmware} has no ${name ?? "such"} mode`;
    if (mode.name === "RTL") return { label: "RTL", confirmLabel: "RTL?", style: style("rtl"), run: () => void run("RTL", api.rtl(v.sysid)) };
    return { label: mode.name, confirmLabel: `${mode.name}?`, style: { mode: "none", holdMs: 0 }, run: () => void run(`Set mode ${mode.name}`, api.setMode(v.sysid, mode.number)) };
  }
  if (item === "wpPrev" || item === "wpNext" || item === "restartMission") {
    const vm = vehicleMissionStore.get();
    const items = vm && vm.sysid === v.sysid ? vm.mission.items : [];
    if (!items.length) return "no mission read from the vehicle";
    const first = v.firmware === "Px4" ? 0 : 1;
    const cur = v.currentWp - first;
    const has = cur >= 0 && cur < items.length;
    const to = item === "restartMission" ? 0 : has ? cur + (item === "wpNext" ? 1 : -1) : item === "wpNext" ? 0 : -1;
    if (to < 0 || to >= items.length) return item === "wpPrev" ? "already at the first item" : "already at the last item";
    const what = `Set current to ${to + 1} - ${shortCommandName(items[to].command)}`;
    const go = () => void run(what, api.setMissionCurrent(v.sysid, to + first));
    if (item === "restartMission") return { label: "Restart Mission", confirmLabel: "Restart from 1?", style: style("restartMission"), run: go };
    return { label: what, confirmLabel: `${what}?`, style: { mode: "none", holdMs: 0 }, run: go };
  }
  if (item.startsWith("control:")) {
    const c = controlsStore.get().find((x) => x.id === item.slice(8));
    if (!c) return "its button / switch was deleted (SYSTEM > Buttons & Switches)";
    // As ControlButton: it asks only when what it is about to do sends something to the vehicle.
    const next = c.type === "button" || !switchStore.get()[c.id] ? c.actions : c.offActions;
    const asks = c.confirm !== "none" && next.some((a) => ACTION_BY_KIND.get(a.kind)?.vehicle);
    return {
      label: c.name || "(unnamed)",
      confirmLabel: `${c.name}?`,
      style: { mode: asks ? c.confirm : "none", holdMs: c.holdMs, allowArmed: c.allowArmed },
      run: () => void (c.type === "button" ? pressButton(c.id) : setSwitch(c.id, "toggle")),
    };
  }
  return "a joystick button can't press that button";
}

const DOUBLE_MS = 3000;
/** Device buttons ("device|index") waiting for their second press (Click twice) or held (Click,
 *  then hold). */
const waiting = new Map<string, { item: string; until: number }>();
const holding = new Map<string, ReturnType<typeof setTimeout>>();

function refuse(text: string, v?: VehicleState) {
  logMessage(text, 4, v?.sysid ?? 0);
  toast(text);
}

/** A device button (`button`: "device|index"; the device calls it `name`) bound to bank entry
 *  `item` went down or up (only while the joystick is on). */
export async function onPadButton(button: string, name: string, item: string, pressed: boolean, now = Date.now()): Promise<void> {
  if (!pressed) {
    const t = holding.get(button);
    if (t !== undefined) {
      clearTimeout(t);
      holding.delete(button);
      toast(`${name} let go: cancelled`, { severity: "info" });
    }
    return;
  }
  const v = vehicleStore.get();
  if (!v?.connected) return;
  const a = await padAction(item, v);
  if (typeof a === "string") return refuse(`${name}: not done, ${a}`, v);
  const act = () => {
    const now = vehicleStore.get();
    if (!allowsArmed(a.style) && now?.armed) return refuse(`${a.label}: not done, it works only while the vehicle is disarmed (LAYOUT › Confirmations)`, now);
    a.run();
  };
  if (!allowsArmed(a.style) && v.armed) return refuse(`${a.label}: not done, it works only while the vehicle is disarmed (LAYOUT › Confirmations)`, v);
  const mode = a.style.onlyArmed && !v.armed ? "none" : a.style.mode;
  if (mode === "none") return act();
  if (mode === "double") {
    const w = waiting.get(button);
    if (w && w.item === item && now <= w.until) {
      waiting.delete(button);
      return act();
    }
    waiting.set(button, { item, until: now + DOUBLE_MS });
    toast(`${a.confirmLabel} Press ${name} again`, { severity: "info", ms: DOUBLE_MS });
    return;
  }
  if (mode === "hold") {
    clearTimeout(holding.get(button));
    toast(`${a.confirmLabel} Keep holding ${name} for ${(a.style.holdMs / 1000).toFixed(1)} s`, { severity: "info", ms: a.style.holdMs });
    holding.set(button, setTimeout(() => {
      holding.delete(button);
      act();
    }, a.style.holdMs));
    return;
  }
  askInWindow(document, a.confirmLabel, a.label, act);
}
