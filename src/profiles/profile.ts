// UI profiles (SETTINGS > Profiles): the user's whole MCS setup, or chosen parts of it, as one
// JSON document: screens and their layouts (with the panels' own settings), the HUD, the Actions
// tab, confirmations, theme, units, logic functions, parameter groups… Saved as a preset on this
// computer or as a `.mcsprofile` file for another one.
//
// Compatibility, both ways: a profile is a list of parts, each with a stable id and the label the
// writing MCS gave it. An older MCS skips parts, settings, panels, HUD elements, tiles and logic
// inputs / actions it doesn't know and says which; a newer one does the same with what it no longer
// has. Settings whose key carries a format version (`….v2`) that differs from this version's are
// not read (the current value stays). Each part lists what its writer knew (`knows`): settings and
// items newer than the profile keep this computer's values, so an old profile merges into a newer
// setup instead of resetting it. Nothing a profile can't express is ever half-applied: a logic
// function that loses a part comes in switched off.
//
// The parameter dictionary (ArduPilot's parameter documentation files on this PC, for a PC used offline) are a
// part of their own, for files only and unticked unless chosen: they are megabytes, and adding
// them never replaces anything newer here (mcs_vehicle::param_meta::import).
//
// Applying writes the settings and reloads the main window (most stores read their settings once
// at start); logic functions go to Rust first. The vehicle link lives in Rust, so a reload doesn't
// drop it.
import { plural, t } from "@lingui/core/macro";
import { api } from "../core/api";
import type { DocsFile } from "../core/types";
import { docsFilesOf } from "../system/paramDictFile";
import { CONFIRMABLE_BY_ID } from "../shell/confirmStyles";
import { freezeSettings, savedKeys, savedValue, writeSettings } from "../core/settings";
import { UNIT_CHOICES } from "../core/units";
import { type CleanLogic, cleanLogic, controlsStore, rulesStore, saveControls, saveRules } from "../logic/engine";
import { TILE_BY_TYPE } from "../panels/actions/actionTiles";
import { WIDGET_BY_ID, hudWidgets } from "../panels/hud/hudWidgets";
import { USER_ITEMS_KEY, USER_PREFIX } from "../panels/hud/userItems";
import { isCopy, moduleOf } from "../panels/instances";
import { MODULE_ID_ALIASES, moduleDef } from "../panels/registry";
import { foldSynthVision } from "../panels/hud/hudBackground";
import { type ScreenEntry, defaultScreens, screenLabel, screensStore, withoutMergedScreens, workspaceIdOf } from "../shell/screens";
import { PLAN_WORKSPACE } from "../shell/PlanView";
import { DATA_WORKSPACE } from "../shell/FlightDataView";
import { SIM_WORKSPACE } from "../shell/SimView";
import { REVIEW_WORKSPACE } from "../shell/ReviewView";
import { workspaces } from "../shell/Workspace";
import { locationOf } from "../shell/windowing";
import { APPLIED_NOTE_KEY, type AppliedNote } from "./appliedNote";

export const PROFILE_FORMAT = "mcs-ui-profile";
/** The document's own layout. Readers accept any version: parts are what carry compatibility. */
export const PROFILE_VERSION = 1;
export const PROFILE_EXT = "mcsprofile";

export interface ProfilePart {
  /** Stable forever: "hud", "screen:data", "screen:s1abc"… */
  id: string;
  /** What the MCS that wrote it called it (shown when this version doesn't have the part). */
  label: string;
  settings?: Record<string, unknown>;
  /** Screen parts: the screen's entry in the top menu. */
  screen?: ScreenEntry;
  /** The logic functions part. */
  logic?: { rules: unknown[]; controls: unknown[] };
  /** The parameter dictionary part: ArduPilot's documentation files, gzip + base64. */
  paramDocs?: DocsFile[];
  /** Every setting key the writing MCS could have put in this part, saved or not. A key it knew
   *  but didn't carry was at its default there (it goes back to default here); a key it didn't
   *  know (newer than that MCS, or a profile written before `knows`) keeps this computer's value. */
  knows?: string[];
  /** The same for settings made of named items (HUD elements, confirmation buttons, unit
   *  quantities): the item ids the writer knew. Items it didn't know keep this computer's value. */
  knowsItems?: Record<string, string[]>;
}

export interface Profile {
  format: typeof PROFILE_FORMAT;
  version: number;
  name: string;
  createdAt: string;
  /** The MCS that wrote it. */
  app?: { version?: string; commit?: string };
  parts: ProfilePart[];
}

// ------------------------------------------------------------------ what a profile can hold

export type PartGroup = "Screens" | "Layout and look" | "Settings" | "This computer";

/** A PartGroup (a key) as shown, in the UI's language. */
export function partGroupLabel(group: PartGroup): string {
  switch (group) {
    case "Screens":
      return t({ message: "Screens", context: "profile part group" });
    case "Layout and look":
      return t({ message: "Layout and look", context: "profile part group" });
    case "Settings":
      return t({ message: "Settings", context: "profile part group" });
    case "This computer":
      return t({ message: "This computer", context: "profile part group" });
  }
}

/** A part made of plain settings. `defaultOn: false` = machine-specific, unticked unless chosen. */
interface SettingsCategory {
  id: string;
  /** Its name in a profile (English: written to files and presets, shown by an MCS without it). */
  name: string;
  /** Its name as shown, in the UI's language. */
  label: string;
  hint: string;
  group: PartGroup;
  keys: string[];
  defaultOn: boolean;
}

// `label` and `hint` are getters: `t` runs where they are shown, in the language of the moment;
// `name` is what a profile file says.
export const CATEGORIES: SettingsCategory[] = [
  {
    id: "screenList",
    name: "Screen list",
    get label() {
      return t`Screen list`;
    },
    get hint() {
      return t`Order, names and icons of the screens; hidden built-in screens`;
    },
    group: "Layout and look",
    keys: ["screens.v1"],
    defaultOn: true,
  },
  {
    id: "hud",
    name: "HUD layout",
    get label() {
      return t`HUD layout`;
    },
    get hint() {
      return t`HUD elements, AOA zones, the speed tape's airspeed and colors, target markers, horizon style, HUD presets`;
    },
    group: "Layout and look",
    defaultOn: true,
    keys: [
      "hud.layout.v1",
      "hud.aoaZones.v1",
      "hud.speedBands.v1",
      "hud.speedSource.v1",
      "hud.altSource.v1",
      "hud.targets.v1",
      "hud.userItems.v1",
      "hud.horizon.v1",
      "hud.presets.v1",
      "hud.preset.active",
      "layout.hud.grid",
      "layout.hud.preview",
      "layout.hud.shape",
      "layout.hud.snap",
    ],
  },
  {
    id: "actions",
    name: "Actions tab",
    get label() {
      return t`Actions tab`;
    },
    get hint() {
      return t`The button grids: Main and the presets for other vehicle types, their tiles and lock; the button bank's Hide used; the altitude frame`;
    },
    group: "Layout and look",
    keys: ["actions.grid.v2", "actions.presets.v1", "actions.altFrame", "actions.bank.hideUsed"],
    defaultOn: true,
  },
  {
    id: "confirm",
    name: "Confirmations",
    get label() {
      return t`Confirmations`;
    },
    get hint() {
      return t`How each risky button asks (SETTINGS > Confirmations)`;
    },
    group: "Layout and look",
    keys: ["confirm.styles.v1"],
    defaultOn: true,
  },
  {
    id: "adsb",
    name: "ADS-B traffic",
    get label() {
      return t`ADS-B traffic`;
    },
    get hint() {
      return t`Whether the Flight Map shows ADS-B aircraft; their icons, alerts, range, altitude and types`;
    },
    group: "Layout and look",
    keys: ["adsb.display.v1"],
    defaultOn: true,
  },
  {
    id: "theme",
    name: "Theme",
    get label() {
      return t`Theme`;
    },
    get hint() {
      return t`Colors in use and your saved themes`;
    },
    group: "Layout and look",
    keys: ["theme.current.v1", "theme.presets.v1"],
    defaultOn: true,
  },
  {
    id: "units",
    name: "Units",
    get label() {
      return t`Units`;
    },
    get hint() {
      return t`Metric / imperial choice per quantity; position format (degrees, UTM, MGRS)`;
    },
    group: "Settings",
    keys: ["units.v2", "coords.format.v1"],
    defaultOn: true,
  },
  {
    id: "maps",
    name: "Map settings",
    get label() {
      return t`Map settings`;
    },
    get hint() {
      return t`Base map and source per kind, Online, the overlay (VFR sectional or radar), your tile servers, the flight track length, the terrain source (SRTM or Terrain Tiles), the 3D views' terrain radius`;
    },
    group: "Settings",
    defaultOn: true,
    keys: [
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
  },
  {
    id: "params",
    name: "Parameter groups and favorites",
    get label() {
      return t`Parameter groups and favorites`;
    },
    get hint() {
      return t`Parameter groups, favorites, tree width; VEHICLE page options (servo arrow steps, stick mode, compass autosave, accel auto-continue, battery cell counts, DroneCAN connection type and update checks; Tuning: more PID terms, roll and pitch together, folded sections, the live graph's loop, window and rate)`;
    },
    group: "Settings",
    defaultOn: true,
    keys: [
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
  },
  {
    id: "joystick",
    name: "Joystick",
    get label() {
      return t`Joystick`;
    },
    get hint() {
      return t`The joystick / gamepad setups (axes on any device, reverse, expo, deadzone, buttons) for each kind of vehicle`;
    },
    group: "Settings",
    keys: ["joystick.setups.v3"],
    defaultOn: true,
  },
  {
    id: "missionPlanning",
    name: "Mission planning",
    get label() {
      return t`Mission planning`;
    },
    get hint() {
      return t`The terrain caution distance the mission table and Mission Graph mark legs by; the map's add tool`;
    },
    group: "Settings",
    keys: ["plan.clearance", "plan.tool"],
    defaultOn: true,
  },
  {
    id: "sim",
    name: "Simulator options",
    get label() {
      return t`Simulator options`;
    },
    get hint() {
      return t`SIMULATE: vehicle, start position, speed-up, custom build, extra arguments`;
    },
    group: "Settings",
    keys: ["sim.options"],
    defaultOn: true,
  },
  {
    id: "system",
    name: "Other system settings",
    get label() {
      return t`Other system settings`;
    },
    get hint() {
      return t`Pull params on connect; reconnecting by itself after a serial link drops; layout lock; keeping Windows awake while connected; spoken alerts and the voice; recording telemetry logs; logic functions paused during playback; smooth playback`;
    },
    group: "Settings",
    keys: [
      "conn.pullParams",
      "conn.autoReconnect",
      "ui.locked",
      "system.keepAwake",
      "speech.alerts.v1",
      "speech.voice.v1",
      "tlog.record",
      "tlog.pauseLogic",
      "tlog.smoothPlayback",
    ],
    defaultOn: true,
  },
  {
    id: "connection",
    name: "Connection fields",
    get label() {
      return t`Connection fields`;
    },
    get hint() {
      return t`Port, baud rate, host and UDP / TCP ports last used, the DroneCAN SLCAN port and multicast interface (COM ports differ per PC); this GCS's MAVLink system id (each ground station has its own)`;
    },
    group: "This computer",
    keys: ["conn.port", "conn.baud", "conn.host", "conn.udpPort", "conn.tcpPort", "dronecan.port", "conn.gcsSysid"],
    defaultOn: false,
  },
  {
    id: "dataDir",
    name: "Map and terrain data folder",
    get label() {
      return t`Map and terrain data folder`;
    },
    get hint() {
      return t`A folder on this PC: the other PC may not have it`;
    },
    group: "This computer",
    keys: ["data.dir"],
    defaultOn: false,
  },
  {
    id: "tlogDir",
    name: "Telemetry log folder",
    get label() {
      return t`Telemetry log folder`;
    },
    get hint() {
      return t`A folder on this PC: the other PC may not have it`;
    },
    group: "This computer",
    keys: ["tlog.dir"],
    defaultOn: false,
  },
  {
    id: "rtkBases",
    name: "RTK base positions",
    get label() {
      return t`RTK base positions`;
    },
    get hint() {
      return t`Base station positions saved after a survey-in (SETTINGS > RTK / GPS Inject): they belong to the spots where the base stood`;
    },
    group: "This computer",
    keys: ["rtk.positions.v1"],
    defaultOn: false,
  },
];

const CATEGORY_BY_ID = new Map(CATEGORIES.map((c) => [c.id, c]));

export const LOGIC_PART = {
  id: "logic",
  name: "Logic functions",
  get label() {
    return t`Logic functions`;
  },
  get hint() {
    return t`Every logic function and its buttons / switches (replaces the ones here)`;
  },
  group: "Settings" as PartGroup,
};

/** The parameter dictionaries on this PC (ArduPilot's documentation), so another PC shows descriptions without
 *  internet. Files only (a preset stays on this PC, which has them). */
export const PARAM_DOCS_PART = {
  id: "paramDocs",
  name: "Parameter dictionary (for offline use)",
  get label() {
    return t`Parameter dictionary (for offline use)`;
  },
  get hint() {
    return t`The parameter dictionaries on this PC (SETTINGS > Online services), for each release; about 300 KB each`;
  },
  group: "This computer" as PartGroup,
};

/** Settings of one panel. The first copy of a module uses the plain key (shared by every screen
 *  showing it), other copies `<key>@<copy id>`. */
export const PANEL_SETTING_KEYS: Record<string, string[]> = {
  quick: ["quick.fields", "quick.columns", "quick.rows", "quick.colors", "quick.textScale"],
  waypoints: ["plan.colWidths", "plan.rawParams"],
  missionGraph: ["plan.graph"],
  tuning: ["tuning.series.v1", "tuning.window", "tuning.rate"],
  pidTuning: ["pidTuning.section"],
  imu: ["imu.window", "imu.rate", "imu.view", "imu.apCheck"],
  // The Map panel (panels/map/mapModes.ts MAP_KEYS): every Map tab is a copy, with its own.
  omniMap: [
    "omniMap.view",
    "omniMap.type",
    "omniMap.mode",
    "omniMap.follow",
    "omniMap.flightHidden",
    "omniMap.planHidden",
    "omniMap.reviewHidden",
    "omniMap.3d",
    // Its 3D view's (map3d/Map3dPanel.tsx Map3dView; the map type is the tab's).
    "map3d.antennaLos",
    "map3d.camera",
    "map3d.exaggeration",
    "map3d.expectedPath",
    "map3d.fog",
    "map3d.ground",
    "map3d.hidden",
    "map3d.hud",
    "map3d.overlay",
    "map3d.waypoints",
  ],
  systemLog: ["debug.log.level"],
  mavlinkInspector: ["debug.inspector.gcs"],
  linkStats: ["linkStats.trend", "linkStats.span", "linkStats.view"],
  plugin: ["plugin.panel.id"],
  // Which of this PC's streams it shows (the streams themselves are never in a profile).
  video: ["video.panel.v1"],
  // Each HUD's background, and Synthetic Vision's own settings.
  hud: [
    "hud.background",
    "hud.videoCrop",
    "synthVision.exaggeration",
    "synthVision.fog",
    "synthVision.ground",
    "synthVision.hidden",
    "synthVision.overlay",
    "synthVision.type",
    "synthVision.waypoints",
  ],
};
const COPY_ONLY_KEYS: Record<string, string[]> = {};

/** The presets saved on this computer (presets.ts). */
export const PRESETS_KEY = "profiles.presets.v1";

/** UI state that is never part of a profile: where you were, old keys already migrated, the
 *  presets themselves, the planning defaults (altitude, frame, radii, vehicle type: chosen per
 *  flight, user decision), the Google / Bing download opt-in (the user accepts its notice on
 *  each computer; a profile never accepts it for them), and the language (the reader's, not the
 *  layout's: importing someone's profile doesn't change yours). (profile.test.ts checks every setting key
 *  in the code is placed somewhere.) */
export const NOT_IN_PROFILES = [
  "system.page",
  "vehicle.page",
  "dronecan.tab",
  "logReview.mission",
  "logReview.messages",
  "logReview.levels",
  "logReview.lastDir",
  "logReview.recent",
  "logic.selected",
  "controls.selected",
  "plan.lastHome",
  "plan.mode",
  "logic.rules.v1",
  "logic.controls.v1",
  "units",
  "ui.language.v1",
  PRESETS_KEY,
  "plan.defaultAlt",
  "plan.defaultFrame",
  "plan.defaultWpRadius",
  "plan.defaultFenceRadius",
  "plan.family",
  "map.commercialTiles",
  // How much of this PC's memory terrain may take.
  "terrain.memoryMb",
  // The network state is Rust's (SETTINGS > Online services), this only marks the old settings handed over.
  "net.migrated.v1",
  // This PC's ports, COM ports and network addresses: not for another PC.
  "relay.config.v1",
  // RTK / GPS Inject's source: this PC's COM port, and an NTRIP account with its password.
  "rtk.settings.v1",
  // The video streams: cameras' logins, this PC's capture devices.
  "video.streams.v1",
  // The .mission file the plan is linked to: a path on this PC.
  "plan.file",
  // VEHICLE > Install Firmware's source, vehicle and release: chosen for the board being flashed.
  "firmware.source",
  "firmware.vehicle",
  "firmware.release",
  "firmware.bootloaderSource",
];

const BUILT_IN_WORKSPACES = [DATA_WORKSPACE, PLAN_WORKSPACE, SIM_WORKSPACE, REVIEW_WORKSPACE];

/** The key a workspace's layout is saved under (as Workspace does; user screens are v2). */
export function layoutKeyOf(workspaceId: string): string {
  const def = BUILT_IN_WORKSPACES.find((d) => d.id === workspaceId);
  return `layout.${workspaceId}.v${def?.layoutVersion ?? 2}`;
}

type Layout = { panels?: Record<string, unknown> } | null | undefined;
const panelIds = (layout: unknown) => Object.keys((layout as Layout)?.panels ?? {});

const knownModule = (panelId: string) => !!moduleDef(panelId) || moduleOf(panelId) in MODULE_ID_ALIASES;

// ------------------------------------------------------------------ parts on offer

export interface PartChoice {
  id: string;
  label: string;
  hint: string;
  group: PartGroup;
  defaultOn: boolean;
}

/** Every part this MCS can put in a profile now: its workspace screens, then the categories.
 *  `file`: for a file (not a preset), which can also carry the parameter dictionary. */
export function partChoices(file = false): PartChoice[] {
  const screens = screensStore.get().filter((s) => s.kind === "workspace");
  return [
    ...screens.map((s) => {
      const screen = screenLabel(s);
      return {
        id: `screen:${s.id}`,
        label: t`${screen} screen`,
        hint: s.builtIn ? t`panels, layout, Quick fields, table columns…` : t`Your own screen: panels, layout, Quick fields, table columns…`,
        group: "Screens" as PartGroup,
        defaultOn: true,
      };
    }),
    ...CATEGORIES.map(({ id, label, hint, group, defaultOn }) => ({ id, label, hint, group, defaultOn })),
    { ...LOGIC_PART, defaultOn: true },
    ...(file ? [{ ...PARAM_DOCS_PART, defaultOn: false }] : []),
  ];
}

// ------------------------------------------------------------------ export

function saved(keys: string[]): Record<string, unknown> {
  const out: Record<string, unknown> = {};
  for (const k of keys) {
    const v = savedValue(k);
    if (v !== undefined) out[k] = v;
  }
  return out;
}

/** The settings of the panels in a layout (first copies: plain keys; copies: `…@<id>`). */
function panelSettings(layout: unknown, all: string[]): Record<string, unknown> {
  const out: Record<string, unknown> = {};
  for (const id of panelIds(layout)) {
    if (isCopy(id)) Object.assign(out, saved(all.filter((k) => k.endsWith(`@${id}`) && !NOT_IN_PROFILES.includes(k.slice(0, -id.length - 1)))));
    else Object.assign(out, saved(PANEL_SETTING_KEYS[moduleOf(id)] ?? []));
  }
  return out;
}

/** Every setting the panels of a layout can have in this version (saved or not). */
function panelSettingKeys(layout: unknown): string[] {
  return panelIds(layout).flatMap((id) => {
    const mod = moduleOf(id);
    if (!isCopy(id)) return PANEL_SETTING_KEYS[mod] ?? [];
    return [...(PANEL_SETTING_KEYS[mod] ?? []), ...(COPY_ONLY_KEYS[mod] ?? [])].map((k) => `${k}@${id}`);
  });
}

/** A screen's own keys besides its layout. */
const screenKeys = (ws: string) => [`layout.${ws}.hudAspect`, `layout.${ws}.introduced`];

/** Settings made of named items, each item on its own (HUD elements, confirmation buttons, unit
 *  quantities): an import merges them item by item. The ids this version knows: */
const ITEM_SETTINGS: Record<string, () => string[]> = {
  "hud.layout.v1": () => hudWidgets().map((w) => w.id),
  "confirm.styles.v1": () => [...CONFIRMABLE_BY_ID.keys()],
  "units.v2": () => Object.keys(UNIT_CHOICES),
};

/** A layout key in another format version than this one uses (`layout.plan.v2` left over from
 *  before PLAN moved to v3): never exported, and ignored in a profile that has the current one. */
const isOtherLayoutVersion = (k: string, ws: string) => /^layout\.[^.]+\.v\d+$/.test(k) && k.startsWith(`layout.${ws}.`) && k !== layoutKeyOf(ws);

function screenPart(s: ScreenEntry, all: string[]): ProfilePart {
  const ws = workspaceIdOf(s.id);
  const own = saved(all.filter((k) => k.startsWith(`layout.${ws}.`) && !isOtherLayoutVersion(k, ws)));
  const layout = own[layoutKeyOf(ws)];
  return {
    id: `screen:${s.id}`,
    label: `${s.label} screen`,
    screen: { ...s },
    settings: { ...own, ...panelSettings(layout, all) },
    knows: [layoutKeyOf(ws), ...screenKeys(ws), ...panelSettingKeys(layout)],
  };
}

/** A profile of the chosen parts, as they are now. */
export function buildProfile(name: string, chosen: Set<string>, app?: Profile["app"]): Profile {
  const all = savedKeys();
  const parts: ProfilePart[] = [];
  for (const s of screensStore.get()) {
    if (s.kind === "workspace" && chosen.has(`screen:${s.id}`)) parts.push(screenPart(s, all));
  }
  for (const c of CATEGORIES) {
    if (!chosen.has(c.id)) continue;
    // The screen list as it is now (also before it was ever changed: then it is the default).
    const settings = c.id === "screenList" ? { "screens.v1": screensStore.get() } : saved(c.keys);
    const items = c.keys.filter((k) => k in ITEM_SETTINGS);
    parts.push({
      id: c.id,
      label: c.name,
      settings,
      knows: [...c.keys],
      ...(items.length ? { knowsItems: Object.fromEntries(items.map((k) => [k, ITEM_SETTINGS[k]()])) } : {}),
    });
  }
  if (chosen.has(LOGIC_PART.id)) parts.push({ id: LOGIC_PART.id, label: LOGIC_PART.name, logic: { rules: rulesStore.get(), controls: controlsStore.get() } });
  return { format: PROFILE_FORMAT, version: PROFILE_VERSION, name, createdAt: new Date().toISOString(), ...(app ? { app } : {}), parts };
}

/** Things the user saved by name, which "MCS defaults" leaves alone: theme / HUD / Actions
 *  presets, tile servers, parameter groups and favorites. (HUD user items stay too:
 *  mergeItems.) */
const KEPT_BY_DEFAULTS = new Set(["theme.presets.v1", "hud.presets.v1", "actions.presets.v1", "map.customServers.v1", "params.groups", "params.favourites"]);

/** The "MCS defaults" profile (SETTINGS > Profiles, built in): every built-in screen in its default
 *  layout and every setting category except "This computer" ones back to its default. It carries
 *  no values: each part only `knows` its keys, so an import puts them back to default (the same
 *  path as a profile whose writer had them at their defaults). Your own screens and logic
 *  functions are not touched, nor what KEPT_BY_DEFAULTS lists. */
export function defaultsProfile(): Profile {
  const parts: ProfilePart[] = defaultScreens()
    .filter((s) => s.kind === "workspace")
    .map((s) => {
      const ws = workspaceIdOf(s.id);
      return {
        id: `screen:${s.id}`,
        label: `${s.label} screen`,
        screen: s,
        settings: {},
        // The panels' own settings (first copies) go back to default with the layout.
        knows: [layoutKeyOf(ws), ...screenKeys(ws), ...Object.values(PANEL_SETTING_KEYS).flat()],
      };
    });
  for (const c of CATEGORIES) {
    if (!c.defaultOn) continue;
    const items = c.keys.filter((k) => k in ITEM_SETTINGS);
    parts.push({
      id: c.id,
      label: c.name,
      settings: c.id === "screenList" ? { "screens.v1": defaultScreens() } : {},
      knows: c.keys.filter((k) => !KEPT_BY_DEFAULTS.has(k)),
      ...(items.length ? { knowsItems: Object.fromEntries(items.map((k) => [k, ITEM_SETTINGS[k]()])) } : {}),
    });
  }
  return { format: PROFILE_FORMAT, version: PROFILE_VERSION, name: t`MCS defaults`, createdAt: "", parts };
}

/** `profile` with the parameter dictionary part added, when chosen (read from the Rust side). */
export async function withParamDocs(profile: Profile, chosen: Set<string>): Promise<Profile> {
  if (!chosen.has(PARAM_DOCS_PART.id)) return profile;
  const files = await api.paramDocsExport();
  return { ...profile, parts: [...profile.parts, { id: PARAM_DOCS_PART.id, label: PARAM_DOCS_PART.name, paramDocs: files }] };
}

/** The documentation files in a parameter dictionary part (malformed entries left out). */
export function paramDocsOf(part: ProfilePart): DocsFile[] {
  return docsFilesOf(part.paramDocs);
}

export const profileToText = (p: Profile) => JSON.stringify(p, null, 2);

/** A profile from a file's text (or a stored preset); throws a readable error if it isn't one. */
export function parseProfile(text: string | unknown): Profile {
  let d: Partial<Profile>;
  try {
    d = (typeof text === "string" ? JSON.parse(text) : text) as Partial<Profile>;
  } catch {
    throw new Error(t`this isn't an MCS UI profile (not JSON)`);
  }
  if (!d || d.format !== PROFILE_FORMAT || !Array.isArray(d.parts)) throw new Error(t`this isn't an MCS UI profile`);
  const parts = d.parts
    .filter((p): p is ProfilePart => !!p && typeof p.id === "string")
    .map((p) => ({ ...p, label: typeof p.label === "string" ? p.label : p.id }))
    // An older MCS's Synthetic Vision panels.
    .map((p) => (isObj(p.settings) ? { ...p, settings: foldSynthVision(p.settings) } : p));
  return {
    format: PROFILE_FORMAT,
    version: Number(d.version) || 1,
    name: typeof d.name === "string" ? d.name : t`Profile`,
    createdAt: typeof d.createdAt === "string" ? d.createdAt : "",
    app: d.app && typeof d.app === "object" ? d.app : undefined,
    parts,
  };
}

// ------------------------------------------------------------------ import

export interface ImportPlan {
  /** Settings to write; undefined = remove (back to the default). */
  writes: [string, unknown][];
  /** The new screen list, when screens change. */
  screens: ScreenEntry[] | null;
  logic: CleanLogic | null;
  /** Parameter documentation files to add to this PC's. */
  paramDocs: DocsFile[] | null;
  /** Labels of the parts that will be applied. */
  applied: string[];
  /** What can't be imported, one line each. Empty = everything chosen comes in. */
  warnings: string[];
}

/** Is this part something this version can import? */
export function isKnownPart(p: ProfilePart): boolean {
  if (p.id === LOGIC_PART.id || p.id === PARAM_DOCS_PART.id || CATEGORY_BY_ID.has(p.id)) return true;
  if (!p.id.startsWith("screen:") || p.screen?.kind !== "workspace") return false;
  // A built-in screen this version doesn't have can't be made: built-ins come from the code.
  return !p.screen.builtIn || BUILT_IN_WORKSPACES.some((d) => d.id === workspaceIdOf(p.id.slice(7)));
}

const strings = (x: unknown): string[] => (Array.isArray(x) ? x.filter((s): s is string => typeof s === "string") : []);
const isObj = (x: unknown): x is Record<string, unknown> => !!x && typeof x === "object" && !Array.isArray(x);
const list = (xs: string[]) => xs.map((x) => `"${x}"`).join(", ");

/** `key` = `<base>.v<n>`, and this version uses `<base>.v<m>` (m ≠ n): which one, and older or newer. */
function otherVersion(key: string, known: string[]): { current: string; older: boolean } | null {
  const m = /^(.*)\.v(\d+)$/.exec(key);
  if (!m) return null;
  for (const k of known) {
    const c = /^(.*)\.v(\d+)$/.exec(k);
    if (c && c[1] === m[1] && c[2] !== m[2]) return { current: k, older: Number(m[2]) < Number(c[2]) };
  }
  return null;
}

const formatNote = (label: string, key: string, older: boolean) =>
  older
    ? t`${label}: "${key}" was saved in an older format this version can't read; yours is kept.`
    : t`${label}: "${key}" was saved in a newer format this version can't read; yours is kept.`;

/** What importing the chosen parts of a profile would change, and what can't come in. Changes
 *  nothing (apply with `applyImport`). */
export function planImport(p: Profile, chosen: Set<string>): ImportPlan {
  const plan: ImportPlan = { writes: [], screens: null, logic: null, paramDocs: null, applied: [], warnings: [] };
  const all = savedKeys();
  const madeBy = p.app?.version;
  let screens = screensStore.get().map((s) => ({ ...s }));
  let screensChanged = false;
  let screenOrder: ScreenEntry[] | null = null;

  for (const part of p.parts) {
    if (!chosen.has(part.id)) continue;
    if (!isKnownPart(part)) {
      const label = part.label;
      plan.warnings.push(
        madeBy
          ? t`"${label}" isn't in this version of MCS (it was made by MCS ${madeBy}), so it was left out.`
          : t`"${label}" isn't in this version of MCS, so it was left out.`,
      );
      continue;
    }
    const settings = part.settings && typeof part.settings === "object" ? part.settings : {};

    if (part.id === LOGIC_PART.id) {
      plan.logic = cleanLogic(part.logic ?? {}, false);
      for (const d of plan.logic.disabled) {
        const name = d.name;
        const what = d.unknown.join(", ");
        plan.warnings.push(
          plural(d.unknown.length, {
            one: `Logic function "${name}" uses ${what}, not in this version: it comes in switched off, without it.`,
            other: `Logic function "${name}" uses ${what}, not in this version: it comes in switched off, without them.`,
          }),
        );
      }
      for (const d of plan.logic.leftOut) {
        const name = d.name;
        const what = d.unknown.join(", ");
        plan.warnings.push(
          plural(d.unknown.length, {
            one: `${name} has ${what}, not in this version: it comes in without it.`,
            other: `${name} has ${what}, not in this version: it comes in without them.`,
          }),
        );
      }
      plan.applied.push(LOGIC_PART.label);
      continue;
    }

    if (part.id === PARAM_DOCS_PART.id) {
      plan.paramDocs = paramDocsOf(part);
      plan.applied.push(PARAM_DOCS_PART.label); // this version's name (applyImport adds the count)
      continue;
    }

    if (part.id.startsWith("screen:")) {
      const entry = part.screen!;
      const id = part.id.slice(7);
      const ws = workspaceIdOf(id);
      const screen = screenLabel({ id, label: entry.label || id });
      const name = t`${screen} screen`;
      const layoutKey = layoutKeyOf(ws);
      const writes: Record<string, unknown> = {};
      const unknownKeys: string[] = [];
      let keepLayout = false;
      const layout = settings[layoutKey];
      for (const [k, v] of Object.entries(settings)) {
        if (k === layoutKey || k === `layout.${ws}.hudAspect` || k === `layout.${ws}.introduced`) {
          writes[k] = v;
        } else if (isOtherLayoutVersion(k, ws)) {
          // The screen's layout in another format version (dockview layouts change with MCS).
          // A leftover beside the current one (older profiles exported those too): ignored.
          if (layout !== undefined) continue;
          const older = Number(k.split(".v").pop()) < Number(layoutKey.split(".v").pop());
          const here = screens.some((s) => s.id === id);
          plan.warnings.push(
            older
              ? here
                ? t`${name}: its layout was saved in an older format this version can't read; the screen keeps its current layout.`
                : t`${name}: its layout was saved in an older format this version can't read; the screen keeps its starting layout.`
              : here
                ? t`${name}: its layout was saved in a newer format this version can't read; the screen keeps its current layout.`
                : t`${name}: its layout was saved in a newer format this version can't read; the screen keeps its starting layout.`,
          );
          keepLayout = true;
        } else if (k.includes("@")) {
          const [base, copy] = [k.slice(0, k.lastIndexOf("@")), k.slice(k.lastIndexOf("@") + 1)];
          const mod = moduleOf(copy);
          if ([...(PANEL_SETTING_KEYS[mod] ?? []), ...(COPY_ONLY_KEYS[mod] ?? [])].includes(base)) writes[k] = v;
          else if (knownModule(copy)) unknownKeys.push(k); // (unknown modules are reported below)
        } else if (Object.values(PANEL_SETTING_KEYS).some((keys) => keys.includes(k))) {
          writes[k] = v;
        } else {
          unknownKeys.push(k);
        }
      }
      const missing = [
        ...new Set(
          panelIds(layout)
            .filter((pid) => !knownModule(pid))
            .map(moduleOf),
        ),
      ];
      if (missing.length) {
        const panels = list(missing);
        plan.warnings.push(
          plural(missing.length, {
            one: `${name}: # panel not in this version (${panels}) is left out of it.`,
            other: `${name}: # panels not in this version (${panels}) are left out of it.`,
          }),
        );
      }
      if (unknownKeys.length) {
        const keys = list(unknownKeys);
        plan.warnings.push(
          plural(unknownKeys.length, {
            one: `${name}: # setting this version doesn't have (${keys}) left out.`,
            other: `${name}: # settings this version doesn't have (${keys}) left out.`,
          }),
        );
      }
      // Which new panels were already added to the layout: belongs to the layout, so it stays
      // with the current one when that is kept.
      const introducedKey = `layout.${ws}.introduced`;
      if (keepLayout) delete writes[introducedKey];
      // What the screen has now and the profile doesn't carry. Settings its writer knew were at
      // their default there: back to default. Settings it didn't know (newer than that MCS) stay.
      // The settings of panel copies the new layout no longer has are forgotten.
      const knows = new Set(strings(part.knows));
      const replaced = !keepLayout && (layout !== undefined || knows.has(layoutKey));
      const stays = new Set(panelIds(layout));
      const goneCopies = replaced ? panelIds(savedValue(layoutKey)).filter((c) => isCopy(c) && !stays.has(c)) : [];
      for (const k of all) {
        if (k in writes) continue;
        const reset =
          isOtherLayoutVersion(k, ws) || // unreadable leftovers
          (knows.has(k) && !(keepLayout && (k === layoutKey || k === introducedKey))) ||
          goneCopies.some((c) => k.endsWith(`@${c}`));
        if (reset) plan.writes.push([k, undefined]);
      }
      plan.writes.push(...Object.entries(writes));
      // The screen itself: replaced if it is here, else added at the end of the menu.
      const i = screens.findIndex((s) => s.id === id);
      if (i >= 0) {
        const s = screens[i];
        screens[i] = s.builtIn
          ? { ...s, label: entry.label || s.label, icon: entry.icon || s.icon, hidden: !!entry.hidden }
          : { ...s, label: entry.label || s.label, icon: entry.icon || s.icon, template: entry.template ?? s.template };
      } else {
        screens.push({ id, label: entry.label || "SCREEN", icon: entry.icon || "◫", kind: "workspace", template: entry.template ?? "empty" });
      }
      screensChanged = true;
      plan.applied.push(name);
      continue;
    }

    // A category of plain settings.
    const cat = CATEGORY_BY_ID.get(part.id)!;
    const kept = new Set<string>(); // current keys whose value stays (the profile's was unreadable)
    for (const [k, v] of Object.entries(settings)) {
      if (cat.keys.includes(k)) {
        if (k === "screens.v1") {
          if (Array.isArray(v)) screenOrder = withoutMergedScreens(v as ScreenEntry[]);
          continue;
        }
        plan.writes.push([k, mergeItems(k, v, part)]);
        checkContent(cat.label, k, v, plan.warnings);
        continue;
      }
      const other = otherVersion(k, cat.keys);
      if (other && other.current in settings) continue; // an old copy beside the current one
      if (other) {
        plan.warnings.push(formatNote(cat.label, k, other.older));
        kept.add(other.current);
      } else {
        const label = cat.label;
        plan.warnings.push(t`${label}: setting "${k}" isn't in this version; left out.`);
      }
    }
    // Keys the profile doesn't carry: the ones its writer knew were at their default there, so
    // back to default; the ones it didn't know (newer than that MCS) keep this computer's value,
    // and so do the HUD items the user made here (mergeItems).
    const knows = new Set(strings(part.knows));
    for (const k of cat.keys)
      if (k !== "screens.v1" && !(k in settings) && knows.has(k) && !kept.has(k) && k !== USER_ITEMS_KEY && all.includes(k))
        plan.writes.push([k, unknownItems(k, part)]);
    plan.applied.push(cat.label);
  }

  // The screen list: names, icons, hidden built-ins and order as in the profile, for the screens
  // there are (it never adds or deletes a screen); screens it doesn't list keep their place after.
  if (screenOrder) {
    const order = new Map(screenOrder.filter((s) => s && typeof s.id === "string").map((s, i) => [s.id, { s, i }]));
    const missing = [...order.keys()].filter((id) => !screens.some((s) => s.id === id));
    screens = screens.map((s) => {
      const f = order.get(s.id)?.s;
      if (!f) return s;
      return s.builtIn
        ? { ...s, label: s.kind === "page" ? s.label : f.label || s.label, icon: s.kind === "page" ? s.icon : f.icon || s.icon, hidden: !!f.hidden }
        : { ...s, label: f.label || s.label, icon: f.icon || s.icon };
    });
    const rank = (s: ScreenEntry, i: number) => order.get(s.id)?.i ?? order.size + i;
    screens = screens
      .map((s, i) => ({ s, r: rank(s, i) }))
      .sort((a, b) => a.r - b.r)
      .map((x) => x.s);
    screensChanged = true;
    const notHere = missing.filter((id) => !p.parts.some((x) => x.id === `screen:${id}` && chosen.has(x.id)));
    if (notHere.length) {
      const names = list(notHere.map((id) => screenLabel({ id, label: order.get(id)!.s.label || id })));
      plan.warnings.push(
        plural(notHere.length, {
          one: `Screen list: ${names} isn't here (not chosen, or not in this version), so it was skipped.`,
          other: `Screen list: ${names} aren't here (not chosen, or not in this version), so they were skipped.`,
        }),
      );
    }
  }
  if (screensChanged) plan.screens = screens;
  missingControls(p, chosen, plan);
  return plan;
}

/** The user's own buttons / switches travel with the Logic functions part, not the Actions tab:
 *  warn when the Actions tab coming in has tiles for ones that won't be here ("Deleted button"). */
function missingControls(p: Profile, chosen: Set<string>, plan: ImportPlan) {
  const actions = p.parts.find((x) => x.id === "actions" && chosen.has(x.id));
  if (!actions?.settings) return;
  const ids = (grid: unknown): string[] => {
    const tiles = (grid as { tiles?: { type?: string; control?: unknown }[] } | null)?.tiles;
    return Array.isArray(tiles) ? tiles.filter((x) => x?.type === "control" && typeof x.control === "string").map((x) => x.control as string) : [];
  };
  const presets = (actions.settings["actions.presets.v1"] as { presets?: { grid?: unknown }[] } | undefined)?.presets;
  const used = new Set([...ids(actions.settings["actions.grid.v2"]), ...(Array.isArray(presets) ? presets.flatMap((x) => ids(x?.grid)) : [])]);
  const here = new Set((plan.logic ? plan.logic.controls : controlsStore.get()).map((c) => c.id));
  const missing = [...used].filter((id) => !here.has(id));
  if (!missing.length) return;
  const logicPart = p.parts.find((x) => x.id === LOGIC_PART.id);
  const inProfile = new Map(
    ((logicPart?.logic?.controls ?? []) as { id?: unknown; name?: unknown }[]).map((c) => [String(c?.id), String(c?.name ?? "") || t`(unnamed)`]),
  );
  const named = missing.filter((id) => inProfile.has(id));
  // This version's names (the part's own label is the file's).
  const tab = CATEGORY_BY_ID.get("actions")?.label ?? actions.label;
  const logic = LOGIC_PART.label;
  if (named.length && !chosen.has(LOGIC_PART.id)) {
    const names = list(named.map((id) => inProfile.get(id)!));
    plan.warnings.push(
      plural(missing.length, {
        one: `${tab}: # button / switch (${names}) comes with "${logic}": tick it too, or it shows as "Deleted button".`,
        other: `${tab}: # buttons / switches (${names}) come with "${logic}": tick it too, or they show as "Deleted button".`,
      }),
    );
  } else if (logicPart) {
    plan.warnings.push(
      plural(missing.length, {
        one: `${tab}: # button / switch on it isn't in this profile: it shows as "Deleted button".`,
        other: `${tab}: # buttons / switches on it aren't in this profile: they show as "Deleted button".`,
      }),
    );
  } else {
    plan.warnings.push(
      plural(missing.length, {
        one: `${tab}: # button / switch on it isn't in this profile (made without "${logic}"): it shows as "Deleted button".`,
        other: `${tab}: # buttons / switches on it aren't in this profile (made without "${logic}"): they show as "Deleted button".`,
      }),
    );
  }
}

const knownUnit = (q: string, id: unknown) => !!(UNIT_CHOICES as Record<string, { id: string }[]>)[q]?.some((u) => u.id === id);

/** A setting made of named items (ITEM_SETTINGS), merged item by item over this computer's: the
 *  items the profile's writer knew are the profile's (one it doesn't carry was at its default
 *  there); items it didn't know, newer than that MCS, keep their value here. A unit this version
 *  doesn't have keeps yours. HUD user items (a list): the profile's, and yours it doesn't have.
 *  Other settings: the profile's value as it is. */
function mergeItems(key: string, v: unknown, part: ProfilePart): unknown {
  if (key === USER_ITEMS_KEY) {
    const here = savedValue(key);
    const theirs = Array.isArray(v) ? v : [];
    const ids = new Set(theirs.map((i) => i?.id));
    return [...theirs, ...(Array.isArray(here) ? here.filter((i) => !ids.has(i?.id)) : [])];
  }
  if (!(key in ITEM_SETTINGS) || !isObj(v)) return v;
  const current = savedValue(key);
  const out: Record<string, unknown> = isObj(current) ? { ...current } : {};
  const usable = (id: string) => key !== "units.v2" || knownUnit(id, v[id]);
  const knew = isObj(part.knowsItems) ? strings(part.knowsItems[key]) : [];
  for (const id of knew) if (!(id in v) || usable(id)) delete out[id];
  for (const [id, x] of Object.entries(v)) if (usable(id)) out[id] = x;
  return out;
}

/** A setting the profile doesn't carry (it was at its default there): undefined, or this computer's
 *  items the profile's writer didn't know (the place of a HUD item made here). A profile from
 *  before they listed items knew no user items. */
function unknownItems(key: string, part: ProfilePart): unknown {
  const here = savedValue(key);
  if (!(key in ITEM_SETTINGS) || !isObj(here)) return undefined;
  const listed = isObj(part.knowsItems) && Array.isArray(part.knowsItems[key]) ? new Set(strings(part.knowsItems[key])) : null;
  const mine = Object.entries(here).filter(([id]) => (listed ? !listed.has(id) : id.startsWith(USER_PREFIX)));
  return mine.length ? Object.fromEntries(mine) : undefined;
}

/** Things inside a setting that this version may not have (HUD elements, Actions tiles…). */
function checkContent(label: string, key: string, v: unknown, warnings: string[]) {
  /** `say(n, items)`: the warning for n unknown things (`items`, quoted). */
  const unknown = (ids: string[], say: (n: number, items: string) => string) => {
    const u = [...new Set(ids)];
    if (u.length) warnings.push(say(u.length, list(u)));
  };
  if (key === "hud.layout.v1" && v && typeof v === "object")
    unknown(
      Object.keys(v).filter((id) => !WIDGET_BY_ID.has(id) && !id.startsWith(USER_PREFIX)),
      (n, items) =>
        plural(n, {
          one: `${label}: # HUD element not in this version (${items}) left out.`,
          other: `${label}: # HUD elements not in this version (${items}) left out.`,
        }),
    );
  const tilesWarning = (n: number, items: string) =>
    plural(n, {
      one: `${label}: # Actions tile not in this version (${items}) left out.`,
      other: `${label}: # Actions tiles not in this version (${items}) left out.`,
    });
  const tileTypes = (grid: unknown): string[] => {
    const tiles = (grid as { tiles?: { type?: string }[] } | null)?.tiles;
    return Array.isArray(tiles) ? tiles.map((x) => String(x?.type)) : [];
  };
  if (key === "actions.grid.v2" && v && typeof v === "object")
    unknown(
      tileTypes(v).filter((x) => !TILE_BY_TYPE.has(x as never)),
      tilesWarning,
    );
  if (key === "actions.presets.v1" && v && typeof v === "object") {
    const presets = (v as { presets?: { grid?: unknown }[] }).presets;
    if (Array.isArray(presets))
      unknown(
        presets.flatMap((p) => tileTypes(p?.grid)).filter((x) => !TILE_BY_TYPE.has(x as never)),
        tilesWarning,
      );
  }
  if (key === "confirm.styles.v1" && v && typeof v === "object")
    unknown(
      Object.keys(v).filter((id) => !CONFIRMABLE_BY_ID.has(id)),
      (n, items) =>
        plural(n, {
          one: `${label}: # button not in this version (${items}) left out.`,
          other: `${label}: # buttons not in this version (${items}) left out.`,
        }),
    );
  if (key === "units.v2" && v && typeof v === "object") {
    // Each quantity falls back to metric on its own (units.ts) when its unit isn't known.
    const bad = Object.entries(v as Record<string, unknown>).filter(([q, id]) => !knownUnit(q, id));
    if (bad.length) {
      const units = bad
        .map(([q, unit]) => {
          const id = String(unit);
          return t`${q} in "${id}"`;
        })
        .join(", ");
      warnings.push(
        plural(bad.length, {
          one: `${label}: ${units} isn't in this version; yours is kept.`,
          other: `${label}: ${units} aren't in this version; yours are kept.`,
        }),
      );
    }
  }
}

// ------------------------------------------------------------------ apply

const pause = (ms: number) => new Promise((r) => setTimeout(r, ms));

/** Apply an import plan and reload the main window. Throws (changing nothing) if storage is full. */
export async function applyImport(plan: ImportPlan, name: string, reload = () => location.reload()) {
  // Pop-out windows go back into their screens first: their panels run in this window's JS and
  // the reload would leave them empty. Their screens save their layout as they return, so the
  // profile is written after that.
  let closed = false;
  for (const ws of Object.values(workspaces.get())) {
    for (const g of ws.api.groups) {
      if (locationOf(g) !== "popout") continue;
      const win = g.element.ownerDocument.defaultView;
      if (win && win !== window) {
        win.close();
        closed = true;
      }
    }
  }
  if (closed) await pause(400);
  if (plan.paramDocs?.length) {
    // Files only add to this PC's: a failure here leaves the rest of the profile to apply.
    try {
      const added = await api.paramDocsImport(plan.paramDocs);
      plan = {
        ...plan,
        applied: plan.applied.map((a) =>
          a === PARAM_DOCS_PART.label ? plural(added, { one: `${a}: # new or newer dictionary`, other: `${a}: # new or newer dictionaries` }) : a,
        ),
      };
    } catch (e) {
      const error = e instanceof Error ? e.message : String(e);
      plan = { ...plan, warnings: [...plan.warnings, t`Parameter dictionary: ${error}`] };
    }
  }
  if (plan.logic) {
    saveControls(plan.logic.controls);
    await saveRules(plan.logic.rules);
  }
  writeSettings([...plan.writes, ...(plan.screens ? [["screens.v1", plan.screens] as [string, unknown]] : [])]);
  // From here nothing may save over the profile before the reload (a layout saving on resize…).
  freezeSettings();
  try {
    sessionStorage.setItem(APPLIED_NOTE_KEY, JSON.stringify({ name, applied: plan.applied, warnings: plan.warnings } satisfies AppliedNote));
  } catch {
    /* only the note is lost */
  }
  reload();
}
