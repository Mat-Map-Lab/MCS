// SYSTEM > Buttons & Switches: the user's own buttons and switches and what they do. A button runs
// its actions when pressed; a switch has actions for turning on and for turning off. They are
// pressed in the Logic Controls tab and on the Actions tab (from the button bank, LAYOUT > Actions
// tab), ask first in the style chosen here when they send something to the vehicle, and show the
// vehicle's answer. Logic functions can watch them too. Stored with the logic functions, in Rust.
import { useState } from "react";
import { useSetting } from "../core/settings";
import { useStore } from "../core/store";
import { ControlButton } from "../logic/ControlButton";
import { controlsStore, rulesStore, saveControls, saveRules } from "../logic/engine";
import { type Action, type ActionKind, type LogicControl, defaultAction, newControl } from "../logic/model";
import { presetsWithControl, removeControlTiles } from "../panels/actions/actionsGrid";
import { AllowArmedField, ConfirmStyleFields } from "../layout/ConfirmationsEditor";
import { ButtonColorField } from "../shell/ColorPicker";
import { ConfirmButton } from "../shell/ConfirmButton";
import { openSystemPage } from "../shell/navigation";
import { ActionOptions, ActionRow, useChoiceEnv } from "./LogicFunctions";
import "./logic.css";
import "./system.css";

const act = (kind: ActionKind, params: Action["params"] = {}): Action => {
  const a = defaultAction(kind);
  return { ...a, params: { ...a.params, ...params } };
};

/** Ready-made controls to start from. */
const TEMPLATES: { title: string; make: () => LogicControl }[] = [
  {
    title: "Reboot autopilot",
    make: () => ({ ...newControl("button", "Reboot autopilot"), confirm: "hold", actions: [act("command", { command: 246, p1: 1 })] }),
  },
  { title: "Flight mode button", make: () => ({ ...newControl("button", "Loiter"), actions: [act("setMode", { mode: "Loiter" })] }) },
  { title: "Go to a waypoint", make: () => ({ ...newControl("button", "Go to WP 1"), actions: [act("gotoWp", { seq: 1 })] }) },
  { title: "Take a picture", make: () => ({ ...newControl("button", "Camera"), confirm: "none", actions: [act("command", { command: 203, p5: 1 })] }) },
  {
    title: "Relay switch",
    make: () => ({
      ...newControl("switch", "Lights"),
      confirm: "none",
      actions: [act("setRelay", { relay: 0, state: "on" })],
      offActions: [act("setRelay", { relay: 0, state: "off" })],
    }),
  },
];

export function ButtonsSwitches() {
  const controls = useStore(controlsStore);
  const [selId, setSelId] = useSetting<string | null>("controls.selected", null);
  const [showTemplates, setShowTemplates] = useState(false);
  const sel = controls.find((c) => c.id === selId) ?? controls[0] ?? null;

  const add = (c: LogicControl) => {
    saveControls([...controlsStore.get(), c]);
    setSelId(c.id);
    setShowTemplates(false);
  };
  const addNew = (type: LogicControl["type"]) => {
    const n = controls.filter((c) => c.type === type).length + 1;
    add(newControl(type, `${type === "button" ? "Button" : "Switch"} ${n}`));
  };
  const update = (c: LogicControl) => saveControls(controlsStore.get().map((x) => (x.id === c.id ? c : x)));
  const remove = (c: LogicControl) => {
    const rest = controlsStore.get().filter((x) => x.id !== c.id);
    saveControls(rest);
    // Conditions on it could never be true again, and the Actions tab can't show it: drop them.
    saveRules(rulesStore.get().map((r) => ({ ...r, conditions: r.conditions.filter((x) => x.input !== `ctrl:${c.id}`) })));
    removeControlTiles(c.id);
    setSelId(rest[0]?.id ?? null);
  };

  return (
    <div className="logic-page">
      <aside className="logic-list">
        <div className="logic-list-head">
          <h2>Buttons &amp; Switches</h2>
        </div>
        {controls.map((c) => (
          <button key={c.id} className={`logic-list-item ${sel?.id === c.id ? "selected" : ""}`} onClick={() => setSelId(c.id)}>
            <span className={`logic-control-kind ${c.type}`} title={c.type === "button" ? "Button" : "Switch"}>
              {c.type === "button" ? "▣" : "◉"}
            </span>
            <span className="logic-list-name">{c.name || "(unnamed)"}</span>
          </button>
        ))}
        <div className="logic-list-buttons">
          <button className="primary" onClick={() => addNew("button")} title="Runs its actions each time it is pressed">
            ＋ Button
          </button>
          <button onClick={() => addNew("switch")} title="Stays on or off: actions for turning on, and for turning off">
            ＋ Switch
          </button>
          <button onClick={() => setShowTemplates(!showTemplates)} className={showTemplates ? "active" : ""}>
            Examples…
          </button>
        </div>
        {showTemplates && (
          <div className="logic-examples">
            {TEMPLATES.map((t) => (
              <button key={t.title} className="logic-example" onClick={() => add(t.make())}>
                <b>{t.title}</b>
              </button>
            ))}
          </div>
        )}
      </aside>
      <section className="logic-editor">
        {sel ? (
          <ControlEditor key={sel.id} control={sel} onChange={update} onDelete={() => remove(sel)} />
        ) : (
          <div className="logic-intro">
            <h3>Your own buttons and switches</h3>
            <p className="muted">
              A button can change the flight mode, go to a waypoint, set a servo or relay, change a parameter, reboot the autopilot or send any MAVLink command.
              A switch does one thing when turned on and another when turned off. Press them in the Logic Controls tab, or put them on the Actions tab (SETTINGS
              › Actions tab, button bank).
            </p>
            <button className="primary" onClick={() => setShowTemplates(true)}>
              Start from an example…
            </button>
          </div>
        )}
      </section>
    </div>
  );
}

function ControlEditor({ control: c, onChange, onDelete }: { control: LogicControl; onChange: (c: LogicControl) => void; onDelete: () => void }) {
  const env = useChoiceEnv();
  const rules = useStore(rulesStore);
  const watchers = rules.filter((r) => r.conditions.some((x) => x.input === `ctrl:${c.id}`));
  const presets = presetsWithControl(c.id);
  const isSwitch = c.type === "switch";
  return (
    <div className="logic-rule ctl-editor">
      <div className="logic-rule-head">
        <span className={`logic-control-kind ${c.type}`}>{isSwitch ? "◉" : "▣"}</span>
        <input
          className="logic-name"
          value={c.name}
          placeholder="Name"
          maxLength={40}
          spellCheck={false}
          onChange={(e) => onChange({ ...c, name: e.target.value })}
        />
        <span className="muted">{isSwitch ? "Switch" : "Button"}</span>
        <span className="logic-spacer" />
        <ConfirmButton
          confirmId="delete"
          label="Delete"
          confirmLabel="Delete it?"
          onConfirm={onDelete}
          title={`Delete this ${isSwitch ? "switch" : "button"}`}
        />
      </div>

      <div className="ctl-row">
        <span>Ask first</span>
        <ConfirmStyleFields style={{ mode: c.confirm, holdMs: c.holdMs }} onChange={(s) => onChange({ ...c, confirm: s.mode, holdMs: s.holdMs })} />
        <span className="muted small">only when it sends something to the vehicle (also on SETTINGS › Confirmations)</span>
        <AllowArmedField
          withText
          style={{ mode: c.confirm, holdMs: c.holdMs, allowArmed: c.allowArmed }}
          onChange={(s) => onChange({ ...c, allowArmed: s.allowArmed !== false })}
        />
      </div>

      <ButtonColorField value={c.color} onChange={(color) => onChange({ ...c, color })} />

      <ActionList title={isSwitch ? "When turned on" : "When pressed"} actions={c.actions} env={env} onChange={(actions) => onChange({ ...c, actions })} />
      {isSwitch && <ActionList title="When turned off" actions={c.offActions} env={env} onChange={(offActions) => onChange({ ...c, offActions })} />}
      {isSwitch && (
        <label className="ctl-row ctl-revert">
          <input type="checkbox" checked={c.revertOnRefusal} onChange={(e) => onChange({ ...c, revertOnRefusal: e.target.checked })} />
          <span>
            Go back if the vehicle refuses
            <span className="muted small ctl-revert-hint">
              When enabled, this switch reverts to off if the flight controller refuses (or doesn't answer) what turning it on sends, and back to on if it
              refuses turning off. When disabled, it stays where you put it; the refusal still shows on it.
            </span>
          </span>
        </label>
      )}
      <p className="muted small">
        Actions run in order, each waiting up to 1.5 s for the vehicle's answer (shown on the {isSwitch ? "switch" : "button"} and in the Messages tab), sent to
        the vehicle selected in the connection bar.
      </p>

      <h4 className="ctl-sub">Use it</h4>
      <div className="ctl-try">
        <ControlButton control={c} className="ctl-try-button" />
        <span className="muted small">This is the real {isSwitch ? "switch" : "button"}: it sends to the vehicle.</span>
      </div>

      <h4 className="ctl-sub">Where it is</h4>
      <ul className="ctl-where muted small">
        <li>The Logic Controls tab (on FLIGHT: right-click a tab bar, Config column).</li>
        <li>{presets.length ? `The Actions tab: ${presets.join(", ")}.` : "Not on the Actions tab: add it from the button bank on SETTINGS › Actions tab."}</li>
        <li>
          {watchers.length ? (
            <>Watched by {watchers.map((r) => `"${r.name}"`).join(", ")}.</>
          ) : (
            <>No logic function watches it (a function can: "{c.name}" is one of its conditions).</>
          )}{" "}
          <button className="ctl-where-link" onClick={() => openSystemPage("logic")}>
            Logic Functions…
          </button>
        </li>
      </ul>
    </div>
  );
}

function ActionList(props: { title: string; actions: Action[]; env: ReturnType<typeof useChoiceEnv>; onChange: (a: Action[]) => void }) {
  const { actions, onChange } = props;
  return (
    <>
      <h4 className="logic-section">{props.title}</h4>
      <div className="logic-actions">
        {actions.map((a, i) => (
          <ActionRow
            key={a.id}
            a={a}
            env={props.env}
            confirm={false}
            forControl
            onChange={(x) => onChange(actions.map((y, j) => (j === i ? x : y)))}
            onRemove={() => onChange(actions.filter((_, j) => j !== i))}
          />
        ))}
        {actions.length === 0 && (
          <div className="muted small logic-empty">
            Nothing yet{props.title === "When pressed" ? " (a logic function can still watch it)" : ""}: add an action below.
          </div>
        )}
        <select className="logic-add" value="" onChange={(e) => e.target.value && onChange([...actions, defaultAction(e.target.value as ActionKind)])}>
          <option value="">＋ Add an action…</option>
          <ActionOptions forControl />
        </select>
      </div>
    </>
  );
}
