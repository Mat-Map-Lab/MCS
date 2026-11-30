// The PLAN screen: map on top, waypoint table below it, mission tools on the right (Mission
// Planner's arrangement, but every panel can be moved). Keyboard: Ctrl+Z / Ctrl+Y undo/redo,
// Delete removes the selected item (when not typing in a cell).
import { useEffect } from "react";
import type { DockviewApi } from "dockview-react";
import { PLAN_PANELS } from "../panels/registry";
import { planStore, redo, removeItem, undo } from "../mission/planStore";
import { Workspace, type WorkspaceDef } from "./Workspace";

function defaultLayout(api: DockviewApi) {
  api.clear();
  api.addPanel({ id: "planMap", component: "planMap", title: "Map", renderer: "always" });
  api.addPanel({
    id: "planTools", component: "planTools", title: "Mission",
    position: { referencePanel: "planMap", direction: "right" }, initialWidth: 300,
  });
  api.addPanel({
    id: "waypoints", component: "waypoints", title: "Waypoints",
    position: { referencePanel: "planMap", direction: "below" }, initialHeight: 300,
  });
  api.addPanel({
    id: "planMessages", component: "planMessages", title: "Messages",
    position: { referencePanel: "planTools", direction: "below" }, initialHeight: 200,
  });
}

export const PLAN_WORKSPACE: WorkspaceDef = { id: "plan", panels: PLAN_PANELS, defaultLayout };

export function PlanView({ active }: { active: boolean }) {
  useEffect(() => {
    if (!active) return;
    const onKey = (e: KeyboardEvent) => {
      const typing = (e.target as HTMLElement).closest("input, select, textarea");
      if (typing) return;
      const ctrl = e.ctrlKey || e.metaKey;
      if (ctrl && e.key.toLowerCase() === "z" && !e.shiftKey) {
        e.preventDefault();
        undo();
      } else if (ctrl && (e.key.toLowerCase() === "y" || (e.key.toLowerCase() === "z" && e.shiftKey))) {
        e.preventDefault();
        redo();
      } else if (e.key === "Delete") {
        const sel = planStore.get().selected;
        if (sel !== null) removeItem(sel);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [active]);

  return <Workspace def={PLAN_WORKSPACE} />;
}
