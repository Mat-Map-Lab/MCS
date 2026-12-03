// LAYOUT > Confirmations (and the Actions tab page): how each risky button asks before it runs.
// Each row: the style, the hold time for "Click, then hold", and a "Try it" button that behaves
// exactly like the real one (without doing anything).
import { useState } from "react";
import { useSetting } from "../core/settings";
import { ConfirmButton } from "../shell/ConfirmButton";
import {
  CONFIRMABLE, type ConfirmMode, type ConfirmableDef, MODE_LABEL, getConfirmStyle, resetConfirmStyles, setConfirmStyle,
} from "../shell/confirmStyles";

const HOLD_CHOICES = [0.5, 1, 1.5, 2, 3, 4, 5, 6, 8, 10];
const MODE_HINT: Record<ConfirmMode, string> = {
  double: "Click, then click again within 3 s",
  hold: "Click, then press and hold for the set time (letting go cancels); a double click can't trigger it",
  dialog: "A window asks: Confirm or Cancel",
  none: "Runs on the first click",
};

/** The confirmation rows for some buttons (all when `where` is not given), grouped by place. */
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
            <ConfirmRow key={d.id} def={d} />
          ))}
        </div>
      ))}
    </div>
  );
}

function ConfirmRow({ def }: { def: ConfirmableDef }) {
  const s = getConfirmStyle(def.id);
  const [tried, setTried] = useState(false);
  const isDefault = s.mode === def.def.mode && (s.mode !== "hold" || s.holdMs === def.def.holdMs);
  return (
    <div className="confirm-row">
      <span className="confirm-row-label" title={def.hint}>
        {def.label}
        {def.hint && <span className="muted small">{def.hint}</span>}
      </span>
      <select value={s.mode} title={MODE_HINT[s.mode]} onChange={(e) => setConfirmStyle(def.id, { ...s, mode: e.target.value as ConfirmMode })}>
        {(Object.keys(MODE_LABEL) as ConfirmMode[]).map((m) => (
          <option key={m} value={m} title={MODE_HINT[m]}>{MODE_LABEL[m]}</option>
        ))}
      </select>
      {s.mode === "hold" ? (
        <select value={s.holdMs / 1000} title="How long to hold" onChange={(e) => setConfirmStyle(def.id, { ...s, holdMs: Number(e.target.value) * 1000 })}>
          {HOLD_CHOICES.map((n) => (
            <option key={n} value={n}>{n} s</option>
          ))}
        </select>
      ) : (
        <span className={`confirm-row-note small ${s.mode === "none" ? "warn" : "muted"}`}>{s.mode === "none" ? "No safety check" : ""}</span>
      )}
      <span className="confirm-try">
        {/* The real button's look and question; "✓" appears beside it, so it never changes size. */}
        <ConfirmButton
          label={def.sample.label}
          confirmLabel={def.sample.confirmLabel}
          styleOverride={s}
          className={def.sample.className}
          title="Try this confirmation (does nothing)"
          onConfirm={() => {
            setTried(true);
            setTimeout(() => setTried(false), 1500);
          }}
        />
        <span className={`confirm-tried ${tried ? "shown" : ""}`} aria-live="polite">✓</span>
      </span>
      <button className="confirm-reset" disabled={isDefault} title={`Back to the default: ${MODE_LABEL[def.def.mode]}`} onClick={() => setConfirmStyle(def.id, def.def)}>
        Default
      </button>
    </div>
  );
}

/** LAYOUT > Confirmations: every button that asks. */
export function ConfirmationsEditor() {
  return (
    <div className="layout-page">
      <div className="layout-page-head">
        <h2>Confirmations</h2>
        <button onClick={resetConfirmStyles} title="Every button back to its default">All to defaults</button>
      </div>
      <p className="muted small layout-page-intro">
        How each risky button asks before it acts. <b>Click twice</b>: click, then click again within 3 s.{" "}
        <b>Click, then hold</b>: click, then press and hold for the set time; letting go early cancels, so a double
        click or a faulty mouse button can't trigger it. <b>Confirm window</b>: a window asks Confirm or Cancel.{" "}
        <b>No confirmation</b>: runs on the first click.
      </p>
      <ConfirmTable />
    </div>
  );
}
