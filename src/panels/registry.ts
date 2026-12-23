// Every dockable module in MCS is listed here (one entry each). To add one: create a folder in src/panels/,
// export a React component, and add one entry to MODULES (with the column it is listed under). Every
// workspace screen, the window menu's "add panel" columns and saved layouts all work from this list
// automatically. A panel's dockview id is its instance id (panels/instances.ts), not always the
// module id: use moduleOf(panel.id) to find its module.
//
// Startup (.agents/skills/mcs-startup/SKILL.md): only the HUD and the small DATA modules are
// imported here. The others are lazyModule()s: a module's code (and CSS) loads the first time a
// layout shows it, on any screen, and every one of them loads once startup is over
// (lazyRetry's preloadAll), so opening one later doesn't wait. The maps are lazy too: MapLibre is half of
// the UI's code.
import { createElement, type FunctionComponent } from "react";
import { t } from "@lingui/core/macro";
import { lazyRetry } from "../core/lazyRetry";
import { DEMO, PLANNER } from "../core/platform";
import { notInDemoPanel } from "../shell/NotInDemo";
import { HudPanel } from "./hud/HudPanel";
import { QuickPanel } from "./quick/QuickPanel";
import { ActionsPanel } from "./actions/ActionsPanel";
import { MessagesPanel } from "./messages/MessagesPanel";
import { StatusPanel } from "./status/StatusPanel";
import { moduleOf } from "./instances";
import { PluginPanel, pluginVariants } from "./plugin/PluginPanel";
import { mapVariants } from "./map/mapModes";
import { MapTabSettings } from "./map/MapTabSettings";

/** The screen a module belongs to (its column in the tab-bar right-click menu). "log": REVIEW's
 *  log panels (logReview/LogReview.tsx). */
export type ModuleHome = "data" | "plan" | "vehicle" | "system" | "sim" | "debug" | "log";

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
  /** Its pop-out window (shell/popoutFit.ts): "scaled" (default) is 75% of its size in the grid,
   *  for panels that fill any size (maps, graphs, lists, tile grids); "content" fits the window to
   *  it (smallest without scroll bars), for a panel with a fixed layout of its own (Link Stats). */
  popoutSize?: "content" | "scaled";
  /** Offered once per variant instead of once (the Plugin panel: one row per plugin). */
  variants?: PanelVariants;
  /** The tab's own settings, in its right-click menu (the Map: the mode it opens in). `done`
   *  closes the menu. */
  tabSettings?: FunctionComponent<{ panelId: string; done: () => void }>;
  /** A map: when the first screen shows one, the startup timeline waits for it (ui:map-ready). */
  map?: boolean;
  /** Needs the desktop app (telemetry log files, the logic engine, the MAVLink link): the web demo
   *  lists it in the add-panel menu marked "Not available in the web demo", not added, and shows a
   *  panel saying so where a layout has it (shell/NotInDemo.tsx). */
  notInDemo?: boolean;
  /** Why it can't be added now (the add-panel menu greys its row out, this as its tooltip), or
   *  null. A copy already in a layout stays and says so itself. */
  unavailable?: () => string | null;
}

/**
 * A module the add-panel menu lists once per variant, under each variant's title (no variants:
 * not listed). Every panel of it is a copy (panels/instances) whose setting `key` names its
 * variant, set when it is added; its tab shows that variant's title ("Antenna LOS", "Antenna LOS 2").
 */
export interface PanelVariants {
  /** The per-copy setting holding the variant's value. */
  key: string;
  /** What the menu offers now; `home`: the column a row is under (default: the module's). */
  list(): { value: string; title: string; home?: ModuleHome }[];
  /** A panel's tab title for its variant (null: the module's title). */
  titleOf(value: string): string | null;
  /** Called when list() or titleOf() may give something new. */
  subscribe(fn: () => void): () => void;
  /** Ask for a fresh list (the add-panel menu is opening). */
  refresh?(): void;
}

// Labels and titles are getters: `t` runs where they are shown, in the language of the moment.

/** Columns of the module menu, in order. `under`: drawn below that one's column (when it shows),
 *  to keep the columns about as long as each other. */
export const MODULE_HOMES: { id: ModuleHome; label: string; under?: ModuleHome }[] = [
  {
    id: "data",
    get label() {
      return t({ message: "Flight", context: "screen name: column of the add-panel menu" });
    },
  },
  {
    id: "plan",
    get label() {
      return t({ message: "Mission", context: "screen name: column of the add-panel menu" });
    },
  },
  {
    id: "vehicle",
    get label() {
      return t({ message: "Vehicle", context: "screen name: column of the add-panel menu" });
    },
  },
  {
    id: "system",
    under: "vehicle",
    get label() {
      return t({ message: "Settings", context: "screen name: column of the add-panel menu" });
    },
  },
  {
    id: "sim",
    get label() {
      return t({ message: "Simulate", context: "screen name: column of the add-panel menu" });
    },
  },
  {
    id: "debug",
    under: "sim",
    get label() {
      return t({ message: "Debug", context: "screen name: column of the add-panel menu" });
    },
  },
  {
    id: "log",
    under: "plan",
    get label() {
      return t({ message: "Review", context: "screen name: column of the add-panel menu" });
    },
  },
];

/** A module whose code loads with import() the first time it is shown, or once startup is over
 *  (preloadAll), not at startup; empty until then (a moment: the code is on disk). */
/** Shown (empty) while a module's code loads: aria-busy tells scripts and the e2e tests the screen
 *  isn't ready yet (e2e/README.md). */
const LOADING = createElement("div", { className: "panel-loading", "aria-busy": true });
const lazyModule = (load: () => Promise<FunctionComponent>): FunctionComponent => lazyRetry(load, LOADING).component;

const PrearmPanel = lazyModule(() => import("./hud/HudPopups").then((m) => m.PrearmPanel));
const EkfPanel = lazyModule(() => import("./hud/HudPopups").then((m) => m.EkfPanel));
const VibePanel = lazyModule(() => import("./hud/HudPopups").then((m) => m.VibePanel));
// One map (map/MapView.tsx): each Map tab opens in its own mode (map/mapModes.ts).
const MapPanel = lazyModule(() => import("./map/MapView").then((m) => m.MapPanel));
const SyntheticVisionPanel = lazyModule(() => import("./map3d/Map3dPanel").then((m) => m.SyntheticVisionPanel));
const WaypointTablePanel = lazyModule(() => import("./plan/WaypointTablePanel").then((m) => m.WaypointTablePanel));
const MissionGraphPanel = lazyModule(() => import("./graph/MissionGraphPanel").then((m) => m.MissionGraphPanel));
const TlogPanel = lazyModule(() => import("./tlog/TlogPanel").then((m) => m.TlogPanel));
const PlaybackGraph = lazyModule(() => import("../logReview/PlaybackGraph").then((m) => m.PlaybackGraph));
const LogParamsPanel = lazyModule(() => import("../logReview/LogReview").then((m) => m.LogParamsPanel));
const LogMessagesPanel = lazyModule(() => import("../logReview/LogReview").then((m) => m.LogMessagesPanel));
const TuningPanel = lazyModule(() => import("./tuning/TuningPanel").then((m) => m.TuningPanel));
const ImuPanel = lazyModule(() => import("./tuning/ImuPanel").then((m) => m.ImuPanel));
const FullParamTree = lazyModule(() => import("../vehicle/FullParamTree").then((m) => m.FullParamTree));
const PidTuningPanel = lazyModule(() => import("../vehicle/TuningPanels").then((m) => m.PidTuningPanel));
const PidGraphPanel = lazyModule(() => import("../vehicle/TuningPanels").then((m) => m.PidGraphPanel));
const ParamGroupsPanel = lazyModule(() => import("../vehicle/ParamGroupsPanel").then((m) => m.ParamGroupsPanel));
const LogicControlsPanel = lazyModule(() => import("./logic/LogicControlsPanel").then((m) => m.LogicControlsPanel));
const SimSetupPanel = lazyModule(() => import("./sim/SimSetupPanel").then((m) => m.SimSetupPanel));
const SimLogPanel = lazyModule(() => import("./sim/SimLogPanel").then((m) => m.SimLogPanel));
const SystemLogPanel = lazyModule(() => import("./debug/SystemLogPanel").then((m) => m.SystemLogPanel));
const LinkStatsPanel = lazyModule(() => import("./linkStats/LinkStatsPanel").then((m) => m.LinkStatsPanel));
const MavlinkInspectorPanel = lazyModule(() => import("./debug/MavlinkInspectorPanel").then((m) => m.MavlinkInspectorPanel));
const VideoPanel = lazyModule(() => import("./video/VideoPanel").then((m) => m.VideoPanel));
const JoystickPanel = lazyModule(() => import("./joystick/JoystickPanel").then((m) => m.JoystickPanel));

/** Every module. Every workspace screen offers all of them (tab-bar right-click), REVIEW too. */
export const MODULES: PanelDef[] = (
  [
    // ---- native to DATA
    {
      id: "hud",
      get title() {
        return t({ message: "HUD", context: "panel name: head-up display" });
      },
      component: HudPanel,
      home: "data",
      renderer: "always",
      resizePriority: "low",
    },
    // The map, one tab per mode it opens in: Flight Map, Mission Map (edit the plan), Start
    // Position, Log Map (map/mapModes.ts); the tab's settings change it.
    {
      id: "omniMap",
      get title() {
        return t({ message: "Map", context: "panel name" });
      },
      component: MapPanel,
      home: "data",
      renderer: "always",
      multi: true,
      resizePriority: "high",
      map: true,
      variants: mapVariants,
      tabSettings: MapTabSettings,
    },
    // The 3D terrain from the cockpit with the HUD over it (issue #204).
    {
      id: "synthVision",
      get title() {
        return t`Synthetic Vision`;
      },
      component: SyntheticVisionPanel,
      home: "data",
      renderer: "always",
      multi: true,
      resizePriority: "high",
    },
    {
      id: "quick",
      get title() {
        return t({ message: "Quick", context: "panel name: big readouts" });
      },
      component: QuickPanel,
      home: "data",
      multi: true,
    },
    {
      id: "actions",
      get title() {
        return t({ message: "Actions", context: "panel name" });
      },
      component: ActionsPanel,
      home: "data",
    },
    {
      id: "messages",
      get title() {
        return t({ message: "Messages", context: "panel name" });
      },
      component: MessagesPanel,
      home: "data",
      multi: true,
    },
    {
      id: "status",
      get title() {
        return t({ message: "Status", context: "panel name: every telemetry value" });
      },
      component: StatusPanel,
      home: "data",
      multi: true,
    },
    // Play back a telemetry log; what is being recorded.
    {
      id: "tlog",
      get title() {
        return t`Log Playback`;
      },
      component: TlogPanel,
      home: "log",
      notInDemo: true,
    },
    // Live graphs of any of the vehicle's values; each copy picks its own. ("Data Graph": the id is
    // kept, it is saved in layouts; VEHICLE > Tuning's PID loop graph is the PID Graph panel.)
    {
      id: "tuning",
      get title() {
        return t`Data Graph`;
      },
      component: TuningPanel,
      home: "data",
      multi: true,
    },
    // How well the telemetry link is doing: bytes, packets, losses, gaps, radio signal, with trends
    // (mcs-vehicle link_stats.rs); each copy picks its own graph. Desktop only: the browser planner
    // has no link (nor link_stats); the web demo lists it, marked.
    ...(PLANNER
      ? []
      : [
          {
            id: "linkStats",
            get title() {
              return t`Link Stats`;
            },
            component: LinkStatsPanel,
            home: "data",
            multi: true,
            notInDemo: true,
            popoutSize: "content",
          } satisfies PanelDef,
        ]),
    // An RTSP camera, a web stream or a capture device; each copy its own. Desktop only: a browser
    // can't reach a camera's RTSP, nor other servers' streams.
    ...(PLANNER
      ? []
      : [
          {
            id: "video",
            get title() {
              return t({ message: "Video", context: "panel name" });
            },
            component: VideoPanel,
            home: "data",
            multi: true,
            notInDemo: true,
          } satisfies PanelDef,
        ]),
    // Every onboard gyro and accelerometer on one graph per axis, and how far apart they are.
    {
      id: "imu",
      get title() {
        return t`Gyro / Accel`;
      },
      component: ImuPanel,
      home: "data",
    },
    // Opened by clicking the HUD's Not Ready to Arm / EKF / VIBE (not in the default layout).
    {
      id: "prearm",
      get title() {
        return t`Pre-arm checks`;
      },
      component: PrearmPanel,
      home: "data",
    },
    {
      id: "ekf",
      get title() {
        return t`EKF status`;
      },
      component: EkfPanel,
      home: "data",
    },
    {
      id: "vibe",
      get title() {
        return t`Vibration (m/s²)`;
      },
      component: VibePanel,
      home: "data",
    },
    // ---- native to PLAN
    // The waypoint table (mission / fence / rally / overlays), also handy on DATA while flying.
    // "waypoints": the Mission panel (the id is kept: it is saved in layouts).
    {
      id: "waypoints",
      get title() {
        return t({ message: "Mission", context: "panel name: the waypoint table" });
      },
      component: WaypointTablePanel,
      home: "plan",
      multi: true,
    },
    // The mission along its route as a graph (height above terrain, altitude, climb angle, distance
    // and elevation angle from home, turns); each copy picks its own graph.
    {
      id: "missionGraph",
      get title() {
        return t`Mission Graph`;
      },
      component: MissionGraphPanel,
      home: "plan",
      multi: true,
    },
    // A plugin's page (SETTINGS > Plugins), listed under each plugin's name. Kept alive while hidden:
    // a page can be large to reload and holds the user's work in it.
    {
      id: "plugin",
      get title() {
        return t({ message: "Plugin", context: "panel name" });
      },
      component: PluginPanel,
      home: "plan",
      renderer: "always",
      multi: true,
      variants: pluginVariants,
    },
    // ---- native to VEHICLE
    // The Full Parameter Tree with its Refresh / Write / Load / Save buttons (same parameters and
    // pending edits as VEHICLE > Full Parameter Tree).
    {
      id: "params",
      get title() {
        return t`Parameters`;
      },
      component: FullParamTree,
      home: "vehicle",
    },
    // Your parameter groups (right-click a parameter → Add to …), tabs per group, editable.
    {
      id: "paramGroups",
      get title() {
        return t`Param Groups`;
      },
      component: ParamGroupsPanel,
      home: "vehicle",
    },
    // VEHICLE > Tuning's sections, one at a time per copy (each is many fields), and its live PID
    // loop graph, mirrored (same loop and settings), with the GCS_PID_MASK editor (TuningPanels.tsx).
    {
      id: "pidTuning",
      get title() {
        return t`PID Tuning`;
      },
      component: PidTuningPanel,
      home: "vehicle",
      multi: true,
    },
    {
      id: "pidGraph",
      get title() {
        return t`PID Graph`;
      },
      component: PidGraphPanel,
      home: "vehicle",
    },
    // ---- native to SYSTEM
    // Buttons / switches for logic functions (SETTINGS > Logic Functions) and their active lights.
    {
      id: "logicControls",
      get title() {
        return t`Logic Controls`;
      },
      component: LogicControlsPanel,
      home: "system",
      notInDemo: true,
    },
    // Drive the vehicle with a gamepad: its setup, the live sticks, On / Off (src/joystick; Rust: mcs-joystick).
    // Desktop only: the browser planner has no game controllers (nor joystick_preset); the web demo lists it, marked.
    ...(PLANNER
      ? []
      : [
          {
            id: "joystick",
            get title() {
              return t`Joystick`;
            },
            component: JoystickPanel,
            home: "system",
            notInDemo: true,
          } satisfies PanelDef,
        ]),
    // ---- native to SIMULATE (ArduPilot SITL; options shared through the `sim.options` setting)
    {
      id: "simSetup",
      get title() {
        return t({ message: "Simulator", context: "panel name" });
      },
      component: SimSetupPanel,
      home: "sim",
      popoutSize: "content",
    },
    {
      id: "simLog",
      get title() {
        return t`Simulator Log`;
      },
      component: SimLogPanel,
      home: "sim",
    },
    // ---- native to REVIEW: the log open (logReview/), each under the log bar (open, close…).
    // The graph, and the playback's timeline while its log plays (controls, bookmarks).
    {
      id: "logGraph",
      get title() {
        return t`Log Graph`;
      },
      component: PlaybackGraph,
      home: "log",
      resizePriority: "high",
      notInDemo: true,
    },
    {
      id: "logParams",
      get title() {
        return t`Log Parameters`;
      },
      component: LogParamsPanel,
      home: "log",
      notInDemo: true,
    },
    {
      id: "logMessages",
      get title() {
        return t`Log Messages`;
      },
      component: LogMessagesPanel,
      home: "log",
      notInDemo: true,
    },
    // ---- for finding problems (no screen of their own)
    // MCS's own log (src-tauri/src/syslog.rs): link, tiles, terrain, SITL, panics, UI errors.
    {
      id: "systemLog",
      get title() {
        return t`System Log`;
      },
      component: SystemLogPanel,
      home: "debug",
    },
    // Every MAVLink message type on the link with its rate and latest values (mcs-vehicle inspector.rs).
    {
      id: "mavlinkInspector",
      get title() {
        return t`MAVLink Inspector`;
      },
      component: MavlinkInspectorPanel,
      home: "debug",
      notInDemo: true,
    },
  ] satisfies PanelDef[]
).map((m): PanelDef =>
  // Copied with its getters (a spread would fix the title in the language of the moment).
  DEMO && m.notInDemo
    ? Object.defineProperties({} as PanelDef, { ...Object.getOwnPropertyDescriptors(m), component: { value: notInDemoPanel(() => m.title), enumerable: true } })
    : m,
);

/** A module of `panels` (a workspace's own list: WorkspaceDef.panels) by its id, or by the id of
 *  one of its panel instances ("quick~…"). */
export const panelDefIn = (panels: PanelDef[], id: string) => panels.find((m) => m.id === moduleOf(id));

/** A module of MODULES by its id, or by the id of one of its panel instances ("quick~…"). */
export const moduleDef = (id: string) => panelDefIn(MODULES, id);

/** Old panel ids in saved layouts → current ids (PLAN had its own copy of Messages; FLIGHT its
 *  own Log Graph, now REVIEW's on any screen). */
export const MODULE_ID_ALIASES: Record<string, string> = { planMessages: "messages", playbackGraph: "logGraph" };
