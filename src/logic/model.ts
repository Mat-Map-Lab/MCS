// Logic functions (CONFIG > Logic Functions): user rules that read like a sentence,
//   "When ALL / ANY of these are true: <conditions>  →  <actions>".
// This file is the vocabulary: what a condition can look at (INPUTS), how it compares
// (operators), what can happen (ACTIONS) and ready-made examples. engine.ts runs the rules.
//
// Values are stored the way MCS stores everything: SI (metres, m/s). The editor shows and takes
// them in the display units, like every other screen.
import { FIELDS, distanceM } from "../core/fields";
import type { VehicleState } from "../core/types";
import type { Quantity } from "../core/units";
import { screensStore } from "../shell/screens";

export type Match = "all" | "any";
export type Scalar = string | number | boolean;

export interface Condition {
  id: string;
  /** An INPUTS id, or "rule:<id>" for "another logic function is active". */
  input: string;
  /** See OPS_FOR: "is" / "isNot" / "atLeast" / "below" (choices), "gt" / "lt" / "ge" / "le" /
   *  "between" (numbers); booleans use "is" with values [true | false]. */
  op: string;
  /** Booleans: [true|false]. Choices: one or more values ("Auto or Guided"). Numbers: [x] or
   *  [low, high] for "between", in SI. */
  values: Scalar[];
  /** Inputs that need one more thing (InputDef.arg), e.g. the point for "Distance from a point":
   *  "lat, lon" in degrees. */
  arg?: string;
}

/** A button or switch the user adds (CONFIG > Logic Functions) and presses on the DATA screen
 *  (Logic Controls tab). Buttons are true for a moment when pressed; switches stay on / off and
 *  can also be set by actions. Switches start off every time MCS starts. */
export interface LogicControl {
  id: string;
  name: string;
  type: "button" | "switch";
}

/** When a one-off action happens: as the function becomes active, or as it stops. */
export type When = "start" | "end";

export interface Action {
  id: string;
  kind: string;
  when: When;
  params: Record<string, Scalar>;
}

export interface LogicRule {
  id: string;
  name: string;
  enabled: boolean;
  /** Vehicle commands ask Send / Don't send first (default true; missing = true). Arm / disarm
   *  always ask. */
  confirm?: boolean;
  match: Match;
  conditions: Condition[];
  /** The conditions must stay true this long before the function becomes active (0 = at once). */
  holdSec: number;
  actions: Action[];
}

export const newId = () => Math.random().toString(36).slice(2, 10);

// ------------------------------------------------------------------ inputs

/** Everything a condition can look at, gathered once per evaluation (engine.ts buildContext). */
export interface LogicContext {
  v: VehicleState | null;
  /** Mission command the vehicle is executing now (MAV_CMD number), if its mission is known. */
  missionCommand: number | null;
  /** Seconds since the vehicle armed; null while disarmed. */
  armedForSec: number | null;
  /** Is another logic function active now. */
  ruleActive: (id: string) => boolean;
  /** Is a switch on / a button being pressed. */
  control: (id: string) => boolean;
  /** Text messages (STATUSTEXT) from the vehicle in the last MESSAGE_WINDOW_MS, newest first. */
  messages: string[];
}

/** A vehicle message counts for this long after it arrives (so "message contains …" is a pulse). */
export const MESSAGE_WINDOW_MS = 2000;

export type InputType = "bool" | "choice" | "number" | "text";

export interface Choice {
  value: Scalar;
  label: string;
  /** Option group in the drop-down (e.g. the firmware a mode belongs to). */
  group?: string;
}

/** What the editor knows to offer choices (modes of the vehicle's firmware, mission commands). */
export interface ChoiceEnv {
  modes: Choice[];
  commands: Choice[];
}

export interface InputDef {
  id: string;
  label: string;
  group: InputGroup;
  type: InputType;
  /** Needs one more value in the condition: "point" = a lat, lon (Condition.arg). */
  arg?: "point";
  /** Booleans: words for true / false (default Yes / No), e.g. on / off for a switch. */
  boolLabels?: [string, string];
  hint?: string;
  /** Numbers: converted for display like the readouts. */
  quantity?: Quantity;
  unit?: string;
  decimals?: number;
  /** Choices: the options offered. */
  choices?: (env: ChoiceEnv) => Choice[];
  /** Choices with an order (GPS fix): also offer "is at least" / "is below". */
  ordered?: boolean;
  /** null = unknown right now (a condition on an unknown value is never true). */
  get: (c: LogicContext, arg?: string) => Scalar | null;
}

export type InputGroup = "Vehicle" | "Mission" | "Readouts" | "RC & servos" | "Buttons & switches" | "Logic functions";
export const INPUT_GROUPS: InputGroup[] = ["Vehicle", "Mission", "Readouts", "RC & servos", "Buttons & switches", "Logic functions"];

/** "lat, lon" → numbers (null when it isn't a position). */
export function parsePoint(s: string | undefined): { lat: number; lon: number } | null {
  const m = (s ?? "").split(/[,\s]+/).filter(Boolean).map(Number);
  if (m.length !== 2 || !m.every(Number.isFinite) || Math.abs(m[0]) > 90 || Math.abs(m[1]) > 180) return null;
  return { lat: m[0], lon: m[1] };
}

const GPS_FIX: Choice[] = [
  { value: 1, label: "No fix" },
  { value: 2, label: "2D fix" },
  { value: 3, label: "3D fix" },
  { value: 4, label: "DGPS" },
  { value: 5, label: "RTK float" },
  { value: 6, label: "RTK fixed" },
];

const VEHICLE_TYPES: Choice[] = [
  { value: "plane", label: "Plane" },
  { value: "vtol", label: "VTOL / QuadPlane" },
  { value: "copter", label: "Multicopter" },
  { value: "heli", label: "Helicopter" },
  { value: "rover", label: "Rover" },
  { value: "boat", label: "Boat" },
  { value: "sub", label: "Sub" },
];

const LANDED: Choice[] = [
  { value: 1, label: "On the ground" },
  { value: 2, label: "In the air" },
  { value: 3, label: "Taking off" },
  { value: 4, label: "Landing" },
];

const ekfOk = (v: VehicleState) =>
  v.ekf ? Math.max(v.ekf.velocity, v.ekf.posHoriz, v.ekf.posVert, v.ekf.compass, v.ekf.terrain) < 0.5 : null;

const BASE_INPUTS: InputDef[] = [
  { id: "connected", label: "Connected", group: "Vehicle", type: "bool", hint: "A vehicle is connected and heard from", get: (c) => !!c.v?.connected },
  { id: "armed", label: "Armed", group: "Vehicle", type: "bool", get: (c) => (c.v ? c.v.armed : null) },
  {
    id: "mode", label: "Flight mode", group: "Vehicle", type: "choice",
    choices: (e) => e.modes, get: (c) => c.v?.modeName ?? null,
  },
  { id: "readyToArm", label: "Ready to arm", group: "Vehicle", type: "bool", hint: "Pre-arm checks pass", get: (c) => c.v?.prearmOk ?? null },
  { id: "ekfOk", label: "EKF healthy", group: "Vehicle", type: "bool", hint: "Every EKF variance below 0.5", get: (c) => (c.v ? ekfOk(c.v) : null) },
  {
    id: "gpsFix", label: "GPS fix", group: "Vehicle", type: "choice", ordered: true,
    choices: () => GPS_FIX, get: (c) => (c.v ? Math.max(1, c.v.gpsFix) : null),
  },
  { id: "hasHome", label: "Home is set", group: "Vehicle", type: "bool", get: (c) => (c.v ? c.v.home !== null : null) },
  {
    id: "linkLost", label: "Link lost", group: "Vehicle", type: "bool", hint: "The vehicle stopped sending heartbeats",
    get: (c) => (c.v ? !c.v.connected : null),
  },
  {
    id: "vehicleType", label: "Vehicle type", group: "Vehicle", type: "choice",
    choices: () => VEHICLE_TYPES, get: (c) => c.v?.vehicleClass ?? null,
  },
  { id: "armedFor", label: "Time since armed", group: "Vehicle", type: "number", unit: "s", decimals: 0, get: (c) => c.armedForSec },
  {
    id: "flying", label: "Flying", group: "Vehicle", type: "bool",
    hint: "In the air (the autopilot's landed state when it sends one, else armed and active)",
    get: (c) => {
      if (!c.v) return null;
      if (c.v.landedState !== null) return c.v.landedState >= 2; // in air / taking off / landing
      return c.v.armed && c.v.systemStatus === 4; // MAV_STATE_ACTIVE
    },
  },
  {
    id: "landedState", label: "Landed state", group: "Vehicle", type: "choice",
    hint: "Only vehicles that send EXTENDED_SYS_STATE (copters, VTOL, PX4)",
    choices: () => LANDED, get: (c) => c.v?.landedState ?? null,
  },
  {
    id: "failsafe", label: "Failsafe", group: "Vehicle", type: "bool",
    hint: "The autopilot reports a critical / emergency state (a failsafe is active)",
    get: (c) => (c.v ? c.v.systemStatus >= 5 : null), // MAV_STATE_CRITICAL / EMERGENCY
  },
  {
    id: "fenceBreached", label: "Outside the fence", group: "Vehicle", type: "bool",
    hint: "Fence breached (unknown while the vehicle doesn't report a fence)",
    get: (c) => c.v?.fenceBreached ?? null,
  },
  {
    id: "message", label: "Message from the vehicle", group: "Vehicle", type: "text",
    hint: `A text message from the autopilot (as in the Messages tab) contains these words; true for ${MESSAGE_WINDOW_MS / 1000} s after it arrives. Not case-sensitive.`,
    get: (c) => (c.messages.length ? c.messages.join("\n") : null),
  },
  {
    id: "missionCommand", label: "Mission command", group: "Mission", type: "choice",
    hint: "The mission item the vehicle is executing now (from the mission read from the vehicle)",
    choices: (e) => e.commands, get: (c) => c.missionCommand,
  },
  {
    id: "lastWpReached", label: "Last waypoint reached", group: "Mission", type: "number", decimals: 0,
    get: (c) => c.v?.lastWpReached ?? null,
  },
  {
    id: "distFromPoint", label: "Distance from a point", group: "Mission", type: "number", quantity: "dist", decimals: 0,
    arg: "point", hint: "Straight-line distance from the vehicle to a position you enter",
    get: (c, arg) => {
      const p = parsePoint(arg);
      return c.v?.hasPosition && p ? distanceM(c.v.lat, c.v.lon, p.lat, p.lon) : null;
    },
  },
  // RC inputs and servo outputs, 1-16 (µs).
  ...Array.from({ length: 16 }, (_, i): InputDef => ({
    id: `rc${i + 1}`, label: `RC channel ${i + 1}`, group: "RC & servos", type: "number", unit: "µs", decimals: 0,
    get: (c) => (c.v?.rcChannels[i] ? c.v.rcChannels[i] : null),
  })),
  ...Array.from({ length: 16 }, (_, i): InputDef => ({
    id: `servo${i + 1}`, label: `Servo output ${i + 1}`, group: "RC & servos", type: "number", unit: "µs", decimals: 0,
    get: (c) => (c.v?.servoOutputs[i] ? c.v.servoOutputs[i] : null),
  })),
];

// Every numeric readout MCS has (core/fields.ts), so new readouts show up here too.
const NOT_CONDITIONS = new Set(["lat", "lon", "sysid", "modeName", "gpsFix"]);
const READOUT_INPUTS: InputDef[] = FIELDS.filter((f) => !NOT_CONDITIONS.has(f.id)).map((f) => ({
  id: `field:${f.id}`,
  label: f.label,
  group: f.id === "currentWp" || f.id === "wpDist" || f.id === "xtrackError" ? "Mission" : "Readouts",
  type: "number",
  quantity: f.quantity,
  unit: f.unit,
  decimals: f.quantity ? Math.min(f.decimals, 1) : f.decimals,
  get: (c) => {
    if (!c.v) return null;
    const x = f.get(c.v);
    return typeof x === "number" && Number.isFinite(x) ? x : null;
  },
}));

export const INPUTS: InputDef[] = [...BASE_INPUTS, ...READOUT_INPUTS];
const INPUT_BY_ID = new Map(INPUTS.map((i) => [i.id, i]));

/** "Another logic function is active" as an input. */
export function ruleInput(rule: Pick<LogicRule, "id" | "name">): InputDef {
  return {
    id: `rule:${rule.id}`,
    label: rule.name || "(unnamed)",
    group: "Logic functions",
    type: "bool",
    get: (c) => c.ruleActive(rule.id),
  };
}

/** "Button X is pressed" / "Switch X is on" as an input. */
export function controlInput(c: LogicControl): InputDef {
  return {
    id: `ctrl:${c.id}`,
    label: `${c.type === "button" ? "Button" : "Switch"} "${c.name || "(unnamed)"}"`,
    group: "Buttons & switches",
    type: "bool",
    boolLabels: c.type === "button" ? ["pressed", "not pressed"] : ["on", "off"],
    hint: c.type === "button" ? "True for a moment each time the button is pressed" : undefined,
    get: (ctx) => ctx.control(c.id),
  };
}

export function inputFor(id: string, rules: LogicRule[], controls: LogicControl[] = []): InputDef | undefined {
  if (id.startsWith("rule:")) {
    const r = rules.find((x) => `rule:${x.id}` === id);
    return r ? ruleInput(r) : undefined;
  }
  if (id.startsWith("ctrl:")) {
    const c = controls.find((x) => `ctrl:${x.id}` === id);
    return c ? controlInput(c) : undefined;
  }
  return INPUT_BY_ID.get(id);
}

// ------------------------------------------------------------------ operators

export const OP_LABEL: Record<string, string> = {
  is: "is",
  isNot: "is not",
  atLeast: "is at least",
  below: "is below",
  gt: "is above",
  lt: "is below",
  ge: "is at least",
  le: "is at most",
  between: "is between",
  contains: "contains",
};

/** The comparison as a symbol, shown next to the words in the operator drop-downs. */
export const OP_SYMBOL: Record<string, string> = {
  is: "=",
  isNot: "≠",
  atLeast: "≥",
  below: "<",
  gt: ">",
  lt: "<",
  ge: "≥",
  le: "≤",
  between: "≤ x ≤",
};

/** "is at least (≥)": the drop-down text of an operator. */
export const opOption = (op: string) => (OP_SYMBOL[op] ? `${OP_LABEL[op] ?? op} (${OP_SYMBOL[op]})` : (OP_LABEL[op] ?? op));

/** Operators offered for an input; the first is what a new condition starts with (≥ for numbers). */
export function opsFor(input: InputDef): string[] {
  if (input.type === "bool") return ["is"];
  if (input.type === "text") return ["contains"];
  if (input.type === "choice") return input.ordered ? ["is", "isNot", "atLeast", "below"] : ["is", "isNot"];
  return ["ge", "gt", "le", "lt", "between"];
}

/** A fresh condition on `input` with sensible starting values. */
export function defaultCondition(input: InputDef, env: ChoiceEnv): Condition {
  const op = opsFor(input)[0];
  let values: Scalar[];
  if (input.type === "bool") values = [true];
  else if (input.type === "choice") values = [input.choices?.(env)[0]?.value ?? ""];
  else if (input.type === "text") values = [""];
  else values = [0];
  return { id: newId(), input: input.id, op, values };
}

const same = (a: Scalar, b: Scalar) =>
  typeof a === "string" || typeof b === "string" ? String(a).toLowerCase() === String(b).toLowerCase() : Number(a) === Number(b);

/** Is the condition true now? `value` is what the input reads (null = unknown). */
export function evalCondition(c: Condition, input: InputDef | undefined, ctx: LogicContext): { ok: boolean; value: Scalar | null } {
  if (!input) return { ok: false, value: null };
  const value = input.get(ctx, c.arg);
  if (value === null || value === undefined) return { ok: false, value: null };
  const vs = c.values;
  let ok = false;
  switch (c.op) {
    case "contains": {
      // Any of the phrases (ignoring case and repeated spaces) in any recent message.
      const norm = (s: string) => s.toLowerCase().replace(/\s+/g, " ").trim();
      const text = norm(String(value));
      ok = vs.some((x) => norm(String(x)) !== "" && text.includes(norm(String(x))));
      break;
    }
    case "is":
      ok = input.type === "bool" ? value === (vs[0] ?? true) : vs.some((x) => same(value, x));
      break;
    case "isNot":
      ok = !vs.some((x) => same(value, x));
      break;
    case "atLeast":
    case "ge":
      ok = Number(value) >= Number(vs[0]);
      break;
    case "below":
    case "lt":
      ok = Number(value) < Number(vs[0]);
      break;
    case "gt":
      ok = Number(value) > Number(vs[0]);
      break;
    case "le":
      ok = Number(value) <= Number(vs[0]);
      break;
    case "between": {
      const [a, b] = [Number(vs[0]), Number(vs[1])];
      ok = Number(value) >= Math.min(a, b) && Number(value) <= Math.max(a, b);
      break;
    }
  }
  return { ok, value };
}

// ------------------------------------------------------------------ actions

export type ActionGroup = "Show" | "Sound" | "Vehicle" | "MCS";

export interface ParamDef {
  key: string;
  label: string;
  /** "mode" = a flight mode; "switch" = one of the user's switches. */
  type: "text" | "number" | "select" | "mode" | "bool" | "switch";
  /** Fixed, or computed when shown (e.g. the screens, which the user can add). */
  options?: SelectOption[] | (() => SelectOption[]);
  placeholder?: string;
  width?: number;
}

export interface ActionDef {
  kind: string;
  label: string;
  group: ActionGroup;
  /** Lasts while the function is active (HUD text) instead of happening once. */
  whileActive?: boolean;
  /** Sends something to the vehicle: once per activation, asks first by default. */
  vehicle?: boolean;
  /** Harmless vehicle actions (reading): never ask, even with "Prompt for confirmation" on. */
  neverAsk?: boolean;
  /** Always asks, even with "Prompt for confirmation" off (arm / disarm). */
  alwaysAsk?: boolean;
  params: ParamDef[];
  defaults: Record<string, Scalar>;
}

export const HUD_COLORS = [
  { value: "green", label: "Green", css: "#30ff60" },
  { value: "white", label: "White", css: "#ffffff" },
  { value: "yellow", label: "Yellow", css: "#ffd040" },
  { value: "red", label: "Red", css: "#ff4848" },
  { value: "cyan", label: "Cyan", css: "#40e0ff" },
];

export const SOUNDS = [
  { value: "chime", label: "Chime" },
  { value: "alert", label: "Alert (3 beeps)" },
  { value: "alarm", label: "Alarm" },
];

export interface SelectOption {
  value: string;
  label: string;
}

/** A select parameter's choices. */
export const optionsOf = (p: { options?: SelectOption[] | (() => SelectOption[]) }): SelectOption[] =>
  typeof p.options === "function" ? p.options() : (p.options ?? []);

/** Every screen in the top menu (built-in and added by the user), as they are now. */
export const SCREEN_CHOICES = () =>
  screensStore.get().filter((s) => s.id !== "setup" && s.id !== "help").map((s) => ({ value: s.id, label: s.label }));

const LEVELS = [
  { value: "info", label: "Info" },
  { value: "warning", label: "Warning" },
  { value: "alert", label: "Alert" },
];

export const ACTIONS: ActionDef[] = [
  {
    kind: "hudText", label: "Show text on the HUD", group: "Show", whileActive: true,
    params: [
      { key: "text", label: "Text", type: "text", placeholder: "Text", width: 180 },
      { key: "color", label: "Colour", type: "select", options: HUD_COLORS },
      { key: "size", label: "Size", type: "select", options: [{ value: "normal", label: "Normal" }, { value: "large", label: "Large" }] },
    ],
    defaults: { text: "", color: "green", size: "normal" },
  },
  {
    kind: "message", label: "Show a message", group: "Show",
    params: [
      { key: "text", label: "Text", type: "text", placeholder: "Message", width: 200 },
      { key: "level", label: "Level", type: "select", options: LEVELS },
      { key: "popup", label: "Pop up", type: "bool" },
    ],
    defaults: { text: "", level: "info", popup: false },
  },
  {
    kind: "say", label: "Speak", group: "Sound",
    params: [{ key: "text", label: "Words", type: "text", placeholder: "What to say", width: 200 }],
    defaults: { text: "" },
  },
  {
    kind: "sound", label: "Play a sound", group: "Sound",
    params: [{ key: "sound", label: "Sound", type: "select", options: SOUNDS }],
    defaults: { sound: "chime" },
  },
  {
    kind: "setMode", label: "Change flight mode", group: "Vehicle", vehicle: true,
    params: [{ key: "mode", label: "Mode", type: "mode" }],
    defaults: { mode: "" },
  },
  { kind: "rtl", label: "Return to launch (RTL)", group: "Vehicle", vehicle: true, params: [], defaults: {} },
  {
    kind: "gotoWp", label: "Go to waypoint", group: "Vehicle", vehicle: true,
    params: [{ key: "seq", label: "Waypoint", type: "number", width: 60 }],
    defaults: { seq: 1 },
  },
  {
    kind: "setServo", label: "Set a servo", group: "Vehicle", vehicle: true,
    params: [
      { key: "servo", label: "Servo output", type: "number", width: 44 },
      { key: "pwm", label: "PWM (µs)", type: "number", width: 60 },
    ],
    defaults: { servo: 9, pwm: 1500 },
  },
  {
    kind: "setRelay", label: "Set a relay", group: "Vehicle", vehicle: true,
    params: [
      { key: "relay", label: "Relay (first = 0)", type: "number", width: 44 },
      { key: "state", label: "State", type: "select", options: [{ value: "on", label: "On" }, { value: "off", label: "Off" }] },
    ],
    defaults: { relay: 0, state: "on" },
  },
  {
    kind: "setParam", label: "Change a parameter", group: "Vehicle", vehicle: true,
    params: [
      { key: "name", label: "Parameter", type: "text", placeholder: "PARAM_NAME", width: 150 },
      { key: "value", label: "Value", type: "number", width: 70 },
    ],
    defaults: { name: "", value: 0 },
  },
  { kind: "arm", label: "Arm", group: "Vehicle", vehicle: true, alwaysAsk: true, params: [], defaults: {} },
  { kind: "disarm", label: "Disarm", group: "Vehicle", vehicle: true, alwaysAsk: true, params: [], defaults: {} },
  { kind: "readMission", label: "Read the mission from the vehicle", group: "Vehicle", vehicle: true, neverAsk: true, params: [], defaults: {} },
  { kind: "writeMission", label: "Write the mission to the vehicle", group: "Vehicle", vehicle: true, params: [], defaults: {} },
  {
    kind: "command", label: "Send a MAVLink command", group: "Vehicle", vehicle: true,
    params: [
      { key: "command", label: "MAV_CMD", type: "number", width: 64 },
      ...[1, 2, 3, 4, 5, 6, 7].map((i): ParamDef => ({ key: `p${i}`, label: `P${i}`, type: "number", width: 52 })),
    ],
    defaults: { command: 0, p1: 0, p2: 0, p3: 0, p4: 0, p5: 0, p6: 0, p7: 0 },
  },
  {
    kind: "setSwitch", label: "Set a switch", group: "MCS",
    params: [
      { key: "control", label: "Switch", type: "switch" },
      { key: "state", label: "To", type: "select", options: [{ value: "on", label: "On" }, { value: "off", label: "Off" }, { value: "toggle", label: "Toggle" }] },
    ],
    defaults: { control: "", state: "on" },
  },
  {
    kind: "screen", label: "Switch screen", group: "MCS",
    params: [{ key: "screen", label: "Screen", type: "select", options: SCREEN_CHOICES }],
    defaults: { screen: "data" },
  },
];

export const ACTION_BY_KIND = new Map(ACTIONS.map((a) => [a.kind, a]));

export function defaultAction(kind: string): Action {
  const def = ACTION_BY_KIND.get(kind)!;
  return { id: newId(), kind, when: "start", params: { ...def.defaults } };
}

export function newRule(name = "New logic function"): LogicRule {
  return { id: newId(), name, enabled: true, confirm: true, match: "all", conditions: [], holdSec: 0, actions: [] };
}

/** Does this action ask Send / Don't send before it runs (in this function: LogicRule.confirm)? */
export function asksFirst(rule: Pick<LogicRule, "confirm">, a: Action): boolean {
  const def = ACTION_BY_KIND.get(a.kind);
  if (!def?.vehicle || def.neverAsk) return false;
  return !!def.alwaysAsk || rule.confirm !== false;
}

// ------------------------------------------------------------------ examples

const cond = (input: string, op: string, values: Scalar[]): Condition => ({ id: newId(), input, op, values });
const act = (kind: string, params: Record<string, Scalar>, when: When = "start"): Action => ({
  ...defaultAction(kind),
  when,
  params: { ...ACTION_BY_KIND.get(kind)!.defaults, ...params },
});

export interface Example {
  title: string;
  description: string;
  /** The function, plus any buttons / switches it uses. */
  make: () => { rule: LogicRule; controls?: LogicControl[] };
}

const one = (rule: LogicRule) => ({ rule });
const FT = 0.3048;

export const EXAMPLES: Example[] = [
  {
    title: "Auto Takeoff on the HUD",
    description: "Armed, in Auto and doing a takeoff command: \"Auto Takeoff\" on the HUD until the takeoff is done",
    make: () => one({
      ...newRule("Auto Takeoff"),
      conditions: [
        cond("armed", "is", [true]),
        cond("mode", "is", ["Auto"]),
        cond("missionCommand", "is", [22, 84]), // NAV_TAKEOFF, NAV_VTOL_TAKEOFF
      ],
      actions: [act("hudText", { text: "Auto Takeoff", color: "green", size: "large" })],
    }),
  },
  {
    title: "Auto Landing on the HUD and spoken",
    description: "Executing a land command in Auto: \"Auto Land\" on the HUD, and say \"Landing\" once",
    make: () => one({
      ...newRule("Auto Land"),
      conditions: [cond("mode", "is", ["Auto"]), cond("missionCommand", "is", [21, 85, 189])], // LAND, VTOL_LAND, DO_LAND_START
      actions: [act("hudText", { text: "Auto Land", color: "yellow", size: "large" }), act("say", { text: "Landing" })],
    }),
  },
  {
    title: "Low battery warning",
    description: "Battery below 25 % for 5 seconds: red BATTERY LOW on the HUD, spoken once",
    make: () => one({
      ...newRule("Low battery"),
      holdSec: 5,
      conditions: [cond("field:batteryRemaining", "lt", [25])],
      actions: [act("hudText", { text: "BATTERY LOW", color: "red", size: "large" }), act("say", { text: "Battery low" })],
    }),
  },
  {
    title: "Altitude limit (400 ft)",
    description: "Above 400 ft: red text on the HUD and an alert sound",
    make: () => one({
      ...newRule("Above 400 ft"),
      conditions: [cond("armed", "is", [true]), cond("field:altRel", "gt", [400 * FT])],
      actions: [act("hudText", { text: "ABOVE 400 FT", color: "red", size: "normal" }), act("sound", { sound: "alert" })],
    }),
  },
  {
    title: "Weak link",
    description: "Link quality below 60 % for 3 seconds: yellow text on the HUD",
    make: () => one({
      ...newRule("Weak link"),
      holdSec: 3,
      conditions: [cond("connected", "is", [true]), cond("field:linkQuality", "lt", [60])],
      actions: [act("hudText", { text: "WEAK LINK", color: "yellow", size: "normal" })],
    }),
  },
  {
    title: "High angle of attack",
    description: "Angle of attack 9° or more: yellow \"High AOA\" on the HUD while it lasts",
    make: () => one({
      ...newRule("High AOA"),
      conditions: [cond("field:aoa", "ge", [9])],
      actions: [act("hudText", { text: "High AOA", color: "yellow", size: "normal" })],
    }),
  },
  {
    title: "Critical battery: offer RTL",
    description: "Armed with less than 15 % battery for 5 seconds: asks whether to send RTL",
    make: () => one({
      ...newRule("Critical battery RTL"),
      holdSec: 5,
      conditions: [cond("armed", "is", [true]), cond("field:batteryRemaining", "lt", [15])],
      actions: [
        act("hudText", { text: "BATTERY CRITICAL", color: "red", size: "large" }),
        act("say", { text: "Battery critical" }),
        act("rtl", {}),
      ],
    }),
  },
  {
    title: "Failsafe alarm",
    description: "The autopilot reports a failsafe: red FAILSAFE on the HUD, alarm sound and spoken",
    make: () => one({
      ...newRule("Failsafe"),
      conditions: [cond("failsafe", "is", [true])],
      actions: [act("hudText", { text: "FAILSAFE", color: "red", size: "large" }), act("sound", { sound: "alarm" }), act("say", { text: "Failsafe" })],
    }),
  },
  {
    title: "Fence breach",
    description: "Outside the geofence: red FENCE BREACH on the HUD and an alarm",
    make: () => one({
      ...newRule("Fence breach"),
      conditions: [cond("fenceBreached", "is", [true])],
      actions: [act("hudText", { text: "FENCE BREACH", color: "red", size: "large" }), act("sound", { sound: "alarm" })],
    }),
  },
  {
    title: "Stay within 2 km of a point",
    description: "Further than 2 km from a position you set (Meigs Field to start with): warning on the HUD, spoken",
    make: () => one({
      ...newRule("Outside 2 km"),
      conditions: [{ ...cond("distFromPoint", "gt", [2000]), arg: "41.8593747, -87.6084718" }],
      actions: [act("hudText", { text: "OUTSIDE 2 KM", color: "yellow", size: "normal" }), act("say", { text: "Outside two kilometres" })],
    }),
  },
  {
    title: "Airspeed sensor failure: turn on airspeed auto-calibration",
    description: "The autopilot says airspeed sensor 1 failed / is unhealthy: set ARSPD_AUTOCAL to 1 (after asking) and say so",
    make: () => one({
      ...newRule("Airspeed failure → ARSPD_AUTOCAL"),
      conditions: [
        // ArduPilot (AP_Airspeed_Health): "Airspeed sensor 1 failure. Disabling";
        // (AP_Airspeed, failed calibration): "Airspeed 1 unhealthy".
        cond("message", "contains", ["Airspeed sensor 1 failure", "Airspeed 1 unhealthy"]),
      ],
      actions: [
        act("setParam", { name: "ARSPD_AUTOCAL", value: 1 }),
        act("say", { text: "Airspeed sensor failed" }),
        act("message", { text: "Airspeed sensor 1 failed (disabled by the autopilot)", level: "warning", popup: true }),
      ],
    }),
  },
  {
    title: "Payload release button",
    description: "Adds a \"Release\" button (Logic Controls tab on DATA): pressing it sets servo 9 to 1900 µs, after asking",
    make: () => {
      const button: LogicControl = { id: newId(), name: "Release", type: "button" };
      return {
        controls: [button],
        rule: {
          ...newRule("Payload release"),
          conditions: [cond(`ctrl:${button.id}`, "is", [true])],
          actions: [act("setServo", { servo: 9, pwm: 1900 }), act("say", { text: "Release" })],
        },
      };
    },
  },
  {
    title: "Loiter hold switch",
    description: "Adds a \"Hold\" switch: turning it on changes to Loiter, turning it off goes back to Auto (each asks first)",
    make: () => {
      const sw: LogicControl = { id: newId(), name: "Hold", type: "switch" };
      return {
        controls: [sw],
        rule: {
          ...newRule("Loiter hold"),
          conditions: [cond(`ctrl:${sw.id}`, "is", [true])],
          actions: [act("setMode", { mode: "Loiter" }), act("setMode", { mode: "Auto" }, "end"), act("hudText", { text: "HOLD", color: "cyan", size: "normal" })],
        },
      };
    },
  },
];
