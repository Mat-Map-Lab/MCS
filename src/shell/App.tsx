// Application shell: Mission Planner-style top menu (DATA, PLAN, SETUP, CONFIG, LAYOUT, SIMULATION,
// HELP) with connection controls on the right. Screens stay mounted when hidden so switching is
// instant and maps/HUD keep their state.
import { useEffect } from "react";
import { api } from "../core/api";
import { useStore } from "../core/store";
import { screenStore } from "./navigation";
import { ConfirmButton } from "./ConfirmButton";
import { ConnectionControls } from "./ConnectionControls";
import { ConfigView } from "./ConfigView";
import { DATA_WORKSPACE, FlightDataView } from "./FlightDataView";
import { LayoutView } from "./LayoutView";
import { PLAN_WORKSPACE, PlanView } from "./PlanView";
import { SettingsMenu } from "./SettingsMenu";
import { SimView } from "./SimView";
import { refuseFileDrops } from "./windowing";
import { resetAllLayouts } from "./Workspace";

interface Screen {
  id: string;
  label: string;
  icon: string;
  /** Dockable workspace id, if the screen has one (for the settings menu). */
  workspace?: string;
  ready: boolean;
}

const SCREENS: Screen[] = [
  { id: "data", label: "DATA", icon: "✈", workspace: DATA_WORKSPACE.id, ready: true },
  { id: "plan", label: "PLAN", icon: "⌖", workspace: PLAN_WORKSPACE.id, ready: true },
  { id: "setup", label: "SETUP", icon: "⚒", ready: false },
  { id: "config", label: "CONFIG", icon: "☰", ready: true },
  { id: "layout", label: "LAYOUT", icon: "▦", ready: true },
  { id: "sim", label: "SIMULATION", icon: "◈", ready: true },
  { id: "help", label: "HELP", icon: "?", ready: false },
];

refuseFileDrops(window);

export function App() {
  const screen = useStore(screenStore);
  const setScreen = screenStore.set;
  // MCS_START_SCREEN (dev/automation) picks the opening screen.
  useEffect(() => {
    api.startupScreen().then((s) => s && SCREENS.some((x) => x.id === s) && setScreen(s)).catch(() => {});
  }, []);
  const current = SCREENS.find((s) => s.id === screen)!;
  const show = (id: string) => ({ display: screen === id ? "block" : "none" });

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
        <ConfirmButton
          className="reset-layout"
          label="Reset layout"
          confirmLabel="Click to confirm"
          title="Close pop-out windows and put every panel back in its default place, on all screens"
          onConfirm={resetAllLayouts}
        />
        <SettingsMenu workspaceId={current.workspace} />
        <ConnectionControls />
      </header>
      <main className="screens">
        <div className="screen" style={show("data")}>
          <FlightDataView />
        </div>
        <div className="screen" style={show("plan")}>
          <PlanView active={screen === "plan"} />
        </div>
        <div className="screen" style={show("config")}>
          <ConfigView />
        </div>
        <div className="screen" style={show("layout")}>
          <LayoutView />
        </div>
        <div className="screen" style={show("sim")}>
          <SimView active={screen === "sim"} />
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
