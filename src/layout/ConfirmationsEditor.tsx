// LAYOUT > Confirmations (and the Actions tab page): how each risky button asks before it runs.
// Each row: the style, the hold time for "Click, then hold", and a "Try it" button that behaves
// exactly like the real one (without doing anything). The user's own buttons / switches (SYSTEM >
// Buttons & Switches) have rows too: their style is saved with them (in Rust, with the logic
// functions), so it travels with them in exports and the "Logic functions" profile part.
import { useState } from "react";
import { t } from "@lingui/core/macro";
import { Trans } from "@lingui/react/macro";
import { useSetting } from "../core/settings";
import { useStore } from "../core/store";
import { controlsStore, saveControls } from "../logic/engine";
import { ACTION_BY_KIND, type LogicControl } from "../logic/model";
import { MAIN, getPresetGrid, usePresets } from "../panels/actions/actionsGrid";
import { buttonColor } from "../shell/buttonColor";
import { ConfirmButton } from "../shell/ConfirmButton";
import {
  CONFIRMABLE,
  type ConfirmMode,
  type ConfirmStyle,
  type ConfirmableDef,
  MODE_LABEL,
  allowsArmed,
  getConfirmStyle,
  offersOnlyArmed,
  resetConfirmStyles,
  sameStyle,
  setConfirmStyle,
  whereLabel,
} from "../shell/confirmStyles";
import "./confirmations.css";
import "./layoutPage.css";

const HOLD_CHOICES = [0.5, 1, 1.5, 2, 3, 4, 5, 6, 8, 10];
// Getters: read when shown, in the language of the moment.
const MODE_HINT: Record<ConfirmMode, string> = {
  get double() {
    return t`Click, then click again within 3 s`;
  },
  get hold() {
    return t`Click, then press and hold for the set time (letting go cancels); a double click can't trigger it`;
  },
  get dialog() {
    return t`A window asks: Confirm or Cancel`;
  },
  get none() {
    return t`Runs on the first click`;
  },
};
/** A user's button / switch when new, and its "Default". */
const CONTROL_DEFAULT: ConfirmStyle = { mode: "double", holdMs: 3000 };

/** The style and, for "Click, then hold", the hold time: two cells of a confirmation row (also on
 *  SYSTEM > Buttons & Switches). */
export function ConfirmStyleFields({ style: s, onChange }: { style: ConfirmStyle; onChange: (s: ConfirmStyle) => void }) {
  return (
    <>
      <select value={s.mode} title={MODE_HINT[s.mode]} aria-label={t`Confirmation`} onChange={(e) => onChange({ ...s, mode: e.target.value as ConfirmMode })}>
        {(Object.keys(MODE_LABEL) as ConfirmMode[]).map((m) => (
          <option key={m} value={m} title={MODE_HINT[m]}>
            {MODE_LABEL[m]}
          </option>
        ))}
      </select>
      {s.mode === "hold" ? (
        <select
          value={s.holdMs / 1000}
          title={t`How long to hold`}
          aria-label={t`Hold time`}
          onChange={(e) => onChange({ ...s, holdMs: Number(e.target.value) * 1000 })}
        >
          {/* A time saved outside the list (a hand-edited file) still shows. */}
          {[...new Set([...HOLD_CHOICES, s.holdMs / 1000])]
            .sort((a, b) => a - b)
            .map((n) => (
              <option key={n} value={n}>
                {n} s
              </option>
            ))}
        </select>
      ) : (
        <span className={`confirm-row-note small ${s.mode === "none" ? "warn" : "muted"}`}>{s.mode === "none" ? t`No safety check` : ""}</span>
      )}
    </>
  );
}

const allowArmedHint = () => t`Allow while armed: unchecked, the button works only while the vehicle is disarmed`;

/** The "Allow while armed" cell of a confirmation row (also on SYSTEM > Buttons & Switches). */
export function AllowArmedField(props: { style: ConfirmStyle; onChange: (s: ConfirmStyle) => void; withText?: boolean }) {
  const { style: s, onChange } = props;
  return (
    <label className="confirm-allow-armed" title={allowArmedHint()}>
      <input type="checkbox" aria-label={t`Allow while armed`} checked={allowsArmed(s)} onChange={(e) => onChange({ ...s, allowArmed: e.target.checked })} />
      {props.withText && (
        <span className="small">
          <Trans>Allow while armed</Trans>
        </span>
      )}
    </label>
  );
}

const onlyArmedHint = () => t`Ask only while armed: checked, the button asks only while a vehicle is armed and runs on the first click while disarmed`;

/** The "Ask only while armed" cell of a confirmation row (buttons that offer it). */
function OnlyArmedField({ style: s, onChange }: { style: ConfirmStyle; onChange: (s: ConfirmStyle) => void }) {
  return (
    <label className="confirm-allow-armed" title={onlyArmedHint()}>
      <input type="checkbox" aria-label={t`Ask only while armed`} checked={!!s.onlyArmed} onChange={(e) => onChange({ ...s, onlyArmed: e.target.checked })} />
    </label>
  );
}

function ConfirmRow(props: {
  label: string;
  hint?: string;
  /** Always allowed while armed, no choice (Arm, Disarm, DISCONNECT). */
  alwaysAllowArmed?: boolean;
  style: ConfirmStyle;
  def: ConfirmStyle;
  sample: ConfirmableDef["sample"];
  onChange: (s: ConfirmStyle) => void;
}) {
  const { style: s, def } = props;
  const [tried, setTried] = useState(false);
  const isDefault = sameStyle(s, def);
  const color = buttonColor(props.sample.color);
  const defaultMode = MODE_LABEL[def.mode];
  return (
    <div className="confirm-row">
      <span className="confirm-row-label" title={props.hint}>
        {props.label}
        {props.hint && <span className="muted small">{props.hint}</span>}
      </span>
      <ConfirmStyleFields style={s} onChange={props.onChange} />
      {props.alwaysAllowArmed ? <span /> : <AllowArmedField style={s} onChange={props.onChange} />}
      {offersOnlyArmed(def) ? <OnlyArmedField style={s} onChange={props.onChange} /> : <span />}
      <span className="confirm-try">
        {/* The real button's look and question; "✓" appears beside it, so it never changes size. */}
        <ConfirmButton
          label={props.sample.label}
          confirmLabel={props.sample.confirmLabel}
          styleOverride={{ ...s, allowArmed: true, onlyArmed: false }}
          className={`${props.sample.className ?? ""} ${color.className}`}
          style={color.style}
          title={t`Try this confirmation (does nothing)`}
          onConfirm={() => {
            setTried(true);
            setTimeout(() => setTried(false), 1500);
          }}
        />
        <span className={`confirm-tried ${tried ? "shown" : ""}`} aria-live="polite">
          ✓
        </span>
      </span>
      <button className="confirm-reset" disabled={isDefault} title={t`Back to the default: ${defaultMode}`} onClick={() => props.onChange(def)}>
        <Trans context="button: back to the default">Default</Trans>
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
        <span>
          <Trans>Button</Trans>
        </span>
        <span>
          <Trans>Confirmation</Trans>
        </span>
        <span>
          <Trans context="hold time">Hold</Trans>
        </span>
        <span title={allowArmedHint()}>
          <Trans>Allow while armed</Trans>
        </span>
        {/* The Actions tab page has no button that offers it. */}
        {defs.some((d) => offersOnlyArmed(d.def)) ? (
          <span title={onlyArmedHint()}>
            <Trans>Ask only while armed</Trans>
          </span>
        ) : (
          <span />
        )}
        <span title={t`The button as it looks in MCS: try its confirmation here (it does nothing)`}>
          <Trans>Try it</Trans>
        </span>
        <span />
      </div>
      {groups.map((g) => (
        <div key={g} className="confirm-group">
          {!where && <div className="confirm-group-title">{whereLabel(g)}</div>}
          {defs
            .filter((d) => d.where === g)
            .map((d) => (
              <ConfirmRow
                key={d.id}
                label={d.label}
                hint={d.hint}
                alwaysAllowArmed={d.alwaysAllowArmed}
                style={getConfirmStyle(d.id)}
                def={d.def}
                sample={d.sample}
                onChange={(s) => setConfirmStyle(d.id, s)}
              />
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
  const onTab = (c: LogicControl) =>
    [MAIN, ...presets.presets.map((p) => p.id)].some((id) => getPresetGrid(id, presets).tiles.some((tile) => tile.control === c.id));
  const shown = onActionsTab ? controls.filter(onTab) : controls;
  if (!shown.length) return null;
  const update = (c: LogicControl, s: ConfirmStyle) =>
    saveControls(controlsStore.get().map((x) => (x.id === c.id ? { ...x, confirm: s.mode, holdMs: s.holdMs, allowArmed: allowsArmed(s) } : x)));
  return (
    <div className="confirm-group">
      <div className="confirm-group-title">
        <Trans>Your buttons & switches</Trans>
      </div>
      {shown.map((c) => {
        const sendsSomething = [...c.actions, ...c.offActions].some((a) => ACTION_BY_KIND.get(a.kind)?.vehicle);
        const name = c.name || t`(unnamed)`;
        return (
          <ConfirmRow
            key={c.id}
            label={c.type === "switch" ? t`${name} (switch)` : name}
            hint={sendsSomething ? t`Asks only when it sends something to the vehicle` : t`Sends nothing to the vehicle yet, so it doesn't ask`}
            style={{ mode: c.confirm, holdMs: c.holdMs, allowArmed: c.allowArmed }}
            def={CONTROL_DEFAULT}
            sample={{ label: name, confirmLabel: c.type === "button" ? t`${name}?` : t`Turn on?` }}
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
        <h2>
          <Trans>Confirmations</Trans>
        </h2>
        <button onClick={resetConfirmStyles} title={t`Every MCS button back to its default (your own buttons and switches keep theirs)`}>
          <Trans>All to defaults</Trans>
        </button>
      </div>
      <p className="muted small layout-page-intro">
        <Trans>
          How each risky button asks before it acts. <b>Click twice</b>: click, then click again within 3 s. <b>Click, then hold</b>: click, then press and hold
          for the set time; letting go early cancels, so a double click or a faulty mouse button can't trigger it. <b>Confirm window</b>: a window asks Confirm
          or Cancel. <b>No confirmation</b>: runs on the first click. <b>Allow while armed</b>: unchecked buttons work only while the vehicle is disarmed.{" "}
          <b>Ask only while armed</b> (DISCONNECT): checked, it runs on the first click while disarmed. Your own buttons and switches (SETTINGS › Buttons &amp;
          Switches) are at the end; theirs is saved with them.
        </Trans>
      </p>
      <ConfirmTable />
    </div>
  );
}
