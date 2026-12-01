// Small settings popover in the top bar: units, and the current screen's panels/layout.
import { useEffect, useRef, useState } from "react";
import { useStore } from "../core/store";
import { UNIT_SYSTEMS, useUnitSystem } from "../core/units";
import { resetLayout, showPanel, workspaces } from "./Workspace";

export function SettingsMenu({ workspaceId }: { workspaceId?: string }) {
  const [open, setOpen] = useState(false);
  const [units, setUnits] = useUnitSystem();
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
            {UNIT_SYSTEMS.map((u) => (
              <label key={u.id}>
                <input type="radio" checked={units === u.id} onChange={() => setUnits(u.id)} /> {u.label}
              </label>
            ))}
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
