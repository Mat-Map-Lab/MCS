// A dockable workspace (every workspace screen: DATA, PLAN and the screens the user adds). Panels
// can be dragged into tabs, splits or their own OS windows; each workspace saves its arrangement
// separately. Panels are added from the window menu (tab-bar ▾ or right-click): a module that can
// be open more than once (PanelDef.multi) gets another copy, others move to where they're asked.
// A workspace offers and restores only its own panels (WorkspaceDef.panels): the screens offer
// every module (MODULES); LOG REVIEW has panels of its own that no other screen offers.
import { createContext, useCallback, useContext, useEffect, useMemo, useRef, useState } from "react";
import { createPortal } from "react-dom";
import {
  DockviewReact,
  type DockviewApi,
  type DockviewGroupPanel,
  type DockviewReadyEvent,
  type IDockviewPanel,
  type IDockviewPanelProps,
  themeAbyss,
} from "dockview-react";
import "dockview-react/dist/styles/dockview.css";
import { MODULES, MODULE_HOMES, MODULE_ID_ALIASES, type ModuleHome, type PanelDef, panelDefIn } from "../panels/registry";
import { PanelInstanceContext, instanceKey, isCopy, moduleOf, newCopyId } from "../panels/instances";
import { PanelErrorBoundary } from "./PanelErrorBoundary";
import { DEMO, NOT_IN_DEMO, WEB } from "../core/platform";
import { NOT_IN_DEMO_TITLE } from "./NotInDemo";
import { copyInstanceSettings, getSetting, removeSettings, setSetting } from "../core/settings";
import { createStore } from "../core/store";
import { logMessage } from "../core/telemetry";
import { GroupActions, PanelTab, WindowMenuContext, WorkspaceContext } from "./GroupActions";
import { handlePlanKey, isPlanPanel, planningMapShown } from "./planShortcuts";
import { isUiLocked, lockClassFor, uiLockStore, useUiLocked } from "./uiLock";
import { reportFirstFrame, startupAwait, startupMark } from "../core/startup";
import {
  applyResizePriorities,
  dropZones,
  keepHudAspect,
  keepSizesOnRemove,
  locationOf,
  onPopoutWindow,
  popOutGroup,
  popoutSizing,
  returnToMcs,
  tiledLayout,
} from "./windowing";
import { lazyRetry } from "../core/lazyRetry";

/** For the empty-screen message (dockview's watermark, drawn above the empty grid). */
// Dropping a tab between tabs shows a thin bar (styled like the screen-reorder bar), not a box.
// Only this theme's CSS is built (DOCKVIEW_THEME in vite.config.ts): change both together.
const DOCK_THEME = { ...themeAbyss, dndTabIndicator: "line" as const };

const EmptyContext = createContext<{ label?: string; openAddMenu: (button: HTMLElement) => void }>({ openAddMenu: () => {} });

/** An empty screen: its name and an "Add panel…" button (opens the add-panel menu). */
function EmptyScreen() {
  const { label, openAddMenu } = useContext(EmptyContext);
  const locked = useUiLocked();
  return (
    <div className="workspace-empty">
      <div className="placeholder-title">{label ?? "Empty screen"}</div>
      <div>This screen has no panels yet.</div>
      {locked ? (
        <div className="muted">Screens are locked (🔒 under ⚙ at the top right): unlock to add panels.</div>
      ) : (
        <button className="big" onClick={(e) => openAddMenu(e.currentTarget)}>
          Add panel…
        </button>
      )}
    </div>
  );
}

export interface WorkspaceDef {
  /** Unique id; also the settings key for the saved layout. */
  id: string;
  /** Shown in pop-out window titles ("HUD (DATA) - MCS"). */
  label?: string;
  /** The panels it offers (add-panel menu) and keeps in a saved layout: MODULES, or a page's own. */
  panels: PanelDef[];
  defaultLayout: (api: DockviewApi) => void;
  /** Has a default layout to go back to ("Reset … layout"): the built-in screens. A screen the
   *  user made only starts from a template; it has no default of its own. */
  resettable?: boolean;
  /** Bump to discard saved layouts when the default changes incompatibly (default 2). */
  layoutVersion?: number;
  /** Hide the tab ✕ buttons (easy to hit by accident); panels are then closed from the tab's
   *  right-click menu (or a middle click) instead. */
  hideTabClose?: boolean;
  /** Panels added to the default layout after people already had saved layouts. Each is put
   *  into an existing layout once (as a tab beside the first of `beside` that is open); if the
   *  user hides it afterwards, it stays hidden. */
  introduced?: { id: string; beside: string[] }[];
}

interface LiveWorkspace {
  def: WorkspaceDef;
  api: DockviewApi;
  el: HTMLElement;
}

/** Workspaces currently on screen, for the settings menu (add panel / reset layout). */
export const workspaces = createStore<Record<string, LiveWorkspace>>({});

type Layout = Parameters<DockviewApi["fromJSON"]>[0];

// v2: layouts saved by v1 could have been measured while hidden (squashed panels).
const layoutKey = (def: WorkspaceDef) => `layout.${def.id}.v${def.layoutVersion ?? 2}`;

/** Run `fn` once `el` has a size: screens that start hidden have zero size, and laying out then
 *  squashes every panel. */
function whenVisible(el: HTMLElement, fn: () => void) {
  if (el.clientWidth > 0) return fn();
  const ro = new ResizeObserver(() => {
    if (el.clientWidth === 0) return;
    ro.disconnect();
    fn();
  });
  ro.observe(el);
}

/** Add module `id` to a layout, with its title and renderer (for default layouts): one of
 *  `panels` (default: the registry's MODULES). */
export function addModule(api: DockviewApi, id: string, opts: Partial<Parameters<DockviewApi["addPanel"]>[0]> = {}, panels: PanelDef[] = MODULES) {
  const def = panelDefIn(panels, id)!;
  return api.addPanel({ id, component: id, title: def.title, renderer: def.renderer, ...opts } as Parameters<DockviewApi["addPanel"]>[0]);
}

/** The open panels of a module (its instances). */
export const panelsOf = (api: DockviewApi, moduleId: string) => api.panels.filter((p) => moduleOf(p.id) === moduleId);

/** The variant a panel of a variants module shows (PanelDef.variants). */
const variantOf = (def: PanelDef, panelId: string) => getSetting<string>(instanceKey(def.variants!.key, panelId), "");

/** A panel's title before numbering: its variant's, else the module's. */
const baseTitle = (def: PanelDef, panelId: string) => (def.variants && def.variants.titleOf(variantOf(def, panelId))) || def.title;

/** Titles from the registry: the first copy plain ("Quick"), extra copies numbered in the order
 *  they were made ("Quick 2", "Quick 3"). A variants module numbers each variant's panels from
 *  its first ("Antenna LOS", "Antenna LOS 2"). */
function renumberTitles(api: DockviewApi, panels: PanelDef[]) {
  const copies = new Map<string, IDockviewPanel[]>();
  for (const p of api.panels) {
    const def = panelDefIn(panels, p.id);
    if (!def) continue;
    const base = baseTitle(def, p.id);
    if (!isCopy(p.id) && !def.variants) {
      if (p.title !== base) p.api.setTitle(base);
    } else {
      const key = `${def.id}\n${base}`;
      copies.set(key, [...(copies.get(key) ?? []), p]);
    }
  }
  for (const [key, list] of copies) {
    const def = panelDefIn(panels, list[0].id)!;
    const base = key.slice(def.id.length + 1);
    list.sort((a, b) => (a.id < b.id ? -1 : 1));
    list.forEach((p, i) => {
      const n = i + (def.variants ? 1 : 2);
      const t = n === 1 ? base : `${base} ${n}`;
      if (p.title !== t) p.api.setTitle(t);
    });
  }
}

/** A saved layout with old panel ids renamed (MODULE_ID_ALIASES). Ids appear as panel keys,
 *  view lists and component names, always as whole JSON strings. */
function renameIds<T>(saved: T, map: Record<string, string>): T {
  let text = JSON.stringify(saved);
  for (const [from, to] of Object.entries(map)) text = text.split(`"${from}"`).join(`"${to}"`);
  return JSON.parse(text) as T;
}

/** A saved layout without the panels whose module no longer exists (the rest of the layout is
 *  kept: a user's own screen shouldn't be lost because one module was removed). */
function withoutUnknownPanels(saved: Layout, known: (id: string) => boolean): Layout {
  const layout = structuredClone(saved) as Layout & { panels?: Record<string, unknown> };
  const panels = layout.panels ?? {};
  for (const id of Object.keys(panels)) if (!known(id)) delete panels[id];
  const walk = (n: unknown) => {
    if (Array.isArray(n)) return n.forEach(walk);
    if (!n || typeof n !== "object") return;
    const o = n as Record<string, unknown>;
    if (Array.isArray(o.views)) {
      o.views = o.views.filter((v) => typeof v === "string" && v in panels);
      if (typeof o.activeView === "string" && !(o.activeView in panels)) o.activeView = (o.views as string[])[0];
    }
    for (const v of Object.values(o)) walk(v);
  };
  walk(layout.grid);
  walk(layout.popoutGroups);
  walk(layout.floatingGroups);
  return layout;
}

/** A workspace's current layout: live if it is mounted, else as saved. */
function layoutOf(workspaceId: string): Layout | null {
  const ws = workspaces.get()[workspaceId];
  if (ws && ws.api.groups.length) return tiledLayout(ws.api.toJSON());
  return getSetting<Layout | null>(ws ? layoutKey(ws.def) : `layout.${workspaceId}.v2`, null);
}

/** Panel ids in a saved layout. */
const panelIdsOf = (layout: Layout | null) => Object.keys((layout as { panels?: object } | null)?.panels ?? {});

/**
 * Start workspace `to` (not mounted yet) as a copy of workspace `from`: same layout, and its
 * extra panel copies get new ids with their settings copied (so the two screens can then be
 * changed separately). First copies keep their ids and plain keys, shared as on every screen.
 */
export function cloneLayout(from: string, to: string) {
  const layout = layoutOf(from);
  if (!layout) return;
  const ids: Record<string, string> = {};
  for (const id of panelIdsOf(layout)) {
    if (!isCopy(id)) continue;
    ids[id] = newCopyId(moduleOf(id));
    copyInstanceSettings(id, ids[id]);
  }
  setSetting(`layout.${to}.v2`, renameIds(layout, ids));
  const aspect = getSetting<number | null>(`layout.${from}.hudAspect`, null);
  if (aspect !== null) setSetting(`layout.${to}.hudAspect`, aspect);
}

/** Forget everything saved for a workspace (a deleted screen): its layouts and its panel copies'
 *  settings. */
export function forgetLayout(workspaceId: string) {
  const copies = panelIdsOf(layoutOf(workspaceId)).filter(isCopy);
  removeSettings((k) => k.startsWith(`layout.${workspaceId}.`) || copies.some((id) => k.endsWith(`@${id}`)));
}

/** Back to the default layout: pop-out windows close and every panel returns to its place. */
export function resetLayout(id: string) {
  const ws = workspaces.get()[id];
  if (!ws) return;
  // Forget the saved layout too, in case MCS closes before a hidden screen is shown again.
  setSetting(layoutKey(ws.def), null);
  // Default layouts start with api.clear(), so a second reset waiting here (or the workspace's
  // own first layout, for a screen not shown yet) does no harm.
  ws.api.clear();
  whenVisible(ws.el, () => {
    ws.api.layout(ws.el.clientWidth, ws.el.clientHeight);
    ws.def.defaultLayout(ws.api);
  });
}

/** Reset these workspaces' layouts: mounted ones now, others by forgetting their saved layout
 *  (every version of it: an unmounted screen's layoutVersion isn't known here). */
export function resetLayouts(ids: string[]) {
  for (const id of ids) {
    const ws = workspaces.get()[id];
    if (ws) resetLayout(id);
    else removeSettings((k) => k.startsWith(`layout.${id}.v`));
  }
}

/** Where showPanel puts a hidden panel: a tab in a group, or a tab beside the first of `tabWith`
 *  that is open in the grid, else a split below `below`. */
export type PanelPlace = DockviewGroupPanel | { tabWith: string[]; below: string };

const inGrid = (g: DockviewGroupPanel) => locationOf(g) === "grid" && g.api.isVisible;

/** Show a (one-per-screen) panel; if it's already open, bring its tab to the front. */
export function showPanel(workspaceId: string, panelId: string, place?: PanelPlace) {
  const ws = workspaces.get()[workspaceId];
  const def = ws && panelDefIn(ws.def.panels, panelId);
  if (!ws || !def) return;
  const { api } = ws;
  const existing = api.getPanel(panelId) ?? panelsOf(api, def.id)[0];
  if (existing) {
    existing.api.setActive();
    return;
  }
  const gridGroupOf = (id: string) => {
    const g = api.getPanel(id)?.group;
    return g && inGrid(g) ? g : undefined;
  };
  let group: DockviewGroupPanel | undefined;
  let below: DockviewGroupPanel | undefined;
  if (place && "api" in place) group = place;
  else if (place) {
    group = place.tabWith.map(gridGroupOf).find((g) => g);
    if (!group) below = gridGroupOf(place.below);
  }
  addInstance(ws.def, api, def, def.id, group ?? (below ? undefined : defaultGroup(api)), below);
}

/** A tab in the active group, like VS Code (or any group, if that one is popped out). */
const defaultGroup = (api: DockviewApi) => (api.activeGroup && inGrid(api.activeGroup) ? api.activeGroup : api.groups.find(inGrid));

function addInstance(ws: WorkspaceDef, api: DockviewApi, def: PanelDef, id: string, group?: DockviewGroupPanel, below?: DockviewGroupPanel) {
  api.addPanel({
    id,
    component: def.id,
    title: def.title,
    renderer: def.renderer,
    // An empty screen takes the first panel without a placement.
    ...(group
      ? { position: { referenceGroup: group } }
      : below
        ? { position: { referenceGroup: below, direction: "below" as const } }
        : api.groups.length
          ? { position: { direction: "right" as const } }
          : {}),
  });
  renumberTitles(api, ws.panels);
}

/**
 * Add a module's panel as a tab in `group` (default: the active group). A module that can be
 * open more than once gets a new copy; one that can't is moved here if it is open elsewhere.
 */
export function addPanelHere(workspaceId: string, moduleId: string, group?: DockviewGroupPanel) {
  const ws = workspaces.get()[workspaceId];
  const def = ws && panelDefIn(ws.def.panels, moduleId);
  if (!ws || !def) return;
  const { api } = ws;
  const target = group && api.groups.includes(group) ? group : defaultGroup(api);
  const open = panelsOf(api, def.id);
  if (open.length && !def.multi) {
    const p = open[0];
    if (target && p.group !== target) p.api.moveTo({ group: target, position: "center" });
    p.api.setActive();
    return;
  }
  // The first copy takes the module id (and its plain settings) when it is free.
  addInstance(ws.def, api, def, api.getPanel(def.id) ? newCopyId(def.id) : def.id, target);
}

/** Add a panel of a variants module (PanelDef.variants) showing `value`, as a tab in `group`
 *  (default: the active group). Always a copy, so its variant is its own setting. */
export function addVariantHere(workspaceId: string, moduleId: string, value: string, group?: DockviewGroupPanel) {
  const ws = workspaces.get()[workspaceId];
  const def = ws && panelDefIn(ws.def.panels, moduleId);
  if (!ws || !def?.variants) return;
  const { api } = ws;
  const id = newCopyId(def.id);
  setSetting(instanceKey(def.variants.key, id), value);
  addInstance(ws.def, api, def, id, group && api.groups.includes(group) ? group : defaultGroup(api));
}

/** The open window menu: for a group (tab-bar ▾ / right-click), a tab (right-click), or the
 *  whole workspace (when it is empty). Drawn on the body of the window it was opened in (`doc`):
 *  inside the workspace, dockview's transformed layers would shift a `position: fixed` menu. */
interface Menu {
  x: number;
  y: number;
  doc: Document;
  group?: DockviewGroupPanel;
  tab?: IDockviewPanel;
}

// Wide enough for the Data / Plan / Config module columns side by side.
const MENU_W = 820;
/** Keys for pop-out title bars (React portals). */
let nextPopoutKey = 0;
/** Loaded when the first pop-out opens (not needed for the first screen: check:bundle). In the
 *  browser (web planner, demo) a pop-out keeps its browser title bar: only its title is set. */
const PopoutTitleBar = lazyRetry(() => import("./PopoutTitleBar").then((m) => (WEB ? m.PopoutTitle : m.PopoutTitleBar))).component;

/** A module's rows in the add-panel menu column `home`: one, or one per variant under it. */
const menuRowsIn = (p: PanelDef, home: ModuleHome) =>
  p.variants ? p.variants.list().filter((v) => (v.home ?? p.home) === home).length : p.home === home ? 1 : 0;

/** The add-panel menu's columns for these panels: the homes they come from, each home `under`
 *  another below it when that one shows too. */
const menuColumnsOf = (panels: PanelDef[]): ModuleHome[][] => {
  const shown = MODULE_HOMES.filter((h) => panels.some((p) => menuRowsIn(p, h.id) > 0));
  const top = shown.filter((h) => !h.under || !shown.some((o) => o.id === h.under));
  return top.map((t) => [t.id, ...shown.filter((h) => h.under === t.id).map((h) => h.id)]);
};
const menuColumnsFor = (panels: PanelDef[]) => menuColumnsOf(panels).length;

/** The add-panel menu's width for these panels: MENU_W for every column, narrower for fewer (a
 *  page's own panels: one column). */
const menuWidthFor = (panels: PanelDef[]) => Math.min(MENU_W, 120 + menuColumnsFor(panels) * 140);

export function Workspace({ def }: { def: WorkspaceDef }) {
  const saveTimer = useRef<number>(undefined);
  const saveInterval = useRef<number>(undefined);
  const stopHudAspect = useRef<(() => void) | null>(null);
  const defRef = useRef(def);
  defRef.current = def;
  const apiRef = useRef<DockviewApi>(undefined);

  useEffect(() => {
    // React StrictMode (dev) runs the cleanup below and then this effect again right after the
    // first mount, while dockview's onReady (which registers the workspace) ran only once:
    // register again here, or the workspace would be missing from `workspaces` in dev.
    const api = apiRef.current;
    const el = wrapRef.current;
    if (api && el) workspaces.update((w) => ({ ...w, [defRef.current.id]: { def: defRef.current, api, el } }));
    return () => {
      window.clearInterval(saveInterval.current);
      clearTimeout(saveTimer.current);
      stopHudAspect.current?.();
      // A deleted screen: no longer offered to the settings menu etc.
      const id = defRef.current.id;
      workspaces.update((w) => {
        if (w[id]?.api !== apiRef.current) return w;
        const { [id]: _gone, ...rest } = w;
        return rest;
      });
    };
  }, []);

  // Keep the registered workspace's definition current (it changes when modules are added, e.g.
  // after a live reload, or the screen is renamed), so showPanel / the settings menu see it.
  useEffect(() => {
    const ws = workspaces.get()[def.id];
    if (ws && ws.def !== def) workspaces.update((w) => ({ ...w, [def.id]: { ...ws, def } }));
  }, [def]);

  // dockview renders components by module id; wrap each panel in its error boundary.
  const components = useMemo<Record<string, React.FunctionComponent<IDockviewPanelProps>>>(
    () => Object.fromEntries(def.panels.map((p) => [p.id, (props: IDockviewPanelProps) => <PanelHost def={p} panel={props} />])),
    [def.panels],
  );

  const wrapRef = useRef<HTMLDivElement>(null);
  const resolver = useMemo(() => dropZones(() => apiRef.current), []);
  const [menu, setMenu] = useState<Menu | null>(null);

  // Variants (one menu row per plugin, a plugin's name as its tab title) can change any time:
  // retitle the panels and redraw an open menu.
  const [, setVariantsSeen] = useState(0);
  useEffect(() => {
    const stops = def.panels.flatMap((p) =>
      p.variants
        ? [
            p.variants.subscribe(() => {
              if (apiRef.current) renumberTitles(apiRef.current, def.panels);
              setVariantsSeen((n) => n + 1);
            }),
          ]
        : [],
    );
    return () => stops.forEach((s) => s());
  }, [def.panels]);

  const menuW = useMemo(() => menuWidthFor(def.panels), [def.panels]);
  // Fewer columns than the grid's five (styles.css): the ones there share the menu's width.
  const menuColumns = useMemo(() => menuColumnsOf(def.panels), [def.panels]);
  const menuCols = menuColumns.length;
  const menuWRef = useRef(menuW);
  menuWRef.current = menuW;
  /** This workspace's open pop-out windows, each given MCS's title bar (PopoutTitleBar). */
  const [popouts, setPopouts] = useState<{ win: Window; key: string }[]>([]);
  /** This workspace's module by panel id. */
  const defOf = (id: string) => panelDefIn(def.panels, id);

  /** A menu taller than guessed (a tab's settings): moved up after it is drawn to fit the window;
   *  one taller than the window scrolls (styles.css). */
  const keepOnScreen = (el: HTMLDivElement | null) => {
    if (!el) return;
    const win = el.ownerDocument.defaultView ?? window;
    const r = el.getBoundingClientRect();
    if (r.bottom > win.innerHeight) el.style.top = `${Math.max(0, win.innerHeight - r.height - 4)}px`;
  };
  const openMenu = (x: number, y: number, doc: Document, group?: DockviewGroupPanel, tab?: IDockviewPanel) => {
    // Locked: no window or tab menu (everything in them changes the layout).
    if (isUiLocked()) return;
    for (const p of def.panels) p.variants?.refresh?.();
    // Keep the menu on screen (right-hand columns sit against the window edge).
    const win = doc.defaultView ?? window;
    const tallest = Math.max(...MODULE_HOMES.map((h) => def.panels.reduce((n, p) => n + menuRowsIn(p, h.id), 0)));
    const w = tab ? 220 : menuWRef.current;
    const h = tab ? 160 : 170 + tallest * 28;
    setMenu({ x: Math.max(0, Math.min(x, win.innerWidth - w - 4)), y: Math.max(0, Math.min(y, win.innerHeight - h)), doc, group, tab });
  };
  const openMenuRef = useRef(openMenu);
  openMenuRef.current = openMenu;

  const locked = useUiLocked();
  const workspaceCtx = useMemo(
    () => ({
      label: def.label,
      hideClose: !!def.hideTabClose || locked,
      locked,
      openTabMenu: (x: number, y: number, doc: Document, panel: IDockviewPanel) => openMenuRef.current(x, y, doc, panel.group, panel),
    }),
    [def.label, def.hideTabClose, locked],
  );
  const emptyCtx = useMemo(
    () => ({
      label: def.label,
      openAddMenu: (button: HTMLElement) => {
        const r = button.getBoundingClientRect();
        openMenuRef.current(r.left + r.width / 2 - menuWRef.current / 2, r.bottom + 4, button.ownerDocument);
      },
    }),
    [def.label],
  );
  const openMenuFromButton = useCallback(
    (right: number, bottom: number, group: DockviewGroupPanel, doc: Document) => openMenuRef.current(right - menuWRef.current, bottom, doc, group),
    [],
  );

  // Right-clicking the tab bar (outside the tabs, which have their own menu) opens the window menu.
  const onContextMenu = (e: React.MouseEvent) => {
    const target = e.target as HTMLElement;
    const api = apiRef.current;
    if (!api || !target.closest(".dv-tabs-and-actions-container")) return;
    e.preventDefault();
    openMenu(
      e.clientX,
      e.clientY,
      target.ownerDocument,
      api.groups.find((g) => g.element.contains(target)),
    );
  };

  /** Run an action, then close the menu. */
  const act = (fn: () => unknown) => {
    setMenu(null);
    fn();
  };
  const live = (g?: DockviewGroupPanel) => (g && apiRef.current?.groups.includes(g) ? g : undefined);

  useEffect(() => {
    if (locked) setMenu(null);
  }, [locked]);

  // Locked: no dragging panels (pop-out windows too). Resizing them still works.
  useEffect(() => {
    const apply = () => apiRef.current?.updateOptions({ disableDnd: isUiLocked() });
    apply();
    return uiLockStore.subscribe(apply);
  }, []);

  useEffect(() => {
    if (!menu) return;
    const close = (e: Event) => {
      if (e instanceof KeyboardEvent && e.key !== "Escape") return;
      if (e instanceof MouseEvent && (e.target as HTMLElement).closest(".panel-menu")) return;
      setMenu(null);
    };
    const win = menu.doc.defaultView ?? window;
    win.addEventListener("mousedown", close);
    win.addEventListener("keydown", close);
    win.addEventListener("blur", close);
    return () => {
      win.removeEventListener("mousedown", close);
      win.removeEventListener("keydown", close);
      win.removeEventListener("blur", close);
    };
  }, [menu]);

  const onReady = useCallback((e: DockviewReadyEvent) => {
    const api = e.api;
    const def = defRef.current;
    apiRef.current = api;
    keepSizesOnRemove(api);
    api.updateOptions({ disableDnd: isUiLocked() });
    const el = wrapRef.current!;
    workspaces.update((w) => ({ ...w, [def.id]: { def, api, el } }));
    api.onDidOpenPopoutWindowFail(() => logMessage("Couldn't open a pop-out window; the panel stayed in MCS.", 4));

    // A pop-out window is a separate document: give it the tab-bar right-click menu and the
    // planning shortcuts (Ctrl+Z…) when it holds a planning panel.
    onPopoutWindow(api, (win) => {
      const stopLockClass = lockClassFor(win.document);
      win.addEventListener("unload", stopLockClass);
      // Titled after its panels; the desktop app's pop-outs have no Windows title bar, so MCS
      // draws one (PopoutTitleBar). Called while the window still shows its first blank page:
      // wait for popout.html.
      win.addEventListener(
        "load",
        () => {
          if (!WEB) {
            win.document.body.classList.add("has-titlebar");
            // Kept on top of MCS from the start (📌 lets it go behind).
            void import("./onTop").then((m) => m.setOnTop(win, true));
          }
          const key = `popout-${nextPopoutKey++}`;
          setPopouts((list) => [...list, { win, key }]);
          win.addEventListener("unload", () => setPopouts((list) => list.filter((p) => p.win !== win)));
        },
        { once: true },
      );
      win.document.addEventListener("contextmenu", (ev) => {
        const t = ev.target as HTMLElement;
        if (!t.closest?.(".dv-tabs-and-actions-container")) return;
        ev.preventDefault();
        openMenuRef.current(
          ev.clientX,
          ev.clientY,
          win.document,
          api.groups.find((g) => g.element.contains(t)),
        );
      });
      win.addEventListener("keydown", (ev) => {
        const here = api.groups.some((g) => g.api.location.type === "popout" && g.api.location.getWindow() === win && g.panels.some((p) => isPlanPanel(p.id)));
        handlePlanKey(ev, here || planningMapShown(win.document));
      });
    });

    const init = () => {
      // Dockview may not have measured itself yet; default sizes need the real size.
      api.layout(el.clientWidth, el.clientHeight);
      const known = (id: string) => !!panelDefIn(def.panels, id);
      const saved = getSetting<Layout | null>(layoutKey(def), null);
      let restored = false;
      if (saved) {
        try {
          api.fromJSON(tiledLayout(withoutUnknownPanels(renameIds(saved, MODULE_ID_ALIASES), known)));
          restored = api.panels.length > 0;
        } catch {
          restored = false;
        }
      }
      if (!restored) def.defaultLayout(api);
      // A popped-out group leaves an empty placeholder in the grid (so it can return to the same
      // spot). tiledLayout refills them; drop any left over in the saved layout.
      for (const g of [...api.groups]) {
        if (g.panels.length === 0 && g.api.location.type === "grid") api.removeGroup(g);
      }
      // Newly introduced default panels, once per layout.
      const seenKey = `layout.${def.id}.introduced`;
      const seen = getSetting<string[]>(seenKey, []);
      const fresh = (def.introduced ?? []).filter((p) => !seen.includes(p.id));
      for (const p of fresh) {
        const ref = p.beside.find((id) => api.getPanel(id));
        if (ref && !panelsOf(api, p.id).length) addModule(api, p.id, { inactive: true, position: { referencePanel: ref, direction: "within" } }, def.panels);
      }
      if (fresh.length) setSetting(seenKey, [...seen, ...fresh.map((p) => p.id)]);
      renumberTitles(api, def.panels);

      let lastSaved = "";
      const save = () => {
        // Never save a layout measured while the screen was hidden (zero size).
        if ((wrapRef.current?.clientWidth ?? 0) === 0) return;
        const layout = tiledLayout(api.toJSON());
        const text = JSON.stringify(layout);
        if (text === lastSaved) return;
        lastSaved = text;
        setSetting(layoutKey(defRef.current), layout);
      };
      applyResizePriorities(api, def.panels);
      // The HUD column keeps its aspect ratio as the window is resized (the map absorbs it).
      stopHudAspect.current?.();
      stopHudAspect.current = keepHudAspect(api, el, def.id);
      api.onDidLayoutChange(() => {
        // Panels moved / added / closed: which group holds the map (resizes first) may have changed.
        applyResizePriorities(api, defRef.current.panels);
        renumberTitles(api, defRef.current.panels);
        clearTimeout(saveTimer.current);
        saveTimer.current = window.setTimeout(save, 500);
      });
      // Not every change raises onDidLayoutChange, so also compare once a second and save only
      // if it differs.
      saveInterval.current = window.setInterval(save, 1000);
      // Startup timeline: the first screen is laid out; its first painted frame ends startup.
      startupMark("ui:screen-laid-out");
      // A map on it loads its code after this frame: startup ends when the first map is drawn.
      if (api.panels.some((p) => p.api.isVisible && panelDefIn(def.panels, p.id)?.map)) startupAwait("ui:map-ready");
      reportFirstFrame();
    };

    whenVisible(el, init);
  }, []);

  const api = apiRef.current;
  const menuGroup = live(menu?.group);
  const menuTab = menu?.tab && api?.getPanel(menu.tab.id) === menu.tab ? menu.tab : undefined;

  /** One module row of the window menu: adds it here; shows how many are open on this screen. */
  const moduleRow = (p: PanelDef) => {
    // The web demo lists what it can't run, marked, so it is still seen (shell/NotInDemo.tsx).
    if (DEMO && p.notInDemo) {
      return (
        <button key={p.id} className="module-row module-row-not-in-demo" disabled title={NOT_IN_DEMO_TITLE}>
          <span className="module-name">{p.title}</span>
          <span className="not-in-demo">{NOT_IN_DEMO}</span>
        </button>
      );
    }
    const open = api ? panelsOf(api, p.id) : [];
    // Nothing to show yet (the Log Graph with no log): greyed out, saying why; one already open
    // can still be shown or moved.
    const why = !open.length ? (p.unavailable?.() ?? null) : null;
    if (why) {
      return (
        <button key={p.id} className="module-row" disabled title={why}>
          <span className="module-name">{p.title}</span>
        </button>
      );
    }
    const here = !!menuGroup && open.some((x) => x.group === menuGroup);
    const badge = !open.length ? "" : p.multi ? `${open.length} open` : here ? "here" : "open";
    const hint = p.multi
      ? open.length
        ? `Add another ${p.title} here (each copy has its own settings)`
        : `Add ${p.title} here`
      : open.length
        ? here
          ? `${p.title} is in this group: show it`
          : `Move ${p.title} here (only one per screen)`
        : `Add ${p.title} here`;
    return (
      <button key={p.id} className="module-row" title={hint} onClick={() => act(() => addPanelHere(def.id, p.id, menuGroup))}>
        <span className="module-name">{p.title}</span>
        {badge && <span className={`module-badge${here ? " here" : ""}`}>{badge}</span>}
      </button>
    );
  };

  /** A variants module's rows (one per plugin…): each adds a panel showing that variant. */
  const variantRows = (p: PanelDef, home: ModuleHome) =>
    p
      .variants!.list()
      .filter((v) => (v.home ?? p.home) === home)
      .map((v) => {
        const open = api ? panelsOf(api, p.id).filter((x) => variantOf(p, x.id) === v.value) : [];
        const hint = open.length ? `Add another ${v.title} here` : `Add ${v.title} here`;
        return (
          <button key={`${p.id}:${v.value}`} className="module-row" title={hint} onClick={() => act(() => addVariantHere(def.id, p.id, v.value, menuGroup))}>
            <span className="module-name">{v.title}</span>
            {open.length > 0 && <span className="module-badge">{open.length} open</span>}
          </button>
        );
      });

  return (
    <div className="workspace" ref={wrapRef} onContextMenu={onContextMenu}>
      <WorkspaceContext.Provider value={workspaceCtx}>
        <EmptyContext.Provider value={emptyCtx}>
          <WindowMenuContext.Provider value={openMenuFromButton}>
            <DockviewReact
              components={components}
              defaultTabComponent={PanelTab}
              rightHeaderActionsComponent={GroupActions}
              watermarkComponent={EmptyScreen}
              // Drops split or tab the group under the pointer, by VS Code's rules; no floating windows,
              // and no extra whole-workspace drop zones along the outer edges.
              disableFloatingGroups
              dndEdges={false}
              dropPositionResolver={resolver}
              // Window resizes go to the map first and the HUD last (applyResizePriorities), instead of
              // shrinking every panel in proportion.
              proportionalLayout={false}
              onReady={onReady}
              theme={DOCK_THEME}
            />
            {api && popouts.map((p) => createPortal(<PopoutTitleBar win={p.win} dock={api} />, p.win.document.body, p.key))}
          </WindowMenuContext.Provider>
        </EmptyContext.Provider>
      </WorkspaceContext.Provider>
      {menu &&
        menuTab &&
        api &&
        createPortal(
          <div className="context-menu panel-menu tab-menu" ref={keepOnScreen} style={{ left: menu.x, top: menu.y }}>
            <button onClick={() => act(() => menuTab.api.close())}>Close</button>
            <button
              disabled={menuTab.group.panels.length < 2}
              onClick={() => act(() => menuTab.group.panels.filter((p) => p !== menuTab).forEach((p) => p.api.close()))}
            >
              Close other tabs
            </button>
            <hr />
            {locationOf(menuTab.group) === "grid" ? (
              <button onClick={() => act(() => popOutGroup(api, menuTab))} title="This tab in its own OS window">
                Pop out this tab
              </button>
            ) : (
              <button onClick={() => act(() => returnToMcs(menuTab.group))} title="Closing the window does the same">
                Return window to MCS
              </button>
            )}
            {defOf(menuTab.id)?.variants ? (
              <button onClick={() => act(() => addVariantHere(def.id, moduleOf(menuTab.id), variantOf(defOf(menuTab.id)!, menuTab.id), menuTab.group))}>
                Add another {baseTitle(defOf(menuTab.id)!, menuTab.id)}
              </button>
            ) : (
              defOf(menuTab.id)?.multi && (
                <button onClick={() => act(() => addPanelHere(def.id, moduleOf(menuTab.id), menuTab.group))}>Add another {defOf(menuTab.id)!.title}</button>
              )
            )}
            {(() => {
              // The tab's own settings (PanelDef.tabSettings: the Map's mode).
              const TabSettings = defOf(menuTab.id)?.tabSettings;
              return TabSettings ? (
                <>
                  <hr />
                  <div className="settings-title">Tab settings</div>
                  <TabSettings panelId={menuTab.id} done={() => act(() => {})} />
                </>
              ) : null;
            })()}
          </div>,
          menu.doc.body,
        )}
      {menu &&
        !menuTab &&
        createPortal(
          <div className="context-menu panel-menu" ref={keepOnScreen} style={{ left: menu.x, top: menu.y, width: menuW }}>
            {menuGroup && api && (
              <>
                <div className="settings-title">Window</div>
                <div className="window-actions">
                  {locationOf(menuGroup) === "grid" ? (
                    <button onClick={() => act(() => popOutGroup(api, menuGroup))} title="Its own OS window: any monitor, Windows Snap">
                      Pop out
                    </button>
                  ) : (
                    <button onClick={() => act(() => returnToMcs(menuGroup))} title="Closing the window does the same">
                      Return to MCS
                    </button>
                  )}
                </div>
                <hr />
              </>
            )}
            <div className="settings-title">{menuGroup ? "Add panel here" : "Add panel"}</div>
            {/* Modules in one column per screen they come from; any can be added to any screen. */}
            <div className="module-columns" style={menuCols < 5 ? { gridTemplateColumns: `repeat(${menuCols}, 1fr)` } : undefined}>
              {menuColumns.map((homes) => (
                <div key={homes[0]} className="module-column">
                  {homes.map((id) => (
                    <div key={id} className={`module-home home-${id}`}>
                      <div className="settings-title">{MODULE_HOMES.find((h) => h.id === id)!.label}</div>
                      {def.panels.filter((p) => menuRowsIn(p, id) > 0).map((p) => (p.variants ? variantRows(p, id) : moduleRow(p)))}
                    </div>
                  ))}
                </div>
              ))}
            </div>
            {def.resettable && (
              <>
                <hr />
                <button onClick={() => act(() => resetLayout(def.id))} title="Put this screen's panels back in their default places">
                  Reset {def.label ?? "screen"} layout
                </button>
              </>
            )}
          </div>,
          menu.doc.body,
        )}
    </div>
  );
}

/**
 * One panel inside its error boundary, telling the component which instance it is (for its
 * settings). When the panel moves into a different window (popped out, or returned), it is
 * re-created there: maps, canvases and observers bind to the window they are created in
 * (MapLibre's drag listeners, animation frames…), so a moved-but-not-rebuilt panel would
 * half-work. Moves within the same window (tabs, splits) keep it as it is.
 */
function PanelHost({ def, panel }: { def: PanelDef; panel: IDockviewPanelProps }) {
  const ref = useRef<HTMLDivElement>(null);
  const doc = useRef<Document | null>(null);
  const [generation, setGeneration] = useState(0);
  useEffect(() => {
    doc.current = ref.current?.ownerDocument ?? null;
    const check = () => {
      const now = ref.current?.ownerDocument ?? null;
      if (now && now !== doc.current) {
        doc.current = now;
        setGeneration((g) => g + 1);
      }
    };
    // The DOM is moved after the location event; look again once it has settled.
    const sub = panel.api.onDidLocationChange(() => {
      setTimeout(check, 0);
      setTimeout(check, 250);
    });
    return () => sub.dispose();
  }, [panel.api]);
  // Just arrived in a pop-out: fit the window to the panel (popoutFit.ts), again as it loads (its
  // first data), and again when its code arrives if that was still loading (the host is empty
  // until then); never once the user has resized the window.
  useEffect(() => {
    const host = ref.current;
    const win = host?.ownerDocument.defaultView;
    if (!host || !win || win === window || popoutSizing(def) !== "content") return;
    const timers: number[] = [];
    let gone = false;
    let loaded: MutationObserver | undefined;
    void import("./popoutFit").then(({ fitPopout }) => {
      if (gone) return;
      const fits = () => timers.push(...[0, 300, 1000].map((ms) => win.setTimeout(() => fitPopout(host), ms)));
      fits();
      if (host.firstElementChild) return;
      loaded = new win.MutationObserver(() => {
        if (!host.firstElementChild) return;
        loaded?.disconnect();
        fits();
      });
      loaded.observe(host, { childList: true });
    });
    return () => {
      gone = true;
      loaded?.disconnect();
      timers.forEach((t) => win.clearTimeout(t));
    };
  }, [generation, def]);
  return (
    <div ref={ref} className="panel-host">
      <PanelInstanceContext.Provider value={panel.api.id}>
        <PanelErrorBoundary key={generation} name={def.title}>
          <def.component />
        </PanelErrorBoundary>
      </PanelInstanceContext.Provider>
    </div>
  );
}
