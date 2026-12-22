// Logic functions (SYSTEM > Logic Functions): user rules that read like a sentence,
//   "When ALL / ANY of these are true: <conditions>  →  <actions>".
// They run in Rust (src-tauri/crates/mcs-logic): the rules' types, what a condition can look at
// (INPUTS) and what can happen (ACTIONS) come from there (core/generated). This file adds what
// the editor needs on top: choices it fills in, operators' words, defaults and examples.
// engine.ts talks to the Rust engine.
//
// Values are stored the way MCS stores everything: SI (meters, m/s). The editor shows and takes
// them in the display units, like every other screen.
import { t } from "@lingui/core/macro";
import { ACTIONS as GEN_ACTIONS, INPUTS as GEN_INPUTS } from "../core/generated/logicCatalog";
import type {
  Action,
  ActionDef,
  ActionKind,
  Condition,
  InputChoice,
  InputDef as GenInputDef,
  InputGroup,
  LogicControl,
  LogicRule,
  Op,
  ParamDef,
  Scalar,
  VehicleKind,
  When,
} from "../core/types";
import { screensStore } from "../shell/screens";

export type { Action, ActionDef, ActionKind, Condition, InputGroup, LogicControl, LogicRule, Op, ParamDef, Scalar, When };
export { MESSAGE_WINDOW_MS } from "../core/generated/logicCatalog";
export type Match = LogicRule["match"];
export type Choice = InputChoice;

export const newId = () => Math.random().toString(36).slice(2, 10);

/** A new button / switch with no actions of its own (it asks first once it has vehicle ones). */
export function newControl(type: LogicControl["type"], name: string, id = newId()): LogicControl {
  return { id, name, type, actions: [], offActions: [], confirm: "double", holdMs: 3000, revertOnRefusal: false, allowArmed: true, color: null };
}

// ------------------------------------------------------------------ inputs

/** What the editor knows to offer choices (modes of the vehicle's firmware, mission commands). */
export interface ChoiceEnv {
  modes: Choice[];
  commands: Choice[];
}

/** An input as the editor uses it: the generated one, with its choices worked out. */
export interface InputDef extends Omit<GenInputDef, "choices" | "choicesFrom"> {
  /** Choices: the options offered. */
  choices?: (env: ChoiceEnv) => Choice[];
}

export const INPUT_GROUPS: InputGroup[] = ["Vehicle", "Mission", "Readouts", "RC & servos", "Buttons & switches", "Logic functions"];

/** "lat, lon" → numbers (null when it isn't a position). Rust: catalog::parse_point. */
export function parsePoint(s: string | undefined): { lat: number; lon: number } | null {
  const m = (s ?? "")
    .split(/[,\s]+/)
    .filter(Boolean)
    .map(Number);
  if (m.length !== 2 || !m.every(Number.isFinite) || Math.abs(m[0]) > 90 || Math.abs(m[1]) > 180) return null;
  return { lat: m[0], lon: m[1] };
}

export const INPUTS: InputDef[] = GEN_INPUTS.map(({ choices, choicesFrom, ...rest }) => ({
  ...rest,
  ...(choicesFrom === "modes"
    ? { choices: (e: ChoiceEnv) => e.modes }
    : choicesFrom === "commands"
      ? { choices: (e: ChoiceEnv) => e.commands }
      : choices
        ? { choices: () => choices }
        : {}),
}));
const INPUT_BY_ID = new Map(INPUTS.map((i) => [i.id, i]));

/** "Another logic function is active" as an input. */
export function ruleInput(rule: Pick<LogicRule, "id" | "name">): InputDef {
  return { id: `rule:${rule.id}`, label: rule.name || t`(unnamed)`, group: "Logic functions", type: "bool" };
}

/** "Button X is pressed" / "Switch X is on" as an input. */
export function controlInput(c: LogicControl): InputDef {
  const name = c.name || t`(unnamed)`;
  return {
    id: `ctrl:${c.id}`,
    label: c.type === "button" ? t`Button "${name}"` : t`Switch "${name}"`,
    group: "Buttons & switches",
    type: "bool",
    boolLabels:
      c.type === "button"
        ? [t({ message: "pressed", context: "a logic button's state" }), t({ message: "not pressed", context: "a logic button's state" })]
        : [t({ message: "on", context: "a logic switch's state" }), t({ message: "off", context: "a logic switch's state" })],
    hint: c.type === "button" ? t`True for a moment each time the button is pressed` : undefined,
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

// Getters: the words are read when shown, in the language of the moment.
export const OP_LABEL: Record<Op, string> = {
  get is() {
    return t({ message: "is", context: "logic condition operator" });
  },
  get isNot() {
    return t({ message: "is not", context: "logic condition operator" });
  },
  get atLeast() {
    return t({ message: "is at least", context: "logic condition operator" });
  },
  get below() {
    return t({ message: "is below", context: "logic condition operator" });
  },
  get gt() {
    return t({ message: "is above", context: "logic condition operator" });
  },
  get lt() {
    return t({ message: "is below", context: "logic condition operator" });
  },
  get ge() {
    return t({ message: "is at least", context: "logic condition operator" });
  },
  get le() {
    return t({ message: "is at most", context: "logic condition operator" });
  },
  get between() {
    return t({ message: "is between", context: "logic condition operator" });
  },
  get contains() {
    return t({ message: "contains", context: "logic condition operator" });
  },
};

/** The comparison as a symbol, shown next to the words in the operator drop-downs. */
export const OP_SYMBOL: Partial<Record<Op, string>> = {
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
export const opOption = (op: Op) => (OP_SYMBOL[op] ? `${OP_LABEL[op] ?? op} (${OP_SYMBOL[op]})` : (OP_LABEL[op] ?? op));

/** Operators offered for an input; the first is what a new condition starts with (≥ for numbers). */
export function opsFor(input: InputDef): Op[] {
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

/** Is a function's set of conditions met, from Rust's live values (no conditions = never). */
export function metByLive(rule: LogicRule, live: Record<string, { ok: boolean }> | undefined): boolean {
  if (!rule.conditions.length) return false;
  const oks = rule.conditions.map((c) => !!live?.[c.id]?.ok);
  return rule.match === "all" ? oks.every(Boolean) : oks.some(Boolean);
}

// ------------------------------------------------------------------ actions

export type ActionGroup = ActionDef["group"];

export const HUD_COLORS = [
  {
    value: "green",
    get label() {
      return t`Green`;
    },
    css: "#30ff60",
  },
  {
    value: "white",
    get label() {
      return t`White`;
    },
    css: "#ffffff",
  },
  {
    value: "yellow",
    get label() {
      return t`Yellow`;
    },
    css: "#ffd040",
  },
  {
    value: "red",
    get label() {
      return t`Red`;
    },
    css: "#ff4848",
  },
  {
    value: "cyan",
    get label() {
      return t`Cyan`;
    },
    css: "#40e0ff",
  },
];

export interface SelectOption {
  value: string;
  label: string;
}

/** Every screen in the top menu (built-in and added by the user), as they are now. */
export const SCREEN_CHOICES = () =>
  screensStore
    .get()
    .filter((s) => s.id !== "vehicle")
    .map((s) => ({ value: s.id, label: s.label }));

/** A select parameter's choices (screens: the screens there are now). */
export const optionsOf = (p: Pick<ParamDef, "type" | "options">): SelectOption[] => (p.type === "screen" ? SCREEN_CHOICES() : (p.options ?? []));

export const ACTIONS: ActionDef[] = GEN_ACTIONS;
export const ACTION_BY_KIND = new Map(ACTIONS.map((a) => [a.kind, a]));

export function defaultAction(kind: ActionKind): Action {
  const def = ACTION_BY_KIND.get(kind)!;
  return { id: newId(), kind, when: "start", params: { ...def.defaults } };
}

export function newRule(name = t`New logic function`): LogicRule {
  return {
    id: newId(),
    name,
    enabled: true,
    confirm: true,
    match: "all",
    conditions: [],
    holdSec: 0,
    actions: [],
    vehicle: { kind: "selected" },
    vehicleKind: "any",
  };
}

/** "For" choices: which kind of vehicle a function is for (Rust: model::VehicleKind). */
export const VEHICLE_KINDS: { value: VehicleKind; label: string }[] = [
  {
    value: "any",
    get label() {
      return t`Any vehicle`;
    },
  },
  {
    value: "fixedWing",
    get label() {
      return t`Fixed wing (incl. VTOL)`;
    },
  },
  {
    value: "multirotor",
    get label() {
      return t`Multirotor / heli`;
    },
  },
];

/** "the selected vehicle", "the fixed-wing vehicle", "vehicle 2 (if fixed-wing)"… (the editor's summary). */
export function vehicleWords(rule: Pick<LogicRule, "vehicle" | "vehicleKind">): string {
  const kind = rule.vehicleKind;
  if (rule.vehicle.kind === "sysid") {
    const sysid = rule.vehicle.sysid;
    if (kind === "fixedWing") return t`vehicle ${sysid} (if fixed-wing)`;
    if (kind === "multirotor") return t`vehicle ${sysid} (if multirotor)`;
    return t`vehicle ${sysid}`;
  }
  if (kind === "fixedWing") return t`the fixed-wing vehicle`;
  if (kind === "multirotor") return t`the multirotor vehicle`;
  return t`the selected vehicle`;
}

/** Does this action ask Send / Don't send before it runs? Rust: catalog::asks_first. */
export function asksFirst(rule: Pick<LogicRule, "confirm">, a: Pick<Action, "kind">): boolean {
  const def = ACTION_BY_KIND.get(a.kind);
  if (!def?.vehicle || def.neverAsk) return false;
  return !!def.alwaysAsk || rule.confirm !== false;
}

// ------------------------------------------------------------------ examples

const cond = (input: string, op: Op, values: Scalar[]): Condition => ({ id: newId(), input, op, values });
const act = (kind: ActionKind, params: Record<string, Scalar>, when: When = "start"): Action => ({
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
    get title() {
      return t`Auto Takeoff on the HUD`;
    },
    get description() {
      return t`Armed, in Auto and doing a takeoff command: "Auto Takeoff" on the HUD until the takeoff is done`;
    },
    make: () =>
      one({
        ...newRule(t`Auto Takeoff`),
        conditions: [
          cond("armed", "is", [true]),
          cond("mode", "is", ["Auto"]),
          cond("missionCommand", "is", [22, 84]), // NAV_TAKEOFF, NAV_VTOL_TAKEOFF
        ],
        actions: [act("hudText", { text: t`Auto Takeoff`, color: "green", size: "large" })],
      }),
  },
  {
    get title() {
      return t`Auto Landing on the HUD and spoken`;
    },
    get description() {
      return t`Executing a land command in Auto: "Auto Land" on the HUD, and say "Landing" once`;
    },
    make: () =>
      one({
        ...newRule(t`Auto Land`),
        conditions: [cond("mode", "is", ["Auto"]), cond("missionCommand", "is", [21, 85, 189])], // LAND, VTOL_LAND, DO_LAND_START
        actions: [act("hudText", { text: t`Auto Land`, color: "yellow", size: "large" }), act("say", { text: t`Landing` })],
      }),
  },
  {
    get title() {
      return t`Low battery warning`;
    },
    get description() {
      return t`Battery below 25 % for 5 seconds: red BATTERY LOW on the HUD, spoken once`;
    },
    make: () =>
      one({
        ...newRule(t`Low battery`),
        holdSec: 5,
        conditions: [cond("field:batteryRemaining", "lt", [25])],
        actions: [act("hudText", { text: t`BATTERY LOW`, color: "red", size: "large" }), act("say", { text: t`Battery low` })],
      }),
  },
  {
    get title() {
      return t`Altitude limit (400 ft)`;
    },
    get description() {
      return t`Above 400 ft: red text on the HUD and an alert sound`;
    },
    make: () =>
      one({
        ...newRule(t`Above 400 ft`),
        conditions: [cond("armed", "is", [true]), cond("field:altRel", "gt", [400 * FT])],
        actions: [act("hudText", { text: t`ABOVE 400 FT`, color: "red", size: "normal" }), act("sound", { sound: "alert" })],
      }),
  },
  {
    get title() {
      return t`Weak link`;
    },
    get description() {
      return t`Link quality below 60 % for 3 seconds: yellow text on the HUD`;
    },
    make: () =>
      one({
        ...newRule(t`Weak link`),
        holdSec: 3,
        conditions: [cond("connected", "is", [true]), cond("field:linkQuality", "lt", [60])],
        actions: [act("hudText", { text: t`WEAK LINK`, color: "yellow", size: "normal" })],
      }),
  },
  {
    get title() {
      return t`High angle of attack`;
    },
    get description() {
      return t`Angle of attack 9° or more: yellow "High AOA" on the HUD while it lasts`;
    },
    make: () =>
      one({
        ...newRule(t`High AOA`),
        vehicleKind: "fixedWing",
        conditions: [cond("field:aoa", "ge", [9])],
        actions: [act("hudText", { text: t`High AOA`, color: "yellow", size: "normal" })],
      }),
  },
  {
    get title() {
      return t`Critical battery: offer RTL`;
    },
    get description() {
      return t`Armed with less than 15 % battery for 5 seconds: asks whether to send RTL`;
    },
    make: () =>
      one({
        ...newRule(t`Critical battery RTL`),
        holdSec: 5,
        conditions: [cond("armed", "is", [true]), cond("field:batteryRemaining", "lt", [15])],
        actions: [act("hudText", { text: t`BATTERY CRITICAL`, color: "red", size: "large" }), act("say", { text: t`Battery critical` }), act("rtl", {})],
      }),
  },
  {
    get title() {
      return t`Failsafe alarm`;
    },
    get description() {
      return t`The autopilot reports a failsafe: red FAILSAFE on the HUD, alarm sound and spoken`;
    },
    make: () =>
      one({
        ...newRule(t`Failsafe`),
        conditions: [cond("failsafe", "is", [true])],
        actions: [act("hudText", { text: t`FAILSAFE`, color: "red", size: "large" }), act("sound", { sound: "alarm" }), act("say", { text: t`Failsafe` })],
      }),
  },
  {
    get title() {
      return t`Fence breach`;
    },
    get description() {
      return t`Outside the geofence: red FENCE BREACH on the HUD and an alarm`;
    },
    make: () =>
      one({
        ...newRule(t`Fence breach`),
        conditions: [cond("fenceBreached", "is", [true])],
        actions: [act("hudText", { text: t`FENCE BREACH`, color: "red", size: "large" }), act("sound", { sound: "alarm" })],
      }),
  },
  {
    get title() {
      return t`Stay within 2 km of a point`;
    },
    get description() {
      return t`Further than 2 km from a position you set (Meigs Field to start with): warning on the HUD, spoken`;
    },
    make: () =>
      one({
        ...newRule(t`Outside 2 km`),
        conditions: [{ ...cond("distFromPoint", "gt", [2000]), arg: "41.8593747, -87.6084718" }],
        actions: [act("hudText", { text: t`OUTSIDE 2 KM`, color: "yellow", size: "normal" }), act("say", { text: t`Outside two kilometers` })],
      }),
  },
  {
    get title() {
      return t`Airspeed sensor failure: turn on airspeed auto-calibration`;
    },
    get description() {
      return t`The autopilot says airspeed sensor 1 failed / is unhealthy: set ARSPD_AUTOCAL to 1 (after asking) and say so`;
    },
    make: () =>
      one({
        ...newRule(t`Airspeed failure → ARSPD_AUTOCAL`),
        vehicleKind: "fixedWing",
        conditions: [
          // ArduPilot (AP_Airspeed_Health): "Airspeed sensor 1 failure. Disabling";
          // (AP_Airspeed, failed calibration): "Airspeed 1 unhealthy".
          cond("message", "contains", ["Airspeed sensor 1 failure", "Airspeed 1 unhealthy"]),
        ],
        actions: [
          act("setParam", { name: "ARSPD_AUTOCAL", value: 1 }),
          act("say", { text: t`Airspeed sensor failed` }),
          act("message", { text: t`Airspeed sensor 1 failed (disabled by the autopilot)`, level: "warning", popup: true }),
        ],
      }),
  },
  {
    get title() {
      return t`Payload release button`;
    },
    get description() {
      return t`Adds a "Release" button (Logic Controls tab on FLIGHT): pressing it sets servo 9 to 1900 µs, after asking`;
    },
    make: () => {
      const button = newControl("button", t`Release`);
      return {
        controls: [button],
        rule: {
          ...newRule(t`Payload release`),
          conditions: [cond(`ctrl:${button.id}`, "is", [true])],
          actions: [act("setServo", { servo: 9, pwm: 1900 }), act("say", { text: t`Release` })],
        },
      };
    },
  },
  {
    get title() {
      return t`Loiter hold switch`;
    },
    get description() {
      return t`Adds a "Hold" switch: turning it on changes to Loiter, turning it off goes back to Auto (each asks first)`;
    },
    make: () => {
      const sw = newControl("switch", t`Hold`);
      return {
        controls: [sw],
        rule: {
          ...newRule(t`Loiter hold`),
          conditions: [cond(`ctrl:${sw.id}`, "is", [true])],
          actions: [
            act("setMode", { mode: "Loiter" }),
            act("setMode", { mode: "Auto" }, "end"),
            act("hudText", { text: t`HOLD`, color: "cyan", size: "normal" }),
          ],
        },
      };
    },
  },
];
