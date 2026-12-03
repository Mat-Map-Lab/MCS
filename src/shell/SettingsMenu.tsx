// Small settings popover in the top bar: units, the current screen's layout, and the full UI reset.
import { useEffect, useRef, useState } from "react";
import { useStore } from "../core/store";
import { unit, useUnits } from "../core/units";
import { openConfigPage } from "./navigation";
import { ConfirmButton } from "./ConfirmButton";
import { resetAllUi } from "./ScreenMenu";
import { useUiLocked } from "./uiLock";
import { resetLayout, workspaces } from "./Workspace";

export function SettingsMenu({ workspaceId }: { workspaceId?: string }) {
  const [open, setOpen] = useState(false);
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
          <button className="settings-item settings-row" onClick={() => { openConfigPage("system"); setOpen(false); }} title="CONFIG › System">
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
        </div>
      )}
    </div>
  );
}
