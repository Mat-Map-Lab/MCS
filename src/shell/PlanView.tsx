// The MISSION screen's default layout: the map (a Map tab opening in Plan) on top, the Mission panel
// (the waypoint table with its vehicle, file and editing controls) below, the Mission Graph beside
// it. Every panel can be moved.
// Its keyboard shortcuts (Ctrl+Z / Ctrl+Y, Delete) are in planShortcuts.ts and work on any screen
// with a planning panel.
import type { DockviewApi } from "dockview-react";
import { MODULES } from "../panels/registry";
import { MAP_MODULE, newMapTab } from "../panels/map/mapModes";
import { type WorkspaceDef, addModule } from "./Workspace";

function defaultLayout(api: DockviewApi) {
  api.clear();
  const map = newMapTab("plan");
  addModule(api, MAP_MODULE, { id: map });
  addModule(api, "waypoints", { position: { referencePanel: map, direction: "below" }, initialHeight: 300 });
  addModule(api, "missionGraph", { position: { referencePanel: "waypoints", direction: "right" } });
}

// layoutVersion 3: the v2 default could leave the Mission column squashed.
// layoutVersion 4: the Mission column is only as wide as its mode switch (it was up to half the
// window); saved PLAN layouts start again from this default (user decision).
// The Mission side panel was later folded into the waypoint table (now titled Mission); saved
// layouts simply drop it (unknown panels are dropped), so the version stays.
// layoutVersion 5: a Map panel (its tab opens in Plan) instead of the Planner Map, and no Messages.
// layoutVersion 6: the Mission Graph beside the Mission panel.
export const PLAN_WORKSPACE: WorkspaceDef = { id: "plan", label: "MISSION", panels: MODULES, defaultLayout, layoutVersion: 6 };
