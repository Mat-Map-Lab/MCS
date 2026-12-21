// The FLIGHT screen's default layout: HUD top-left, tabbed Quick/Actions/Messages/Status/Mission/Log Playback/Tuning/
// Gyro / Accel below it, map right (Mission Planner's arrangement). Everything can be rearranged, and any module (also
// the PLAN, VEHICLE and SYSTEM ones) can be added from the window menu; see Workspace.
import type { DockviewApi } from "dockview-react";
import { MODULES } from "../panels/registry";
import { MAP_MODULE, newMapTab } from "../panels/map/mapModes";
import { type WorkspaceDef, addModule } from "./Workspace";

function defaultLayout(api: DockviewApi) {
  api.clear();
  // Its own Map tab (its own view, map type and layers), opening in Flight.
  const map = newMapTab("flight");
  addModule(api, MAP_MODULE, { id: map });
  addModule(api, "hud", { position: { referencePanel: map, direction: "left" }, initialWidth: 520 });
  addModule(api, "quick", { position: { referencePanel: "hud", direction: "below" } });
  for (const id of ["actions", "messages", "status", "waypoints", "tlog", "tuning", "imu"]) {
    addModule(api, id, { position: { referencePanel: "quick", direction: "within" }, inactive: true });
  }
  // The parameter tree as a tab beside the map (the map stays the visible tab).
  addModule(api, "params", { position: { referencePanel: map, direction: "within" }, inactive: true });
}

export const DATA_WORKSPACE: WorkspaceDef = {
  id: "flightData",
  label: "FLIGHT",
  // 3: one Map panel (its tab opens in Flight) instead of the Flight Map; older layouts start again.
  layoutVersion: 3,
  panels: MODULES,
  defaultLayout,
  hideTabClose: true,
  // Added to the default layout later: put into existing layouts once.
  introduced: [
    { id: "waypoints", beside: ["status", "quick", "messages", "actions"] },
    { id: "tlog", beside: ["status", "quick", "messages", "actions"] },
    { id: "tuning", beside: ["status", "quick", "messages", "actions"] },
    { id: "imu", beside: ["status", "quick", "messages", "actions"] },
  ],
};
