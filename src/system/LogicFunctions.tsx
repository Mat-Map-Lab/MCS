// SETTINGS > Logic Functions: the user's "when … then …" rules (logic/model.ts, run by
// logic/engine.ts). Built to read like a sentence, with every condition showing its live value
// and ✓ / ✗, so it is clear why a function is (or isn't) active.
import { Fragment, useEffect, useMemo, useState } from "react";
import { plural, t } from "@lingui/core/macro";
import { Trans } from "@lingui/react/macro";
import { api } from "../core/api";
import { useSetting } from "../core/settings";
import { useStore, useThrottledStore } from "../core/store";
import { snapshotStore, vehicleStore } from "../core/telemetry";
import type { ConditionLive, Firmware } from "../core/types";
import { convert, decimalsFor, unit, useUnits } from "../core/units";
import { open, save } from "@tauri-apps/plugin-dialog";
import {
  activeStore,
  controlsStore,
  describeAction,
  exportText,
  importText,
  liveStore,
  rulesStore,
  saveControls,
  saveRules,
  switchStore,
  watchingStore,
} from "../logic/engine";
import {
  ACTIONS,
  ACTION_BY_KIND,
  type Action,
  type ChoiceEnv,
  type Choice,
  type Condition,
  EXAMPLES,
  type Example,
  INPUTS,
  INPUT_GROUPS,
  type InputDef,
  type InputGroup,
  type LogicControl,
  type LogicRule,
  OP_LABEL,
  opOption,
  type Scalar,
  asksFirst,
  controlInput,
  optionsOf,
  defaultAction,
  defaultCondition,
  inputFor,
  metByLive,
  type ActionKind,
  type Op,
  newId,
  newRule,
  opsFor,
  parsePoint,
  ruleInput,
  VEHICLE_KINDS,
  vehicleWords,
} from "../logic/model";
import type { VehicleKind } from "../core/types";
import { catalogStore } from "../mission/catalog";
import { ConfirmButton } from "../shell/ConfirmButton";
import { UnitInput } from "../shell/UnitInput";
import { toast } from "../shell/toast";
import { openSystemPage } from "../shell/navigation";
import { currentScreenId } from "../shell/screens";
import { COMMON_COMMANDS, commonCommandOf } from "../logic/commonCommands";
import "./logic.css";

// ------------------------------------------------------------------ choices (modes, commands)

const FIRMWARES: { fw: Firmware; label: string }[] = [
  { fw: "ArduPlane", label: "Plane" },
  { fw: "ArduCopter", label: "Copter" },
  { fw: "ArduRover", label: "Rover" },
  { fw: "ArduSub", label: "Sub" },
  { fw: "Px4", label: "PX4" },
];

let modeTables: Promise<{ fw: Firmware; label: string; names: string[] }[]> | null = null;
/** Every firmware's mode names (asked of Rust once). */
export const loadModes = () => (modeTables ??= Promise.all(FIRMWARES.map(async (f) => ({ ...f, names: (await api.modesFor(f.fw)).map((m) => m.name) }))));

/** Modes of every firmware (the connected vehicle's first), and the mission commands. */
export function useChoiceEnv(): ChoiceEnv {
  const [tables, setTables] = useState<Awaited<ReturnType<typeof loadModes>>>([]);
  const catalog = useStore(catalogStore);
  const fw = useThrottledStore(vehicleStore, 1000)?.firmware;
  useEffect(() => {
    loadModes()
      .then(setTables)
      .catch(() => {});
  }, []);
  return useMemo(() => {
    const ordered = [...tables].sort((a, b) => (a.fw === fw ? -1 : b.fw === fw ? 1 : 0));
    const modes: Choice[] = ordered.flatMap((table) => table.names.map((n) => ({ value: n, label: n, group: table.label })));
    const commands: Choice[] = (catalog?.commands ?? [])
      .filter((c) => c.kind === "mission")
      .map((c) => ({ value: c.id, label: c.name }))
      .sort((a, b) => a.label.localeCompare(b.label));
    return { modes, commands };
  }, [tables, catalog, fw]);
}

// ------------------------------------------------------------------ the page

export function LogicFunctions() {
  const rules = useStore(rulesStore);
  const controls = useStore(controlsStore);
  const active = useStore(activeStore);
  const [selId, setSelId] = useSetting<string | null>("logic.selected", null);
  const [showExamples, setShowExamples] = useState(false);
  const env = useChoiceEnv();
  const sel = rules.find((r) => r.id === selId) ?? rules[0] ?? null;

  const update = (r: LogicRule) => saveRules(rulesStore.get().map((x) => (x.id === r.id ? r : x)));
  const add = (r: LogicRule, newControls: LogicControl[] = []) => {
    if (newControls.length) saveControls([...controlsStore.get(), ...newControls]);
    saveRules([...rulesStore.get(), r]);
    setSelId(r.id);
    setShowExamples(false);
  };
  const addExample = (e: Example) => {
    const { rule, controls: cs } = e.make();
    add(rule, cs);
  };
  const remove = (r: LogicRule) => {
    const rest = rulesStore
      .get()
      .filter((x) => x.id !== r.id)
      // Conditions on the deleted function would never be true again: drop them.
      .map((x) => ({ ...x, conditions: x.conditions.filter((c) => c.input !== `rule:${r.id}`) }));
    saveRules(rest);
    setSelId(rest[0]?.id ?? null);
  };

  return (
    <div className="logic-page">
      <aside className="logic-list">
        <div className="logic-list-head">
          <h2>
            <Trans>Logic Functions</Trans>
          </h2>
        </div>
        {rules.map((r) => (
          <button key={r.id} className={`logic-list-item ${sel?.id === r.id ? "selected" : ""} ${r.enabled ? "" : "disabled"}`} onClick={() => setSelId(r.id)}>
            <span className={`logic-dot ${active[r.id] ? "on" : ""}`} title={active[r.id] ? t`Active now` : t`Not active`} />
            <span className="logic-list-name">{r.name || t`(unnamed)`}</span>
            {!r.enabled && (
              <span className="muted small">
                <Trans context="logic function turned off">off</Trans>
              </span>
            )}
          </button>
        ))}
        <div className="logic-list-buttons">
          <button className="primary" onClick={() => add(newRule())}>
            ＋ <Trans context="new logic function">New</Trans>
          </button>
          <button onClick={() => setShowExamples(!showExamples)} className={showExamples ? "active" : ""}>
            <Trans>Examples…</Trans>
          </button>
        </div>
        {showExamples && <ExampleList onAdd={addExample} />}
        <FileButtons rule={sel} />
        <ControlsLink controls={controls} />
      </aside>
      <section className="logic-editor">
        {sel ? (
          <RuleEditor
            key={sel.id}
            rule={sel}
            rules={rules}
            controls={controls}
            env={env}
            active={!!active[sel.id]}
            onChange={update}
            onDelete={() => remove(sel)}
            onDuplicate={() => {
              const name = sel.name;
              add({ ...structuredClone(sel), id: newId(), name: t`${name} (copy)` });
            }}
          />
        ) : (
          <Intro onAdd={add} onExample={addExample} />
        )}
      </section>
    </div>
  );
}

const fileFilters = () => [{ name: t`MCS logic functions`, extensions: ["mcslogic", "json"] }];

/** "Added 2 functions and 1 button / switch". */
function addedText(rules: number, controls: number): string {
  const functions = plural(rules, { one: "# function", other: "# functions" });
  if (!controls) return t`Added ${functions}`;
  const buttons = plural(controls, { one: "# button / switch", other: "# buttons / switches" });
  return t`Added ${functions} and ${buttons}`;
}

/** Export all / the selected function, import from a file. */
function FileButtons({ rule }: { rule: LogicRule | null }) {
  const run = (what: "Export" | "Import", fn: () => Promise<string | null>) =>
    fn()
      .then((n) => n && toast(n, { severity: "info" }))
      .catch((e) => {
        const error = String(e);
        toast(what === "Export" ? t`Export failed: ${error}` : t`Import failed: ${error}`);
      });
  const exportTo = (rules: LogicRule[] | undefined, name: string) =>
    run("Export", async () => {
      const path = await save({ filters: fileFilters(), defaultPath: `${name}.mcslogic` });
      if (!path) return null;
      await api.textFileWrite(path, exportText(rules));
      const file = path.split(/[\\/]/).pop() ?? path;
      return t`Saved to ${file}`;
    });
  const ruleName = rule?.name ?? "";
  return (
    <div className="logic-files">
      <div className="logic-files-title">
        <Trans context="import / export">File</Trans>
      </div>
      <div className="logic-list-buttons">
        <button
          title={t`Add logic functions (and their buttons / switches) from a file, e.g. from another PC`}
          onClick={() =>
            run("Import", async () => {
              const path = await open({ filters: fileFilters(), multiple: false, directory: false });
              if (typeof path !== "string") return null;
              const n = importText(await api.textFileRead(path));
              const added = addedText(n.rules, n.controls);
              // Functions from a newer MCS that use things this version lacks come in switched off.
              const off = n.disabled.map((d) => `"${d.name}" (${d.unknown.join(", ")})`).join("; ");
              return n.disabled.length ? t`${added}. Switched off (made by a newer MCS): ${off}` : added;
            })
          }
        >
          <Trans>Import…</Trans>
        </button>
        <button title={t`Save every logic function and button / switch to a file`} onClick={() => exportTo(undefined, "logic-functions")}>
          <Trans>Export all…</Trans>
        </button>
        {rule && (
          <button
            title={t`Save only "${ruleName}" (and the buttons / switches it uses)`}
            onClick={() => exportTo([rule], rule.name.replace(/[\\/:*?"<>|]/g, "") || "logic-function")}
          >
            <Trans>Export this…</Trans>
          </button>
        )}
      </div>
    </div>
  );
}

/** The user's buttons and switches are made on their own page; a function can watch them. */
function ControlsLink({ controls }: { controls: LogicControl[] }) {
  const sw = useStore(switchStore);
  return (
    <div className="logic-controls-edit">
      <div className="logic-files-title">
        <Trans>Buttons &amp; switches</Trans>
      </div>
      {controls.map((c) => (
        <div key={c.id} className="logic-control-row">
          <span
            className={`logic-control-kind ${c.type} ${sw[c.id] ? "on" : ""}`}
            title={c.type === "button" ? t`Button` : sw[c.id] ? t`Switch: on` : t`Switch: off`}
          >
            {c.type === "button" ? "▣" : sw[c.id] ? "◉" : "○"}
          </span>
          <span className="logic-control-name">{c.name || t`(unnamed)`}</span>
        </div>
      ))}
      <button onClick={() => openSystemPage("controls")} title={t`Make buttons and switches, and what they do (a function can watch them too)`}>
        <Trans>Edit on Buttons &amp; Switches…</Trans>
      </button>
    </div>
  );
}

function Intro({ onAdd, onExample }: { onAdd: (r: LogicRule) => void; onExample: (e: Example) => void }) {
  return (
    <div className="logic-intro">
      <h3>
        <Trans>Make MCS react to what the vehicle is doing</Trans>
      </h3>
      <p className="muted">
        <Trans>
          A logic function watches things like the flight mode, the mission command being flown or the battery, and when its conditions are true it shows text
          on the HUD, speaks, plays a sound or sends a command to the vehicle. Start from an example and change it, or make a new one.
        </Trans>
      </p>
      <ExampleList onAdd={onExample} />
      <button className="primary" onClick={() => onAdd(newRule())}>
        ＋ <Trans>New logic function</Trans>
      </button>
    </div>
  );
}

function ExampleList({ onAdd }: { onAdd: (e: Example) => void }) {
  return (
    <div className="logic-examples">
      {EXAMPLES.map((e) => (
        <button key={e.title} className="logic-example" onClick={() => onAdd(e)}>
          <b>{e.title}</b>
          <span className="muted small">{e.description}</span>
        </button>
      ))}
    </div>
  );
}

// ------------------------------------------------------------------ one function

function RuleEditor(props: {
  rule: LogicRule;
  rules: LogicRule[];
  controls: LogicControl[];
  env: ChoiceEnv;
  active: boolean;
  onChange: (r: LogicRule) => void;
  onDelete: () => void;
  onDuplicate: () => void;
}) {
  const { rule, rules, env, onChange } = props;
  // Live values from the Rust engine (~4 Hz is plenty to read).
  const live = useThrottledStore(liveStore, 250)[rule.id];
  const met = metByLive(rule, live);
  const set = (patch: Partial<LogicRule>) => onChange({ ...rule, ...patch });
  const setCondition = (c: Condition) => set({ conditions: rule.conditions.map((x) => (x.id === c.id ? c : x)) });
  const setAction = (a: Action) => set({ actions: rule.actions.map((x) => (x.id === a.id ? a : x)) });

  const watching = useStore(watchingStore)[rule.id];
  const hold = rule.holdSec;
  const matchSelect = (
    <select value={rule.match} onChange={(e) => set({ match: e.target.value as LogicRule["match"] })}>
      <option value="all">{t({ message: "all", context: "when all of these are true" })}</option>
      <option value="any">{t({ message: "any", context: "when any of these are true" })}</option>
    </select>
  );
  const status = !rule.enabled
    ? { cls: "off", text: t`Turned off` }
    : watching === undefined && !isDefaultVehicle(rule)
      ? { cls: "off", text: t`Doesn't apply now` }
      : props.active
        ? { cls: "on", text: t`Active now` }
        : met && hold > 0
          ? { cls: "wait", text: t`Conditions met, waiting ${hold} s` }
          : { cls: "", text: t`Not active` };

  return (
    <div className="logic-rule">
      <div className="logic-rule-head">
        <input className="logic-name" value={rule.name} placeholder={t`Name`} onChange={(e) => set({ name: e.target.value })} spellCheck={false} />
        <span className={`logic-status ${status.cls}`}>{status.text}</span>
        <label className="logic-enabled" title={t`Turn this logic function on or off`}>
          <input type="checkbox" checked={rule.enabled} onChange={(e) => set({ enabled: e.target.checked })} />{" "}
          <Trans context="logic function turned on">On</Trans>
        </label>
        <label
          className={`logic-enabled ${rule.confirm === false ? "logic-no-confirm" : ""}`}
          title={t`Ticked: vehicle commands from this function ask Send / Don't send first (recommended).
Unticked: they are sent straight away. Arm and disarm always ask.`}
        >
          <input type="checkbox" checked={rule.confirm !== false} onChange={(e) => set({ confirm: e.target.checked })} /> <Trans>Prompt for confirmation</Trans>
        </label>
        <span className="logic-spacer" />
        <button onClick={props.onDuplicate}>
          <Trans>Duplicate</Trans>
        </button>
        <ConfirmButton label={t`Delete`} confirmId="delete" confirmLabel={t`Delete it?`} onConfirm={props.onDelete} />
      </div>
      <VehicleLine rule={rule} watching={watching} onChange={set} />
      <Summary rule={rule} rules={rules} env={env} />

      <h4 className="logic-section">
        <Trans>When {matchSelect} of these are true</Trans>
      </h4>
      <div className="logic-conditions">
        {rule.conditions.map((c, i) => (
          <Fragment key={c.id}>
            {i > 0 && (
              <div className="logic-join">
                {rule.match === "all" ? t({ message: "and", context: "joins conditions" }) : t({ message: "or", context: "joins conditions" })}
              </div>
            )}
            <ConditionRow
              c={c}
              rule={rule}
              rules={rules}
              env={env}
              live={live?.[c.id]}
              onChange={setCondition}
              onRemove={() => set({ conditions: rule.conditions.filter((x) => x.id !== c.id) })}
            />
          </Fragment>
        ))}
        {!rule.conditions.length && (
          <div className="muted small logic-empty">
            <Trans>No conditions yet: add one below.</Trans>
          </div>
        )}
        <AddCondition rule={rule} rules={rules} env={env} onAdd={(c) => set({ conditions: [...rule.conditions, c] })} />
      </div>
      <div className="logic-hold">
        <label>
          <Trans>
            Wait <NumField value={rule.holdSec} onChange={(n) => set({ holdSec: Math.max(0, n) })} width={52} /> seconds before it becomes active
          </Trans>
        </label>
        <span className="muted small">
          {" "}
          <Trans>(the conditions must stay true that long; 0 = at once)</Trans>
        </span>
      </div>

      <h4 className="logic-section">
        <Trans context="when … then …">Then</Trans>
      </h4>
      <div className="logic-actions">
        {rule.actions.map((a) => (
          <ActionRow
            key={a.id}
            a={a}
            env={env}
            confirm={rule.confirm}
            onChange={setAction}
            onRemove={() => set({ actions: rule.actions.filter((x) => x.id !== a.id) })}
          />
        ))}
        {!rule.actions.length && (
          <div className="muted small logic-empty">
            <Trans>Nothing happens yet: add an action below.</Trans>
          </div>
        )}
        <select
          className="logic-add"
          value=""
          onChange={(e) => e.target.value && set({ actions: [...rule.actions, defaultAction(e.target.value as ActionKind)] })}
        >
          <option value="">{t`＋ Add an action…`}</option>
          <ActionOptions />
        </select>
      </div>
    </div>
  );
}

const isDefaultVehicle = (r: LogicRule) => r.vehicle.kind === "selected" && r.vehicleKind === "any";

/** Which vehicle the function watches ("Vehicle") and which kind it is for ("For"), and which
 *  one it watches now. */
function VehicleLine({ rule, watching, onChange }: { rule: LogicRule; watching: number | undefined; onChange: (p: Partial<LogicRule>) => void }) {
  const vehicles = useThrottledStore(snapshotStore, 1000).vehicles;
  const ids = [...new Set([...vehicles.map((v) => v.sysid), ...(rule.vehicle.kind === "sysid" ? [rule.vehicle.sysid] : [])])].sort((a, b) => a - b);
  const kind = rule.vehicleKind;
  let note = "";
  if (watching !== undefined) {
    if (vehicles.length > 1 || !isDefaultVehicle(rule)) note = t`Watching vehicle ${watching}`;
  } else if (rule.vehicle.kind === "sysid") {
    const id = rule.vehicle.sysid;
    note =
      kind === "fixedWing"
        ? t`Doesn't apply: vehicle ${id} is not a fixed-wing vehicle`
        : kind === "multirotor"
          ? t`Doesn't apply: vehicle ${id} is not a multirotor vehicle`
          : t`Doesn't apply: vehicle ${id} is not connected`;
  } else {
    note =
      kind === "fixedWing"
        ? t`Doesn't apply: no fixed-wing vehicle connected`
        : kind === "multirotor"
          ? t`Doesn't apply: no multirotor vehicle connected`
          : t`Doesn't apply: no vehicle connected`;
  }
  const vehicleSelect = (
    <select
      value={rule.vehicle.kind === "sysid" ? String(rule.vehicle.sysid) : "selected"}
      onChange={(e) => onChange({ vehicle: e.target.value === "selected" ? { kind: "selected" } : { kind: "sysid", sysid: Number(e.target.value) } })}
    >
      <option value="selected">{t`Selected vehicle`}</option>
      {ids.map((id) => (
        <option key={id} value={id}>
          {t`Vehicle ${id}`}
        </option>
      ))}
    </select>
  );
  const kindSelect = (
    <select value={rule.vehicleKind} onChange={(e) => onChange({ vehicleKind: e.target.value as VehicleKind })}>
      {VEHICLE_KINDS.map((k) => (
        <option key={k.value} value={k.value}>
          {k.label}
        </option>
      ))}
    </select>
  );
  return (
    <div className="logic-vehicle">
      <label title={t`Which vehicle this function watches, and sends its commands to`}>
        <Trans>Vehicle {vehicleSelect}</Trans>
      </label>
      <label
        title={t`Which kind of vehicle this function is for. With none of that kind connected it doesn't apply:
it stays off, as if turned off, so one set of functions serves a plane and a copter.`}
      >
        <Trans context="for which kind of vehicle">For {kindSelect}</Trans>
      </label>

      {note && <span className={`muted small ${watching === undefined ? "logic-vehicle-idle" : ""}`}>{note}</span>}
    </div>
  );
}

/** The whole function in one plain sentence. */
function Summary({ rule, rules, env }: { rule: LogicRule; rules: LogicRule[]; env: ChoiceEnv }) {
  const units = useUnits();
  const controls = useStore(controlsStore);
  if (!rule.conditions.length && !rule.actions.length) return null;
  const conds = rule.conditions.map((c) => {
    const input = inputFor(c.input, rules, controls);
    if (!input) return t`(missing input)`;
    const subject = input.arg === "point" ? `${input.label} ${c.arg?.trim() || t`(no position set)`}` : input.label;
    const op = OP_LABEL[c.op] ?? c.op;
    const values = describeValues(c, input, env, units);
    return t({ message: `${subject} ${op} ${values}`, comment: "a condition: input, comparison, value (Altitude is above 100 m)" });
  });
  const starts = rule.actions.filter((a) => ACTION_BY_KIND.get(a.kind)?.whileActive || a.when === "start").map(describeAction);
  const ends = rule.actions.filter((a) => !ACTION_BY_KIND.get(a.kind)?.whileActive && a.when === "end").map(describeAction);
  const joiner = rule.match === "all" ? t({ message: "and", context: "joins conditions" }) : t({ message: "or", context: "joins conditions" });
  const when = conds.length ? conds.join(` ${joiner} `) : "…";
  const actions = starts.length ? starts.join(", ") : t({ message: "nothing", context: "no actions" });
  const hold = rule.holdSec;
  const vehicle = vehicleWords(rule);
  const main = isDefaultVehicle(rule)
    ? hold > 0
      ? t`When ${when} for ${hold} s: ${actions}`
      : t`When ${when}: ${actions}`
    : hold > 0
      ? t`On ${vehicle}, when ${when} for ${hold} s: ${actions}`
      : t`On ${vehicle}, when ${when}: ${actions}`;
  const stops = ends.join(", ");
  return (
    <p className="logic-summary">
      {ends.length ? t`${main}; when it stops: ${stops}.` : t({ message: `${main}.`, comment: "a sentence ending" })}
      {rule.confirm === false && rule.actions.some((a) => ACTION_BY_KIND.get(a.kind)?.vehicle) && (
        <span className="logic-summary-warn">
          {" "}
          <Trans>Vehicle commands are sent without asking.</Trans>
        </span>
      )}
    </p>
  );
}

function describeValues(c: Condition, input: InputDef, env: ChoiceEnv, units: ReturnType<typeof useUnits>): string {
  if (input.type === "bool") return boolWord(input, c.values[0] !== false);
  const or = ` ${t({ message: "or", context: "either value" })} `;
  if (input.type === "text") return c.values.map((v) => `"${v}"`).join(or);
  if (input.type === "choice") {
    const choices = input.choices?.(env) ?? [];
    return c.values.map((v) => choices.find((x) => String(x.value).toLowerCase() === String(v).toLowerCase())?.label ?? String(v)).join(or);
  }
  const show = (v: Scalar) => formatNumber(input, Number(v), units);
  if (c.op !== "between") return show(c.values[0]);
  const low = show(c.values[0]);
  const high = show(c.values[1] ?? 0);
  return t({ message: `${low} and ${high}`, context: "between two values" });
}

const boolWord = (input: InputDef, b: boolean) => (input.boolLabels ?? [t`Yes`, t`No`])[b ? 0 : 1];

/** An input group's heading in the condition menu. */
function inputGroupLabel(g: InputGroup): string {
  switch (g) {
    case "Vehicle":
      return t({ message: "Vehicle", context: "group of inputs" });
    case "Mission":
      return t({ message: "Mission", context: "group of inputs" });
    case "Readouts":
      return t({ message: "Readouts", context: "group of inputs" });
    case "RC & servos":
      return t`RC & servos`;
    case "Buttons & switches":
      return t`Buttons & switches`;
    case "Logic functions":
      return t`Another logic function is active`;
    default:
      return g;
  }
}

function formatNumber(input: InputDef, si: number, units: ReturnType<typeof useUnits>): string {
  if (!Number.isFinite(si)) return "?";
  if (input.quantity) {
    const d = decimalsFor(input.quantity, input.decimals ?? 1, units);
    return `${Number(convert(input.quantity, si, units).toFixed(d))} ${unit(input.quantity, units).label}`;
  }
  return `${Number(si.toFixed(input.decimals ?? 1))}${input.unit ? ` ${input.unit}` : ""}`;
}

// ------------------------------------------------------------------ conditions

/** Inputs offered for a condition: the fixed ones plus the other logic functions. */
function inputOptions(rule: LogicRule, rules: LogicRule[], controls: LogicControl[]) {
  const others = rules.filter((r) => r.id !== rule.id).map(ruleInput);
  const all = [...INPUTS, ...controls.map(controlInput), ...others];
  return INPUT_GROUPS.map((g) => ({ group: g, inputs: all.filter((i) => i.group === g) })).filter((g) => g.inputs.length);
}

function InputSelect(props: { value: string; rule: LogicRule; rules: LogicRule[]; onChange: (id: string) => void; placeholder?: string }) {
  const controls = useStore(controlsStore);
  return (
    <select className="logic-input" value={props.value} onChange={(e) => e.target.value && props.onChange(e.target.value)}>
      {props.placeholder && <option value="">{props.placeholder}</option>}
      {inputOptions(props.rule, props.rules, controls).map((g) => (
        <optgroup key={g.group} label={inputGroupLabel(g.group)}>
          {g.inputs.map((i) => (
            <option key={i.id} value={i.id}>
              {i.label}
            </option>
          ))}
        </optgroup>
      ))}
    </select>
  );
}

function AddCondition(props: { rule: LogicRule; rules: LogicRule[]; env: ChoiceEnv; onAdd: (c: Condition) => void }) {
  return (
    <InputSelect
      value=""
      placeholder={t`＋ Add a condition…`}
      rule={props.rule}
      rules={props.rules}
      onChange={(id) => {
        const input = inputFor(id, props.rules, controlsStore.get());
        if (input) props.onAdd(defaultCondition(input, props.env));
      }}
    />
  );
}

function ConditionRow(props: {
  c: Condition;
  rule: LogicRule;
  rules: LogicRule[];
  env: ChoiceEnv;
  /** What Rust says about it now (absent until the engine has seen it). */
  live?: ConditionLive;
  onChange: (c: Condition) => void;
  onRemove: () => void;
}) {
  const { c, rules, env, onChange } = props;
  const units = useUnits();
  const controls = useStore(controlsStore);
  const input = inputFor(c.input, rules, controls);
  const live = props.live ?? { ok: false, value: null };
  const ops = input ? opsFor(input) : [];
  const nowValue = input ? liveText(input, live.value, env, units) : "—";
  return (
    <div className={`logic-row ${live.ok ? "ok" : ""}`}>
      <InputSelect
        value={c.input}
        rule={props.rule}
        rules={rules}
        onChange={(id) => {
          const next = inputFor(id, rules, controls);
          if (next) onChange({ ...defaultCondition(next, env), id: c.id });
        }}
      />
      {!input ? (
        <span className="muted">
          <Trans>This input no longer exists</Trans>
        </span>
      ) : (
        <>
          {input.arg === "point" && <PointField value={c.arg ?? ""} onChange={(arg) => onChange({ ...c, arg })} />}
          {ops.length > 1 ? (
            <select
              value={c.op}
              onChange={(e) => {
                const op = e.target.value as Op;
                // Single-value comparisons keep just the first value; "between" needs two.
                const values =
                  op === "between" ? [c.values[0] ?? 0, c.values[1] ?? c.values[0] ?? 0] : op === "is" || op === "isNot" ? c.values : [c.values[0]];
                onChange({ ...c, op, values });
              }}
            >
              {ops.map((o) => (
                <option key={o} value={o}>
                  {opOption(o)}
                </option>
              ))}
            </select>
          ) : (
            <span className="logic-op">
              <Trans context="condition: input is value">is</Trans>
            </span>
          )}
          <ValueEditor c={c} input={input} env={env} onChange={onChange} />
        </>
      )}
      <span className="logic-spacer" />
      <span className={`logic-live ${live.ok ? "ok" : ""}`} title={live.ok ? t`True now` : t`Not true now`}>
        <Trans context="the live value">now: {nowValue}</Trans> {live.ok ? "✓" : "✗"}
      </span>
      <button className="logic-remove" title={t`Remove this condition`} onClick={props.onRemove}>
        ✕
      </button>
    </div>
  );
}

/** "lat, lon" for "Distance from a point", with a button to take the vehicle's position. */
function PointField({ value, onChange }: { value: string; onChange: (s: string) => void }) {
  const [draft, setDraft] = useState<string | null>(null);
  const v = useThrottledStore(vehicleStore, 1000);
  const bad = (draft ?? value).trim() !== "" && !parsePoint(draft ?? value);
  return (
    <span className="logic-values">
      <input
        type="text"
        className={`logic-point ${bad ? "bad" : ""}`}
        placeholder={t`lat, lon (degrees)`}
        title={t`The position, as latitude, longitude in degrees (e.g. 41.8594, -87.6085)`}
        value={draft ?? value}
        spellCheck={false}
        onFocus={() => setDraft(value)}
        onChange={(e) => setDraft(e.target.value)}
        onBlur={() => {
          if (draft !== null && draft !== value) onChange(draft.trim());
          setDraft(null);
        }}
        onKeyDown={(e) => e.key === "Enter" && (e.target as HTMLInputElement).blur()}
      />
      <button
        disabled={!v?.hasPosition}
        title={v?.hasPosition ? t`Use the vehicle's position now` : t`No vehicle position`}
        onClick={() => v && onChange(`${v.lat.toFixed(7)}, ${v.lon.toFixed(7)}`)}
      >
        <Trans>Vehicle here</Trans>
      </button>
    </span>
  );
}

function liveText(input: InputDef, value: Scalar | null, env: ChoiceEnv, units: ReturnType<typeof useUnits>): string {
  if (input.type === "text") {
    if (value === null || value === undefined) return t`no message just now`;
    const last = String(value).split("\n")[0];
    return `"${last.length > 40 ? `${last.slice(0, 40)}…` : last}"`;
  }
  if (value === null || value === undefined) return t({ message: "unknown", context: "live value" });
  if (input.type === "bool") return boolWord(input, !!value);
  if (input.type === "choice") {
    return input.choices?.(env).find((x) => String(x.value).toLowerCase() === String(value).toLowerCase())?.label ?? String(value);
  }
  return formatNumber(input, Number(value), units);
}

function ValueEditor(props: { c: Condition; input: InputDef; env: ChoiceEnv; onChange: (c: Condition) => void }) {
  const { c, input, env, onChange } = props;
  const units = useUnits();
  const setValue = (i: number, v: Scalar) => onChange({ ...c, values: c.values.map((x, j) => (j === i ? v : x)) });

  if (input.type === "bool") {
    return (
      <select value={c.values[0] === false ? "no" : "yes"} onChange={(e) => onChange({ ...c, values: [e.target.value === "yes"] })}>
        <option value="yes">{boolWord(input, true)}</option>
        <option value="no">{boolWord(input, false)}</option>
      </select>
    );
  }

  if (input.type === "text") {
    return (
      <span className="logic-values">
        {c.values.map((v, i) => (
          <Fragment key={i}>
            {i > 0 && <span className="logic-or">{t({ message: "or", context: "either value" })}</span>}
            <input
              type="text"
              className="logic-phrase"
              value={String(v)}
              placeholder={t`words in the message`}
              spellCheck={false}
              onChange={(e) => setValue(i, e.target.value)}
            />
            {c.values.length > 1 && (
              <button
                className="logic-remove small"
                title={t`Remove this phrase`}
                onClick={() => onChange({ ...c, values: c.values.filter((_, j) => j !== i) })}
              >
                ✕
              </button>
            )}
          </Fragment>
        ))}
        <button className="logic-or-add" title={t`Also match another phrase`} onClick={() => onChange({ ...c, values: [...c.values, ""] })}>
          + {t({ message: "or", context: "either value" })}
        </button>
      </span>
    );
  }

  if (input.type === "choice") {
    const choices = input.choices?.(env) ?? [];
    const multi = c.op === "is" || c.op === "isNot";
    const values = multi ? c.values : c.values.slice(0, 1);
    return (
      <span className="logic-values">
        {values.map((v, i) => (
          <Fragment key={i}>
            {i > 0 && <span className="logic-or">{t({ message: "or", context: "either value" })}</span>}
            <ChoiceSelect value={v} choices={choices} onChange={(x) => setValue(i, x)} />
            {values.length > 1 && (
              <button
                className="logic-remove small"
                title={t`Remove this choice`}
                onClick={() => onChange({ ...c, values: c.values.filter((_, j) => j !== i) })}
              >
                ✕
              </button>
            )}
          </Fragment>
        ))}
        {multi && (
          <button
            className="logic-or-add"
            title={t`Also accept another value`}
            onClick={() => onChange({ ...c, values: [...c.values, choices[0]?.value ?? ""] })}
          >
            + {t({ message: "or", context: "either value" })}
          </button>
        )}
      </span>
    );
  }

  const field = (i: number) =>
    input.quantity ? (
      <UnitInput q={input.quantity} value={Number(c.values[i] ?? 0)} onChange={(si) => setValue(i, si ?? 0)} decimals={2} style={{ width: 70 }} />
    ) : (
      <NumField value={Number(c.values[i] ?? 0)} onChange={(n) => setValue(i, n)} width={70} />
    );
  const unitLabel = input.quantity ? unit(input.quantity, units).label : (input.unit ?? "");
  return (
    <span className="logic-values">
      {field(0)}
      {c.op === "between" && (
        <>
          <span className="logic-or">{t({ message: "and", context: "between two values" })}</span>
          {field(1)}
        </>
      )}
      {unitLabel && <span className="muted">{unitLabel}</span>}
    </span>
  );
}

function ChoiceSelect({ value, choices, onChange }: { value: Scalar; choices: Choice[]; onChange: (v: Scalar) => void }) {
  const key = String(value).toLowerCase();
  const known = choices.some((c) => String(c.value).toLowerCase() === key);
  const groups = [...new Set(choices.map((c) => c.group ?? ""))];
  // Options are keyed by the lower-cased value, so a mode saved as "AUTO" matches "Auto".
  const asOption = (c: Choice) => (
    <option key={`${c.group ?? ""}:${c.value}`} value={String(c.value).toLowerCase()}>
      {c.label}
    </option>
  );
  return (
    <select
      value={key}
      onChange={(e) => {
        const picked = choices.find((c) => String(c.value).toLowerCase() === e.target.value);
        onChange(picked ? picked.value : e.target.value);
      }}
    >
      {!known && <option value={key}>{String(value)}</option>}
      {groups.length > 1
        ? groups.map((g) => (
            <optgroup key={g} label={g}>
              {choices.filter((c) => (c.group ?? "") === g).map(asOption)}
            </optgroup>
          ))
        : choices.map(asOption)}
    </select>
  );
}

// ------------------------------------------------------------------ actions

/** An action group's heading; a function's vehicle actions say when they are sent. */
function actionGroupLabel(g: "Show" | "Sound" | "Vehicle" | "MCS", forControl: boolean): string {
  switch (g) {
    case "Show":
      return t({ message: "Show", context: "group of actions: show text" });
    case "Sound":
      return t({ message: "Sound", context: "group of actions" });
    case "Vehicle":
      return forControl ? t({ message: "Vehicle", context: "group of actions" }) : t`Vehicle (sent once each time it becomes active)`;
    case "MCS":
      return "MCS";
  }
}

/** The actions on offer (a button's own: not the "while active" ones, which need a function). */
export function ActionOptions({ forControl = false }: { forControl?: boolean }) {
  return (
    <>
      {(["Show", "Sound", "Vehicle", "MCS"] as const).map((g) => (
        <optgroup key={g} label={actionGroupLabel(g, forControl)}>
          {ACTIONS.filter((a) => a.group === g && !(forControl && a.whileActive)).map((a) => (
            <option key={a.kind} value={a.kind}>
              {a.label}
            </option>
          ))}
        </optgroup>
      ))}
    </>
  );
}

/** "Send a MAVLink command": pick a ready-made one (fills in the number and P1-P7). */
function CommonCommandPicker({ a, onChange }: { a: Action; onChange: (a: Action) => void }) {
  const params = [1, 2, 3, 4, 5, 6, 7].map((i) => Number(a.params[`p${i}`] ?? 0));
  const known = commonCommandOf(Number(a.params.command ?? 0), params);
  return (
    <select
      className="logic-common-cmd"
      value={known ? COMMON_COMMANDS.indexOf(known) : ""}
      title={known?.hint ?? t`Pick a common command to fill in the number and parameters`}
      onChange={(e) => {
        const c = COMMON_COMMANDS[Number(e.target.value)];
        if (!c) return;
        onChange({ ...a, params: { ...a.params, command: c.command, ...Object.fromEntries(c.params.map((v, i) => [`p${i + 1}`, v])) } });
      }}
    >
      <option value="" disabled>
        {Number(a.params.command) ? t`Custom command` : t`Common command…`}
      </option>
      {COMMON_COMMANDS.map((c, i) => (
        <option key={i} value={i} title={c.hint}>
          {c.label}
        </option>
      ))}
    </select>
  );
}

/** One action. `forControl`: a button's / switch's own (no "when", never asks: the button does). */
export function ActionRow(props: { a: Action; env: ChoiceEnv; confirm: boolean; forControl?: boolean; onChange: (a: Action) => void; onRemove: () => void }) {
  const { a, env, onChange } = props;
  const controls = useStore(controlsStore);
  const def = ACTION_BY_KIND.get(a.kind);
  const kind = a.kind;
  if (!def) {
    return (
      <div className="logic-row">
        <span className="muted">
          <Trans>Unknown action "{kind}"</Trans>
        </span>
        <span className="logic-spacer" />
        <button className="logic-remove" onClick={props.onRemove}>
          ✕
        </button>
      </div>
    );
  }
  const setParam = (key: string, v: Scalar) => onChange({ ...a, params: { ...a.params, [key]: v } });
  const switches = controls.filter((c) => c.type === "switch");
  return (
    <div className={`logic-row ${def.vehicle ? "vehicle" : ""}`}>
      <select className="logic-kind" value={a.kind} onChange={(e) => onChange({ ...defaultAction(e.target.value as ActionKind), id: a.id, when: a.when })}>
        <ActionOptions forControl={props.forControl} />
      </select>
      {a.kind === "command" && <CommonCommandPicker a={a} onChange={onChange} />}
      {def.params.map((p) => (
        <label key={p.key} className="logic-param" title={p.label}>
          {(p.type === "number" || p.type === "bool") && <span className="muted small">{p.label}</span>}
          {p.type === "text" && (
            <input
              type="text"
              value={String(a.params[p.key] ?? "")}
              placeholder={p.placeholder}
              style={{ width: p.width }}
              onChange={(e) => setParam(p.key, e.target.value)}
            />
          )}
          {p.type === "number" && <NumField value={Number(a.params[p.key] ?? 0)} onChange={(n) => setParam(p.key, n)} width={p.width ?? 60} />}
          {(p.type === "select" || p.type === "screen") && (
            <select
              value={p.type === "screen" ? currentScreenId(String(a.params[p.key] ?? "")) : String(a.params[p.key] ?? "")}
              onChange={(e) => setParam(p.key, e.target.value)}
            >
              {optionsOf(p).map((o) => (
                <option key={o.value} value={o.value}>
                  {o.label}
                </option>
              ))}
            </select>
          )}
          {p.type === "mode" && <ChoiceSelect value={a.params[p.key] ?? ""} choices={env.modes} onChange={(v) => setParam(p.key, v)} />}
          {p.type === "bool" && <input type="checkbox" checked={!!a.params[p.key]} onChange={(e) => setParam(p.key, e.target.checked)} />}
          {p.type === "switch" &&
            (switches.length ? (
              <select value={String(a.params[p.key] ?? "")} onChange={(e) => setParam(p.key, e.target.value)}>
                {!switches.some((s) => s.id === a.params[p.key]) && <option value="">{t`Choose a switch…`}</option>}
                {switches.map((s) => (
                  <option key={s.id} value={s.id}>
                    {s.name || t`(unnamed)`}
                  </option>
                ))}
              </select>
            ) : (
              <span className="muted small">
                <Trans>Add a switch first (SETTINGS › Buttons &amp; Switches)</Trans>
              </span>
            ))}
        </label>
      ))}
      <span className="logic-spacer" />
      {props.forControl ? null : def.whileActive ? (
        <span className="muted small logic-when">
          <Trans>while active</Trans>
        </span>
      ) : (
        <select className="logic-when" value={a.when} onChange={(e) => onChange({ ...a, when: e.target.value as Action["when"] })}>
          <option value="start">{t`when it becomes active`}</option>
          <option value="end">{t`when it stops`}</option>
        </select>
      )}
      {!props.forControl &&
        def.vehicle &&
        !def.neverAsk &&
        // Set for the whole function ("Prompt for confirmation" at the top); shown per action.
        (asksFirst({ confirm: props.confirm }, a) ? (
          <span
            className="logic-ask-first"
            title={def.alwaysAsk ? t`Arming and disarming always ask first` : t`Asks Send / Don't send first (Prompt for confirmation is on)`}
          >
            <Trans>asks first</Trans>
          </span>
        ) : (
          <span className="logic-ask-first off" title={t`Sent straight away (Prompt for confirmation is off for this function)`}>
            <Trans>sent without asking</Trans>
          </span>
        ))}
      <button className="logic-remove" title={t`Remove this action`} onClick={props.onRemove}>
        ✕
      </button>
    </div>
  );
}

// ------------------------------------------------------------------ small inputs

/** Plain number input that commits on Enter / leaving the field (keeps half-typed text). */
function NumField({ value, onChange, width }: { value: number; onChange: (n: number) => void; width?: number }) {
  const [draft, setDraft] = useState<string | null>(null);
  const commit = () => {
    if (draft === null) return;
    const n = Number(draft.trim().replace(",", "."));
    if (draft.trim() !== "" && Number.isFinite(n)) onChange(n);
    setDraft(null);
  };
  return (
    <input
      type="text"
      inputMode="decimal"
      className="num"
      style={{ width }}
      value={draft ?? String(value)}
      onFocus={() => setDraft(String(value))}
      onChange={(e) => setDraft(e.target.value)}
      onBlur={commit}
      onKeyDown={(e) => {
        if (e.key === "Enter") (e.target as HTMLInputElement).blur();
        if (e.key === "Escape") {
          setDraft(null);
          (e.target as HTMLInputElement).blur();
        }
      }}
    />
  );
}
