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

/** Show a hidden panel: as a tab in `group` if given, otherwise as a floating window. */
export function showPanel(workspaceId: string, panelId: string, group?: DockviewGroupPanel) {
  const ws = workspaces.get()[workspaceId];
  const def = ws?.def.panels.find((p) => p.id === panelId);
  if (!ws || !def) return;
  const existing = ws.api.getPanel(panelId);
  if (existing) {
    existing.api.setActive();
    return;
  }
  ws.api.addPanel({
    id: panelId,
    component: panelId,
    title: def.title,
    renderer: def.renderer,
    ...(group ? { position: { referenceGroup: group } } : { floating: { width: 460, height: 340 } }),
  });
}

export function Workspace({ def }: { def: WorkspaceDef }) {
  const saveTimer = useRef<number>(undefined);

  // dockview renders components by name; wrap each panel in its error boundary.
  const components = useMemo<Record<string, React.FunctionComponent<IDockviewPanelProps>>>(
    () =>
      Object.fromEntries(
        def.panels.map((p) => [
          p.id,
          () => (
            <PanelErrorBoundary name={p.title}>
              <p.component />
            </PanelErrorBoundary>
          ),
        ]),
      ),
    [def],
  );

  const wrapRef = useRef<HTMLDivElement>(null);
  const apiRef = useRef<DockviewApi>(undefined);
  const [menu, setMenu] = useState<{ x: number; y: number; group?: DockviewGroupPanel } | null>(null);
  const [, rerender] = useState(0);

  // Right-click on a tab bar: choose which panels are visible on this screen.
  const onContextMenu = (e: React.MouseEvent) => {
    const target = e.target as HTMLElement;
    const api = apiRef.current;
    if (!api || !target.closest(".dv-tabs-and-actions-container")) return;
    e.preventDefault();
    const group = api.groups.find((g) => g.element.contains(target));
    // Keep the menu on screen (right-hand columns sit against the window edge).
    const x = Math.min(e.clientX, window.innerWidth - 220);
    const y = Math.min(e.clientY, window.innerHeight - (60 + def.panels.length * 28));
    setMenu({ x: Math.max(0, x), y: Math.max(0, y), group });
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

        api.onDidLayoutChange(() => {
          clearTimeout(saveTimer.current);
          saveTimer.current = window.setTimeout(() => {
            // Never save a layout measured while the screen was hidden (zero size).
            if ((wrapRef.current?.clientWidth ?? 0) > 0) setSetting(layoutKey(def), api.toJSON());
          }, 500);
        });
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
      <DockviewReact
        components={components}
        defaultTabComponent={def.hideTabClose ? TabWithoutClose : undefined}
        onReady={onReady}
        theme={themeAbyss}
      />
      {menu && (
        <div className="context-menu panel-menu" style={{ left: menu.x, top: menu.y }}>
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

/** Tab without the ✕ button (workspaces with `hideTabClose`). */
function TabWithoutClose(props: IDockviewPanelHeaderProps) {
  return <DockviewDefaultTab {...props} hideClose />;
}
