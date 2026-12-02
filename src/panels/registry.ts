// Every dockable module in MCS is listed here (one entry each). To add one: create a folder in src/panels/,
// export a React component, and add one entry to MODULES (with the screen it belongs to). The
// DATA and PLAN workspaces, the tab-bar right-click menu (one column per home screen) and saved
// layouts all work from this list automatically.
import type { FunctionComponent } from "react";
import { FullParamTree } from "../config/FullParamTree";
import { HudPanel } from "./hud/HudPanel";
import { EkfPanel, PrearmPanel, VibePanel } from "./hud/HudPopups";
import { MapPanel } from "./map/MapPanel";
import { QuickPanel } from "./quick/QuickPanel";
import { ActionsPanel } from "./actions/ActionsPanel";
import { MessagesPanel } from "./messages/MessagesPanel";
import { StatusPanel } from "./status/StatusPanel";
import { LogicControlsPanel } from "./logic/LogicControlsPanel";
import { PlanMapPanel } from "./plan/PlanMapPanel";
import { WaypointTablePanel } from "./plan/WaypointTablePanel";
import { PlanToolsPanel } from "./plan/PlanToolsPanel";
import { ParamGroupsPanel } from "../config/ParamGroupsPanel";

/** The screen a module belongs to (its column in the tab-bar right-click menu). */
export type ModuleHome = "data" | "plan" | "config";

export interface PanelDef {
  /** Unique id across MCS; used in saved layouts, so don't rename casually. */
  id: string;
  title: string;
  component: FunctionComponent;
  /** The screen it is native to. Every module can be opened on the DATA and PLAN screens. */
  home: ModuleHome;
  /** "always" keeps the panel alive while its tab is hidden (map, HUD: expensive to rebuild). */
  renderer?: "always" | "onlyWhenVisible";
}

/** Columns of the module menu, in order. */
export const MODULE_HOMES: { id: ModuleHome; label: string }[] = [
  { id: "data", label: "Data" },
  { id: "plan", label: "Plan" },
  { id: "config", label: "Config" },
];

/** Every module. The DATA and PLAN screens both offer all of them (tab-bar right-click). */
export const MODULES: PanelDef[] = [
  // ---- native to DATA
  { id: "hud", title: "HUD", component: HudPanel, home: "data", renderer: "always" },
  { id: "map", title: "Flight Map", component: MapPanel, home: "data", renderer: "always" },
  { id: "quick", title: "Quick", component: QuickPanel, home: "data" },
  { id: "actions", title: "Actions", component: ActionsPanel, home: "data" },
  { id: "messages", title: "Messages", component: MessagesPanel, home: "data" },
  { id: "status", title: "Status", component: StatusPanel, home: "data" },
  // Opened by clicking the HUD's Not Ready to Arm / EKF / VIBE (not in the default layout).
  { id: "prearm", title: "Pre-arm checks", component: PrearmPanel, home: "data" },
  { id: "ekf", title: "EKF status", component: EkfPanel, home: "data" },
  { id: "vibe", title: "Vibration (m/s²)", component: VibePanel, home: "data" },
  // ---- native to PLAN
  { id: "planMap", title: "Planner Map", component: PlanMapPanel, home: "plan", renderer: "always" },
  // The waypoint table (mission / fence / rally / overlays), also handy on DATA while flying.
  { id: "waypoints", title: "Waypoints", component: WaypointTablePanel, home: "plan" },
  { id: "planTools", title: "Mission", component: PlanToolsPanel, home: "plan" },
  // ---- native to CONFIG
  // The Full Parameter Tree with its Refresh / Write / Load / Save buttons (same parameters and
  // pending edits as the CONFIG screen).
  { id: "params", title: "Parameters", component: FullParamTree, home: "config" },
  // Your parameter groups (right-click a parameter → Add to …), tabs per group, editable.
  { id: "paramGroups", title: "Param Groups", component: ParamGroupsPanel, home: "config" },
  // Buttons / switches for logic functions (CONFIG > Logic Functions) and their active lights.
  { id: "logicControls", title: "Logic Controls", component: LogicControlsPanel, home: "config" },
];

export const moduleDef = (id: string) => MODULES.find((m) => m.id === id);

/** Old panel ids in saved layouts → current ids (PLAN had its own copy of Messages). */
export const MODULE_ID_ALIASES: Record<string, string> = { planMessages: "messages" };
