// The title bar of a pop-out window, drawn by MCS in place of Windows' (pop-outs have none:
// create_popout_window, src-tauri/src/lib.rs): the window's title, its buttons (📌 keep on top, on
// when it opens; with one group, ⇲ return), then minimize, maximize and close. Drag it to move the
// window (Windows Snap included), double-click to maximize. A window split into several groups
// keeps ⇲ on each group's tab bar (GroupActions). Pop-outs have no ▾ window menu.
import { useContext, useEffect, useState } from "react";
import { t } from "@lingui/core/macro";
import type { DockviewApi } from "dockview-react";
import { api as rust } from "../core/api";
// Bundled by Vite (a plain "/app-icon.svg" exists only on the dev server).
import appIcon from "../../app-icon.svg";
import { WorkspaceContext } from "./GroupActions";
import { setOnTop, useOnTop } from "./onTop";
import { groupsIn, returnToMcs } from "./windowing";

type PopoutWindow = Window & { __MCS_WINDOW_LABEL__?: string };

/** Re-render on any change to the layout (groups added, moved, tabs switched) or to a title
 *  shown in window `win`. */
function useLayoutChanges(dock: DockviewApi, win: Window) {
  const [n, bump] = useState(0);
  useEffect(() => {
    const f = () => bump((k) => k + 1);
    const subs = [dock.onDidLayoutChange(f), dock.onDidAddGroup(f), dock.onDidRemoveGroup(f), dock.onDidActivePanelChange(f)];
    return () => subs.forEach((s) => s.dispose());
  }, [dock]);
  useEffect(() => {
    const subs = groupsIn(dock, win).flatMap((g) => (g.activePanel ? [g.activePanel.api.onDidTitleChange(() => bump((k) => k + 1))] : []));
    return () => subs.forEach((s) => s.dispose());
  }, [dock, win, n]);
}

/** Windows' own look for a maximized window: it covers the screen's work area. */
function looksMaximized(win: Window) {
  return win.outerWidth >= win.screen.availWidth && win.outerHeight >= win.screen.availHeight;
}

/** Titles pop-out window `win` after the panels showing in it, one per group if it is split
 *  (the desktop app copies document.title to the window, for the taskbar and Alt+Tab). */
function usePopoutTitle(win: Window, dock: DockviewApi): string {
  useLayoutChanges(dock, win);
  const { label: screen } = useContext(WorkspaceContext);
  const titles = groupsIn(dock, win).flatMap((g) => (g.activePanel ? [g.activePanel.title ?? g.activePanel.id] : []));
  const title = titles.length ? `${titles.join(", ")}${screen ? ` (${screen})` : ""} - MCS` : "MCS";
  useEffect(() => {
    if (!win.closed) win.document.title = title;
  }, [win, title]);
  return title;
}

/** A browser pop-out (web planner, demo) keeps its browser title bar: only its title is set. */
export function PopoutTitle({ win, dock }: { win: Window; dock: DockviewApi }) {
  usePopoutTitle(win, dock);
  return null;
}

export function PopoutTitleBar({ win, dock }: { win: Window; dock: DockviewApi }) {
  const title = usePopoutTitle(win, dock);
  const { locked } = useContext(WorkspaceContext);
  const onTop = useOnTop(win);
  const label = (win as PopoutWindow).__MCS_WINDOW_LABEL__;
  const [maximized, setMaximized] = useState(() => looksMaximized(win));
  useEffect(() => {
    const f = () => setMaximized(looksMaximized(win));
    win.addEventListener("resize", f);
    return () => win.removeEventListener("resize", f);
  }, [win]);

  const groups = groupsIn(dock, win);

  const act = (action: "drag" | "minimize" | "toggleMaximize") => {
    if (!label) return;
    rust.popoutWindow(label, action).then(setMaximized, () => {});
  };
  const only = groups.length === 1 ? groups[0] : undefined;

  return (
    <div
      className="popout-titlebar"
      onMouseDown={(e) => {
        if (e.button === 0 && e.detail === 1 && !(e.target as HTMLElement).closest("button")) act("drag");
      }}
      onDoubleClick={(e) => {
        if (!(e.target as HTMLElement).closest("button")) act("toggleMaximize");
      }}
    >
      <img className="popout-titlebar-icon" src={appIcon} alt="" draggable={false} />
      <span className="popout-titlebar-title">{title}</span>
      <div className="popout-titlebar-actions group-actions">
        <button
          className={onTop ? "on" : undefined}
          aria-pressed={onTop}
          title={onTop ? t`Kept on top of MCS: click to let it go behind` : t`Keep this window on top of MCS (the newest pop-out kept on top is the top one)`}
          onClick={() => void setOnTop(win, !onTop)}
        >
          📌
        </button>
        {only && !locked && (
          <>
            <button title={t`Return to the MCS window (closing this window does the same)`} onClick={() => returnToMcs(only)}>
              ⇲
            </button>
          </>
        )}
      </div>
      <div className="popout-titlebar-controls">
        <button title={t`Minimize`} onClick={() => act("minimize")}>
          {"—"}
        </button>
        <button title={maximized ? t`Restore` : t`Maximize`} onClick={() => act("toggleMaximize")}>
          {maximized ? "❐" : "☐"}
        </button>
        <button className="popout-titlebar-close" title={t`Close (returns the panels to MCS)`} onClick={() => win.close()}>
          ✕
        </button>
      </div>
    </div>
  );
}
