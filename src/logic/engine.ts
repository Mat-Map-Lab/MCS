// The UI side of logic functions. They run in Rust (src-tauri/crates/mcs-logic: evaluated beside
// the link, so a reload or a busy WebView doesn't stop them); this module mirrors their state
// into stores (editor, Logic Controls, HUD), sends edits / presses / the selected vehicle to
// Rust, and carries out what only the UI can: messages, speech, sounds, switching screens,
// asking Send / Don't send, and supplying the planned mission.
//
// Started once, in the main window (main.tsx). Every action that does something is written to the
// Messages tab by Rust.
import { plural, t } from "@lingui/core/macro";
import { api } from "../core/api";
import { onEvent } from "../core/events";
import { getSetting, isSettingSaved } from "../core/settings";
import { speak } from "../core/speech";
import { createStore } from "../core/store";
import { logMessage, selectedSysidStore } from "../core/telemetry";
import type { ActionOutcome, Ask, ConditionLive, LogicEvent, LogicState, Mission, SwitchState, VehicleTarget } from "../core/types";
import { noteParamWritten } from "../vehicle/paramStore";
import { loadMission, markSaved, toMission } from "../mission/planStore";
import { vehicleListStore } from "../mission/vehicleMission";
import { MAX_HOLD_MS, MIN_HOLD_MS } from "../shell/confirmStyles";
import { screenStore } from "../shell/navigation";
import { validColor } from "../shell/buttonColor";
import { currentScreenId, screenById } from "../shell/screens";
import { toast } from "../shell/toast";
import { ACTION_BY_KIND, HUD_COLORS, OP_LABEL, SCREEN_CHOICES, type Action, type LogicControl, type LogicRule, type Op, inputFor, newId } from "./model";

/** Where the functions lived before they moved to Rust (migrated once, then left as a backup). */
const OLD_RULES_KEY = "logic.rules.v1";
const OLD_CONTROLS_KEY = "logic.controls.v1";

export const rulesStore = createStore<LogicRule[]>([]);
export const controlsStore = createStore<LogicControl[]>([]);
/** Which functions are active now (by rule id). */
export const activeStore = createStore<Record<string, boolean>>({});
/** The vehicle each function watches now (function id → system id); missing = it doesn't apply. */
export const watchingStore = createStore<Record<string, number>>({});
/** Switch positions (by control id). Every switch starts off when MCS starts. */
export const switchStore = createStore<Record<string, boolean>>({});
/** Buttons being pressed now. */
export const pressedStore = createStore<Record<string, boolean>>({});
/** Each condition's live value (rule id → condition id → ✓ / ✗ and value), for the editor. */
export const liveStore = createStore<Record<string, Record<string, ConditionLive>>>({});

export interface HudLogicText {
  text: string;
  color: string;
  large: boolean;
}

/** Texts the active functions put on the HUD, in list order. */
export const hudTextStore = createStore<HudLogicText[]>([]);

// Edits go to Rust one after another, in order (each saved there at once).
let queue: Promise<unknown> = Promise.resolve();
// `failed`: the Messages line for a failure, given the error.
function send(failed: (error: string) => string, f: () => Promise<unknown>) {
  queue = queue.then(f).catch((e) => logMessage(failed(String(e)), 3));
  return queue;
}

export function saveRules(rules: LogicRule[]) {
  rulesStore.set(rules);
  return send(
    (error) => t`Logic functions: could not save the functions: ${error}`,
    () => api.logicSetRules(rules),
  );
}

export function saveControls(controls: LogicControl[]) {
  controlsStore.set(controls);
  return send(
    (error) => t`Logic functions: could not save the buttons / switches: ${error}`,
    () => api.logicSetControls(controls),
  );
}

/** What became of a button's / switch's own actions the last time it was used (shown on it for
 *  RESULT_MS). `busy`: waiting for the vehicle's answers. */
export interface ControlResult {
  busy: boolean;
  outcomes: ActionOutcome[];
  at: number;
}
export const controlResultStore = createStore<Record<string, ControlResult>>({});
const RESULT_MS = 4000;

/** Press / turn a control: Rust runs its actions and answers what became of each. Waits for the
 *  edits sent before (so a changed action is the one that runs) but doesn't hold up later ones. */
async function runControl(id: string, f: () => Promise<ActionOutcome[]>): Promise<ActionOutcome[]> {
  const set = (r: ControlResult | null) => {
    const { [id]: _, ...rest } = controlResultStore.get();
    controlResultStore.set(r ? { ...rest, [id]: r } : rest);
  };
  const c = controlsStore.get().find((x) => x.id === id);
  const own = !!c && c.actions.length + c.offActions.length > 0;
  if (own) set({ busy: true, outcomes: [], at: Date.now() });
  let outcomes: ActionOutcome[];
  try {
    outcomes = (await queue.then(f)) ?? [];
  } catch (e) {
    outcomes = [{ what: c?.name ?? t`the button`, ok: false, detail: String(e) }];
  }
  if (own || outcomes.length) {
    const at = Date.now();
    set({ busy: false, outcomes, at });
    setTimeout(() => controlResultStore.get()[id]?.at === at && set(null), RESULT_MS);
  }
  return outcomes;
}

export function setSwitch(id: string, state: SwitchState) {
  const cur = switchStore.get();
  switchStore.set({ ...cur, [id]: state === "toggle" ? !cur[id] : state === "on" });
  return runControl(id, () => api.logicSetSwitch(id, state));
}

export function pressButton(id: string) {
  pressedStore.set({ ...pressedStore.get(), [id]: true });
  return runControl(id, () => api.logicPress(id));
}

// ------------------------------------------------------------------ state from Rust

function applyState(s: LogicState) {
  activeStore.set(s.active);
  watchingStore.set(s.watching);
  switchStore.set(s.switches);
  pressedStore.set(Object.fromEntries(s.pressed.map((id) => [id, true])));
  liveStore.set(s.live);
  hudTextStore.set(s.hud.map((h) => ({ text: h.text, color: HUD_COLORS.find((c) => c.value === h.color)?.css ?? "#ffffff", large: h.large })));
  syncAsks(s.asks);
}

function onLogic(e: LogicEvent) {
  switch (e.type) {
    case "state":
      applyState(e);
      break;
    case "message":
      logMessage(e.text, e.severity);
      if (e.popup) toast(e.text, { severity: e.severity <= 3 ? "bad" : e.severity === 4 ? "warn" : "info" });
      break;
    case "say":
      speak(e.text);
      break;
    case "sound":
      playSound(e.sound);
      break;
    case "screen":
      // A screen the user has deleted since: nothing to switch to.
      if (screenById(currentScreenId(e.screen))) screenStore.set(currentScreenId(e.screen));
      break;
    case "ask":
      showAsk(e);
      break;
    case "askClosed":
      closeAsk(e.id);
      break;
    case "needPlan": {
      let m: Mission | null = null;
      try {
        m = toMission("mission");
      } catch (err) {
        const error = String(err);
        logMessage(t`Logic functions: could not read the planned mission: ${error}`, 3);
      }
      void api.logicPlanReply(e.request, m);
      break;
    }
    // `plan` false: a plugin read / wrote it (its own line is on the Messages tab); PLAN is left alone.
    case "missionRead":
      vehicleListStore("mission").set({ sysid: e.sysid, mission: e.mission });
      if (!e.plan) break;
      loadMission(e.mission, false, "mission");
      logMessage(missionMessage("read", e.mission.items.length));
      break;
    case "missionWritten":
      vehicleListStore("mission").set({ sysid: e.sysid, mission: e.mission });
      if (!e.plan) break;
      markSaved("mission");
      logMessage(missionMessage("written", e.mission.items.length));
      break;
    case "paramWritten":
      noteParamWritten(e.sysid, e.name, e.value);
      break;
  }
}

/** The Messages line for a mission a plugin read or wrote into PLAN. */
const missionMessage = (how: "read" | "written", count: number) =>
  how === "read"
    ? plural(count, { one: "Mission read from vehicle: # item", other: "Mission read from vehicle: # items" })
    : plural(count, { one: "Mission written to vehicle: # item", other: "Mission written to vehicle: # items" });

let started = false;
/** Connect to the Rust engine (once, in the main window). */
export async function startLogic() {
  if (started) return;
  started = true;
  await onEvent("logic", onLogic);
  const snap = await api.logicState();
  let { rules, controls } = snap;
  // First start since logic functions moved to Rust: bring the ones saved in this window along.
  if (!snap.stored && !rules.length && (isSettingSaved(OLD_RULES_KEY) || isSettingSaved(OLD_CONTROLS_KEY))) {
    controls = getSetting<LogicControl[]>(OLD_CONTROLS_KEY, []);
    rules = getSetting<LogicRule[]>(OLD_RULES_KEY, []).map((r) => ({ ...r, confirm: r.confirm !== false }));
    await api.logicSetControls(controls);
    await api.logicSetRules(rules);
    logMessage(
      plural(rules.length, {
        one: "Logic functions: # moved to MCS's own file (they now run in the background, beside the link)",
        other: "Logic functions: # moved to MCS's own file (they now run in the background, beside the link)",
      }),
    );
  }
  controlsStore.set(controls);
  rulesStore.set(rules);
  applyState(snap.state);
  selectedSysidStore.subscribe(() => void api.logicSelectVehicle(selectedSysidStore.get()));
  await api.logicSelectVehicle(selectedSysidStore.get());
}

// ------------------------------------------------------------------ actions

/** One-line description of an action, for the editor's summary and for prompts / messages. */
export function describeAction(a: Action): string {
  const p = a.params;
  switch (a.kind) {
    case "hudText": {
      const text = String(p.text);
      return t`show "${text}" on the HUD`;
    }
    case "message": {
      const text = String(p.text);
      return t`show the message "${text}"`;
    }
    case "say": {
      const text = String(p.text);
      return t`say "${text}"`;
    }
    case "sound": {
      // The sound's name is its stored value (alert, alarm, chime).
      const sound = String(p.sound);
      return t`play the ${sound} sound`;
    }
    case "setMode": {
      const mode = String(p.mode || "?");
      return t`change mode to ${mode}`;
    }
    case "rtl":
      return t`return to launch (RTL)`;
    case "gotoWp": {
      const seq = String(p.seq);
      return t`go to waypoint ${seq}`;
    }
    case "command": {
      const command = String(p.command);
      const params = [1, 2, 3, 4, 5, 6, 7].map((i) => p[`p${i}`] ?? 0).join(", ");
      return t`send MAV_CMD ${command} (${params})`;
    }
    case "setServo": {
      const servo = String(p.servo);
      const pwm = String(p.pwm);
      return t`set servo ${servo} to ${pwm} µs`;
    }
    case "setRelay": {
      const relay = String(p.relay);
      if (p.state === "on") return t`turn relay ${relay} on`;
      if (p.state === "off") return t`turn relay ${relay} off`;
      const state = String(p.state);
      return t`turn relay ${relay} ${state}`;
    }
    case "setParam": {
      const name = String(p.name || "?");
      const value = String(p.value);
      return t`set parameter ${name} to ${value}`;
    }
    case "arm":
      return t`ARM the vehicle`;
    case "disarm":
      return t`DISARM the vehicle`;
    case "readMission":
      return t`read the mission from the vehicle`;
    case "writeMission":
      return t`write the mission to the vehicle`;
    case "setSwitch": {
      const c = controlsStore.get().find((x) => x.id === p.control);
      const name = c?.name ?? "?";
      if (p.state === "toggle") return t`toggle the switch "${name}"`;
      if (p.state === "on") return t`turn on the switch "${name}"`;
      if (p.state === "off") return t`turn off the switch "${name}"`;
      const state = String(p.state);
      return t`turn ${state} the switch "${name}"`;
    }
    case "screen": {
      const screen = SCREEN_CHOICES().find((s) => s.value === currentScreenId(String(p.screen)))?.label ?? String(p.screen);
      return t`switch to ${screen}`;
    }
    default:
      return a.kind;
  }
}

// ------------------------------------------------------------------ files

const FILE_FORMAT = "mcs-logic-functions";

/** The given functions (all by default) and every button / switch, as a file's text. */
export function exportText(rules = rulesStore.get()): string {
  const used = new Set(
    rules.flatMap((r) => [
      ...r.conditions.filter((c) => c.input.startsWith("ctrl:")).map((c) => c.input.slice(5)),
      ...r.actions.filter((a) => a.kind === "setSwitch").map((a) => String(a.params.control)),
    ]),
  );
  const controls = rules === rulesStore.get() ? controlsStore.get() : controlsStore.get().filter((c) => used.has(c.id));
  return JSON.stringify({ format: FILE_FORMAT, version: 1, rules, controls }, null, 2);
}

function importTarget(v: unknown): VehicleTarget {
  const target = v as { kind?: string; sysid?: unknown } | undefined;
  const sysid = Number(target?.sysid);
  return target?.kind === "sysid" && Number.isInteger(sysid) && sysid >= 1 && sysid <= 255 ? { kind: "sysid", sysid } : { kind: "selected" };
}

/** Functions and buttons / switches read from a file (a logic functions file or a UI profile),
 *  checked against this version. A function that uses something this version doesn't know (an
 *  input, an operator or an action from a newer MCS) loses that part and is imported switched
 *  OFF, so it can never run with half its conditions or actions: `disabled` names them. */
export interface CleanLogic {
  rules: LogicRule[];
  controls: LogicControl[];
  /** Functions switched off because parts of them were left out, with what was left out. */
  disabled: { name: string; unknown: string[] }[];
  /** Buttons / switches that lost actions this version doesn't have ("Button "Drop""). */
  leftOut: { name: string; unknown: string[] }[];
}

const CONFIRMS = new Set<string>(["double", "hold", "dialog", "none"]);

/** `newIds`: give everything new ids (an import adds copies) or keep them (a profile replaces). */
export function cleanLogic(d: { rules?: unknown; controls?: unknown }, newIds: boolean): CleanLogic {
  const ctrlIds = new Map<string, string>();
  const ruleIds = new Map<string, string>();
  const idFor = (old: unknown) => (newIds || typeof old !== "string" || !old ? newId() : old);
  /** An action as this version has it, or null (named in `unknown`). */
  const cleanAction = (a: Partial<Action>, unknown: string[]): Action | null => {
    if (!a || !ACTION_BY_KIND.has(a.kind as Action["kind"])) {
      const kind = String(a?.kind);
      unknown.push(t`action "${kind}"`);
      return null;
    }
    return {
      id: newIds ? newId() : String(a.id ?? newId()),
      kind: a.kind as Action["kind"],
      when: a.when === "end" ? "end" : "start",
      params: {
        ...(a.params ?? {}),
        ...(a.kind === "setSwitch" ? { control: ctrlIds.get(String(a.params?.control)) ?? String(a.params?.control ?? "") } : {}),
      },
    };
  };
  const rawControls = (Array.isArray(d.controls) ? d.controls : []) as Partial<LogicControl>[];
  for (const c of rawControls) ctrlIds.set(String(c.id), idFor(c.id));
  const leftOut: CleanLogic["leftOut"] = [];
  const controls: LogicControl[] = rawControls.map((c) => {
    const type = c.type === "button" ? "button" : "switch";
    const unknown: string[] = [];
    const list = (x: unknown) => (Array.isArray(x) ? x : []).map((a) => cleanAction(a, unknown)).filter((a): a is Action => !!a);
    const control: LogicControl = {
      id: ctrlIds.get(String(c.id))!,
      name: String(c.name ?? ""),
      type,
      actions: list(c.actions),
      offActions: type === "switch" ? list(c.offActions) : [],
      confirm: CONFIRMS.has(String(c.confirm)) ? (c.confirm as LogicControl["confirm"]) : "double",
      holdMs: Number.isFinite(Number(c.holdMs)) ? Math.max(MIN_HOLD_MS, Math.min(MAX_HOLD_MS, Number(c.holdMs))) : 3000,
      revertOnRefusal: type === "switch" && c.revertOnRefusal === true,
      allowArmed: c.allowArmed !== false,
      color: validColor(c.color),
    };
    const name = control.name;
    if (unknown.length) leftOut.push({ name: type === "button" ? t`Button "${name}"` : t`Switch "${name}"`, unknown });
    return control;
  });
  const raw = (Array.isArray(d.rules) ? d.rules : []) as Partial<LogicRule>[];
  for (const r of raw) ruleIds.set(String(r.id), idFor(r.id));
  const remap = (input: string) =>
    input.startsWith("rule:")
      ? `rule:${ruleIds.get(input.slice(5)) ?? input.slice(5)}`
      : input.startsWith("ctrl:")
        ? `ctrl:${ctrlIds.get(input.slice(5)) ?? input.slice(5)}`
        : input;
  const disabled: CleanLogic["disabled"] = [];
  const rules: LogicRule[] = raw.map((r) => {
    const unknown: string[] = [];
    const rule: LogicRule = {
      id: ruleIds.get(String(r.id))!,
      name: String(r.name ?? t`Imported`),
      enabled: r.enabled !== false,
      confirm: r.confirm !== false,
      match: r.match === "any" ? "any" : "all",
      holdSec: Number(r.holdSec) > 0 ? Number(r.holdSec) : 0,
      vehicle: importTarget(r.vehicle),
      vehicleKind: r.vehicleKind === "fixedWing" || r.vehicleKind === "multirotor" ? r.vehicleKind : "any",
      conditions: [],
      actions: [],
    };
    for (const c of Array.isArray(r.conditions) ? r.conditions : []) {
      if (!(String(c.op) in OP_LABEL)) {
        const op = c.op;
        unknown.push(t`operator "${op}"`);
        continue;
      }
      rule.conditions.push({
        id: newIds ? newId() : String(c.id ?? newId()),
        input: remap(String(c.input)),
        op: c.op as Op,
        values: Array.isArray(c.values) ? c.values : [],
        ...(c.arg !== undefined ? { arg: String(c.arg) } : {}),
      });
    }
    for (const a of Array.isArray(r.actions) ? r.actions : []) {
      const clean = cleanAction(a, unknown);
      if (clean) rule.actions.push(clean);
    }
    if (unknown.length) {
      rule.enabled = false;
      disabled.push({ name: rule.name, unknown });
    }
    return rule;
  });
  // Inputs are checked once every function and button is known (a condition may name another
  // imported function or button).
  for (const rule of rules) {
    const bad = rule.conditions.filter((c) => !inputFor(c.input, rules, controls));
    if (!bad.length) continue;
    rule.conditions = rule.conditions.filter((c) => !bad.includes(c));
    rule.enabled = false;
    const entry = disabled.find((x) => x.name === rule.name) ?? disabled[disabled.push({ name: rule.name, unknown: [] }) - 1];
    entry.unknown.push(
      ...bad.map((c) => {
        const input = c.input;
        return t`input "${input}"`;
      }),
    );
  }
  return { rules, controls, disabled, leftOut };
}

/** Add the functions and buttons / switches from a file (as new copies: nothing is replaced).
 *  Functions that used something this version doesn't know come in switched off (`disabled`). */
export function importText(text: string): { rules: number; controls: number; disabled: CleanLogic["disabled"]; leftOut: CleanLogic["leftOut"] } {
  let d: { format?: string; rules?: unknown; controls?: unknown };
  try {
    d = JSON.parse(text);
  } catch {
    throw new Error(t`this isn't an MCS logic functions file`);
  }
  if (d.format !== FILE_FORMAT || !Array.isArray(d.rules)) throw new Error(t`this isn't an MCS logic functions file`);
  const { rules, controls, disabled, leftOut } = cleanLogic(d, true);
  saveControls([...controlsStore.get(), ...controls]);
  saveRules([...rulesStore.get(), ...rules]);
  return { rules: rules.length, controls: controls.length, disabled, leftOut };
}

// ------------------------------------------------------------------ questions

const asks = new Map<number, { box: HTMLDivElement; timer: number }>();

/** Show the open questions Rust lists (after a reload too), drop the closed ones. */
function syncAsks(list: Ask[]) {
  for (const a of list) if (!asks.has(a.id)) showAsk(a, false);
  for (const id of [...asks.keys()]) if (!list.some((a) => a.id === id)) closeAsk(id);
}

/** "Logic function X wants to: … [Send] [Don't send]", bottom right of the main window. Rust
 *  counts it as "don't send" when it isn't answered in time. */
function showAsk(a: Ask, sound = true) {
  if (asks.has(a.id)) return;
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
  const rule = a.rule;
  title.textContent = a.from === "plugin" ? t`Plugin "${rule}" wants to:` : t`Logic function "${rule}" wants to:`;
  const body = doc.createElement("div");
  body.className = "logic-ask-what";
  body.textContent = a.what[0].toUpperCase() + a.what.slice(1);
  const buttons = doc.createElement("div");
  buttons.className = "logic-ask-buttons";
  const yes = doc.createElement("button");
  yes.className = "primary";
  yes.textContent = t({ message: "Send", context: "logic function question: send the command to the vehicle" });
  const no = doc.createElement("button");
  let left = a.secondsLeft;
  no.textContent = t`Don't send (${left})`;
  buttons.append(yes, no);
  box.append(title, body, buttons);
  host.appendChild(box);
  if (sound) chime();
  const timer = window.setInterval(() => {
    left = Math.max(0, left - 1);
    no.textContent = t`Don't send (${left})`;
  }, 1000);
  asks.set(a.id, { box, timer });
  const answer = (sendIt: boolean) => {
    closeAsk(a.id);
    void api.logicAnswer(a.id, sendIt);
  };
  yes.addEventListener("click", () => answer(true));
  no.addEventListener("click", () => answer(false));
}

function closeAsk(id: number) {
  const a = asks.get(id);
  if (!a) return;
  clearInterval(a.timer);
  a.box.remove();
  asks.delete(id);
}

// ------------------------------------------------------------------ messages, speech, sound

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
    const at = ac.currentTime + start;
    g.gain.setValueAtTime(0, at);
    g.gain.linearRampToValueAtTime(vol, at + 0.01);
    g.gain.setValueAtTime(vol, at + dur - 0.03);
    g.gain.linearRampToValueAtTime(0, at + dur);
    o.connect(g).connect(ac.destination);
    o.start(at);
    o.stop(at + dur + 0.02);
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
