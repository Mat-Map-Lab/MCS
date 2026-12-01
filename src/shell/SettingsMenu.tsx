// Small settings popover in the top bar: units, and the current screen's panels/layout.
import { useEffect, useRef, useState } from "react";
import { useStore } from "../core/store";
import { unit, useUnits } from "../core/units";
import { openConfigPage } from "./navigation";
import { resetLayout, showPanel, workspaces } from "./Workspace";

export function SettingsMenu({ workspaceId }: { workspaceId?: string }) {
  const [open, setOpen] = useState(false);
  const units = useUnits();
  const live = useStore(workspaces);
  const ws = workspaceId ? live[workspaceId] : undefined;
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
          <div className="settings-section">
            <div className="settings-title">Units</div>
            <div className="muted small settings-units">
              {unit("speed", units).label} · {unit("alt", units).label} alt · {unit("dist", units).label} dist
            </div>
            <button className="settings-item" onClick={() => { openConfigPage("planner"); setOpen(false); }}>
              Change units… (CONFIG › Planner)
            </button>
          </div>
          {ws && (
            <div className="settings-section">
              <div className="settings-title">Panels (this screen)</div>
              {ws.def.panels.map((p) => (
                <button key={p.id} className="settings-item" onClick={() => { showPanel(ws.def.id, p.id); setOpen(false); }}>
                  Show {p.title}
                </button>
              ))}
              <button className="settings-item" onClick={() => { resetLayout(ws.def.id); setOpen(false); }}>
                Reset this screen's layout
              </button>
            </div>
          )}
        </div>
      )}
    </div>
  );
}
