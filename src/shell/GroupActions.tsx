// Tab-bar parts rendered by dockview inside each group's header:
//  - GroupActions, the buttons at the right of every tab bar: pop the group out into its own OS
//    window (⇱) or, in a split pop-out window, return it (⇲); ▾ opens the window menu (pop out,
//    add panels here; not in pop-outs). A pop-out with one group has ⇲ in its title bar.
//  - PanelTab, every tab: right-click for its menu (close, close others, pop out this tab, add
//    another copy); middle-click closes it.
import { t } from "@lingui/core/macro";
import { createContext, useContext, useEffect, useState } from "react";
import {
  DockviewDefaultTab,
  type DockviewGroupPanel,
  type IDockviewHeaderActionsProps,
  type IDockviewPanel,
  type IDockviewPanelHeaderProps,
} from "dockview-react";
import { type GroupLocation, groupsIn, locationOf, popOutGroup, returnToMcs } from "./windowing";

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
  const { locked } = useContext(WorkspaceContext);
  const [location, setLocation] = useState<GroupLocation>(() => locationOf(props.group));
  useEffect(() => {
    setLocation(locationOf(props.group));
    const sub = props.api.onDidLocationChange(() => setLocation(locationOf(props.group)));
    return () => sub.dispose();
  }, [props.api, props.group]);

  // In a pop-out, how many groups share its window: with one, its ⇲ ▾ are in the window's title
  // bar (PopoutTitleBar) instead.
  const { containerApi } = props;
  const [shared, setShared] = useState(false);
  useEffect(() => {
    const at = props.api.location;
    if (location !== "popout" || at.type !== "popout") return;
    const win = at.getWindow();
    const update = () => setShared(groupsIn(containerApi, win).length > 1);
    update();
    const subs = [containerApi.onDidLayoutChange(update), containerApi.onDidAddGroup(update), containerApi.onDidRemoveGroup(update)];
    return () => subs.forEach((s) => s.dispose());
  }, [location, props.api, containerApi]);

  const menuButton = (
    <button
      title={t`Window: pop out / return, add panels here`}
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
    if (!shared) return <div className="group-actions" />;
    return (
      <div className="group-actions">
        <button title={t`Return to the MCS window (closing this window does the same)`} onClick={() => returnToMcs(props.group)}>
          ⇲
        </button>
      </div>
    );
  }
  return (
    <div className="group-actions">
      <button title={t`Pop out into its own window (drag it anywhere, even to another monitor)`} onClick={() => popOutGroup(props.containerApi, props.group)}>
        ⇱
      </button>
      {menuButton}
    </div>
  );
}
