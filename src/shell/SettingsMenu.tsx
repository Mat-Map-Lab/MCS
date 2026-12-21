// Small settings popover in the top bar: units, the current screen's layout, the full UI reset and
// Report an issue and About MCS (their dialogs stay open after the menu closes), and in a dev build
// Inspect (developer tools: WebView2's own right-click menu is off, lib.rs no_default_context_menu).
import { Suspense, useEffect, useRef, useState, type ComponentType } from "react";
import { lazyRetry } from "../core/lazyRetry";
import { createPortal } from "react-dom";
import { api } from "../core/api";
import { WEB } from "../core/platform";
import { toast } from "./toast";
import { useStore } from "../core/store";
import { unit, useUnits } from "../core/units";
import { openSystemPage } from "./navigation";
import { ConfirmButton } from "./ConfirmButton";
import { PanelErrorBoundary } from "./PanelErrorBoundary";
import { resetAllUi } from "./ScreenMenu";
import { useUiLocked } from "./uiLock";
import { resetLayout, workspaces } from "./Workspace";

// Loaded once startup is over or when first opened; a failed load is tried again (Try again, or
// Close and reopen: lazyRetry).
const ReportIssueDialog = lazyRetry(() => import("../debug/ReportIssueDialog").then((m) => m.ReportIssueDialog)).component;
const AboutDialog = lazyRetry(() => import("./AboutDialog").then((m) => m.AboutDialog)).component;

export function SettingsMenu({ workspaceId }: { workspaceId?: string }) {
  const [open, setOpen] = useState(false);
  const [about, setAbout] = useState(false);
  const [report, setReport] = useState(false);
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
      <button className="settings-button" onClick={() => setOpen(!open)} title="Settings">
        ⚙
      </button>
      {open && (
        <div className="settings-menu">
          <button
            className="settings-item settings-row"
            onClick={() => {
              openSystemPage("settings");
              setOpen(false);
            }}
            title="SETTINGS › General"
          >
            <span>Units…</span>
            <span className="muted small">
              {unit("speed", units).label} · {unit("alt", units).label} · {unit("dist", units).label}
            </span>
          </button>
          {locked && <div className="muted small">Screens are locked (🔒 under ⚙): unlock to reset layouts.</div>}
          {!locked && ws?.def.resettable && (
            <button
              className="settings-item"
              onClick={() => {
                resetLayout(ws.def.id);
                setOpen(false);
              }}
            >
              Reset {ws.def.label ?? "screen"} layout
            </button>
          )}
          {!locked && (
            <>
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
            </>
          )}
          <hr />
          <button
            className="settings-item"
            onClick={() => {
              setReport(true);
              setOpen(false);
            }}
            title="A bug report with MCS's version and recent log, for GitHub"
          >
            Report an issue…
          </button>
          <button
            className="settings-item"
            onClick={() => {
              setAbout(true);
              setOpen(false);
            }}
          >
            About MCS…
          </button>
          {import.meta.env.DEV && !WEB && (
            <>
              <hr />
              <button
                className="settings-item"
                onClick={(e) => {
                  const doc = e.currentTarget.ownerDocument;
                  setOpen(false);
                  api.openDevtools().catch((err) => toast(`Inspect: ${err}`, { severity: "bad", doc }));
                }}
                title="The WebView's developer tools (dev builds only; WebView2's own right-click menu is off)"
              >
                Inspect
              </button>
            </>
          )}
        </div>
      )}
      {report && <LazyDialog name="Report an issue" dialog={ReportIssueDialog} onClose={() => setReport(false)} />}
      {about && <LazyDialog name="About MCS" dialog={AboutDialog} onClose={() => setAbout(false)} />}
    </div>
  );
}

/** A dialog whose code is loaded when needed; DialogError in its place when that fails. */
function LazyDialog({ name, dialog: Dialog, onClose }: { name: string; dialog: ComponentType<{ onClose: () => void }>; onClose: () => void }) {
  // A failed load is tried again by the next render (lazyRetry).
  const [, setLoads] = useState(0);
  const reload = () => setLoads((n) => n + 1);
  return createPortal(
    <PanelErrorBoundary
      name={name}
      kind="dialog"
      renderError={(e, retry) => (
        <DialogError
          title={`${name} couldn't open`}
          error={e}
          onRetry={() => {
            reload();
            retry();
          }}
          onClose={onClose}
        />
      )}
    >
      <Suspense fallback={null}>
        <Dialog onClose={onClose} />
      </Suspense>
    </PanelErrorBoundary>,
    document.body,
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
