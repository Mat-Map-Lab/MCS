// Small settings popover in the top bar: units, the current screen's layout, the full UI reset and
// Report an issue and About MCS (their dialogs stay open after the menu closes), and in a dev build
// Inspect (developer tools: WebView2's own right-click menu is off, lib.rs no_default_context_menu).
import { Suspense, useEffect, useRef, useState, type ComponentType } from "react";
import { t } from "@lingui/core/macro";
import { Trans } from "@lingui/react/macro";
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
  const wsLabel = ws?.def.label;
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
      <button className="settings-button" onClick={() => setOpen(!open)} title={t`Settings`}>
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
            title={t`SETTINGS › General`}
          >
            <span>
              <Trans>Units…</Trans>
            </span>
            <span className="muted small">
              {unit("speed", units).label} · {unit("alt", units).label} · {unit("dist", units).label}
            </span>
          </button>
          {locked && (
            <div className="muted small">
              <Trans>Screens are locked (🔒 under ⚙): unlock to reset layouts.</Trans>
            </div>
          )}
          {!locked && ws?.def.resettable && (
            <button
              className="settings-item"
              onClick={() => {
                resetLayout(ws.def.id);
                setOpen(false);
              }}
            >
              {wsLabel ? <Trans>Reset {wsLabel} layout</Trans> : <Trans>Reset screen layout</Trans>}
            </button>
          )}
          {!locked && (
            <>
              <hr />
              <ConfirmButton
                keepSize={false}
                className="settings-item danger-text"
                confirmId="resetAllUi"
                label={t`Reset all UI…`}
                confirmLabel={t`Click again: deletes your screens`}
                title={t`Delete every screen you made and put the built-in screens and their layouts back to default (pop-outs close). Units, HUD layout, logic functions and parameter groups are kept.`}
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
            title={t`A bug report with MCS's version and recent log, for GitHub`}
          >
            <Trans>Report an issue…</Trans>
          </button>
          <button
            className="settings-item"
            onClick={() => {
              setAbout(true);
              setOpen(false);
            }}
          >
            <Trans>About MCS…</Trans>
          </button>
          {import.meta.env.DEV && !WEB && (
            <>
              <hr />
              <button
                className="settings-item"
                onClick={(e) => {
                  const doc = e.currentTarget.ownerDocument;
                  setOpen(false);
                  api.openDevtools().catch((err) => {
                    const error = String(err);
                    toast(t`Inspect: ${error}`, { severity: "bad", doc });
                  });
                }}
                title={t`The WebView's developer tools (dev builds only; WebView2's own right-click menu is off)`}
              >
                <Trans context="developer tools">Inspect</Trans>
              </button>
            </>
          )}
        </div>
      )}
      {report && <LazyDialog name="Report an issue" failTitle={t`Report an issue couldn't open`} dialog={ReportIssueDialog} onClose={() => setReport(false)} />}
      {about && <LazyDialog name="About MCS" failTitle={t`About MCS couldn't open`} dialog={AboutDialog} onClose={() => setAbout(false)} />}
    </div>
  );
}

/** A dialog whose code is loaded when needed; DialogError in its place when that fails. */
/** `name` is for the log (English); `failTitle` is shown when it can't open. */
function LazyDialog({
  name,
  failTitle,
  dialog: Dialog,
  onClose,
}: {
  name: string;
  failTitle: string;
  dialog: ComponentType<{ onClose: () => void }>;
  onClose: () => void;
}) {
  // A failed load is tried again by the next render (lazyRetry).
  const [, setLoads] = useState(0);
  const reload = () => setLoads((n) => n + 1);
  return createPortal(
    <PanelErrorBoundary
      name={name}
      kind="dialog"
      renderError={(e, retry) => (
        <DialogError
          title={failTitle}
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
          <button onClick={props.onRetry}>
            <Trans>Try again</Trans>
          </button>
          <button className="primary" onClick={props.onClose} autoFocus>
            <Trans>Close</Trans>
          </button>
        </div>
      </div>
    </div>
  );
}
