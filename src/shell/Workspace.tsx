// A dockable workspace (used by the DATA and PLAN screens). Panels can be dragged into tabs,
// splits or their own OS windows; each workspace saves its arrangement separately.
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { createPortal } from "react-dom";
import {
  DockviewReact,
  type DockviewApi,
  type DockviewGroupPanel,
  type DockviewReadyEvent,
  type IDockviewPanelProps,
  DockviewDefaultTab,
  type IDockviewPanelHeaderProps,
  themeAbyss,
} from "dockview-react";
import "dockview-react/dist/styles/dockview.css";
import { MODULE_HOMES, MODULE_ID_ALIASES, type PanelDef, moduleDef } from "../panels/registry";
import { PanelErrorBoundary } from "./PanelErrorBoundary";
import { getSetting, setSetting } from "../core/settings";
import { createStore } from "../core/store";
import { logMessage } from "../core/telemetry";
import { GroupActions, WindowMenuContext } from "./GroupActions";
import { applyResizePriorities, dropZones, keepHudAspect, keepSizesOnRemove, locationOf, popOutGroup, tiledLayout } from "./windowing";

export interface WorkspaceDef {
  /** Unique id; also the settings key for the saved layout. */
  id: string;
  panels: PanelDef[];
  defaultLayout: (api: DockviewApi) => void;
  /** Bump to discard saved layouts when the default changes incompatibly (default 2). */
  layoutVersion?: number;
  /** Hide the tab ✕ buttons (easy to hit by accident); panels are then hidden via the
   *  tab-bar right-click menu instead. */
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

/** Add module `id` to a layout, with its registry title and renderer (for default layouts). */
export function addModule(api: DockviewApi, id: string, opts: Partial<Parameters<DockviewApi["addPanel"]>[0]> = {}) {
  const def = moduleDef(id)!;
  return api.addPanel({ id, component: id, title: def.title, renderer: def.renderer, ...opts } as Parameters<DockviewApi["addPanel"]>[0]);
}

/** A saved layout with old panel ids renamed (MODULE_ID_ALIASES). Ids appear as panel keys,
 *  view lists and component names, always as whole JSON strings. */
function withCurrentIds<T>(saved: T): T {
  let text = JSON.stringify(saved);
  for (const [from, to] of Object.entries(MODULE_ID_ALIASES)) text = text.split(`"${from}"`).join(`"${to}"`);
  return JSON.parse(text) as T;
}

/** Back to the default layout: pop-out windows close and every panel returns to its place. */
export function resetLayout(id: string) {
  const ws = workspaces.get()[id];
  if (!ws) return;
  // Forget the saved layout too, in case MCS closes before a hidden screen is shown again.
  setSetting(layoutKey(ws.def), null);
  // Nothing in it: not laid out yet (it will start from the default), or a reset is already waiting.
  if (ws.api.groups.length === 0) return;
  ws.api.clear();
  whenVisible(ws.el, () => {
    ws.api.layout(ws.el.clientWidth, ws.el.clientHeight);
    ws.def.defaultLayout(ws.api);
  });
}

/** Reset every screen's layout. */
export function resetAllLayouts() {
  Object.keys(workspaces.get()).forEach(resetLayout);
}

/** Where showPanel puts a hidden panel: a tab in a group, or a tab beside the first of `tabWith`
 *  that is open in the grid, else a split below `below`. */
export type PanelPlace = DockviewGroupPanel | { tabWith: string[]; below: string };

/** Show a panel; if it's already open, bring its tab to the front. */
export function showPanel(workspaceId: string, panelId: string, place?: PanelPlace) {
  const ws = workspaces.get()[workspaceId];
  // The registry is the source of truth (a workspace's list may predate a newly added module).
  const def = ws?.def.panels.find((p) => p.id === panelId) ?? moduleDef(panelId);
  if (!ws || !def) return;
  const { api } = ws;
  const existing = api.getPanel(panelId);
  if (existing) {
    existing.api.setActive();
    return;
  }
  const inGrid = (g: DockviewGroupPanel) => locationOf(g) === "grid" && g.api.isVisible;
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
  // Otherwise a tab in the active group, like VS Code (or any group, if that one is popped out).
  if (!group && !below) group = api.activeGroup && inGrid(api.activeGroup) ? api.activeGroup : api.groups.find(inGrid);
  api.addPanel({
    id: panelId,
    component: panelId,
    title: def.title,
    renderer: def.renderer,
    position: group
      ? { referenceGroup: group }
      : below
        ? { referenceGroup: below, direction: "below" }
        : { direction: "right" },
  });
}

export function Workspace({ def }: { def: WorkspaceDef }) {
  const saveTimer = useRef<number>(undefined);
  const saveInterval = useRef<number>(undefined);
  const stopHudAspect = useRef<(() => void) | null>(null);
  useEffect(
    () => () => {
      window.clearInterval(saveInterval.current);
      stopHudAspect.current?.();
    },
    [],
  );

  // dockview renders components by name; wrap each panel in its error boundary.
  // Keep the registered workspace's definition current (it changes when modules are added, e.g.
  // after a live reload), so showPanel / the settings menu see every module.
  useEffect(() => {
    const ws = workspaces.get()[def.id];
    if (ws && ws.def !== def) workspaces.update((w) => ({ ...w, [def.id]: { ...ws, def } }));
  }, [def]);

  const components = useMemo<Record<string, React.FunctionComponent<IDockviewPanelProps>>>(
    () => Object.fromEntries(def.panels.map((p) => [p.id, (props: IDockviewPanelProps) => <PanelHost def={p} panel={props} />])),
    [def],
  );

  const wrapRef = useRef<HTMLDivElement>(null);
  const apiRef = useRef<DockviewApi>(undefined);
  const resolver = useMemo(() => dropZones(() => apiRef.current), []);
  /** The window menu, drawn on the body of the window it was opened in (`doc`): inside the
   *  workspace, dockview's transformed layers would shift a `position: fixed` menu. */
  const [menu, setMenu] = useState<{ x: number; y: number; group?: DockviewGroupPanel; doc: Document } | null>(null);
  const [, rerender] = useState(0);

  // The window menu: opened by right-clicking a tab bar, or by a group's ▾ button.
  // Wide enough for the Data / Plan / Config module columns side by side.
  const MENU_W = 500;
  const openMenu = (x: number, y: number, doc: Document, group?: DockviewGroupPanel) => {
    // Keep the menu on screen (right-hand columns sit against the window edge).
    const win = doc.defaultView ?? window;
    const tallest = Math.max(...MODULE_HOMES.map((h) => def.panels.filter((p) => p.home === h.id).length));
    const h = 170 + tallest * 28;
    setMenu({
      x: Math.max(0, Math.min(x, win.innerWidth - MENU_W - 4)),
      y: Math.max(0, Math.min(y, win.innerHeight - h)),
      group,
      doc,
    });
  };
  const openMenuFromButton = (right: number, bottom: number, group: DockviewGroupPanel, doc: Document) =>
    openMenu(right - MENU_W, bottom, doc, group);
  const onContextMenu = (e: React.MouseEvent) => {
    const target = e.target as HTMLElement;
    const api = apiRef.current;
    if (!api || !target.closest(".dv-tabs-and-actions-container")) return;
    e.preventDefault();
    openMenu(e.clientX, e.clientY, target.ownerDocument, api.groups.find((g) => g.element.contains(target)));
  };
  /** Run a window action on the menu's group, then close the menu. */
  const windowAction = (fn: (api: DockviewApi, group: DockviewGroupPanel) => unknown) => {
    const api = apiRef.current;
    const group = menu?.group;
    setMenu(null);
    if (api && group && api.groups.includes(group)) fn(api, group);
  };

  const togglePanel = (panelId: string) => {
    const api = apiRef.current;
    if (!api) return;
    const existing = api.getPanel(panelId);
    if (existing) existing.api.close();
    // Re-shown panels open as a tab in the group that was right-clicked (if it still exists).
    else showPanel(def.id, panelId, menu?.group && api.groups.includes(menu.group) ? menu.group : undefined);
    rerender((n) => n + 1);
  };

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

  const onReady = useCallback(
    (e: DockviewReadyEvent) => {
      const api = e.api;
      apiRef.current = api;
      keepSizesOnRemove(api);
      const el = wrapRef.current!;
      workspaces.update((w) => ({ ...w, [def.id]: { def, api, el } }));
      api.onDidOpenPopoutWindowFail(() => logMessage("Couldn't open a pop-out window; the panel stayed in MCS.", 4));

      const init = () => {
        // Dockview may not have measured itself yet; default sizes need the real size.
        api.layout(el.clientWidth, el.clientHeight);
        const known = new Set(def.panels.map((p) => p.id));
        const saved = getSetting<unknown>(layoutKey(def), null);
        let restored = false;
        if (saved) {
          try {
            api.fromJSON(tiledLayout(withCurrentIds(saved as Parameters<DockviewApi["fromJSON"]>[0])));
            // A saved layout referencing a panel that no longer exists is unusable.
            restored = api.panels.length > 0 && api.panels.every((p) => known.has(p.id));
            // Titles come from the registry (e.g. "Map" became "Flight Map" / "Planner Map").
            if (restored) for (const p of api.panels) p.api.setTitle(def.panels.find((d) => d.id === p.id)!.title);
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
          const pd = def.panels.find((x) => x.id === p.id);
          const ref = p.beside.find((id) => api.getPanel(id));
          if (pd && ref && !api.getPanel(p.id)) {
            api.addPanel({ id: p.id, component: p.id, title: pd.title, renderer: pd.renderer, inactive: true, position: { referencePanel: ref, direction: "within" } });
          }
        }
        if (fresh.length) setSetting(seenKey, [...seen, ...fresh.map((p) => p.id)]);

        let lastSaved = "";
        const save = () => {
          // Never save a layout measured while the screen was hidden (zero size).
          if ((wrapRef.current?.clientWidth ?? 0) === 0) return;
          const layout = tiledLayout(api.toJSON());
          const text = JSON.stringify(layout);
          if (text === lastSaved) return;
          lastSaved = text;
          setSetting(layoutKey(def), layout);
        };
        applyResizePriorities(api);
        // The HUD column keeps its aspect ratio as the window is resized (the map absorbs it).
        stopHudAspect.current?.();
        stopHudAspect.current = keepHudAspect(api, el, def.id);
        api.onDidLayoutChange(() => {
          // Panels moved / added / closed: which group holds the map (resizes first) may have changed.
          applyResizePriorities(api);
          clearTimeout(saveTimer.current);
          saveTimer.current = window.setTimeout(save, 500);
        });
        // Not every change raises onDidLayoutChange, so also compare once a second and save only
        // if it differs.
        saveInterval.current = window.setInterval(save, 1000);
      };

      whenVisible(el, init);
    },
    [def],
  );

  return (
    <div className="workspace" ref={wrapRef} onContextMenu={onContextMenu}>
      <WindowMenuContext.Provider value={openMenuFromButton}>
        <DockviewReact
          components={components}
          defaultTabComponent={def.hideTabClose ? TabWithoutClose : undefined}
          rightHeaderActionsComponent={GroupActions}
          // Drops split or tab the group under the pointer, by VS Code's rules; no floating windows,
          // and no extra whole-workspace drop zones along the outer edges.
          disableFloatingGroups
          dndEdges={false}
          dropPositionResolver={resolver}
          // Window resizes go to the map first and the HUD last (applyResizePriorities), instead of
          // shrinking every panel in proportion.
          proportionalLayout={false}
          onReady={onReady}
          theme={themeAbyss}
        />
      </WindowMenuContext.Provider>
      {menu && createPortal(
        <div className="context-menu panel-menu" style={{ left: menu.x, top: menu.y, width: MENU_W }}>
          {menu.group && apiRef.current?.groups.includes(menu.group) && (
            <>
              <div className="settings-title">Window</div>
              <div className="window-actions">
                <button onClick={() => windowAction((api, g) => popOutGroup(api, g))} title="Its own OS window: any monitor, Windows Snap">
                  Pop out
                </button>
              </div>
              <hr />
            </>
          )}
          {/* Modules in one column per screen they come from; any can be shown on this screen. */}
          <div className="module-columns">
            {MODULE_HOMES.map((h) => {
              const mods = def.panels.filter((p) => p.home === h.id);
              if (!mods.length) return null;
              return (
                <div key={h.id} className={`module-column home-${h.id}`}>
                  <div className="settings-title">{h.label}</div>
                  {mods.map((p) => (
                    <label key={p.id}>
                      <input type="checkbox" checked={!!apiRef.current?.getPanel(p.id)} onChange={() => togglePanel(p.id)} />
                      {p.title}
                    </label>
                  ))}
                </div>
              );
            })}
          </div>
          <hr />
          <button onClick={() => { resetLayout(def.id); setMenu(null); }}>Reset layout</button>
        </div>,
        menu.doc.body,
      )}
    </div>
  );
}

/**
 * One panel inside its error boundary. When the panel moves into a different window (popped out,
 * or returned), it is re-created there: maps, canvases and observers bind to the window they are
 * created in (MapLibre's drag listeners, animation frames…), so a moved-but-not-rebuilt panel
 * would half-work. Moves within the same window (tabs, splits) keep it as it is.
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
  return (
    <div ref={ref} className="panel-host">
      <PanelErrorBoundary key={generation} name={def.title}>
        <def.component />
      </PanelErrorBoundary>
    </div>
  );
}

/** Tab without the ✕ button (workspaces with `hideTabClose`). */
function TabWithoutClose(props: IDockviewPanelHeaderProps) {
  return <DockviewDefaultTab {...props} hideClose />;
}
