// A dockable workspace (used by the DATA and PLAN screens). Panels can be dragged into tabs,
// splits or floating windows; each workspace saves its arrangement separately.
import { useCallback, useMemo, useRef } from "react";
import {
  DockviewReact,
  type DockviewApi,
  type DockviewReadyEvent,
  type IDockviewPanelProps,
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
}

interface LiveWorkspace {
  def: WorkspaceDef;
  api: DockviewApi;
}

/** Workspaces currently on screen, for the settings menu (add panel / reset layout). */
export const workspaces = createStore<Record<string, LiveWorkspace>>({});

// v2: layouts saved by v1 could have been measured while hidden (squashed panels).
const layoutKey = (id: string) => `layout.${id}.v2`;

export function resetLayout(id: string) {
  const ws = workspaces.get()[id];
  if (ws) ws.def.defaultLayout(ws.api);
}

export function showPanel(workspaceId: string, panelId: string) {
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
    floating: { width: 460, height: 340 },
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

  const onReady = useCallback(
    (e: DockviewReadyEvent) => {
      const api = e.api;
      workspaces.update((w) => ({ ...w, [def.id]: { def, api } }));

      const init = () => {
        const known = new Set(def.panels.map((p) => p.id));
        const saved = getSetting<unknown>(layoutKey(def.id), null);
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
            if ((wrapRef.current?.clientWidth ?? 0) > 0) setSetting(layoutKey(def.id), api.toJSON());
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
    <div className="workspace" ref={wrapRef}>
      <DockviewReact components={components} onReady={onReady} theme={themeAbyss} />
    </div>
  );
}
