// Window operations on a workspace's panel groups (a group = a tab bar and its panels). A group is
// either tiled in the workspace's grid or popped out; nothing floats over the workspace.
//  - drop zones: where a dragged tab or group lands in the grid (same rules as VS Code)
//  - pop out:    a real OS window (drag it anywhere, other monitors, Windows Snap). The panel keeps
//                running in the main window's JavaScript, so it shares telemetry and edits live.
//  - dock:       back into the tiled grid
import { type DockviewApi, type DockviewGroupPanel, type IDockviewPanel, getPanelData, type PositionResolver } from "dockview-react";
import { getSetting, setSetting } from "../core/settings";
import { themeWindow } from "../core/theme";
import { localizeWindow } from "../core/i18n";
import { MODULES, type PanelDef, panelDefIn } from "../panels/registry";
import { REMOTE, WEB } from "../core/platform";
import { installLinkGuard } from "../core/externalLinks";
import { installEditMenu } from "./editMenu";
import { trackToastWindow } from "./toast";

export type GroupLocation = "grid" | "popout";

export const locationOf = (group: DockviewGroupPanel): GroupLocation => (group.api.location.type === "popout" ? "popout" : "grid");

/** Edge band that splits instead of adding a tab. Dragging a whole group (by its tab bar) uses a
 *  wider band left/right, as VS Code does. */
const EDGE = 0.1;
const EDGE_GROUP_X = 0.3;

/**
 * VS Code's drop zones for the body of a group: the middle adds a tab; near an edge, the left and
 * right thirds split sideways and the middle third splits up or down. (Tab bars are separate:
 * a tab dropped there goes between the tabs.)
 */
export function dropZones(getApi: () => DockviewApi | undefined): PositionResolver {
  return {
    resolve: ({ x, y, width, height, event }) => {
      const drag = getPanelData();
      const wholeGroup = !!drag && drag.panelId === null;
      const source = drag && getApi()?.groups.find((g) => g.id === drag.groupId);
      // A group can't be split off itself: offer nothing rather than a drop that does nothing.
      if (source && (wholeGroup || source.panels.length < 2) && isOver(source, event)) return null;

      const edgeX = width * (wholeGroup ? EDGE_GROUP_X : EDGE);
      const edgeY = height * EDGE;
      if (x > edgeX && x < width - edgeX && y > edgeY && y < height - edgeY) return { position: "center" };
      if (x < width / 3) return { position: "left" };
      if (x > (width * 2) / 3) return { position: "right" };
      return { position: y < height / 2 ? "top" : "bottom" };
    },
  };
}

function isOver(group: DockviewGroupPanel, e: DragEvent | PointerEvent): boolean {
  // Popped-out windows have their own coordinates.
  if (e.view && e.view !== group.element.ownerDocument.defaultView) return false;
  const r = group.element.getBoundingClientRect();
  return e.clientX >= r.left && e.clientX < r.right && e.clientY >= r.top && e.clientY < r.bottom;
}

/** Refuse files dropped on a window: WebView2 would open the file in place of MCS. */
export function refuseFileDrops(win: Window) {
  const refuse = (e: DragEvent) => {
    if (!e.dataTransfer?.types.includes("Files")) return;
    e.preventDefault();
    e.dataTransfer.dropEffect = "none";
  };
  win.addEventListener("dragover", refuse);
  win.addEventListener("drop", refuse);
}

/** The dockview internals used by `keepSizesOnRemove` (no public option for it in dockview 8). */
interface GridBranch {
  children: unknown[];
  isChildVisible(i: number): boolean;
  getChildSize(i: number): number;
  resizeChild(i: number, size: number): void;
}
interface GridInternals {
  getNode(location: number[]): [unknown, GridBranch];
  removeView(location: number[], sizing?: unknown): unknown;
}

/**
 * When a group leaves the grid, give its space to its neighbor and leave every other size alone,
 * as VS Code does. Dockview instead evens out the whole row or column, so closing one panel would
 * undo every size the user had dragged.
 */
export function keepSizesOnRemove(api: DockviewApi) {
  const grid = (api as unknown as { component?: { gridview?: GridInternals } }).component?.gridview;
  if (!grid?.removeView || !grid.getNode) return;
  const removeView = grid.removeView.bind(grid);
  grid.removeView = (location) => {
    const index = location[location.length - 1];
    const [, parent] = grid.getNode(location.slice(0, -1));
    const before = parent.children.map((_, i) => (parent.isChildVisible(i) ? parent.getChildSize(i) : null));
    const view = removeView(location);
    const freed = before.splice(index, 1)[0];
    // With one child left, dockview merges it into the row or column above; it fills the space.
    if (before.length < 2 || freed === null) return view;
    const visible = before.flatMap((size, i) => (size === null ? [] : [i]));
    const neighbor = visible.filter((i) => i < index).pop() ?? visible[0];
    if (neighbor === undefined) return view;
    before[neighbor]! += freed;
    for (const i of visible) parent.resizeChild(i, before[i]!);
    return view;
  };
}

/** Called with each new pop-out window of a workspace (Workspace adds its right-click menu and
 *  keyboard shortcuts there: events in a pop-out never reach the main window). */
const popoutHooks = new WeakMap<DockviewApi, (win: Window) => void>();
export function onPopoutWindow(api: DockviewApi, fn: (win: Window) => void) {
  popoutHooks.set(api, fn);
}

/** How a module's pop-out window is sized (popoutFit.ts fits the "content" ones). */
export function popoutSizing(def: PanelDef | undefined): "content" | "scaled" {
  return def?.popoutSize ?? "scaled";
}

/** A "scaled" pop-out: this part of the panel's size in the grid. */
export const SCALED_POPOUT = 0.75;

/** Height of a pop-out's title bar (styles.css .popout-titlebar, PopoutTitleBar.tsx). */
export const POPOUT_TITLEBAR_PX = 32;

/** The groups shown in pop-out window `win`. */
export function groupsIn(api: DockviewApi, win: Window): DockviewGroupPanel[] {
  return api.groups.filter((g) => g.api.location.type === "popout" && g.api.location.getWindow() === win);
}

/** Pop a group, or a single tab, out into its own OS window, placed where it is now. */
export async function popOutGroup(api: DockviewApi, item: DockviewGroupPanel | IDockviewPanel): Promise<boolean> {
  const group = "panels" in item ? item : item.group;
  const r = group.element.getBoundingClientRect();
  // Screen position of the page's top-left (outer window minus its title bar / frame).
  const frameX = (window.outerWidth - window.innerWidth) / 2;
  const frameY = window.outerHeight - window.innerHeight - frameX;
  // Maps, graphs…: 75% of their size here. A panel with a size of its own opens at its size here
  // and is then fitted to its content (popoutFit.ts, from PanelHost).
  const shown = "panels" in item ? item.activePanel : item;
  const k = popoutSizing(shown && panelDefIn(MODULES, shown.id)) === "scaled" ? SCALED_POPOUT : 1;
  return api.addPopoutGroup(item, {
    popoutUrl: "/popout.html",
    onDidOpen: ({ window: win }) => {
      themeWindow(win); // the color theme, kept up to date while the window is open
      win.addEventListener("unload", localizeWindow(win)); // lang, and dir (Hebrew: right to left)
      trackToastWindow(win); // toasts show in the window the user is working in
      refuseFileDrops(win);
      installLinkGuard(win); // outside links: not opened while offline
      if (!WEB) installEditMenu(win); // Cut / Copy / Paste on text fields (no WebView2 menu)
      popoutHooks.get(api)?.(win);
    },
    position: {
      left: Math.round(window.screenX + frameX + r.left + 30),
      top: Math.round(window.screenY + frameY + r.top + 30),
      width: Math.round(Math.max(r.width * k, 360)),
      // Plus MCS's title bar (the desktop app's pop-outs have no Windows one: PopoutTitleBar).
      height: Math.round(Math.max(r.height * k, 260)) + (WEB || REMOTE ? 0 : POPOUT_TITLEBAR_PX),
    },
  });
}

/** Put a popped-out group back into the tiled grid (at the right-hand side). */
export function dockGroup(group: DockviewGroupPanel) {
  group.api.moveTo({ position: "right" });
}

/** Return a popped-out group to the MCS window: closing its window does that (dockview puts it
 *  back where it came from); if the window can't be found, dock it instead. */
export function returnToMcs(group: DockviewGroupPanel) {
  const w = group.element.ownerDocument.defaultView;
  if (w && w !== window) w.close();
  else dockGroup(group);
}

type Layout = ReturnType<DockviewApi["toJSON"]>;

/** The parts of dockview's saved layout used by `tiledLayout`. */
interface GroupState {
  id: string;
  views: string[];
  activeView?: string;
}
interface GridNode {
  type: "leaf" | "branch";
  data: GridNode[] | GroupState;
  size?: number;
  visible?: boolean;
}
interface SavedWindow {
  data?: GroupState;
  grid?: { root: GridNode };
  gridReferenceGroup?: string;
}

function leavesOf(node: GridNode): GridNode[] {
  return node.type === "leaf" ? [node] : (node.data as GridNode[]).flatMap(leavesOf);
}

/** Show a hidden group again, taking its space back from the biggest sibling. */
function unhide(node: GridNode, leaf: GridNode) {
  if (node.type === "leaf") return;
  const children = node.data as GridNode[];
  if (!children.includes(leaf)) return children.forEach((c) => unhide(c, leaf));
  if (leaf.visible !== false) return;
  delete leaf.visible;
  const [biggest] = children.filter((c) => c !== leaf && c.visible !== false).sort((a, b) => (b.size ?? 0) - (a.size ?? 0));
  if (biggest?.size && leaf.size && biggest.size > leaf.size) biggest.size -= leaf.size;
}

/**
 * The layout with every window put back into the grid, used both to save and to restore. A pop-out
 * can't be reopened at startup (windows open only from a click), so its panels go back to the spot
 * it was popped out of (dockview keeps that group in the grid, hidden and empty). Layouts saved
 * when MCS had floating windows are tiled the same way.
 */
export function tiledLayout(saved: Layout): Layout {
  if (!saved.popoutGroups?.length && !saved.floatingGroups?.length) return saved;
  const layout = structuredClone(saved);
  const root = layout.grid.root as unknown as GridNode;
  const windows = [...(layout.popoutGroups ?? []), ...(layout.floatingGroups ?? [])] as unknown as SavedWindow[];
  for (const w of windows) {
    const groups = w.grid ? leavesOf(w.grid.root).map((l) => l.data as GroupState) : w.data ? [w.data] : [];
    const views = groups.flatMap((g) => g.views);
    if (!views.length) continue;
    const leaves = leavesOf(root);
    const state = (l: GridNode) => l.data as GroupState;
    const home =
      leaves.find((l) => w.gridReferenceGroup !== undefined && state(l).id === w.gridReferenceGroup) ?? leaves.find((l) => state(l).views.length === 0);
    if (home) {
      const t = state(home);
      if (!t.views.length) t.activeView = groups[0].activeView ?? views[0];
      t.views.push(...views);
      unhide(root, home);
    } else {
      // Nowhere to return to: its own column (or row), so it isn't hidden behind another tab.
      const { orientation, width, height } = layout.grid;
      let horizontal = orientation === "HORIZONTAL";
      let parent = root.data as GridNode[];
      // The root may only wrap the real top-level split (which runs the other way).
      while (parent.length === 1 && parent[0].type === "branch") {
        parent = parent[0].data as GridNode[];
        horizontal = !horizontal;
      }
      parent.push({ type: "leaf", data: { ...groups[0], views }, size: Math.round((horizontal ? width : height) / 3) });
    }
  }
  delete layout.floatingGroups;
  delete layout.popoutGroups;
  // The active group may have been one of the windows.
  if (!leavesOf(root).some((l) => (l.data as GroupState).id === layout.activeGroup)) delete layout.activeGroup;
  return layout;
}

/**
 * When the MCS window (or a workspace) changes size, dockview by default shrinks every group in
 * proportion, which squashes the HUD and the tabs under it. With `proportionalLayout={false}` the
 * change goes by priority instead: here the map's group (Flight Map / Planner Map) first, the
 * HUD's last. Dockview has no API for a group's priority, so this sets its internal `_priority`
 * (what dockview's own grid reads) and clears the cached priorities of the rows / columns above.
 * Call after anything that changes which panels are where. Recheck when upgrading dockview.
 */
export function applyResizePriorities(api: DockviewApi, panels: PanelDef[]) {
  for (const g of api.groups) {
    // From the workspace's panels (PanelDef.resizePriority): maps first, the HUD last.
    const wants = g.panels.map((p) => panelDefIn(panels, p.id)?.resizePriority);
    const priority = wants.includes("high") ? "high" : wants.includes("low") ? "low" : "normal";
    (g as unknown as { _priority?: string })._priority = priority;
  }
  type Node = { children?: Node[]; orientation?: string; invalidateCachedSizes?: () => void; splitview?: { proportionalLayout: boolean } };
  const root = (api as unknown as { component?: { gridview?: { root?: Node } } }).component?.gridview?.root;
  const walk = (n: Node | undefined) => {
    if (!n?.children) return;
    n.children.forEach(walk);
    n.invalidateCachedSizes?.();
    // Columns (panels stacked vertically) share height changes in proportion, so the HUD and its
    // tabs, or the map and the table under it, keep their shares. Rows (side by side) go by
    // priority: width changes go to the map first and the HUD last.
    if (n.splitview) n.splitview.proportionalLayout = n.orientation === "VERTICAL";
  };
  walk(root);
}

/**
 * Keep the HUD's column at the same aspect ratio as the window grows or shrinks (or moves to a
 * monitor with other scaling): its width follows the workspace height, and the map takes up the
 * difference. The ratio is the one the user last set by dragging a divider (remembered per
 * workspace in settings); it is never re-measured mid-resize, where in-between sizes would skew
 * it. Returns a function that stops it.
 */
export function keepHudAspect(api: DockviewApi, el: HTMLElement, workspaceId: string): () => void {
  const key = `layout.${workspaceId}.hudAspect`;
  const hudGroup = () => {
    const g = api.getPanel("hud")?.group;
    return g && locationOf(g) === "grid" ? g : undefined;
  };
  const measure = () => {
    const g = hudGroup();
    return g && el.clientHeight > 0 ? g.width / el.clientHeight : null;
  };
  let ratio: number | null = getSetting<number | null>(key, null) ?? measure();
  const remember = () => {
    const r = measure();
    if (r === null) return;
    ratio = r;
    setSetting(key, Math.round(r * 10000) / 10000);
  };
  const apply = () => {
    const g = hudGroup();
    const w = el.clientWidth;
    const h = el.clientHeight;
    if (!g || ratio === null || w === 0 || h === 0) return;
    const target = Math.min(Math.round(ratio * h), Math.round(w * 0.7));
    if (Math.abs(g.width - target) <= 1) return;
    // Resize only the HUD's column within its row. (group.api.setSize would also "resize" the
    // column's height split, re-saving its proportions, which at a tiny window size are the
    // squashed minimums.)
    type Node = { children?: Node[]; view?: unknown; orientation?: string; resizeChild?: (i: number, size: number) => void };
    const root = (api as unknown as { component?: { gridview?: { root?: Node } } }).component?.gridview?.root;
    const holds = (n: Node): boolean => n.view === g || (n.children?.some(holds) ?? false);
    const i = root?.children?.findIndex(holds) ?? -1;
    if (root?.orientation === "HORIZONTAL" && root.resizeChild && i >= 0) root.resizeChild(i, target);
  };

  // The user dragging a divider sets the ratio (when the drag ends).
  let dragging = false;
  const onDown = (e: PointerEvent) => {
    if ((e.target as HTMLElement).closest?.(".dv-sash")) dragging = true;
  };
  const onUp = () => {
    if (!dragging) return;
    dragging = false;
    setTimeout(remember, 0);
  };
  el.addEventListener("pointerdown", onDown, true);
  window.addEventListener("pointerup", onUp, true);
  // A HUD added later (from the module menu): take its ratio once.
  const sub = api.onDidLayoutChange(() => {
    if (ratio === null) remember();
  });

  let lastH = el.clientHeight;
  const ro = new ResizeObserver(() => {
    const h = el.clientHeight;
    if (el.clientWidth === 0 || h === 0 || h === lastH) return; // hidden, or only the width changed
    lastH = h;
    requestAnimationFrame(apply); // after dockview has laid out the new size
  });
  ro.observe(el);
  requestAnimationFrame(apply); // a saved ratio applies straight away

  return () => {
    ro.disconnect();
    sub.dispose();
    el.removeEventListener("pointerdown", onDown, true);
    window.removeEventListener("pointerup", onUp, true);
  };
}
