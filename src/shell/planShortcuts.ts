// Planning keyboard shortcuts: Ctrl+Z / Ctrl+Y (or Ctrl+Shift+Z) undo/redo, Ctrl+A selects every
// item, Delete removes the selected items (when not typing in a cell, nor in an open window). Active wherever a planning panel is: in the main
// window when the shown screen has a Mission panel in its grid (App), in a pop-out window when it
// holds one (Workspace), and wherever a Map in Plan mode is shown.
import {
  activePlanStore,
  editsNoList,
  planModeStore,
  redo,
  removeAllSelected,
  removeItems,
  selectMany,
  selectedCounts,
  selectedUids,
  undo,
} from "../mission/planStore";
import { moduleOf } from "../panels/instances";

const PLAN_MODULES = new Set(["waypoints"]);

export const isPlanPanel = (panelId: string) => PLAN_MODULES.has(moduleOf(panelId));

// ---- Map panels in Plan mode (panels/map/MapView.tsx): the shortcuts work while one is shown

const planning = new Set<HTMLElement>();

/** Register a map's element while it is in Plan mode; returns the unregister. */
export function markPlanning(el: HTMLElement): () => void {
  planning.add(el);
  return () => planning.delete(el);
}

/** A map in Plan mode is shown in this window's document (not on a hidden screen or tab). */
export function planningMapShown(doc: Document): boolean {
  for (const el of planning) {
    if (el.ownerDocument === doc && el.isConnected && el.getClientRects().length > 0) return true;
  }
  return false;
}

export function handlePlanKey(e: KeyboardEvent, active: boolean) {
  if (!active || e.defaultPrevented) return;
  const target = e.target as HTMLElement | null;
  const typing = target?.closest?.("input, select, textarea");
  // A window open over the app (Jump to, KML import…): its keys are its own, wherever the focus
  // is in it (a button) or behind it (the page body after a click on the window's background).
  const modal = (target?.ownerDocument ?? document).querySelector(".modal-backdrop");
  // Overlay and GCS mode edit no list: undo / delete would act on one that isn't shown. Survey and
  // RWY mode edit the mission through its surveys and runways: undo / redo, but no select-all / delete of rows it
  // doesn't show.
  if (typing || modal || editsNoList(planModeStore.get())) return;
  const survey = planModeStore.get() === "survey" || planModeStore.get() === "runway";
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
    // A selection across lists (the map's Box / Lasso, Ctrl+click), or one left in a list other
    // than the one shown (its last point Ctrl+clicked off): all of it.
    const sel = selectedUids(activePlanStore.get());
    const lists = Object.values(selectedCounts()).filter((n) => n > 0).length;
    if (lists > 1 || (lists === 1 && !sel.length)) return removeAllSelected();
    if (sel.length) removeItems(sel);
  }
}
