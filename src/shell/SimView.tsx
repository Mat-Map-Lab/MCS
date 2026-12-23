// The SIMULATE screen's default layout: a simulated flight started, flown and watched on one screen.
// As on FLIGHT, the HUD with tabs under it (the four a simulated flight needs most) on the left; a
// Flight Map showing the start flag in the middle; the simulator's options, with the log under them,
// on the right. Every panel can be moved, popped out or added to other screens; see Workspace.
import type { DockviewApi } from "dockview-react";
import { MODULES } from "../panels/registry";
import { MAP_MODULE, newSimMapTab } from "../panels/map/mapModes";
import { type WorkspaceDef, addModule } from "./Workspace";

/** The HUD column's share of the screen's width. */
const HUD_COLUMN = 0.27;
const SIM_WIDTH = 360;
const LOG_HEIGHT = 220;

function defaultLayout(api: DockviewApi) {
  api.clear();
  const map = newSimMapTab();
  const hudWidth = Math.round(api.width * HUD_COLUMN);
  addModule(api, MAP_MODULE, { id: map });
  addModule(api, "hud", { position: { referencePanel: map, direction: "left" }, initialWidth: hudWidth });
  addModule(api, "actions", { position: { referencePanel: "hud", direction: "below" }, initialHeight: Math.round(api.height / 2) });
  for (const id of ["waypoints", "joystick", "messages"]) {
    addModule(api, id, { position: { referencePanel: "actions", direction: "within" }, inactive: true });
  }
  addModule(api, "simSetup", { position: { referencePanel: map, direction: "right" }, initialWidth: SIM_WIDTH });
  addModule(api, "simLog", { position: { referencePanel: "simSetup", direction: "below" }, initialHeight: LOG_HEIGHT });
  // Splitting re-flows the columns: size the outer two afterwards.
  api.getPanel("hud")?.group.api.setSize({ width: hudWidth });
  api.getPanel("simSetup")?.group.api.setSize({ width: SIM_WIDTH });
}

// layoutVersion 3: a Map panel instead of the Start Position panel. Its saved Simulator Start maps
// become Flight Maps where they are (mapModes.ts migrateSimMaps): no new version.
// layoutVersion 4: the HUD, Actions, Mission, Joystick and Messages, to fly from this screen.
export const SIM_WORKSPACE: WorkspaceDef = { id: "sim", label: "SIMULATE", panels: MODULES, defaultLayout, layoutVersion: 4 };
