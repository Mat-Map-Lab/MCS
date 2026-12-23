// The SIMULATE screen's default layout: simulator options on the left with the log under them,
// a Flight Map showing the start flag on the right (its Simulator start tool moves it). Every
// panel can be moved, popped out or added to other screens; see Workspace.
import type { DockviewApi } from "dockview-react";
import { MODULES } from "../panels/registry";
import { MAP_MODULE, newSimMapTab } from "../panels/map/mapModes";
import { type WorkspaceDef, addModule } from "./Workspace";

function defaultLayout(api: DockviewApi) {
  api.clear();
  const map = newSimMapTab();
  addModule(api, MAP_MODULE, { id: map });
  addModule(api, "simSetup", { position: { referencePanel: map, direction: "left" }, initialWidth: 360 });
  addModule(api, "simLog", { position: { referencePanel: "simSetup", direction: "below" }, initialHeight: 220 });
  // Splitting re-flows the columns: size the options column afterwards.
  api.getPanel("simSetup")?.group.api.setSize({ width: 360 });
}

// layoutVersion 3: a Map panel instead of the Start Position panel. Its saved Simulator Start maps
// become Flight Maps where they are (mapModes.ts migrateSimMaps): no new version.
export const SIM_WORKSPACE: WorkspaceDef = { id: "sim", label: "SIMULATE", panels: MODULES, defaultLayout, layoutVersion: 3 };
