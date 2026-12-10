// Every dockable module in MCS is listed here (one entry each). To add one: create a folder in src/panels/,
// export a React component, and add one entry to MODULES (with the column it is listed under). Every
// workspace screen, the window menu's "add panel" columns and saved layouts all work from this list
// automatically. A panel's dockview id is its instance id (panels/instances.ts), not always the
// module id: use moduleOf(panel.id) to find its module.
import { Suspense, createElement, lazy, type FunctionComponent } from "react";
import { FullParamTree } from "../vehicle/FullParamTree";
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
import { ParamGroupsPanel } from "../vehicle/ParamGroupsPanel";
import { moduleOf } from "./instances";
import { SimLogPanel } from "./sim/SimLogPanel";
import { SimMapPanel } from "./sim/SimMapPanel";
import { SimSetupPanel } from "./sim/SimSetupPanel";
import { SystemLogPanel } from "./debug/SystemLogPanel";
import { MavlinkInspectorPanel } from "./debug/MavlinkInspectorPanel";
import { PluginPanel, pluginVariants } from "./plugin/PluginPanel";

/** The screen a module belongs to (its column in the tab-bar right-click menu). */
export type ModuleHome = "data" | "plan" | "vehicle" | "system" | "sim" | "debug";

export interface PanelDef {
  /** Unique id across MCS; used in saved layouts, so don't rename casually. */
  id: string;
  title: string;
  component: FunctionComponent;
  /** The screen it is native to. Every module can be opened on the DATA and PLAN screens. */
  home: ModuleHome;
  /** "always" keeps the panel alive while its tab is hidden (map, HUD: expensive to rebuild). */
  renderer?: "always" | "onlyWhenVisible";
  /** Can be open more than once on a screen (each copy with its own settings: panels/instances).
   *  Others are one per screen: "add" moves the open one instead. */
  multi?: boolean;
  /** Window resizes go to "high" groups first (maps) and to "low" ones last (HUD). */
  resizePriority?: "high" | "low";
  /** Offered once per variant instead of once (the Plugin panel: one row per plugin). */
  variants?: PanelVariants;
}

/**
 * A module the add-panel menu lists once per variant, under each variant's title (no variants:
 * not listed). Every panel of it is a copy (panels/instances) whose setting `key` names its
 * variant, set when it is added; its tab shows that variant's title ("Antenna LOS", "Antenna LOS 2").
 */
export interface PanelVariants {
  /** The per-copy setting holding the variant's value. */
  key: string;
  /** What the menu offers now. */
  list(): { value: string; title: string }[];
  /** A panel's tab title for its variant (null: the module's title). */
  titleOf(value: string): string | null;
  /** Called when list() or titleOf() may give something new. */
  subscribe(fn: () => void): () => void;
  /** Ask for a fresh list (the add-panel menu is opening). */
  refresh?(): void;
}

/** Columns of the module menu, in order. */
export const MODULE_HOMES: { id: ModuleHome; label: string }[] = [
  { id: "data", label: "Data" },
  { id: "plan", label: "Plan" },
  { id: "vehicle", label: "Vehicle" },
  { id: "system", label: "System" },
  { id: "sim", label: "Simulation" },
  { id: "debug", label: "Debug" },
];

// Telemetry Logs: its code and CSS (tlog.css) load when the tab first shows, not at startup.
const LazyTlogPanel = lazy(() => import("./tlog/TlogPanel").then((m) => ({ default: m.TlogPanel })));
const TlogPanel: FunctionComponent = () => createElement(Suspense, { fallback: null }, createElement(LazyTlogPanel));
// Mission Graph: loads when the panel first shows (its code and graph.css), not at startup.
const LazyMissionGraphPanel = lazy(() => import("./graph/MissionGraphPanel").then((m) => ({ default: m.MissionGraphPanel })));
const MissionGraphPanel: FunctionComponent = () => createElement(Suspense, { fallback: null }, createElement(LazyMissionGraphPanel));
// The live graphs: their code loads when the tab first shows, not at startup.
const LazyTuningPanel = lazy(() => import("./tuning/TuningPanel").then((m) => ({ default: m.TuningPanel })));
const TuningPanel: FunctionComponent = () => createElement(Suspense, { fallback: null }, createElement(LazyTuningPanel));
const LazyImuPanel = lazy(() => import("./tuning/ImuPanel").then((m) => ({ default: m.ImuPanel })));
const ImuPanel: FunctionComponent = () => createElement(Suspense, { fallback: null }, createElement(LazyImuPanel));

/** Every module. The DATA and PLAN screens both offer all of them (tab-bar right-click). */
export const MODULES: PanelDef[] = [
  // ---- native to DATA
  { id: "hud", title: "HUD", component: HudPanel, home: "data", renderer: "always", resizePriority: "low" },
  { id: "map", title: "Flight Map", component: MapPanel, home: "data", renderer: "always", multi: true, resizePriority: "high" },
  { id: "quick", title: "Quick", component: QuickPanel, home: "data", multi: true },
  { id: "actions", title: "Actions", component: ActionsPanel, home: "data" },
  { id: "messages", title: "Messages", component: MessagesPanel, home: "data", multi: true },
  { id: "status", title: "Status", component: StatusPanel, home: "data", multi: true },
  // Play back a telemetry log; what is being recorded.
  { id: "tlog", title: "Telemetry Logs", component: TlogPanel, home: "data" },
  // Live graphs of any of the vehicle's values; each copy picks its own.
  { id: "tuning", title: "Tuning", component: TuningPanel, home: "data", multi: true },
  // Every onboard gyro and accelerometer on one graph per axis, and how far apart they are.
  { id: "imu", title: "Gyro / Accel", component: ImuPanel, home: "data" },
  // Opened by clicking the HUD's Not Ready to Arm / EKF / VIBE (not in the default layout).
  { id: "prearm", title: "Pre-arm checks", component: PrearmPanel, home: "data" },
  { id: "ekf", title: "EKF status", component: EkfPanel, home: "data" },
  { id: "vibe", title: "Vibration (m/s²)", component: VibePanel, home: "data" },
  // ---- native to PLAN
  { id: "planMap", title: "Planner Map", component: PlanMapPanel, home: "plan", renderer: "always", resizePriority: "high" },
  // The waypoint table (mission / fence / rally / overlays), also handy on DATA while flying.
  // "waypoints": the Mission panel (the id is kept: it is saved in layouts).
  { id: "waypoints", title: "Mission", component: WaypointTablePanel, home: "plan", multi: true },
  // The mission along its route as a graph (height above terrain, altitude, climb angle, distance
  // and elevation angle from home, turns); each copy picks its own graph.
  { id: "missionGraph", title: "Mission Graph", component: MissionGraphPanel, home: "plan", multi: true },
  // A plugin's page (SYSTEM > Plugins), listed under each plugin's name. Kept alive while hidden:
  // a page can be large to reload and holds the user's work in it.
  { id: "plugin", title: "Plugin", component: PluginPanel, home: "plan", renderer: "always", multi: true, variants: pluginVariants },
  // ---- native to VEHICLE
  // The Full Parameter Tree with its Refresh / Write / Load / Save buttons (same parameters and
  // pending edits as VEHICLE > Full Parameter Tree).
  { id: "params", title: "Parameters", component: FullParamTree, home: "vehicle" },
  // Your parameter groups (right-click a parameter → Add to …), tabs per group, editable.
  { id: "paramGroups", title: "Param Groups", component: ParamGroupsPanel, home: "vehicle" },
  // ---- native to SYSTEM
  // Buttons / switches for logic functions (SYSTEM > Logic Functions) and their active lights.
  { id: "logicControls", title: "Logic Controls", component: LogicControlsPanel, home: "system" },
  // ---- native to SIMULATION (ArduPilot SITL; options shared through the `sim.options` setting)
  { id: "simSetup", title: "Simulator", component: SimSetupPanel, home: "sim" },
  { id: "simMap", title: "Start Position", component: SimMapPanel, home: "sim", renderer: "always", resizePriority: "high" },
  { id: "simLog", title: "Simulator Log", component: SimLogPanel, home: "sim" },
  // ---- for finding problems (no screen of their own)
  // MCS's own log (src-tauri/src/syslog.rs): link, tiles, terrain, SITL, panics, UI errors.
  { id: "systemLog", title: "System Log", component: SystemLogPanel, home: "debug" },
  // Every MAVLink message type on the link with its rate and latest values (mcs-vehicle inspector.rs).
  { id: "mavlinkInspector", title: "MAVLink Inspector", component: MavlinkInspectorPanel, home: "debug" },
];

/** A module by its id, or by the id of one of its panel instances ("quick~…"). */
export const moduleDef = (id: string) => MODULES.find((m) => m.id === moduleOf(id));

/** Old panel ids in saved layouts → current ids (PLAN had its own copy of Messages). */
export const MODULE_ID_ALIASES: Record<string, string> = { planMessages: "messages" };
