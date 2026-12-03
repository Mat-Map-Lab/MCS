// Tab-bar parts rendered by dockview inside each group's header:
//  - GroupActions, the buttons at the right of every tab bar: pop the group out into its own OS
//    window (⇱) or, in a popped-out window, return it (⇲); ▾ opens the window menu (pop out /
//    return, add panels here).
//  - PanelTab, every tab: right-click for its menu (close, close others, pop out this tab, add
//    another copy); middle-click closes it.
import { createContext, useContext, useEffect, useState } from "react";
import {
  DockviewDefaultTab,
  type DockviewGroupPanel,
  type IDockviewHeaderActionsProps,
  type IDockviewPanel,
  type IDockviewPanelHeaderProps,
} from "dockview-react";
import { type GroupLocation, locationOf, popOutGroup, returnToMcs } from "./windowing";

/** Opens the window menu at (x, y) in `doc` (the window the click happened in). */
export const WindowMenuContext = createContext<(x: number, y: number, group: DockviewGroupPanel, doc: Document) => void>(() => {});

/** The workspace a tab bar belongs to (provided by Workspace). */
export const WorkspaceContext = createContext<{
  /** Screen name, for pop-out window titles. */
  label?: string;
  /** Tabs without the ✕ button (close from the tab menu or a middle click). */
  hideClose: boolean;
  /** The layout lock (uiLock.tsx) is on: no tab menu, no closing, no pop-out buttons. */
  locked: boolean;
  openTabMenu: (x: number, y: number, doc: Document, panel: IDockviewPanel) => void;
}>({ hideClose: false, locked: false, openTabMenu: () => {} });

/** Every tab: dockview's own, plus a right-click menu and middle-click to close. */
export function PanelTab(props: IDockviewPanelHeaderProps) {
  const ws = useContext(WorkspaceContext);
  return (
    <div
      style={{ display: "contents" }}
      onContextMenu={(e) => {
        const panel = props.containerApi.getPanel(props.api.id);
        if (!panel) return;
        e.preventDefault();
        e.stopPropagation();
        ws.openTabMenu(e.clientX, e.clientY, e.currentTarget.ownerDocument, panel);
      }}
      // Middle button: no auto-scroll on press, close on release (like VS Code / browsers).
      onMouseDown={(e) => e.button === 1 && e.preventDefault()}
      onAuxClick={(e) => {
        if (e.button !== 1) return;
        e.preventDefault();
        if (!ws.locked) props.api.close();
      }}
    >
      <DockviewDefaultTab {...props} hideClose={ws.hideClose} />
    </div>
  );
}

export function GroupActions(props: IDockviewHeaderActionsProps) {
  const openMenu = useContext(WindowMenuContext);
  const { label, locked } = useContext(WorkspaceContext);
  const [location, setLocation] = useState<GroupLocation>(() => locationOf(props.group));
  useEffect(() => {
    setLocation(locationOf(props.group));
    const sub = props.api.onDidLocationChange(() => setLocation(locationOf(props.group)));
    return () => sub.dispose();
  }, [props.api, props.group]);

  // A popped-out window is titled after the panels showing in it, one per group if it is split
  // (Rust copies document.title to the OS window title).
  const { activePanel, containerApi } = props;
  useEffect(() => {
    const at = props.api.location;
    if (location !== "popout" || at.type !== "popout") return;
    const win = at.getWindow();
    const update = () => {
      if (win.closed) return;
      const titles = containerApi.groups
        .filter((g) => g.api.location.type === "popout" && g.api.location.getWindow() === win)
        .flatMap((g) => (g.activePanel ? [g.activePanel.title ?? g.activePanel.id] : []));
      if (titles.length) win.document.title = `${titles.join(", ")}${label ? ` (${label})` : ""} - MCS`;
    };
    update();
    const subs = [containerApi.onDidLayoutChange(update), containerApi.onDidRemoveGroup(update)];
    if (activePanel) subs.push(activePanel.api.onDidTitleChange(update));
    return () => subs.forEach((s) => s.dispose());
  }, [location, props.api, containerApi, activePanel, label]);

  const menuButton = (
    <button
      title="Window: pop out / return, add panels here"
      onClick={(e) => {
        const r = e.currentTarget.getBoundingClientRect();
        openMenu(r.right, r.bottom + 2, props.group, e.currentTarget.ownerDocument);
      }}
    >
      ▾
    </button>
  );

  // Locked: no pop out / return / window menu (dockview still asks for the component).
  if (locked) return <div className="group-actions" />;
  if (location === "popout") {
    return (
      <div className="group-actions">
        <button title="Return to the MCS window (closing this window does the same)" onClick={() => returnToMcs(props.group)}>⇲</button>
        {menuButton}
      </div>
    );
  }
  return (
    <div className="group-actions">
      <button title="Pop out into its own window (drag it anywhere, even to another monitor)" onClick={() => popOutGroup(props.containerApi, props.group)}>
        ⇱
      </button>
      {menuButton}
    </div>
  );
}
