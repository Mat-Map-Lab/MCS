// Buttons at the right of every tab bar: pop the group out into its own OS window, or open the
// window menu (pop out, which panels are shown). In a popped-out window there is a
// single "return" button instead. Rendered by dockview inside each group's header.
import { createContext, useContext, useEffect, useState } from "react";
import type { DockviewGroupPanel, IDockviewHeaderActionsProps } from "dockview-react";
import { dockGroup, type GroupLocation, locationOf, popOutGroup } from "./windowing";

/** Opens the workspace's window menu for a group at a screen point (provided by Workspace). */
/** Opens the window menu at (x, y) in `doc` (the window the click happened in). */
export const WindowMenuContext = createContext<(x: number, y: number, group: DockviewGroupPanel, doc: Document) => void>(() => {});

export function GroupActions(props: IDockviewHeaderActionsProps) {
  const openMenu = useContext(WindowMenuContext);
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
      if (titles.length) win.document.title = `${titles.join(", ")} - MCS`;
    };
    update();
    const subs = [containerApi.onDidLayoutChange(update), containerApi.onDidRemoveGroup(update)];
    if (activePanel) subs.push(activePanel.api.onDidTitleChange(update));
    return () => subs.forEach((s) => s.dispose());
  }, [location, props.api, containerApi, activePanel]);

  if (location === "popout") {
    // Closing the window is what returns a popout to where it came from (dockview restores it);
    // if the window can't be found, dock it instead.
    const returnToMcs = () => {
      const w = props.group.element.ownerDocument.defaultView;
      if (w && w !== window) w.close();
      else dockGroup(props.group);
    };
    return (
      <div className="group-actions">
        <button title="Return to the MCS window (closing this window does the same)" onClick={returnToMcs}>⇲</button>
      </div>
    );
  }
  return (
    <div className="group-actions">
      <button title="Pop out into its own window (drag it anywhere, even to another monitor)" onClick={() => popOutGroup(props.containerApi, props.group)}>
        ⇱
      </button>
      <button
        title="Window: pop out, panels"
        onClick={(e) => {
          const r = e.currentTarget.getBoundingClientRect();
          openMenu(r.right, r.bottom + 2, props.group, e.currentTarget.ownerDocument);
        }}
      >
        ▾
      </button>
    </div>
  );
}
