// The DATA screen: HUD top-left, tabbed Quick/Actions/Messages/Status below it, map right
// (Mission Planner's arrangement). Everything can be rearranged; see Workspace.
import type { DockviewApi } from "dockview-react";
import { DATA_PANELS } from "../panels/registry";
import { Workspace, type WorkspaceDef } from "./Workspace";

function defaultLayout(api: DockviewApi) {
  api.clear();
  api.addPanel({ id: "map", component: "map", title: "Map", renderer: "always" });
  api.addPanel({
    id: "hud", component: "hud", title: "HUD", renderer: "always",
    position: { referencePanel: "map", direction: "left" }, initialWidth: 520,
  });
  api.addPanel({ id: "quick", component: "quick", title: "Quick", position: { referencePanel: "hud", direction: "below" } });
  for (const id of ["actions", "messages", "status"]) {
    const def = DATA_PANELS.find((p) => p.id === id)!;
    api.addPanel({ id, component: id, title: def.title, position: { referencePanel: "quick", direction: "within" }, inactive: true });
  }
}


export const DATA_WORKSPACE: WorkspaceDef = {
  id: "flightData", panels: DATA_PANELS, defaultLayout, hideTabClose: true,
};

export function FlightDataView() {
  return <Workspace def={DATA_WORKSPACE} />;
}
