// The DATA screen: a dockable workspace. Panels can be dragged into tabs, splits or floating
// windows; the arrangement is saved automatically and restored on the next start.
import { useCallback, useRef } from "react";
import {
  DockviewReact,
  type DockviewApi,
  type DockviewReadyEvent,
  type IDockviewPanelProps,
  themeAbyss,
} from "dockview-react";
import "dockview-react/dist/styles/dockview.css";
import { PANELS, PANEL_BY_ID } from "../panels/registry";
import { PanelErrorBoundary } from "./PanelErrorBoundary";
import { getSetting, setSetting } from "../core/settings";
import { createStore } from "../core/store";

const LAYOUT_KEY = "layout.flightData.v1";

/** The live dockview API, for the settings menu (add panel / reset layout). */
export const flightDataApi = createStore<DockviewApi | null>(null);

// dockview renders components by name; wrap each panel in its error boundary.
const components: Record<string, React.FunctionComponent<IDockviewPanelProps>> = Object.fromEntries(
  PANELS.map((p) => [
    p.id,
    () => (
      <PanelErrorBoundary name={p.title}>
        <p.component />
      </PanelErrorBoundary>
    ),
  ]),
);

/** Mission Planner's arrangement: HUD top-left, tabbed Quick/Actions/... below it, map right. */
export function applyDefaultLayout(api: DockviewApi) {
  api.clear();
  api.addPanel({ id: "map", component: "map", title: "Map", renderer: "always" });
  api.addPanel({
    id: "hud", component: "hud", title: "HUD", renderer: "always",
    position: { referencePanel: "map", direction: "left" }, initialWidth: 520,
  });
  api.addPanel({ id: "quick", component: "quick", title: "Quick", position: { referencePanel: "hud", direction: "below" } });
  for (const id of ["actions", "messages", "status"]) {
    const def = PANEL_BY_ID.get(id)!;
    api.addPanel({ id, component: id, title: def.title, position: { referencePanel: "quick", direction: "within" }, inactive: true });
  }
}

export function addPanel(id: string) {
  const api = flightDataApi.get();
  const def = PANEL_BY_ID.get(id);
  if (!api || !def) return;
  const existing = api.getPanel(id);
  if (existing) {
    existing.api.setActive();
    return;
  }
  api.addPanel({ id, component: id, title: def.title, renderer: def.renderer, floating: { width: 420, height: 320 } });
}

export function FlightDataView() {
  const saveTimer = useRef<number>(undefined);

  const onReady = useCallback((e: DockviewReadyEvent) => {
    const api = e.api;
    flightDataApi.set(api);
    const saved = getSetting<unknown>(LAYOUT_KEY, null);
    let restored = false;
    if (saved) {
      try {
        api.fromJSON(saved as Parameters<DockviewApi["fromJSON"]>[0]);
        // A saved layout referencing a panel that no longer exists is unusable.
        restored = api.panels.length > 0 && api.panels.every((p) => PANEL_BY_ID.has(p.id));
      } catch {
        restored = false;
      }
    }
    if (!restored) applyDefaultLayout(api);

    api.onDidLayoutChange(() => {
      clearTimeout(saveTimer.current);
      saveTimer.current = window.setTimeout(() => setSetting(LAYOUT_KEY, api.toJSON()), 500);
    });
  }, []);

  return (
    <div className="flight-data-view">
      <DockviewReact components={components} onReady={onReady} theme={themeAbyss} />
    </div>
  );
}
