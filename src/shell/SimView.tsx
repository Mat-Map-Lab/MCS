// The SIMULATION screen's default layout: simulator options on the left with the log under them,
// the start-position map on the right (as the page was before it became a workspace). Every
// panel can be moved, popped out or added to other screens; see Workspace.
import type { DockviewApi } from "dockview-react";
import { MODULES } from "../panels/registry";
import { type WorkspaceDef, addModule } from "./Workspace";

function defaultLayout(api: DockviewApi) {
  api.clear();
  addModule(api, "simMap");
  addModule(api, "simSetup", { position: { referencePanel: "simMap", direction: "left" }, initialWidth: 360 });
  addModule(api, "simLog", { position: { referencePanel: "simSetup", direction: "below" }, initialHeight: 220 });
  // Splitting re-flows the columns: size the options column afterwards.
  api.getPanel("simSetup")?.group.api.setSize({ width: 360 });
}

export const SIM_WORKSPACE: WorkspaceDef = { id: "sim", label: "SIMULATION", panels: MODULES, defaultLayout };
