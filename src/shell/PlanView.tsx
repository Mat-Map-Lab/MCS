// The PLAN screen's default layout: map on top, waypoint table below it, mission tools on the
// right (Mission Planner's arrangement, but every panel can be moved). Its keyboard shortcuts
// (Ctrl+Z / Ctrl+Y, Delete) are in planShortcuts.ts and work on any screen with a planning panel.
import type { DockviewApi } from "dockview-react";
import { MODULES } from "../panels/registry";
import { type WorkspaceDef, addModule } from "./Workspace";

function defaultLayout(api: DockviewApi) {
  api.clear();
  addModule(api, "planMap");
  addModule(api, "planTools", { position: { referencePanel: "planMap", direction: "right" }, initialWidth: 300 });
  addModule(api, "waypoints", { position: { referencePanel: "planMap", direction: "below" }, initialHeight: 300 });
  addModule(api, "messages", { position: { referencePanel: "planTools", direction: "below" }, initialHeight: 200 });
  // Splitting the map below re-flows the columns and squashes the Mission column, so size it
  // afterwards: just wide enough for its Mission / Fence / Rally / Overlay switch (the map gets
  // the rest; the buttons below wrap).
  api.getPanel("planTools")?.group.api.setSize({ width: FALLBACK_WIDTH });
  fitMissionColumn(api);
}

const FALLBACK_WIDTH = 260;
/** Room for the switch's bold label moving to another mode, and a scrollbar. */
const SLACK = 14;

/** Once the Mission panel has drawn, set its column to the width of its mode switch. */
function fitMissionColumn(api: DockviewApi) {
  const group = api.getPanel("planTools")?.group;
  if (!group) return;
  const win = group.element.ownerDocument.defaultView ?? window;
  let tries = 0;
  const fit = () => {
    const sw = group.element.querySelector<HTMLElement>(".plan-tools .mode-switch");
    const tools = sw?.closest<HTMLElement>(".plan-tools");
    if (!sw || !tools || sw.offsetWidth === 0) {
      if (++tries < 60) win.requestAnimationFrame(fit); // not drawn yet (about 1 s at most)
      return;
    }
    const cs = win.getComputedStyle(tools);
    const padding = parseFloat(cs.paddingLeft) + parseFloat(cs.paddingRight);
    group.api.setSize({ width: Math.ceil(sw.offsetWidth + padding + SLACK) });
  };
  win.requestAnimationFrame(fit);
}

// layoutVersion 3: the v2 default could leave the Mission column squashed.
// layoutVersion 4: the Mission column is only as wide as its mode switch (it was up to half the
// window); saved PLAN layouts start again from this default (user decision).
export const PLAN_WORKSPACE: WorkspaceDef = { id: "plan", label: "PLAN", panels: MODULES, defaultLayout, layoutVersion: 4 };
