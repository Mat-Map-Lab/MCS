// The SIMULATION screen's default layout: simulator options on the left with the log under them,
// the start-position map on the right (as the page was before it became a workspace). Every
// panel can be moved, popped out or added to other screens; see Workspace.
import type { DockviewApi } from "dockview-react";
import { MODULES } from "../panels/registry";
import { MAP_MODULE, newMapTab } from "../panels/map/mapModes";
import { type WorkspaceDef, addModule } from "./Workspace";

function defaultLayout(api: DockviewApi) {
  api.clear();
  const map = newMapTab("sim");
  addModule(api, MAP_MODULE, { id: map });
  addModule(api, "simSetup", { position: { referencePanel: map, direction: "left" }, initialWidth: 360 });
  addModule(api, "simLog", { position: { referencePanel: "simSetup", direction: "below" }, initialHeight: 220 });
  // Splitting re-flows the columns: size the options column afterwards.
  api.getPanel("simSetup")?.group.api.setSize({ width: 360 });
}

// layoutVersion 3: a Map panel (its tab opens in Start position) instead of the Start Position panel.
export const SIM_WORKSPACE: WorkspaceDef = { id: "sim", label: "SIMULATION", panels: MODULES, defaultLayout, layoutVersion: 3 };
