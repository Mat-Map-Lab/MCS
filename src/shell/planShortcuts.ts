// Planning keyboard shortcuts: Ctrl+Z / Ctrl+Y (or Ctrl+Shift+Z) undo/redo, Ctrl+A selects every
// item, Delete removes the selected items (when not typing in a cell, nor in an open window). Active wherever a planning panel is: in the main
// window when the shown screen has the Planner Map or a Mission panel in its grid (App), in a
// pop-out window when it holds one (Workspace).
import { activePlanStore, editsNoList, planModeStore, redo, removeItems, selectMany, selectedUids, undo } from "../mission/planStore";
import { moduleOf } from "../panels/instances";

const PLAN_MODULES = new Set(["planMap", "waypoints"]);

export const isPlanPanel = (panelId: string) => PLAN_MODULES.has(moduleOf(panelId));

export function handlePlanKey(e: KeyboardEvent, active: boolean) {
  if (!active || e.defaultPrevented) return;
  const target = e.target as HTMLElement | null;
  const typing = target?.closest?.("input, select, textarea");
  // A window open over the app (Jump to, KML import…): its keys are its own, wherever the focus
  // is in it (a button) or behind it (the page body after a click on the window's background).
  const modal = (target?.ownerDocument ?? document).querySelector(".modal-backdrop");
  // Overlay and GCS mode edit no list: undo / delete would act on one that isn't shown. Survey mode
  // edits the mission through its surveys: undo / redo, but no select-all / delete of rows it
  // doesn't show.
  if (typing || modal || editsNoList(planModeStore.get())) return;
  const survey = planModeStore.get() === "survey";
  const ctrl = e.ctrlKey || e.metaKey;
  const key = e.key.toLowerCase();
  if (ctrl && key === "z" && !e.shiftKey) {
    e.preventDefault();
    undo();
  } else if (ctrl && (key === "y" || (key === "z" && e.shiftKey))) {
    e.preventDefault();
    redo();
  } else if (survey) {
    return;
  } else if (ctrl && key === "a") {
    e.preventDefault();
    selectMany(activePlanStore.get().items.map((i) => i.uid));
  } else if (e.key === "Delete") {
    const sel = selectedUids(activePlanStore.get());
    if (sel.length) removeItems(sel);
  }
}
