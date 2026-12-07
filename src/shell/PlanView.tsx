// The PLAN screen's default layout: map on top with Messages beside it, the Mission panel (the
// waypoint table with its vehicle, file and editing controls) below. Every panel can be moved.
// Its keyboard shortcuts (Ctrl+Z / Ctrl+Y, Delete) are in planShortcuts.ts and work on any screen
// with a planning panel.
import type { DockviewApi } from "dockview-react";
import { MODULES } from "../panels/registry";
import { type WorkspaceDef, addModule } from "./Workspace";

function defaultLayout(api: DockviewApi) {
  api.clear();
  addModule(api, "planMap");
  addModule(api, "messages", { position: { referencePanel: "planMap", direction: "right" }, initialWidth: MESSAGES_WIDTH });
  addModule(api, "waypoints", { position: { referencePanel: "planMap", direction: "below" }, initialHeight: 300 });
  // Splitting the map below re-flows the columns: size the Messages column afterwards.
  api.getPanel("messages")?.group.api.setSize({ width: MESSAGES_WIDTH });
}

const MESSAGES_WIDTH = 260;

// layoutVersion 3: the v2 default could leave the Mission column squashed.
// layoutVersion 4: the Mission column is only as wide as its mode switch (it was up to half the
// window); saved PLAN layouts start again from this default (user decision).
// The Mission side panel was later folded into the waypoint table (now titled Mission); saved
// layouts simply drop it (unknown panels are dropped), so the version stays.
export const PLAN_WORKSPACE: WorkspaceDef = { id: "plan", label: "PLAN", panels: MODULES, defaultLayout, layoutVersion: 4 };
