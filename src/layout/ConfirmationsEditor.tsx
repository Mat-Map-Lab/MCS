// LAYOUT > Confirmations (and the Actions tab page): how each risky button asks before it runs.
// Each row: the style, the hold time for "Click, then hold", and a "Try it" button that behaves
// exactly like the real one (without doing anything). The user's own buttons / switches (CONFIG >
// Buttons & Switches) have rows too: their style is saved with them (in Rust, with the logic
// functions), so it travels with them in exports and the "Logic functions" profile part.
import { useState } from "react";
import { useSetting } from "../core/settings";
import { useStore } from "../core/store";
import { controlsStore, saveControls } from "../logic/engine";
import { ACTION_BY_KIND, type LogicControl } from "../logic/model";
import { MAIN, getPresetGrid, usePresets } from "../panels/actions/actionsGrid";
import { ConfirmButton } from "../shell/ConfirmButton";
import {
  CONFIRMABLE, type ConfirmMode, type ConfirmStyle, type ConfirmableDef, MODE_LABEL, getConfirmStyle, resetConfirmStyles, setConfirmStyle,
} from "../shell/confirmStyles";

const HOLD_CHOICES = [0.5, 1, 1.5, 2, 3, 4, 5, 6, 8, 10];
const MODE_HINT: Record<ConfirmMode, string> = {
  double: "Click, then click again within 3 s",
  hold: "Click, then press and hold for the set time (letting go cancels); a double click can't trigger it",
  dialog: "A window asks: Confirm or Cancel",
  none: "Runs on the first click",
};
/** A user's button / switch when new, and its "Default". */
const CONTROL_DEFAULT: ConfirmStyle = { mode: "double", holdMs: 3000 };
const CONTROLS_GROUP = "Your buttons & switches";

/** The style and, for "Click, then hold", the hold time: two cells of a confirmation row (also on
 *  CONFIG > Buttons & Switches). */
export function ConfirmStyleFields({ style: s, onChange }: { style: ConfirmStyle; onChange: (s: ConfirmStyle) => void }) {
  return (
    <>
      <select value={s.mode} title={MODE_HINT[s.mode]} aria-label="Confirmation" onChange={(e) => onChange({ ...s, mode: e.target.value as ConfirmMode })}>
        {(Object.keys(MODE_LABEL) as ConfirmMode[]).map((m) => (
          <option key={m} value={m} title={MODE_HINT[m]}>{MODE_LABEL[m]}</option>
        ))}
      </select>
      {s.mode === "hold" ? (
        <select value={s.holdMs / 1000} title="How long to hold" aria-label="Hold time" onChange={(e) => onChange({ ...s, holdMs: Number(e.target.value) * 1000 })}>
          {/* A time saved outside the list (a hand-edited file) still shows. */}
          {[...new Set([...HOLD_CHOICES, s.holdMs / 1000])].sort((a, b) => a - b).map((n) => (
            <option key={n} value={n}>{n} s</option>
          ))}
        </select>
      ) : (
        <span className={`confirm-row-note small ${s.mode === "none" ? "warn" : "muted"}`}>{s.mode === "none" ? "No safety check" : ""}</span>
      )}
    </>
  );
}

function ConfirmRow(props: {
  label: string;
  hint?: string;
  style: ConfirmStyle;
  def: ConfirmStyle;
  sample: ConfirmableDef["sample"];
  onChange: (s: ConfirmStyle) => void;
}) {
  const { style: s, def } = props;
  const [tried, setTried] = useState(false);
  const isDefault = s.mode === def.mode && (s.mode !== "hold" || s.holdMs === def.holdMs);
  return (
    <div className="confirm-row">
      <span className="confirm-row-label" title={props.hint}>
        {props.label}
        {props.hint && <span className="muted small">{props.hint}</span>}
      </span>
      <ConfirmStyleFields style={s} onChange={props.onChange} />
      <span className="confirm-try">
        {/* The real button's look and question; "✓" appears beside it, so it never changes size. */}
        <ConfirmButton
          label={props.sample.label}
          confirmLabel={props.sample.confirmLabel}
          styleOverride={s}
          className={props.sample.className}
          title="Try this confirmation (does nothing)"
          onConfirm={() => {
            setTried(true);
            setTimeout(() => setTried(false), 1500);
          }}
        />
        <span className={`confirm-tried ${tried ? "shown" : ""}`} aria-live="polite">✓</span>
      </span>
      <button className="confirm-reset" disabled={isDefault} title={`Back to the default: ${MODE_LABEL[def.mode]}`} onClick={() => props.onChange(def)}>
        Default
      </button>
    </div>
  );
}

/** The confirmation rows for some buttons (all when `where` is not given), grouped by place. On
 *  the Actions tab page: the user's buttons / switches that are on the tab (any preset). */
export function ConfirmTable({ where }: { where?: ConfirmableDef["where"] }) {
  useSetting("confirm.styles.v1", {}); // re-render on change
  const defs = CONFIRMABLE.filter((d) => !where || d.where === where);
  const groups = [...new Set(defs.map((d) => d.where))];
  return (
    <div className="confirm-table">
      <div className="confirm-row confirm-head">
        <span>Button</span>
        <span>Confirmation</span>
        <span>Hold</span>
        <span title="The button as it looks in MCS: try its confirmation here (it does nothing)">Try it</span>
        <span />
      </div>
      {groups.map((g) => (
        <div key={g} className="confirm-group">
          {!where && <div className="confirm-group-title">{g}</div>}
          {defs.filter((d) => d.where === g).map((d) => (
            <ConfirmRow key={d.id} label={d.label} hint={d.hint} style={getConfirmStyle(d.id)} def={d.def} sample={d.sample} onChange={(s) => setConfirmStyle(d.id, s)} />
          ))}
        </div>
      ))}
      {(!where || where === "Actions tab") && <ControlRows onActionsTab={where === "Actions tab"} />}
    </div>
  );
}

/** Rows for the user's buttons / switches. */
function ControlRows({ onActionsTab }: { onActionsTab: boolean }) {
  const controls = useStore(controlsStore);
  const presets = usePresets();
  const onTab = (c: LogicControl) => [MAIN, ...presets.presets.map((p) => p.id)].some((id) => getPresetGrid(id, presets).tiles.some((t) => t.control === c.id));
  const shown = onActionsTab ? controls.filter(onTab) : controls;
  if (!shown.length) return null;
  const update = (c: LogicControl, s: ConfirmStyle) =>
    saveControls(controlsStore.get().map((x) => (x.id === c.id ? { ...x, confirm: s.mode, holdMs: s.holdMs } : x)));
  return (
    <div className="confirm-group">
      <div className="confirm-group-title">{CONTROLS_GROUP}</div>
      {shown.map((c) => {
        const sendsSomething = [...c.actions, ...c.offActions].some((a) => ACTION_BY_KIND.get(a.kind)?.vehicle);
        const name = c.name || "(unnamed)";
        return (
          <ConfirmRow
            key={c.id}
            label={`${name}${c.type === "switch" ? " (switch)" : ""}`}
            hint={sendsSomething ? "Asks only when it sends something to the vehicle" : "Sends nothing to the vehicle yet, so it doesn't ask"}
            style={{ mode: c.confirm, holdMs: c.holdMs }}
            def={CONTROL_DEFAULT}
            sample={{ label: name, confirmLabel: c.type === "button" ? `${name}?` : "Turn on?" }}
            onChange={(s) => update(c, s)}
          />
        );
      })}
    </div>
  );
}

/** LAYOUT > Confirmations: every button that asks. */
export function ConfirmationsEditor() {
  return (
    <div className="layout-page">
      <div className="layout-page-head">
        <h2>Confirmations</h2>
        <button onClick={resetConfirmStyles} title="Every MCS button back to its default (your own buttons and switches keep theirs)">All to defaults</button>
      </div>
      <p className="muted small layout-page-intro">
        How each risky button asks before it acts. <b>Click twice</b>: click, then click again within 3 s.{" "}
        <b>Click, then hold</b>: click, then press and hold for the set time; letting go early cancels, so a double
        click or a faulty mouse button can't trigger it. <b>Confirm window</b>: a window asks Confirm or Cancel.{" "}
        <b>No confirmation</b>: runs on the first click. Your own buttons and switches (CONFIG › Buttons &amp; Switches)
        are at the end; theirs is saved with them.
      </p>
      <ConfirmTable />
    </div>
  );
}
