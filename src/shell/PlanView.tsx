// The PLAN screen: map on top, waypoint table below it, mission tools on the right (Mission
// Planner's arrangement, but every panel can be moved). Keyboard: Ctrl+Z / Ctrl+Y undo/redo,
// Delete removes the selected item (when not typing in a cell).
import { useEffect } from "react";
import type { DockviewApi } from "dockview-react";
import { MODULES } from "../panels/registry";
import { activePlanStore, planModeStore, redo, removeItem, undo } from "../mission/planStore";
import { Workspace, type WorkspaceDef, addModule } from "./Workspace";

function defaultLayout(api: DockviewApi) {
  api.clear();
  addModule(api, "planMap");
  addModule(api, "planTools", { position: { referencePanel: "planMap", direction: "right" }, initialWidth: 300 });
  addModule(api, "waypoints", { position: { referencePanel: "planMap", direction: "below" }, initialHeight: 300 });
  addModule(api, "messages", { position: { referencePanel: "planTools", direction: "below" }, initialHeight: 200 });
  // Splitting the map below re-flows the columns and squashes the Mission column, so size it
  // afterwards: its left edge lines up with the connection port dropdown in the top bar.
  api.getPanel("planTools")?.group.api.setSize({ width: missionColumnWidth(api.width) });
}

function missionColumnWidth(workspaceWidth: number): number {
  const fallback = 300;
  const portSelect = document.querySelector(".conn-fields > select");
  if (!portSelect) return fallback;
  const w = window.innerWidth - portSelect.getBoundingClientRect().left;
  // Keep the map usable on a narrow window.
  return Math.round(Math.max(fallback, Math.min(w, workspaceWidth / 2)));
}

// layoutVersion 3: the v2 default could leave the Mission column squashed.
export const PLAN_WORKSPACE: WorkspaceDef = { id: "plan", panels: MODULES, defaultLayout, layoutVersion: 3 };

export function PlanView({ active }: { active: boolean }) {
  useEffect(() => {
    if (!active) return;
    const onKey = (e: KeyboardEvent) => {
      const typing = (e.target as HTMLElement).closest("input, select, textarea");
      // Overlay mode edits no list: undo / delete would act on one that isn't shown.
      if (typing || planModeStore.get() === "overlay") return;
      const ctrl = e.ctrlKey || e.metaKey;
      if (ctrl && e.key.toLowerCase() === "z" && !e.shiftKey) {
        e.preventDefault();
        undo();
      } else if (ctrl && (e.key.toLowerCase() === "y" || (e.key.toLowerCase() === "z" && e.shiftKey))) {
        e.preventDefault();
        redo();
      } else if (e.key === "Delete") {
        const sel = activePlanStore.get().selected;
        if (sel !== null) removeItem(sel);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [active]);

  return <Workspace def={PLAN_WORKSPACE} />;
}
