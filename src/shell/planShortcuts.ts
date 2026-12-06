// Planning keyboard shortcuts: Ctrl+Z / Ctrl+Y (or Ctrl+Shift+Z) undo/redo, Ctrl+A selects every
// item, Delete removes the selected items (when not typing in a cell). Active wherever a planning panel is: in the main
// window when the shown screen has the Planner Map or a Waypoints table in its grid (App), in a
// pop-out window when it holds one (Workspace).
import { activePlanStore, planModeStore, redo, removeItems, selectMany, selectedUids, undo } from "../mission/planStore";
import { moduleOf } from "../panels/instances";

const PLAN_MODULES = new Set(["planMap", "waypoints"]);

export const isPlanPanel = (panelId: string) => PLAN_MODULES.has(moduleOf(panelId));

export function handlePlanKey(e: KeyboardEvent, active: boolean) {
  if (!active || e.defaultPrevented) return;
  const typing = (e.target as HTMLElement | null)?.closest?.("input, select, textarea");
  // Overlay mode edits no list: undo / delete would act on one that isn't shown.
  if (typing || planModeStore.get() === "overlay") return;
  const ctrl = e.ctrlKey || e.metaKey;
  const key = e.key.toLowerCase();
  if (ctrl && key === "z" && !e.shiftKey) {
    e.preventDefault();
    undo();
  } else if (ctrl && (key === "y" || (key === "z" && e.shiftKey))) {
    e.preventDefault();
    redo();
  } else if (ctrl && key === "a") {
    e.preventDefault();
    selectMany(activePlanStore.get().items.map((i) => i.uid));
  } else if (e.key === "Delete") {
    const sel = selectedUids(activePlanStore.get());
    if (sel.length) removeItems(sel);
  }
}
