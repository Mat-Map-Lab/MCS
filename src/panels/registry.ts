// Every dockable panel in MCS is listed here, per screen. To add a panel: create a folder in
// src/panels/, export a React component, and add one entry below. The workspace, the
// "Show panel" menu and saved layouts all work from these lists automatically.
import type { FunctionComponent } from "react";
import { FullParamTree } from "../config/FullParamTree";
import { HudPanel } from "./hud/HudPanel";
import { EkfPanel, PrearmPanel, VibePanel } from "./hud/HudPopups";
import { MapPanel } from "./map/MapPanel";
import { QuickPanel } from "./quick/QuickPanel";
import { ActionsPanel } from "./actions/ActionsPanel";
import { MessagesPanel } from "./messages/MessagesPanel";
import { StatusPanel } from "./status/StatusPanel";
import { PlanMapPanel } from "./plan/PlanMapPanel";
import { WaypointTablePanel } from "./plan/WaypointTablePanel";
import { PlanToolsPanel } from "./plan/PlanToolsPanel";

export interface PanelDef {
  /** Unique id within its screen; used in saved layouts, so don't rename casually. */
  id: string;
  title: string;
  component: FunctionComponent;
  /** "always" keeps the panel alive while its tab is hidden (map, HUD: expensive to rebuild). */
  renderer?: "always" | "onlyWhenVisible";
}

export const DATA_PANELS: PanelDef[] = [
  { id: "hud", title: "HUD", component: HudPanel, renderer: "always" },
  { id: "map", title: "Map", component: MapPanel, renderer: "always" },
  { id: "quick", title: "Quick", component: QuickPanel },
  { id: "actions", title: "Actions", component: ActionsPanel },
  { id: "messages", title: "Messages", component: MessagesPanel },
  { id: "status", title: "Status", component: StatusPanel },
  // The PLAN screen's waypoint table, editing the same mission (also handy while flying).
  { id: "waypoints", title: "Waypoints", component: WaypointTablePanel },
  // CONFIG's Full Parameter Tree with its Refresh / Write / Load / Save buttons (same parameters
  // and pending edits as CONFIG).
  { id: "params", title: "Parameters", component: FullParamTree },
  // Opened by clicking the HUD's Not Ready to Arm / EKF / VIBE (not in the default layout).
  { id: "prearm", title: "Pre-arm checks", component: PrearmPanel },
  { id: "ekf", title: "EKF status", component: EkfPanel },
  { id: "vibe", title: "Vibration (m/s²)", component: VibePanel },
];

export const PLAN_PANELS: PanelDef[] = [
  { id: "planMap", title: "Map", component: PlanMapPanel, renderer: "always" },
  { id: "waypoints", title: "Waypoints", component: WaypointTablePanel },
  { id: "planTools", title: "Mission", component: PlanToolsPanel },
  { id: "planMessages", title: "Messages", component: MessagesPanel },
];
