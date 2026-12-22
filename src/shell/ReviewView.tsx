// The REVIEW screen's default layout: the Log Graph (its field list beside it) over the Log Map,
// the log's messages down the right with Log Playback under them (the log replayed as if live:
// FLIGHT's panel, the same player) (Log Parameters isn't open at first: add it from the
// window menu). A workspace screen like the others: every panel can be moved, popped out or added
// to other screens, and it offers every module; the log open is the top bar's (LogChip).
import type { DockviewApi } from "dockview-react";
import { MAP_MODULE, newMapTab } from "../panels/map/mapModes";
import { MODULES } from "../panels/registry";
import { type WorkspaceDef, addModule } from "./Workspace";

const MESSAGES_WIDTH = 400;
const PLAYBACK_HEIGHT = 260;

function defaultLayout(api: DockviewApi) {
  api.clear();
  addModule(api, "logGraph");
  // Beside the graph before the map goes under it, so the messages run the full height.
  addModule(api, "logMessages", { position: { referencePanel: "logGraph", direction: "right" }, initialWidth: MESSAGES_WIDTH });
  const map = newMapTab("review");
  addModule(api, MAP_MODULE, { id: map, position: { referencePanel: "logGraph", direction: "below" } });
  addModule(api, "tlog", { position: { referencePanel: "logMessages", direction: "below" }, initialHeight: PLAYBACK_HEIGHT });
  // Splitting re-flows the grid: size the side columns and the map afterwards.
  api.getPanel("logMessages")?.group.api.setSize({ width: MESSAGES_WIDTH });
  api.getPanel(map)?.group.api.setSize({ height: Math.round(api.height / 2) });
  api.getPanel("tlog")?.group.api.setSize({ height: PLAYBACK_HEIGHT });
}

// layoutVersion 3: the log panels renamed (Log Graph…), a Map panel in Review mode for the map.
// layoutVersion 4: Log Playback under Log Messages. 5: no Log Fields (the Log Graph has its list).
export const REVIEW_WORKSPACE: WorkspaceDef = { id: "logReview", label: "REVIEW", panels: MODULES, defaultLayout, layoutVersion: 5 };
