// Every dockable panel in MCS is listed here. To add a panel: create a folder in src/panels/,
// export a React component, and add one entry below. The Flight Data workspace, the
// "Add panel" menu and saved layouts all work from this list automatically.
import type { FunctionComponent } from "react";
import { HudPanel } from "./hud/HudPanel";
import { MapPanel } from "./map/MapPanel";
import { QuickPanel } from "./quick/QuickPanel";
import { ActionsPanel } from "./actions/ActionsPanel";
import { MessagesPanel } from "./messages/MessagesPanel";
import { StatusPanel } from "./status/StatusPanel";

export interface PanelDef {
  /** Unique id; also used in saved layouts, so don't rename casually. */
  id: string;
  title: string;
  component: FunctionComponent;
  /** "always" keeps the panel alive while its tab is hidden (map, HUD: expensive to rebuild). */
  renderer?: "always" | "onlyWhenVisible";
}

export const PANELS: PanelDef[] = [
  { id: "hud", title: "HUD", component: HudPanel, renderer: "always" },
  { id: "map", title: "Map", component: MapPanel, renderer: "always" },
  { id: "quick", title: "Quick", component: QuickPanel },
  { id: "actions", title: "Actions", component: ActionsPanel },
  { id: "messages", title: "Messages", component: MessagesPanel },
  { id: "status", title: "Status", component: StatusPanel },
];

export const PANEL_BY_ID = new Map(PANELS.map((p) => [p.id, p]));
