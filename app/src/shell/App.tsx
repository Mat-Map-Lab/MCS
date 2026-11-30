// Application shell: Mission Planner-style top menu (DATA, PLAN, SETUP, CONFIG, SIMULATION,
// HELP) with connection controls on the right. Screens stay mounted when hidden so switching is
// instant and the map/HUD keep their state.
import { useState } from "react";
import { ConnectionControls } from "./ConnectionControls";
import { FlightDataView } from "./FlightDataView";
import { SettingsMenu } from "./SettingsMenu";

interface Screen {
  id: string;
  label: string;
  icon: string;
  ready: boolean;
}

const SCREENS: Screen[] = [
  { id: "data", label: "DATA", icon: "✈", ready: true },
  { id: "plan", label: "PLAN", icon: "⌖", ready: false },
  { id: "setup", label: "SETUP", icon: "⚒", ready: false },
  { id: "config", label: "CONFIG", icon: "☰", ready: false },
  { id: "sim", label: "SIMULATION", icon: "◈", ready: false },
  { id: "help", label: "HELP", icon: "?", ready: false },
];

export function App() {
  const [screen, setScreen] = useState("data");

  return (
    <div className="app">
      <header className="topbar">
        <nav className="menu">
          {SCREENS.map((s) => (
            <button
              key={s.id}
              className={`menu-item ${screen === s.id ? "active" : ""}`}
              onClick={() => setScreen(s.id)}
            >
              <span className="menu-icon">{s.icon}</span>
              <span className="menu-label">{s.label}</span>
            </button>
          ))}
        </nav>
        <div className="brand">MCS</div>
        <SettingsMenu />
        <ConnectionControls />
      </header>
      <main className="screens">
        <div className="screen" style={{ display: screen === "data" ? "block" : "none" }}>
          <FlightDataView />
        </div>
        {SCREENS.filter((s) => !s.ready).map((s) =>
          screen === s.id ? (
            <div key={s.id} className="screen placeholder">
              <div>
                <div className="placeholder-title">{s.label}</div>
                <div>This screen is planned for a later milestone.</div>
              </div>
            </div>
          ) : null,
        )}
      </main>
    </div>
  );
}
