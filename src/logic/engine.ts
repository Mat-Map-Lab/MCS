// Runs the logic functions (model.ts) in the main window (plus buttons / switches, import /
// export): evaluates every enabled rule ~10 times a second against the selected vehicle, and runs
// its actions when it becomes active / stops.
//
// Safety: vehicle commands happen once per activation (never repeated while active), only to a
// connected vehicle, and ask first unless "Prompt for confirmation" is off for the function
// (arm / disarm always ask). Every action that does something is written to the Messages tab.
import { api, commandParams } from "../core/api";
import { getSetting, setSetting } from "../core/settings";
import { createStore } from "../core/store";
import { linkStore, logMessage, messagesStore, vehicleStore } from "../core/telemetry";
import { writeParamNow } from "../config/paramStore";
import { loadMission, markSaved, toMission } from "../mission/planStore";
import { readFromVehicle, vehicleMissionStore, writeToVehicle } from "../mission/vehicleMission";
import { armedSince } from "../panels/hud/armTimer";
import { screenStore } from "../shell/navigation";
import { screenById } from "../shell/screens";
import {
  ACTION_BY_KIND, HUD_COLORS, SCREEN_CHOICES, type Action, type LogicContext, type LogicControl, type LogicRule,
  MESSAGE_WINDOW_MS, asksFirst, evalCondition, inputFor, newId,
} from "./model";

const RULES_KEY = "logic.rules.v1";

export const rulesStore = createStore<LogicRule[]>(getSetting<LogicRule[]>(RULES_KEY, []));

export function saveRules(rules: LogicRule[]) {
  rulesStore.set(rules);
  setSetting(RULES_KEY, rules);
}

/** Which functions are active now (by rule id). */
export const activeStore = createStore<Record<string, boolean>>({});

// ------------------------------------------------------------------ buttons and switches

const CONTROLS_KEY = "logic.controls.v1";

export const controlsStore = createStore<LogicControl[]>(getSetting<LogicControl[]>(CONTROLS_KEY, []));

export function saveControls(controls: LogicControl[]) {
  controlsStore.set(controls);
  setSetting(CONTROLS_KEY, controls);
}

/** Switch positions (by control id). Not saved: every switch starts off when MCS starts. */
export const switchStore = createStore<Record<string, boolean>>({});
/** Buttons being pressed: true for a moment (BUTTON_MS) after a press. */
export const pressedStore = createStore<Record<string, boolean>>({});
const BUTTON_MS = 400;

export function setSwitch(id: string, state: "on" | "off" | "toggle") {
  const cur = switchStore.get();
  const on = state === "toggle" ? !cur[id] : state === "on";
  if (!!cur[id] === on) return;
  switchStore.set({ ...cur, [id]: on });
  tick();
}

export function pressButton(id: string) {
  pressedStore.set({ ...pressedStore.get(), [id]: true });
  tick();
  setTimeout(() => {
    const { [id]: _, ...rest } = pressedStore.get();
    pressedStore.set(rest);
    tick();
  }, BUTTON_MS);
}

export interface HudLogicText {
  text: string;
  color: string;
  large: boolean;
}

/** Texts the active functions put on the HUD, in list order. */
export const hudTextStore = createStore<HudLogicText[]>([]);

// ------------------------------------------------------------------ evaluation

/** STATUSTEXT from the selected vehicle that arrived in the last MESSAGE_WINDOW_MS, newest first. */
function recentVehicleMessages(sysid: number | null): string[] {
  if (sysid === null) return [];
  const since = Date.now() - MESSAGE_WINDOW_MS;
  const out: string[] = [];
  for (const m of messagesStore.get()) {
    if (m.time < since) break; // newest first
    if (m.source === "vehicle" && m.sysid === sysid) out.push(m.text);
  }
  return out;
}

/** What the conditions look at right now (also used by the editor for its live ✓ / ✗). */
export function buildContext(active: Record<string, boolean> = activeStore.get()): LogicContext {
  const v = vehicleStore.get();
  let missionCommand: number | null = null;
  const list = vehicleMissionStore.get();
  if (v && list && list.sysid === v.sysid) {
    // ArduPilot numbers home as item 0; PX4 has no home item.
    const index = v.firmware === "Px4" ? v.currentWp : v.currentWp - 1;
    missionCommand = list.mission.items[index]?.command ?? null;
  }
  const since = armedSince();
  return {
    v,
    missionCommand,
    armedForSec: v?.armed && since !== null ? (Date.now() - since) / 1000 : null,
    ruleActive: (id) => !!active[id],
    control: (id) => !!switchStore.get()[id] || !!pressedStore.get()[id],
    messages: recentVehicleMessages(v?.sysid ?? null),
  };
}

/** Are the rule's conditions met (ignoring hold time)? No conditions = never. */
export function conditionsMet(rule: LogicRule, ctx: LogicContext, rules: LogicRule[], controls = controlsStore.get()): boolean {
  if (!rule.conditions.length) return false;
  const results = rule.conditions.map((c) => evalCondition(c, inputFor(c.input, rules, controls), ctx).ok);
  return rule.match === "all" ? results.every(Boolean) : results.some(Boolean);
}

/** The function was made active by pressing one of its buttons (a deliberate act, so the
 *  repeat guard below doesn't apply). */
function pressedByButton(rule: LogicRule): boolean {
  const pressed = pressedStore.get();
  return rule.conditions.some((c) => c.input.startsWith("ctrl:") && pressed[c.input.slice(5)]);
}

const trueSince = new Map<string, number>();
/** Functions whose current activation came from a button press. */
const lastStartByButton = new Set<string>();

function tick() {
  const rules = rulesStore.get();
  const prev = activeStore.get();
  const next: Record<string, boolean> = {};
  // "Function X is active": X's state from this pass if already evaluated, else from the last one.
  const current: Record<string, boolean> = { ...prev };
  const ctx = buildContext(current);
  const now = Date.now();
  for (const rule of rules) {
    let active = false;
    if (rule.enabled && conditionsMet(rule, ctx, rules)) {
      if (!trueSince.has(rule.id)) trueSince.set(rule.id, now);
      active = now - trueSince.get(rule.id)! >= Math.max(0, rule.holdSec) * 1000;
    } else {
      trueSince.delete(rule.id);
    }
    next[rule.id] = active;
    current[rule.id] = active;
    const was = !!prev[rule.id];
    // Turning a function off (disabling / deleting it) just stops it: no "when it stops" actions.
    if (active && !was) runActions(rule, "start", pressedByButton(rule));
    if (!active && was && rule.enabled) runActions(rule, "end", lastStartByButton.has(rule.id));
    if (active && !was) {
      if (pressedByButton(rule)) lastStartByButton.add(rule.id);
      else lastStartByButton.delete(rule.id);
    }
  }
  if (Object.keys(next).some((k) => next[k] !== !!prev[k]) || Object.keys(prev).some((k) => !(k in next))) {
    activeStore.set(next);
    updateHudTexts(rules, next);
  }
}

function updateHudTexts(rules: LogicRule[], active: Record<string, boolean>) {
  const texts: HudLogicText[] = [];
  for (const r of rules) {
    if (!active[r.id]) continue;
    for (const a of r.actions) {
      if (a.kind !== "hudText" || !String(a.params.text ?? "").trim()) continue;
      const color = HUD_COLORS.find((c) => c.value === a.params.color)?.css ?? "#ffffff";
      texts.push({ text: String(a.params.text), color, large: a.params.size === "large" });
    }
  }
  hudTextStore.set(texts);
}

// Texts can change while a function is active (editing it): refresh them with the rules.
rulesStore.subscribe(() => updateHudTexts(rulesStore.get(), activeStore.get()));

let started = false;
/** Start evaluating (once, in the main window). */
export function startLogic() {
  if (started) return;
  started = true;
  let pending = false;
  const soon = () => {
    if (pending) return;
    pending = true;
    setTimeout(() => {
      pending = false;
      tick();
    }, 100);
  };
  vehicleStore.subscribe(soon);
  linkStore.subscribe(soon);
  vehicleMissionStore.subscribe(soon);
  rulesStore.subscribe(soon);
  controlsStore.subscribe(soon);
  messagesStore.subscribe(soon);
  setInterval(tick, 250); // hold times and "time since armed" move on without new telemetry
}

// ------------------------------------------------------------------ actions

/** One-line description of an action, for the editor's summary and for prompts / messages. */
export function describeAction(a: Action): string {
  const p = a.params;
  switch (a.kind) {
    case "hudText": return `show "${p.text}" on the HUD`;
    case "message": return `show the message "${p.text}"`;
    case "say": return `say "${p.text}"`;
    case "sound": return `play the ${p.sound} sound`;
    case "setMode": return `change mode to ${p.mode || "?"}`;
    case "rtl": return "return to launch (RTL)";
    case "gotoWp": return `go to waypoint ${p.seq}`;
    case "command": return `send MAV_CMD ${p.command} (${[1, 2, 3, 4, 5, 6, 7].map((i) => p[`p${i}`] ?? 0).join(", ")})`;
    case "setServo": return `set servo ${p.servo} to ${p.pwm} µs`;
    case "setRelay": return `turn relay ${p.relay} ${p.state}`;
    case "setParam": return `set parameter ${p.name || "?"} to ${p.value}`;
    case "arm": return "ARM the vehicle";
    case "disarm": return "DISARM the vehicle";
    case "readMission": return "read the mission from the vehicle";
    case "writeMission": return "write the mission to the vehicle";
    case "setSwitch": {
      const c = controlsStore.get().find((x) => x.id === p.control);
      return `${p.state === "toggle" ? "toggle" : `turn ${p.state}`} the switch "${c?.name ?? "?"}"`;
    }
    case "screen": return `switch to ${SCREEN_CHOICES().find((s) => s.value === p.screen)?.label ?? p.screen}`;
    default: return a.kind;
  }
}

// A value hovering at a threshold (battery 15 % ↔ 14 %) turns a function on and off quickly.
// One-off actions don't repeat within REPEAT_MS, and a vehicle command isn't asked / sent again
// while its question is open or within VEHICLE_REPEAT_MS. (A hold time on the function is the
// user's own tool against this.)
const REPEAT_MS = 5_000;
const VEHICLE_REPEAT_MS = 30_000;
const lastRun = new Map<string, number>();
const asking = new Set<string>();

function runActions(rule: LogicRule, when: "start" | "end", byButton = false) {
  const now = Date.now();
  for (const a of rule.actions) {
    const def = ACTION_BY_KIND.get(a.kind);
    if (!def || def.whileActive || a.when !== when) continue;
    if (asking.has(a.id)) continue;
    if (!byButton && now - (lastRun.get(a.id) ?? -Infinity) < (def.vehicle ? VEHICLE_REPEAT_MS : REPEAT_MS)) continue;
    lastRun.set(a.id, now);
    try {
      runAction(rule, a);
    } catch (e) {
      logMessage(`Logic "${rule.name}": ${describeAction(a)} failed: ${e}`, 4);
    }
  }
}

function runAction(rule: LogicRule, a: Action) {
  const p = a.params;
  const def = ACTION_BY_KIND.get(a.kind)!;
  if (def.vehicle) return vehicleAction(rule, a);
  switch (a.kind) {
    case "message": {
      const severity = p.level === "alert" ? 2 : p.level === "warning" ? 4 : 6;
      logMessage(String(p.text), severity);
      if (p.popup) toast(String(p.text), severity);
      break;
    }
    case "say":
      speak(String(p.text));
      break;
    case "sound":
      playSound(String(p.sound));
      break;
    case "screen":
      // A screen the user has deleted since: nothing to switch to.
      if (screenById(String(p.screen))) screenStore.set(String(p.screen));
      break;
    case "setSwitch":
      if (p.control) setSwitch(String(p.control), p.state === "off" ? "off" : p.state === "toggle" ? "toggle" : "on");
      break;
  }
}


function vehicleAction(rule: LogicRule, a: Action) {
  const v = vehicleStore.get();
  const what = describeAction(a);
  if (!v || !v.connected) {
    logMessage(`Logic "${rule.name}": not sent (no vehicle connected): ${what}`, 4);
    return;
  }
  const sysid = v.sysid;
  const send = async () => {
    const p = a.params;
    try {
      switch (a.kind) {
        case "setMode": {
          const mode = (await api.getModes(sysid)).find((m) => m.name.toLowerCase() === String(p.mode).toLowerCase());
          if (!mode) throw new Error(`this vehicle has no mode "${p.mode}"`);
          await api.setMode(sysid, mode.number);
          break;
        }
        case "rtl":
          await api.rtl(sysid);
          break;
        case "gotoWp":
          await api.setMissionCurrent(sysid, Math.round(Number(p.seq)));
          break;
        case "command":
          await api.sendCommand(sysid, Math.round(Number(p.command)), commandParams(...[1, 2, 3, 4, 5, 6, 7].map((i) => Number(p[`p${i}`] ?? 0))));
          break;
        case "setServo": // MAV_CMD_DO_SET_SERVO
          await api.sendCommand(sysid, 183, [Math.round(Number(p.servo)), Math.round(Number(p.pwm)), 0, 0, 0, 0, 0]);
          break;
        case "setRelay": // MAV_CMD_DO_SET_RELAY
          await api.sendCommand(sysid, 181, [Math.round(Number(p.relay)), p.state === "on" ? 1 : 0, 0, 0, 0, 0, 0]);
          break;
        case "setParam":
          await writeParamNow(sysid, String(p.name).trim().toUpperCase(), Number(p.value));
          break;
        case "arm":
        case "disarm":
          await api.arm(sysid, a.kind === "arm", false);
          break;
        case "readMission":
          loadMission(await readFromVehicle(sysid, "mission"), false, "mission");
          break;
        case "writeMission": {
          const m = toMission("mission");
          // An empty plan would erase the vehicle's mission: never do that from a logic function.
          if (!m.items.length) throw new Error("the planned mission is empty");
          await writeToVehicle(sysid, m, "mission");
          markSaved("mission");
          break;
        }
      }
      logMessage(`Logic "${rule.name}": sent: ${what}`);
    } catch (e) {
      logMessage(`Logic "${rule.name}": ${what} failed: ${e}`, 3);
    }
  };
  if (!asksFirst(rule, a)) void send();
  else {
    asking.add(a.id);
    askToSend(rule.name, what, send, () => {
      asking.delete(a.id);
      lastRun.set(a.id, Date.now()); // the 30 s count starts from the answer
    });
  }
}

// ------------------------------------------------------------------ files

const FILE_FORMAT = "mcs-logic-functions";

/** The given functions (all by default) and every button / switch, as a file's text. */
export function exportText(rules = rulesStore.get()): string {
  const used = new Set(rules.flatMap((r) => [
    ...r.conditions.filter((c) => c.input.startsWith("ctrl:")).map((c) => c.input.slice(5)),
    ...r.actions.filter((a) => a.kind === "setSwitch").map((a) => String(a.params.control)),
  ]));
  const controls = rules === rulesStore.get() ? controlsStore.get() : controlsStore.get().filter((c) => used.has(c.id));
  return JSON.stringify({ format: FILE_FORMAT, version: 1, rules, controls }, null, 2);
}

/** Add the functions and buttons / switches from a file (as new copies: nothing is replaced). */
export function importText(text: string): { rules: number; controls: number } {
  let d: { format?: string; rules?: unknown; controls?: unknown };
  try {
    d = JSON.parse(text);
  } catch {
    throw new Error("this isn't an MCS logic functions file");
  }
  if (d.format !== FILE_FORMAT || !Array.isArray(d.rules)) throw new Error("this isn't an MCS logic functions file");
  const ctrlIds = new Map<string, string>();
  const ruleIds = new Map<string, string>();
  const controls: LogicControl[] = (Array.isArray(d.controls) ? d.controls : []).map((c: Partial<LogicControl>) => {
    const id = newId();
    ctrlIds.set(String(c.id), id);
    return { id, name: String(c.name ?? ""), type: c.type === "button" ? "button" : "switch" };
  });
  const raw = d.rules as Partial<LogicRule>[];
  for (const r of raw) ruleIds.set(String(r.id), newId());
  const remap = (input: string) =>
    input.startsWith("rule:") ? `rule:${ruleIds.get(input.slice(5)) ?? input.slice(5)}`
    : input.startsWith("ctrl:") ? `ctrl:${ctrlIds.get(input.slice(5)) ?? input.slice(5)}`
    : input;
  const rules: LogicRule[] = raw.map((r) => ({
    id: ruleIds.get(String(r.id))!,
    name: String(r.name ?? "Imported"),
    enabled: r.enabled !== false,
    confirm: r.confirm !== false,
    match: r.match === "any" ? "any" : "all",
    holdSec: Number(r.holdSec) > 0 ? Number(r.holdSec) : 0,
    conditions: (Array.isArray(r.conditions) ? r.conditions : []).map((c) => ({
      id: newId(),
      input: remap(String(c.input)),
      op: String(c.op),
      values: Array.isArray(c.values) ? c.values : [],
      ...(c.arg !== undefined ? { arg: String(c.arg) } : {}),
    })),
    actions: (Array.isArray(r.actions) ? r.actions : []).map((a) => ({
      id: newId(),
      kind: String(a.kind),
      when: a.when === "end" ? "end" : "start",
      params: {
        ...(a.params ?? {}),
        ...(a.kind === "setSwitch" ? { control: ctrlIds.get(String(a.params?.control)) ?? String(a.params?.control ?? "") } : {}),
      },
    })),
  }));
  saveControls([...controlsStore.get(), ...controls]);
  saveRules([...rulesStore.get(), ...rules]);
  return { rules: rules.length, controls: controls.length };
}

// ------------------------------------------------------------------ prompts, speech, sound

const ASK_TIMEOUT_S = 20;

/** "Logic function X wants to: … [Send] [Don't send]", bottom right of the main window. Not
 *  answered in time = not sent. */
function askToSend(name: string, what: string, send: () => void, done: () => void) {
  const doc = document;
  let host = doc.querySelector<HTMLDivElement>(".logic-asks");
  if (!host) {
    host = doc.createElement("div");
    host.className = "logic-asks";
    doc.body.appendChild(host);
  }
  const box = doc.createElement("div");
  box.className = "logic-ask";
  const title = doc.createElement("div");
  title.className = "logic-ask-title";
  title.textContent = `Logic function "${name}" wants to:`;
  const body = doc.createElement("div");
  body.className = "logic-ask-what";
  body.textContent = what[0].toUpperCase() + what.slice(1);
  const buttons = doc.createElement("div");
  buttons.className = "logic-ask-buttons";
  const yes = doc.createElement("button");
  yes.className = "primary";
  yes.textContent = "Send";
  const no = doc.createElement("button");
  let left = ASK_TIMEOUT_S;
  no.textContent = `Don't send (${left})`;
  buttons.append(yes, no);
  box.append(title, body, buttons);
  host.appendChild(box);
  chime();
  const timer = setInterval(() => {
    left -= 1;
    no.textContent = `Don't send (${left})`;
    if (left <= 0) close(false, true);
  }, 1000);
  const close = (ok: boolean, timedOut = false) => {
    clearInterval(timer);
    box.remove();
    done();
    if (ok) send();
    else logMessage(`Logic "${name}": not sent${timedOut ? " (no answer)" : ""}: ${what}`, 4);
  };
  yes.addEventListener("click", () => close(true));
  no.addEventListener("click", () => close(false));
}

function toast(text: string, severity: number) {
  const el = document.createElement("div");
  el.className = `toast logic-toast ${severity <= 3 ? "bad" : severity === 4 ? "warn" : "info"}`;
  el.textContent = text;
  document.body.appendChild(el);
  setTimeout(() => el.remove(), 6000);
}

function speak(text: string) {
  if (!text.trim() || !("speechSynthesis" in window)) return;
  window.speechSynthesis.speak(new SpeechSynthesisUtterance(text));
}

let audio: AudioContext | null = null;

/** Short generated tones (no sound files to ship). */
export function playSound(kind: string) {
  audio ??= new AudioContext();
  const ac = audio;
  void ac.resume();
  const tone = (freq: number, start: number, dur: number, type: OscillatorType = "sine", vol = 0.25) => {
    const o = ac.createOscillator();
    const g = ac.createGain();
    o.type = type;
    o.frequency.value = freq;
    const t = ac.currentTime + start;
    g.gain.setValueAtTime(0, t);
    g.gain.linearRampToValueAtTime(vol, t + 0.01);
    g.gain.setValueAtTime(vol, t + dur - 0.03);
    g.gain.linearRampToValueAtTime(0, t + dur);
    o.connect(g).connect(ac.destination);
    o.start(t);
    o.stop(t + dur + 0.02);
  };
  if (kind === "alert") [0, 0.25, 0.5].forEach((s) => tone(1000, s, 0.15, "square", 0.12));
  else if (kind === "alarm") [0, 0.4, 0.8, 1.2].forEach((s, i) => tone(i % 2 ? 660 : 880, s, 0.38, "sawtooth", 0.1));
  else {
    tone(880, 0, 0.18);
    tone(1320, 0.16, 0.3);
  }
}

/** A gentle chime so a waiting question isn't missed. */
function chime() {
  try {
    playSound("chime");
  } catch {
    /* no audio */
  }
}
