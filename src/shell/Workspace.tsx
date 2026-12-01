// A dockable workspace (used by the DATA and PLAN screens). Panels can be dragged into tabs,
// splits or floating windows; each workspace saves its arrangement separately.
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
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
import type { PanelDef } from "../panels/registry";
import { PanelErrorBoundary } from "./PanelErrorBoundary";
import { getSetting, setSetting } from "../core/settings";
import { createStore } from "../core/store";
import { logMessage } from "../core/telemetry";
import { GroupActions, WindowMenuContext } from "./GroupActions";
import { TILES, dockGroup, floatGroup, locationOf, popOutGroup, tileGroup } from "./windowing";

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
}

interface LiveWorkspace {
  def: WorkspaceDef;
  api: DockviewApi;
}

/** Workspaces currently on screen, for the settings menu (add panel / reset layout). */
export const workspaces = createStore<Record<string, LiveWorkspace>>({});

// v2: layouts saved by v1 could have been measured while hidden (squashed panels).
const layoutKey = (def: WorkspaceDef) => `layout.${def.id}.v${def.layoutVersion ?? 2}`;

export function resetLayout(id: string) {
  const ws = workspaces.get()[id];
  if (ws) ws.def.defaultLayout(ws.api);
}

/** Where showPanel puts a hidden panel: a tab in a group, or a floating window (optionally at a
 *  given place in the workspace). */
export type PanelPlace = DockviewGroupPanel | { x?: number; y?: number; width?: number; height?: number };

/** Show a panel; if it's already open, bring its tab to the front. */
export function showPanel(workspaceId: string, panelId: string, place?: PanelPlace) {
  const ws = workspaces.get()[workspaceId];
  const def = ws?.def.panels.find((p) => p.id === panelId);
  if (!ws || !def) return;
  const existing = ws.api.getPanel(panelId);
  if (existing) {
    existing.api.setActive();
    return;
  }
  const isGroup = place && "api" in place;
  const box = !isGroup ? (place as Exclude<PanelPlace, DockviewGroupPanel> | undefined) : undefined;
  ws.api.addPanel({
    id: panelId,
    component: panelId,
    title: def.title,
    renderer: def.renderer,
    ...(isGroup
      ? { position: { referenceGroup: place as DockviewGroupPanel } }
      : { floating: { width: box?.width ?? 460, height: box?.height ?? 340, ...(box?.x !== undefined ? { x: box.x, y: box.y } : {}) } }),
  });
}

/**
 * The layout as saved: popped-out windows are stored as floating windows. A pop-out can't be
 * reopened at startup (windows open only from a click), and dockview's fallback for that
 * scrambles the rest of the layout, so after a restart they come back floating inside MCS.
 */
function savableLayout(layout: ReturnType<DockviewApi["toJSON"]>): ReturnType<DockviewApi["toJSON"]> {
  const popouts = layout.popoutGroups ?? [];
  if (!popouts.length) return layout;
  const floating = [...(layout.floatingGroups ?? [])];
  popouts.forEach((p, i) => {
    floating.push({
      data: p.data,
      position: {
        top: 40 + i * 30,
        left: 40 + i * 30,
        width: Math.round(p.position?.width ?? 520),
        height: Math.round(p.position?.height ?? 400),
      },
    } as (typeof floating)[number]);
  });
  return { ...layout, floatingGroups: floating, popoutGroups: [] };
}

export function Workspace({ def }: { def: WorkspaceDef }) {
  const saveTimer = useRef<number>(undefined);
  const saveInterval = useRef<number>(undefined);
  useEffect(() => () => window.clearInterval(saveInterval.current), []);

  // dockview renders components by name; wrap each panel in its error boundary.
  const components = useMemo<Record<string, React.FunctionComponent<IDockviewPanelProps>>>(
    () => Object.fromEntries(def.panels.map((p) => [p.id, (props: IDockviewPanelProps) => <PanelHost def={p} panel={props} />])),
    [def],
  );

  const wrapRef = useRef<HTMLDivElement>(null);
  const apiRef = useRef<DockviewApi>(undefined);
  const [menu, setMenu] = useState<{ x: number; y: number; group?: DockviewGroupPanel } | null>(null);
  const [, rerender] = useState(0);

  // The window menu: opened by right-clicking a tab bar, or by a group's ▾ button.
  const MENU_W = 236;
  const openMenu = (x: number, y: number, group?: DockviewGroupPanel) => {
    // Keep the menu on screen (right-hand columns sit against the window edge).
    const h = 230 + def.panels.length * 28;
    setMenu({
      x: Math.max(0, Math.min(x, window.innerWidth - MENU_W - 4)),
      y: Math.max(0, Math.min(y, window.innerHeight - h)),
      group,
    });
  };
  const openMenuFromButton = (right: number, bottom: number, group: DockviewGroupPanel) => openMenu(right - MENU_W, bottom, group);
  const onContextMenu = (e: React.MouseEvent) => {
    const target = e.target as HTMLElement;
    const api = apiRef.current;
    if (!api || !target.closest(".dv-tabs-and-actions-container")) return;
    e.preventDefault();
    openMenu(e.clientX, e.clientY, api.groups.find((g) => g.element.contains(target)));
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
    window.addEventListener("mousedown", close);
    window.addEventListener("keydown", close);
    window.addEventListener("blur", close);
    return () => {
      window.removeEventListener("mousedown", close);
      window.removeEventListener("keydown", close);
      window.removeEventListener("blur", close);
    };
  }, [menu]);

  const onReady = useCallback(
    (e: DockviewReadyEvent) => {
      const api = e.api;
      apiRef.current = api;
      workspaces.update((w) => ({ ...w, [def.id]: { def, api } }));
      api.onDidOpenPopoutWindowFail(() => logMessage("Couldn't open a pop-out window; the panel stayed in MCS.", 4));

      const init = () => {
        const known = new Set(def.panels.map((p) => p.id));
        const saved = getSetting<unknown>(layoutKey(def), null);
        let restored = false;
        if (saved) {
          try {
            api.fromJSON(saved as Parameters<DockviewApi["fromJSON"]>[0]);
            // A saved layout referencing a panel that no longer exists is unusable.
            restored = api.panels.length > 0 && api.panels.every((p) => known.has(p.id));
          } catch {
            restored = false;
          }
        }
        if (!restored) def.defaultLayout(api);
        // A popped-out panel leaves an empty placeholder in the grid (so it can return to the same
        // spot); it is restored floating instead, so drop placeholders left in the saved layout.
        for (const g of [...api.groups]) {
          if (g.panels.length === 0 && g.api.location.type === "grid") api.removeGroup(g);
        }

        let lastSaved = "";
        const save = () => {
          // Never save a layout measured while the screen was hidden (zero size).
          if ((wrapRef.current?.clientWidth ?? 0) === 0) return;
          const layout = savableLayout(api.toJSON());
          const text = JSON.stringify(layout);
          if (text === lastSaved) return;
          lastSaved = text;
          setSetting(layoutKey(def), layout);
        };
        api.onDidLayoutChange(() => {
          clearTimeout(saveTimer.current);
          saveTimer.current = window.setTimeout(save, 500);
        });
        // Not every change raises onDidLayoutChange (floating a group, moving or resizing a
        // floating window), so also compare once a second and save only if it differs.
        saveInterval.current = window.setInterval(save, 1000);
      };

      // Screens that start hidden have zero size; laying out then squashes every panel.
      // Wait until the workspace is actually visible.
      const el = wrapRef.current;
      if (!el || el.clientWidth > 0) init();
      else {
        const ro = new ResizeObserver(() => {
          if (el.clientWidth > 0) {
            ro.disconnect();
            init();
          }
        });
        ro.observe(el);
      }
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
          // Floating windows snap to the workspace edges and to each other while dragged.
          smartGuides={{ snapDistance: 12 }}
          floatingGroupBounds="boundedWithinViewport"
          onReady={onReady}
          theme={themeAbyss}
        />
      </WindowMenuContext.Provider>
      {menu && (
        <div className="context-menu panel-menu" style={{ left: menu.x, top: menu.y, width: MENU_W }}>
          {menu.group && apiRef.current?.groups.includes(menu.group) && (
            <>
              <div className="settings-title">Window</div>
              <div className="window-actions">
                {locationOf(menu.group) !== "floating" && (
                  <button onClick={() => windowAction((api, g) => floatGroup(api, g))} title="Float over the workspace; drag it anywhere">
                    Float
                  </button>
                )}
                <button onClick={() => windowAction((api, g) => popOutGroup(api, g))} title="Its own OS window: any monitor, Windows Snap">
                  Pop out
                </button>
                {locationOf(menu.group) !== "grid" && (
                  <button onClick={() => windowAction((_api, g) => dockGroup(g))} title="Back into the tiled layout">Dock</button>
                )}
              </div>
              <div className="tile-row">
                <span className="muted">Tile</span>
                <div className="tile-grid">
                  {TILES.map((t) => (
                    <button key={t.id} className={`tile tile-${t.id}`} title={t.label} onClick={() => windowAction((api, g) => tileGroup(api, g, t.id))}>
                      <span />
                    </button>
                  ))}
                </div>
              </div>
              <hr />
            </>
          )}
          <div className="settings-title">Panels</div>
          {def.panels.map((p) => (
            <label key={p.id}>
              <input type="checkbox" checked={!!apiRef.current?.getPanel(p.id)} onChange={() => togglePanel(p.id)} />
              {p.title}
            </label>
          ))}
          <hr />
          <button onClick={() => { resetLayout(def.id); setMenu(null); }}>Reset layout</button>
        </div>
      )}
    </div>
  );
}

/**
 * One panel inside its error boundary. When the panel moves into a different window (popped out,
 * or returned), it is re-created there: maps, canvases and observers bind to the window they are
 * created in (MapLibre's drag listeners, animation frames…), so a moved-but-not-rebuilt panel
 * would half-work. Moves within the same window (float / tile / dock) keep it as it is.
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
