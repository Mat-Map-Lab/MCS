// Small settings popover in the top bar: units, panels, layout.
import { useEffect, useRef, useState } from "react";
import { PANELS } from "../panels/registry";
import { UNIT_SYSTEMS, useUnitSystem } from "../core/units";
import { addPanel, applyDefaultLayout, flightDataApi } from "./FlightDataView";

export function SettingsMenu() {
  const [open, setOpen] = useState(false);
  const [units, setUnits] = useUnitSystem();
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
          <div className="settings-section">
            <div className="settings-title">Panels (DATA screen)</div>
            {PANELS.map((p) => (
              <button key={p.id} className="settings-item" onClick={() => { addPanel(p.id); setOpen(false); }}>
                Show {p.title}
              </button>
            ))}
            <button
              className="settings-item"
              onClick={() => {
                const api = flightDataApi.get();
                if (api) applyDefaultLayout(api);
                setOpen(false);
              }}
            >
              Reset layout to default
            </button>
          </div>
        </div>
      )}
    </div>
  );
}
