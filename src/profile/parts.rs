//! What a profile can hold: the parts, their settings and the panels', by the app's names
//! (src/profiles/profile.ts), which never change.

use crate::dock::Panel;
use mcs_ui::i18n::Msg;
use mcs_ui::{msg, tr};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Group {
    Screens,
    Look,
    Settings,
    /// Off unless ticked: it may not suit another PC.
    Computer,
}

impl Group {
    pub const ALL: [Self; 4] = [Self::Screens, Self::Look, Self::Settings, Self::Computer];

    pub fn title(self) -> &'static str {
        match self {
            Self::Screens => tr!("profile part group" => "Screens"),
            Self::Look => tr!("profile part group" => "Layout and look"),
            Self::Settings => tr!("profile part group" => "Settings"),
            Self::Computer => tr!("profile part group" => "This computer"),
        }
    }
}

/// A part made of plain settings.
pub struct Category {
    pub id: &'static str,
    pub name: Msg,
    pub hint: Msg,
    pub group: Group,
    pub keys: &'static [&'static str],
}

const fn category(id: &'static str, name: Msg, group: Group, hint: Msg, keys: &'static [&'static str]) -> Category {
    Category { id, name, hint, group, keys }
}

pub const LOGIC: Category = category(
    "logic",
    msg!("Logic functions"),
    Group::Settings,
    msg!("Every logic function and its buttons / switches (replaces the ones here)"),
    &[],
);

/// ArduPilot's documentation files, for files only: a preset stays on this PC, which has them.
pub const DOCS: Category = category(
    "paramDocs",
    msg!("Parameter dictionary (for offline use)"),
    Group::Computer,
    msg!("The parameter dictionaries on this PC (SETTINGS > Online services), for each release; about 300 KB each"),
    &[],
);

pub const SCREENS: &str = "screens.v1";
pub const HUD_LAYOUT: &str = "hud.layout.v1";
pub const HUD_ITEMS: &str = "hud.userItems.v1";
/// What the user's own HUD elements are called in the layout.
pub const HUD_OWN: &str = "user:";
pub const CONFIRMATIONS: &str = "confirm.styles.v1";
pub const UNITS: &str = "units.v2";
pub const ACTIONS: &str = "actions.grid.v2";
pub const ACTION_PRESETS: &str = "actions.presets.v1";

pub const CATEGORIES: [Category; 17] = [
    category(
        "screenList",
        msg!("Screen list"),
        Group::Look,
        msg!("Order, names and icons of the screens; hidden built-in screens"),
        &[SCREENS],
    ),
    category(
        "hud",
        msg!("HUD layout"),
        Group::Look,
        msg!("HUD elements, AOA zones, the speed tape's airspeed and colors, target markers, horizon style, HUD presets"),
        &[
            HUD_LAYOUT,
            "hud.aoaZones.v1",
            "hud.speedBands.v1",
            "hud.speedSource.v1",
            "hud.altSource.v1",
            "hud.targets.v1",
            HUD_ITEMS,
            "hud.horizon.v1",
            "hud.presets.v1",
            "hud.preset.active",
            "layout.hud.grid",
            "layout.hud.preview",
            "layout.hud.shape",
            "layout.hud.snap",
        ],
    ),
    category(
        "actions",
        msg!("Actions tab"),
        Group::Look,
        msg!("The button grids: Main and the presets for other vehicle types, their tiles and lock; the button bank's Hide used; the altitude frame"),
        &[ACTIONS, ACTION_PRESETS, "actions.altFrame", "actions.bank.hideUsed"],
    ),
    category(
        "confirm",
        msg!("Confirmations"),
        Group::Look,
        msg!("How each risky button asks (SETTINGS > Confirmations)"),
        &[CONFIRMATIONS],
    ),
    category(
        "adsb",
        msg!("ADS-B traffic"),
        Group::Look,
        msg!("Whether the Flight Map shows ADS-B aircraft; their icons, alerts, range, altitude and types"),
        &["adsb.display.v1"],
    ),
    category(
        "theme",
        msg!("Theme"),
        Group::Look,
        msg!("Colors in use and your saved themes"),
        &["theme.current.v1", "theme.presets.v1"],
    ),
    category(
        "units",
        msg!("Units"),
        Group::Settings,
        msg!("Metric / imperial choice per quantity; position format (degrees, UTM, MGRS)"),
        &[UNITS, "coords.format.v1"],
    ),
    category(
        "maps",
        msg!("Map settings"),
        Group::Settings,
        msg!(
            "Base map and source per kind, Online, your tile servers, the flight track length, the terrain \
         source (SRTM or Terrain Tiles), the 3D views' terrain radius"
        ),
        &[
            "map.type",
            "map.kindSource",
            "map.online",
            "map.sectional",
            "map.overlay",
            "map.customServers.v1",
            "map.trackLength",
            "terrain.source",
            "map3d.terrainRadius",
            "synthVision.terrainRadius",
        ],
    ),
    category(
        "params",
        msg!("Parameter groups and favorites"),
        Group::Settings,
        msg!(
            "Parameter groups, favorites, tree width; VEHICLE page options (servo arrow steps, stick mode, compass autosave, accel auto-continue, \
         battery cell counts, DroneCAN connection type and update checks; Tuning: more PID terms, roll and pitch together, folded sections, the \
         live graph's loop, window and rate)"
        ),
        &[
            "params.groups",
            "params.favourites",
            "params.groupTab",
            "params.treeWidth",
            "setup.servoSteps.v1",
            "setup.servoStepIdx",
            "setup.servoEquidistant",
            "setup.radio.stickMode",
            "setup.compass.autosave",
            "setup.accel.autoContinue",
            "setup.battery.cells.v1",
            "dronecan.options.v1",
            "dronecan.checkUpdates",
            "vehicleTuning.moreTerms",
            "vehicleTuning.rollPitchTogether",
            "vehicleTuning.collapsed",
            "vehicleTuning.graph.open",
            "vehicleTuning.graph.loop",
            "vehicleTuning.graph.window",
            "vehicleTuning.graph.rate",
        ],
    ),
    category(
        "joystick",
        msg!("Joystick"),
        Group::Settings,
        msg!("The joystick / gamepad profiles (axes on any device, reverse, expo, deadzone, buttons, send rate) for each kind of vehicle"),
        &["joystick.setups.v3"],
    ),
    category(
        "missionPlanning",
        msg!("Mission planning"),
        Group::Settings,
        msg!("The terrain caution distance the mission table and Mission Graph mark legs by; runway dimensions"),
        &["plan.clearance", "plan.runwayDims"],
    ),
    category(
        "sim",
        msg!("Simulator options"),
        Group::Settings,
        msg!("SIMULATE: vehicle, start position, speed-up, custom build, extra arguments"),
        &["sim.options"],
    ),
    category(
        "system",
        msg!("Other system settings"),
        Group::Settings,
        msg!(
            "Pull params on connect; reconnecting by itself after a serial link drops; layout lock; keeping Windows awake while connected; spoken \
         alerts and the voice; recording telemetry logs; logic functions paused during playback; smooth playback; motion smoothing"
        ),
        &[
            "conn.pullParams",
            "conn.autoReconnect",
            "ui.locked",
            "system.keepAwake",
            "speech.alerts.v1",
            "speech.voice.v1",
            "tlog.record",
            "tlog.pauseLogic",
            "tlog.smoothPlayback",
            "motion.smoothing",
        ],
    ),
    category(
        "connection",
        msg!("Connection fields"),
        Group::Computer,
        msg!(
            "Port, baud rate, host and UDP / TCP ports last used, the DroneCAN SLCAN port and multicast interface (COM ports differ per PC); this \
         GCS's MAVLink system id (each ground station has its own)"
        ),
        &[
            "conn.port",
            "conn.baud",
            "conn.host",
            "conn.udpPort",
            "conn.tcpPort",
            "dronecan.port",
            "conn.gcsSysid",
        ],
    ),
    category(
        "dataDir",
        msg!("Map and terrain data folder"),
        Group::Computer,
        msg!("A folder on this PC: the other PC may not have it"),
        &["data.dir"],
    ),
    category(
        "tlogDir",
        msg!("Telemetry log folder"),
        Group::Computer,
        msg!("A folder on this PC: the other PC may not have it"),
        &["tlog.dir"],
    ),
    category(
        "rtkBases",
        msg!("RTK base positions"),
        Group::Computer,
        msg!("Base station positions saved after a survey-in (SETTINGS > RTK / GPS Inject): they belong to the spots where the base stood"),
        &["rtk.positions.v1"],
    ),
];

/// A part's place in the lists above, screens apart.
pub fn find(id: &str) -> Option<&'static Category> {
    const EXTRA: [&Category; 2] = [&LOGIC, &DOCS];
    CATEGORIES.iter().chain(EXTRA).find(|c| c.id == id && c.is_here())
}

impl Category {
    /// A page in a browser has none of what these are for.
    pub fn is_here(&self) -> bool {
        const PC: [&str; 7] = ["logic", "paramDocs", "joystick", "connection", "dataDir", "tlogDir", "rtkBases"];
        crate::platform::DESKTOP || !PC.contains(&self.id)
    }
}

/// What the user saved by name, which "MCS defaults" leaves alone.
pub const KEPT_BY_DEFAULTS: [&str; 6] = [
    "theme.presets.v1",
    "hud.presets.v1",
    ACTION_PRESETS,
    "map.customServers.v1",
    "params.groups",
    "params.favourites",
];

/// The app's panels: its id, the title here, and the settings of one panel of it. The first copy
/// has the plain key, another `<key>@<copy>`.
pub struct Module {
    pub id: &'static str,
    pub title: &'static str,
    pub keys: &'static [&'static str],
}

const fn module(id: &'static str, title: &'static str, keys: &'static [&'static str]) -> Module {
    Module { id, title, keys }
}

/// One panel of the app is three here: which, its mode says.
pub const MAP: &str = "omniMap";
pub const MAP_MODE: &str = "omniMap.mode";

const MODULES: [Module; 36] = [
    module(
        "hud",
        "HUD",
        &[
            "hud.background",
            "hud.shows",
            "hud.videoCrop",
            "synthVision.exaggeration",
            "synthVision.ground",
            "synthVision.hidden",
            "synthVision.overlay",
            "synthVision.type",
            "synthVision.waypoints",
        ],
    ),
    module(MAP, "Flight Map", MAP_KEYS),
    module(MAP, "Mission Map", MAP_KEYS),
    module(MAP, "Log Map", MAP_KEYS),
    module("quick", "Quick", &QUICK),
    module("actions", "Actions", &["actions.altFrame", "actions.shown"]),
    module("messages", "Messages", &[]),
    module("status", "Status", &[]),
    module("tlog", "Log Playback", &[]),
    module("tuning", "Data Graph", &["tuning.series.v1", "tuning.window", "tuning.rate"]),
    module("linkStats", "Link Stats", &["linkStats.trend", "linkStats.span", "linkStats.view"]),
    // Which of this PC's streams it shows (the streams themselves are never in a profile).
    module("video", "Video", &["video.panel.v1"]),
    module("imu", "Gyro / Accel", &["imu.window", "imu.rate", "imu.view", "imu.apCheck"]),
    module("prearm", "Pre-arm checks", &[]),
    module("ekf", "EKF status", &[]),
    module("vibe", "Vibration (m/s²)", &[]),
    module("waypoints", "Mission", &["plan.colWidths", "plan.rawParams"]),
    module("missionGraph", "Mission Graph", &["plan.graph"]),
    module("elements", "Elements", &["elements.listHeight", "elements.listWidth"]),
    module("undoHistory", "Undo History", &[]),
    module("plugin", "Plugin", &["plugin.panel.id"]),
    module("params", "Parameters", &["params.treeWidth"]),
    module("paramGroups", "Param Groups", &["params.groupTab"]),
    module("pidTuning", "PID Tuning", &["pidTuning.section"]),
    module(
        "pidGraph",
        "PID Graph",
        &["vehicleTuning.graph.loop", "vehicleTuning.graph.window", "vehicleTuning.graph.rate"],
    ),
    module("logicControls", "Logic Controls", &["controls.hidden"]),
    module("joystick", "Joystick", &[]),
    module("simSetup", "Simulator", &[]),
    module("simLog", "Simulator Log", &[]),
    module("logGraph", "Log Graph", &["logReview.mission", "logReview.messages", "logReview.graphLevels"]),
    module("logParams", "Log Parameters", &[]),
    module("logMessages", "Log Messages", &["logReview.levels"]),
    module("systemLog", "System Log", &["debug.log.level"]),
    module("mavlinkInspector", "MAVLink Inspector", &["debug.inspector.gcs"]),
    // Former ids.
    module("planMessages", "Messages", &[]),
    module("playbackGraph", "Log Graph", &[]),
];

pub const QUICK: [&str; 5] = ["quick.fields", "quick.columns", "quick.rows", "quick.colors", "quick.textScale"];

/// The app's, then the Mission Map's and the 3D view's as they are kept here.
const MAP_KEYS: &[&str] = &[
    "omniMap.view",
    "omniMap.type",
    MAP_MODE,
    "omniMap.follow",
    "omniMap.flightHidden",
    "omniMap.planHidden",
    "omniMap.reviewHidden",
    "omniMap.3d",
    "map3d.antennaLos",
    "map3d.camera",
    "map3d.exaggeration",
    "map3d.expectedPath",
    "map3d.ground",
    "map3d.hidden",
    "map3d.hud",
    "omniMap.overlay",
    "omniMap.planOverlay",
    "map3d.overlay",
    "map3d.planOverlay",
    "map3d.waypoints",
    "omniMap.planView",
    "omniMap.planType",
    "omniMap.orbit",
    "omniMap.planOrbit",
    "omniMap.globe",
    "omniMap.planGlobe",
];

/// "quick~lq3x8a" is a copy of "quick".
pub fn module_of(panel: &str) -> &str {
    panel.split('~').next().unwrap_or(panel)
}

/// `mode`: of a map panel.
pub fn panel(id: &str, mode: &str) -> Option<Panel> {
    let title = match (module_of(id), mode) {
        (MAP, "plan") => "Mission Map",
        (MAP, "review") => "Log Map",
        (id, _) => MODULES.iter().find(|m| m.id == id)?.title,
    };
    Panel::named(title)
}

/// The settings of a panel; none for one the app doesn't have.
pub fn keys(p: Panel) -> &'static [&'static str] {
    MODULES.iter().find(|m| m.title == p.title()).map_or(&[], |m| m.keys)
}

#[cfg(test)]
pub fn is_module(p: Panel) -> bool {
    MODULES.iter().any(|m| m.title == p.title())
}

pub fn is_panel_key(key: &str) -> bool {
    MODULES.iter().any(|m| m.keys.contains(&key))
}

pub fn all_panel_keys() -> impl Iterator<Item = &'static str> {
    let of = |(i, m): (usize, &'static Module)| (!MODULES.iter().take(i).any(|b| b.id == m.id)).then_some(m.keys);
    MODULES.iter().enumerate().filter_map(of).flatten().copied()
}

/// The HUD's elements in this version: a profile may have others.
pub const HUD_ELEMENTS: [&str; 21] = [
    "heading",
    "roll",
    "speed",
    "alt",
    "vsi",
    "aoa",
    "flightPath",
    "speeds",
    "mode",
    "waypoint",
    "battery",
    "prearm",
    "ekf",
    "airspeedSource",
    "vibe",
    "gps",
    "link",
    "clock",
    "armed",
    "message",
    "logicText",
];

/// Settings that are never in a profile: where the user was, what belongs to this PC, secrets.
#[cfg(test)]
pub const NOT_IN_PROFILES: [&str; 29] = [
    "ui.language.v1",
    "oldApp.broughtOver",
    "system.page",
    "vehicle.page",
    "logReview.lastDir",
    "logReview.recent",
    "logic.selected",
    "controls.selected",
    "plan.lastHome",
    "plan.mode",
    "plan.camera",
    "plan.defaultAlt",
    "plan.defaultFrame",
    "plan.photoOverlap",
    "plan.defaultWpRadius",
    "plan.defaultFenceRadius",
    "plan.family",
    "plan.file",
    "plan.partial",
    "plan.unsaved",
    "profiles.presets.v1",
    "terrain.memoryMb",
    "video.streams.v1",
    "native.debugBar.v1",
    "native.limitFrameRate.v1",
    "map.commercialTiles",
    "rtk.settings.v1",
    "relay.config.v1",
    "mcp.live.v1",
];
