// Small settings popover in the top bar: units, the current screen's layout, the full UI reset and
// Report an issue and About MCS (their dialogs stay open after the menu closes).
import { lazy, Suspense, useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { useStore } from "../core/store";
import { unit, useUnits } from "../core/units";
import { openSystemPage } from "./navigation";
import { AboutDialog } from "./AboutDialog";
import { ConfirmButton } from "./ConfirmButton";
import { PanelErrorBoundary } from "./PanelErrorBoundary";
import { resetAllUi } from "./ScreenMenu";
import { useUiLocked } from "./uiLock";
import { resetLayout, workspaces } from "./Workspace";

// Loaded the first time it is opened. React.lazy keeps a failed load for good, so after one it is
// made again (Try again, or Close and reopen) instead of showing the same error until a reload.
const loadReportIssueDialog = () => lazy(() => import("../debug/ReportIssueDialog").then((m) => ({ default: m.ReportIssueDialog })));
let ReportIssueDialog = loadReportIssueDialog();

export function SettingsMenu({ workspaceId }: { workspaceId?: string }) {
  const [open, setOpen] = useState(false);
  const [about, setAbout] = useState(false);
  const [report, setReport] = useState(false);
  const [, setReportLoads] = useState(0);
  const reloadReport = () => {
    ReportIssueDialog = loadReportIssueDialog();
    setReportLoads((n) => n + 1);
  };
  const units = useUnits();
  const live = useStore(workspaces);
  const ws = workspaceId ? live[workspaceId] : undefined;
  const locked = useUiLocked();
  const ref = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!open) return;
    const close = (e: MouseEvent) => {
      if (!ref.current?.contains(e.target as Node)) setOpen(false);
    };
    window.addEventListener("mousedown", close);
    return () => window.removeEventListener("mousedown", close);
  }, [open]);

  return (
    <div className="settings" ref={ref}>
      <button className="settings-button" onClick={() => setOpen(!open)} title="Settings">⚙</button>
      {open && (
        <div className="settings-menu">
          <button className="settings-item settings-row" onClick={() => { openSystemPage("settings"); setOpen(false); }} title="SYSTEM › Settings">
            <span>Units…</span>
            <span className="muted small">
              {unit("speed", units).label} · {unit("alt", units).label} · {unit("dist", units).label}
            </span>
          </button>
          {locked && <div className="muted small">Screens are locked (🔒 under ⚙): unlock to reset layouts.</div>}
          {!locked && ws?.def.resettable && (
            <button className="settings-item" onClick={() => { resetLayout(ws.def.id); setOpen(false); }}>
              Reset {ws.def.label ?? "screen"} layout
            </button>
          )}
          {!locked && (<>
          <hr />
          <ConfirmButton
            keepSize={false}
            className="settings-item danger-text"
            confirmId="resetAllUi"
            label="Reset all UI…"
            confirmLabel="Click again: deletes your screens"
            title="Delete every screen you made and put the built-in screens and their layouts back to default (pop-outs close). Units, HUD layout, logic functions and parameter groups are kept."
            onConfirm={() => {
              resetAllUi();
              setOpen(false);
            }}
          />
          </>)}
          <hr />
          <button className="settings-item" onClick={() => { setReport(true); setOpen(false); }} title="A bug report with MCS's version and recent log, for GitHub">
            Report an issue…
          </button>
          <button className="settings-item" onClick={() => { setAbout(true); setOpen(false); }}>
            About MCS…
          </button>
        </div>
      )}
      {report &&
        createPortal(
          <PanelErrorBoundary
            name="Report an issue"
            kind="dialog"
            renderError={(e, retry) => (
              <DialogError
                title="Report an issue couldn't open"
                error={e}
                onRetry={() => {
                  reloadReport();
                  retry();
                }}
                onClose={() => {
                  reloadReport();
                  setReport(false);
                }}
              />
            )}
          >
            <Suspense fallback={null}>
              <ReportIssueDialog onClose={() => setReport(false)} />
            </Suspense>
          </PanelErrorBoundary>,
          document.body,
        )}
      {about && createPortal(<AboutDialog onClose={() => setAbout(false)} />, document.body)}
    </div>
  );
}

/** In place of a dialog that failed (e.g. its code couldn't be loaded): what went wrong, Try again
 *  and Close. Closes on the backdrop, Close or Escape, like the dialogs it stands in for. */
function DialogError(props: { title: string; error: Error; onRetry: () => void; onClose: () => void }) {
  const { onClose } = props;
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") onClose();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);
  return (
    <div className="modal-backdrop" onMouseDown={props.onClose}>
      <div className="modal confirm-dialog" role="alertdialog" aria-label={props.title} onMouseDown={(e) => e.stopPropagation()}>
        <h3>{props.title}</h3>
        <pre className="dialog-error-text">{props.error.message}</pre>
        <div className="confirm-dialog-buttons">
          <button onClick={props.onRetry}>Try again</button>
          <button className="primary" onClick={props.onClose} autoFocus>
            Close
          </button>
        </div>
      </div>
    </div>
  );
}
