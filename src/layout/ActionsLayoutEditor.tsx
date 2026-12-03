// LAYOUT > Actions tab: the order of the tab's sections, which are shown, and how its risky
// buttons ask for confirmation.
import { DEFAULT_ORDER, SECTION_HINTS, SECTION_TITLES, useActionsLayout } from "../panels/actions/actionsLayout";
import { ConfirmTable } from "./ConfirmationsEditor";

export function ActionsLayoutEditor() {
  const layout = useActionsLayout();
  const changed = layout.hidden.size > 0 || layout.order.some((id, i) => id !== DEFAULT_ORDER[i]);
  return (
    <div className="layout-page">
      <div className="layout-page-head">
        <h2>Actions tab</h2>
        <button disabled={!changed} onClick={layout.reset} title="Default order, every section shown">
          Default layout
        </button>
      </div>
      <p className="muted small layout-page-intro">
        The sections of the Actions tab, top to bottom. Untick a section to hide it. (The ▲ ▼ in the corner of each
        section on the tab move it too.)
      </p>
      <div className="actions-sections">
        {layout.order.map((id, i) => (
          <div key={id} className={`actions-section-row ${layout.hidden.has(id) ? "hidden-section" : ""}`}>
            <span className="actions-section-move">
              <button disabled={i === 0} onClick={() => layout.move(id, -1)} title="Move up">▲</button>
              <button disabled={i === layout.order.length - 1} onClick={() => layout.move(id, 1)} title="Move down">▼</button>
            </span>
            <label className="actions-section-label">
              <input type="checkbox" checked={!layout.hidden.has(id)} onChange={(e) => layout.setHidden(id, !e.target.checked)} />
              <span>
                <b>{SECTION_TITLES[id]}</b>
                <span className="muted small">{SECTION_HINTS[id]}</span>
              </span>
            </label>
          </div>
        ))}
      </div>

      <h3 className="layout-page-sub">Confirmations</h3>
      <p className="muted small layout-page-intro">
        How the tab's risky buttons ask before acting. Every button in MCS that asks is on LAYOUT › Confirmations.
      </p>
      <ConfirmTable where="Actions tab" />
    </div>
  );
}
