// Typed wrappers around the Rust commands (src-tauri/src/lib.rs).
import { invoke } from "@tauri-apps/api/core";
import type { Commands } from "./generated/commands";
import type {
  AskAnswer,
  GroupSetting,
  NetworkState,
  Service,
  ServiceGroup,
  CanConnectOptions,
  CanParamOpcode,
  PopoutWindowAction,
  CanParamValue,
  CanPassthroughKind,
  CanTransferKind,
  CustomTileServer,
  DocsFile,
  FirmwareBuild,
  FirmwareRelease,
  FirmwareVehicle,
  FtpEntryKind,
  VehicleLog,
  GraphRequest,
  InspectorKey,
  JoystickConfig,
  LoopSource,
  Firmware,
  LinkConfig,
  LogLevel,
  LogicControl,
  LogicRule,
  Mission,
  MissionKind,
  PassthroughOptions,
  PlanFile,
  ExportFormat,
  QgcVehicle,
  PluginCommand,
  PluginParamValue,
  PluginPermission,
  RelayConfig,
  BasePosition,
  Caster,
  RtkConnect,
  SurveyInSettings,
  VideoSource,
  SetupCommand,
  SitlOptions,
  StartupMark,
  SwitchState,
  LosAntenna,
  LosRadio,
  TerrainSettings,
  TerrainUse,
} from "./types";

type Cmd = keyof Commands;
type Args<K extends Cmd> = Commands[K]["args"];

/** Invoke a Rust command, typed by generated/commands.ts (made from the Rust signatures by
 *  `npm run check:contract`): a wrong name, argument or result type fails tsc. */
function call<K extends Cmd>(cmd: K, ...args: {} extends Args<K> ? [args?: Args<K>] : [args: Args<K>]): Promise<Commands[K]["result"]> {
  return invoke<Commands[K]["result"]>(cmd, args[0]);
}

/** P1-P7 of a COMMAND_LONG: exactly seven numbers (Rust takes `[f32; 7]`). */
export type CommandParams = Args<"send_command">["params"];
/** Where a MAVFTP command goes: a component of a vehicle, on one link (null: the one open). */
export type FtpAt = { sysid: number; compid: number | null; link: number | null };

/** P1-P7 from up to seven values (missing = 0, extra = an error). */
export function commandParams(...p: number[]): CommandParams {
  if (p.length > 7) throw new Error(`a MAVLink command has 7 parameters, not ${p.length}`);
  return [0, 1, 2, 3, 4, 5, 6].map((i) => p[i] ?? 0) as CommandParams;
}

export const api = {
  listPorts: () => call("list_ports"),
  connect: (config: LinkConfig) => call("connect", { config }),
  disconnect: () => call("disconnect"),
  linkStatus: () => call("link_status"),
  arm: (sysid: number, arm: boolean, force = false) => call("arm", { sysid, arm, force }),
  setMode: (sysid: number, mode: number) => call("set_mode", { sysid, mode }),
  rtl: (sysid: number) => call("rtl", { sysid }),
  /** Make mission item `seq` (vehicle numbering: ArduPilot home = 0) the current one. */
  setMissionCurrent: (sysid: number, seq: number) => call("set_mission_current", { sysid, seq }),
  runPrearmChecks: (sysid: number) => call("run_prearm_checks", { sysid }),
  getModes: (sysid: number) => call("get_modes", { sysid }),
  /** Flight modes of a firmware (no vehicle needed). */
  modesFor: (firmware: Firmware) => call("modes_for", { firmware }),
  /** Any MAVLink command (COMMAND_LONG) by number, params P1-P7. */
  sendCommand: (sysid: number, command: number, params: CommandParams) => call("send_command", { sysid, command, params }),
  /** A VEHICLE setup command (calibrations, reboot, fast RC for radio calibration): resolves with the
   *  vehicle's answer when it accepted, rejects with its refusal. Gyro / level answer when done. */
  setupCommand: (sysid: number, command: SetupCommand) => call("setup_command", { sysid, command }),
  textFileRead: (path: string) => call("text_file_read", { path }),
  textFileWrite: (path: string, text: string) => call("text_file_write", { path, text }),
  setMapOnline: (online: boolean) => call("set_map_online", { online }),
  /** Online mode (RFC #148, core/network.ts): the status the top bar shows. */
  netStatus: () => call("net_status"),
  /** SYSTEM > Online services: the groups, their services, mirrors, counts, proxy. */
  netOverview: () => call("net_overview"),
  /** Off / Mirrors only / Online; rejects while the policy locks it. */
  netSetState: (network: NetworkState) => call("net_set_state", { network }),
  netSetGroup: (group: ServiceGroup, setting: GroupSetting) => call("net_set_group", { group, setting }),
  /** A mirror's base address for a service, or null for its own address. */
  netSetMirror: (service: Service, base: string | null) => call("net_set_mirror", { service, base }),
  netAnswer: (group: ServiceGroup, metered: boolean, answer: AskAnswer) => call("net_answer", { group, metered, answer }),
  netPendingAsks: () => call("net_pending_asks"),
  /** Keep Windows from sleeping / locking while a vehicle is connected (SYSTEM > Settings). */
  setKeepAwake: (enabled: boolean) => call("set_keep_awake", { enabled }),
  /** Stop waiting for a dropped link; one that is open again by now stays open. */
  stopReconnecting: () => call("stop_reconnecting"),
  /** Open a serial link again by itself after it drops (SYSTEM > Settings). */
  setAutoReconnect: (enabled: boolean) => call("set_auto_reconnect", { enabled }),
  setGcsSysid: (sysid: number) => call("set_gcs_sysid", { sysid }),
  /** SYSTEM > GCS Relay: run these endpoints for other ground stations; resolves with what runs. */
  relayConfigure: (config: RelayConfig) => call("relay_configure", { config }),
  relayStatus: () => call("relay_status"),
  /** Disconnect a ground station from a server endpoint (kept out until the endpoint reopens). */
  relayKick: (endpoint: string, client: number) => call("relay_kick", { endpoint, client }),
  /** SETTINGS > RTK / GPS Inject: connect to a correction source (closing the open one). */
  rtkConnect: (config: RtkConnect, inject: boolean) => call("rtk_connect", { config, inject }),
  rtkDisconnect: () => call("rtk_disconnect"),
  /** Send what arrives to the vehicle, or only show it. */
  rtkSetInject: (on: boolean) => call("rtk_set_inject", { on }),
  rtkStatus: () => call("rtk_status"),
  /** Start the base's survey-in again (a base on a serial port). */
  rtkSurveyIn: (settings: SurveyInSettings) => call("rtk_survey_in", { settings }),
  /** Make the base a fixed station at a saved position. */
  rtkUsePosition: (position: BasePosition) => call("rtk_use_position", { position }),
  /** The streams an NTRIP caster offers (its source table). */
  ntripMountpoints: (caster: Caster) => call("ntrip_mountpoints", { caster }),
  /** The Video panel (panels/video): start receiving a stream; its number. */
  videoOpen: (source: VideoSource) => call("video_open", { source }),
  /** What arrived since the last call (panels/video/records.ts); waits up to a second. */
  videoTake: (id: number) => call("video_take", { id }),
  videoClose: (id: number) => call("video_close", { id }),
  /** A playlist or a piece of an HLS stream (panels/video/hlsLoader.ts); `part`: its bytes, both included. */
  videoFetch: (id: number, url: string, part: { first: number; last: number } | null) => call("video_fetch", { id, url, ...part }),
  /** The server's answer to a WebRTC offer (SDP). */
  videoWhep: (id: number, offer: string) => call("video_whep", { id, offer }),
  mapCacheDir: () => call("map_cache_dir"),
  /** FAA VFR sectional: which edition is shown, for the out-of-date advisory. */
  chartStatus: () => call("chart_status"),
  loopStatus: (source: LoopSource) => call("loop_status", { source }),
  /** Whether missing Google / Bing tiles are downloaded, and whether the PC's policy forbids it. */
  tilePolicy: () => call("tile_policy"),
  /** Turn Google / Bing tile downloads on / off; returns the policy now in force (stays off when locked). */
  setCommercialTiles: (enabled: boolean) => call("set_commercial_tiles", { enabled }),
  /** The tile servers the user added (all of them); rejects with the reason if one can't be used. */
  setCustomTileServers: (servers: CustomTileServer[]) => call("set_custom_tile_servers", { servers }),
  /** Move the mouse cursor by (dx, dy) physical pixels (map drag wrap-around). */
  moveCursorBy: (dx: number, dy: number) => call("move_cursor_by", { dx, dy }),
  /** ⚙ > Inspect: the WebView's developer tools (dev builds only; rejects in a release build). */
  openDevtools: () => call("open_devtools"),
  /** 📌 in a pop-out: keep that window (by its label, shell/onTop.ts) above the others, or stop. */
  setPopoutOnTop: (label: string, on: boolean) => call("set_popout_on_top", { label, on }),
  /** Size a pop-out's page area (physical px; kept on its monitor): shell/popoutFit.ts. */
  resizePopout: (label: string, width: number, height: number) => call("resize_popout", { label, width, height }),
  /** A pop-out's own title bar (shell/PopoutTitleBar.tsx): drag, minimize, maximize; resolves to whether it is maximized. */
  popoutWindow: (label: string, action: PopoutWindowAction) => call("popout_window", { label, action }),

  // Logic functions (run in Rust: mcs-logic)
  logicState: () => call("logic_state"),
  logicSetRules: (rules: LogicRule[]) => call("logic_set_rules", { rules }),
  logicSetControls: (controls: LogicControl[]) => call("logic_set_controls", { controls }),
  logicPress: (id: string) => call("logic_press", { id }),
  logicSetSwitch: (id: string, state: SwitchState) => call("logic_set_switch", { id, state }),
  /** The vehicle the functions watch (the one selected here); null = the first. */
  logicSelectVehicle: (sysid: number | null) => call("logic_select_vehicle", { sysid }),
  logicAnswer: (id: number, send: boolean) => call("logic_answer", { id, send }),
  logicPlanReply: (request: number, mission: Mission | null) => call("logic_plan_reply", { request, mission }),
  /** Pause logic functions while a telemetry log plays (true) or let them run on it. */
  logicSetHoldInPlayback: (hold: boolean) => call("logic_set_hold_in_playback", { hold }),

  // Joystick (src/joystick, the Joystick panel; Rust: mcs-joystick)
  /** The setup a new user starts from for a firmware (null: no joystick for it yet). */
  joystickPreset: (firmware: Firmware) => call("joystick_preset", { firmware }),
  /** The gamepads, what would be sent, whether it is on. */
  joystickState: () => call("joystick_state"),
  /** The setup for the shown vehicle (with its RC ranges); a different one while on turns it off. */
  joystickSetConfig: (config: JoystickConfig | null) => call("joystick_set_config", { config }),
  /** On for `sysid` with exactly `config`, the setup checked against that vehicle. */
  joystickStart: (sysid: number, config: JoystickConfig) => call("joystick_start", { sysid, config }),
  joystickStop: () => call("joystick_stop"),

  // PLAN
  missionCatalog: () => call("mission_catalog"),
  missionDownload: (sysid: number, kind: MissionKind) => call("mission_download", { sysid, kind }),
  /** `fast`: Write Fast, items sent ahead of the vehicle's requests. */
  missionUpload: (sysid: number, kind: MissionKind, mission: Mission, fast: boolean) => call("mission_upload", { sysid, kind, mission, fast }),
  kmlLoadFile: (path: string) => call("kml_load_file", { path }),
  /** A plan file: a .mission (the whole plan) or a .waypoints file, told apart by its contents. */
  planLoadFile: (path: string) => call("plan_load_file", { path }),
  /** Save the whole plan as a .mission file. */
  planSaveFile: (path: string, plan: PlanFile) => call("plan_save_file", { path, plan }),
  /** Export the plan as a QGroundControl .plan or a Google Earth .kml file: what it couldn't hold. */
  planExport: (path: string, plan: PlanFile, format: ExportFormat, vehicle: QgcVehicle) => call("plan_export", { path, plan, format, vehicle }),
  /** Which of these files exist. */
  planFilesExisting: (paths: string[]) => call("plan_files_existing", { paths }),
  missionSaveFile: (path: string, mission: Mission) => call("mission_save_file", { path, mission }),
  /** The plan as MCS last left it (mission/planAutosave.ts), and why it couldn't be read if not. */
  planRestore: () => call("plan_restore"),
  /** A .mission file MCS was started with (double-clicked, Open with), once; null if none. */
  planStartupFile: () => call("plan_startup_file"),
  /** Keep the plan for the next run (`%LOCALAPPDATA%\MCS\plan.mission`). */
  planAutosave: (plan: PlanFile) => call("plan_autosave", { plan }),
  planKeepAside: (plan: PlanFile) => call("plan_keep_aside", { plan }),
  /** New target altitude only (m; frame 3 relative to home, 0 MSL, 10 terrain); resolves on the
   *  vehicle's acceptance. */
  changeAltitude: (sysid: number, alt: number, frame: number) => call("change_altitude", { sysid, alt, frame }),
  flyTo: (sysid: number, lat: number, lon: number, alt: number, frame: number) => call("fly_to", { sysid, lat, lon, alt, frame }),

  // VEHICLE: parameters
  // `compid`: the component of `sysid` (connection bar); null means its autopilot.
  paramsDownload: (sysid: number, compid: number | null) => call("params_download", { sysid, compid }),
  /** `link`: `LinkStatus.link` the value was chosen on; fails once another link is open. */
  paramSet: (link: number, sysid: number, compid: number | null, name: string, value: number, ptype: number) =>
    call("param_set", { link, sysid, compid, name, value, ptype }),
  paramsCommit: (sysid: number, compid: number | null) => call("params_commit", { sysid, compid }),
  /** One parameter of `sysid`'s autopilot by name (not the full list; mission/fallbacks.ts). */
  paramRead: (sysid: number, name: string) => call("param_read", { sysid, name }),
  /** Parameter descriptions for this firmware, matched to vehicle `sysid`'s version when given
   *  (the release it runs, else the closest, else the latest; see mcs_vehicle::param_meta). */
  paramMeta: (firmware: Firmware, sysid?: number) => call("param_meta", { firmware, sysid: sysid ?? null }),
  /** Descriptions on this PC and on the server, per firmware (SYSTEM > Settings, offline use). */
  paramDocsCatalog: () => call("param_docs_catalog"),
  /** Download one release's descriptions (`version` "4.5.7"), or the latest (null). */
  paramDocsDownload: (firmware: Firmware, version: string | null) => call("param_docs_download", { firmware, version }),
  /** Delete one release's parameter dictionary (`version` "4.5.7"), or the latest (null), from this PC. */
  paramDocsRemove: (firmware: Firmware, version: string | null) => call("param_docs_remove", { firmware, version }),
  /** Every description file on this PC (for a UI profile). */
  paramDocsExport: () => call("param_docs_export"),
  /** Adds description files from a UI profile; returns how many were new or newer. */
  paramDocsImport: (files: DocsFile[]) => call("param_docs_import", { files }),
  paramsLoadFile: (path: string) => call("params_load_file", { path }),
  paramsSaveFile: (path: string, params: [string, number][]) => call("params_save_file", { path, params }),

  // VEHICLE > MAVFTP: the files of component `at.compid` of `at.sysid` (null: its autopilot), only
  // on link `at.link` (`LinkStatus.link`; null: the one open now). One conversation at a time;
  // reads and writes report `ftp-progress`.
  ftpList: (at: FtpAt, path: string) => call("ftp_list", { ...at, path }),
  /** Copy a vehicle file to `dest` on this PC; resolves to its size in bytes. `replace`: a file
   *  already there is replaced (else kept, resolving to null); `within`: `dest` must be in this
   *  folder (a folder download, whose names come from the vehicle). */
  ftpDownload: (at: FtpAt, path: string, dest: string, replace: boolean, within: string | null = null) =>
    call("ftp_download", { ...at, path, dest, replace, within }),
  /** Copy `source` on this PC to `path` on the vehicle (replacing it), checked by the vehicle's CRC32. */
  ftpUpload: (at: FtpAt, source: string, path: string) => call("ftp_upload", { ...at, source, path }),
  /** A vehicle file as text, for viewing (at most 256 KiB). */
  ftpReadText: (at: FtpAt, path: string) => call("ftp_read_text", { ...at, path }),
  ftpRemove: (at: FtpAt, path: string, kind: FtpEntryKind) => call("ftp_remove", { ...at, path, kind }),
  ftpCreateDir: (at: FtpAt, path: string) => call("ftp_create_dir", { ...at, path }),
  ftpRename: (at: FtpAt, from: string, to: string) => call("ftp_rename", { ...at, from, to }),
  /** The vehicle's CRC32 of a file; null when it can't compute one. */
  ftpCrc: (at: FtpAt, path: string) => call("ftp_crc", { ...at, path }),
  /** Stop the running transfer. */
  ftpCancel: () => call("ftp_cancel"),

  // DATA > Log Playback and REVIEW, "Download via MAVLink": the vehicle's onboard logs over MAVLink's
  // log messages, on link `link` (`LinkStatus.link`); one transfer at a time, disarmed only.
  vehicleLogs: (sysid: number, link: number) => call("vehicle_logs", { sysid, link }),
  /** Save `log` (as listed) in the vehicle's folder inside `dir` (null: the default logs folder);
   *  resolves to the file. Reports `vehicle-log-progress`. */
  vehicleLogDownload: (sysid: number, link: number, log: VehicleLog, dir: string | null) => call("vehicle_log_download", { sysid, link, log, dir }),
  /** Stop the list or download running. */
  vehicleLogsCancel: () => call("vehicle_logs_cancel"),

  // VEHICLE > Install Firmware (src-tauri/src/firmware.rs): one update at a time, polled by the page.
  /** What a firmware file (.apj / .px4) is for. */
  firmwareFileInfo: (path: string) => call("firmware_file_info", { path }),
  /** ArduPilot's published .apj builds, one per board (the manifest, downloaded at most daily). */
  firmwareBuilds: (vehicle: FirmwareVehicle, release: FirmwareRelease) => call("firmware_builds", { vehicle, release }),
  /** The stable versions ArduPilot publishes for a vehicle, newest first (each one a release
   *  `{ version }` for `firmwareBuilds`). */
  firmwareVersions: (vehicle: FirmwareVehicle) => call("firmware_versions", { vehicle }),
  /** Start flashing a file or a published build (downloaded first). `vehicle`: the connected
   *  vehicle, restarted into its bootloader first, only on link `vehicle.link` (`LinkStatus.link`
   *  it was chosen on; fails once another link is open). Without it, Rust scans for the board:
   *  a bootloader, or an autopilot plugged in over USB (restarted into its bootloader). */
  firmwareFlash: (from: { path: string } | { build: FirmwareBuild }, vehicle: { link: number; sysid: number } | null) =>
    call("firmware_flash", {
      path: "path" in from ? from.path : null,
      build: "build" in from ? from.build : null,
      sysid: vehicle?.sysid ?? null,
      link: vehicle?.link ?? null,
    }),
  firmwareState: () => call("firmware_state"),
  firmwareCancel: () => call("firmware_cancel"),
  /** Boards in the STM32 chip's own DFU mode now, with what keeps MCS from using each. */
  firmwareDfuDevices: () => call("firmware_dfu_devices"),
  /** Install a bootloader through DFU mode: a `_bl.bin` file, or ArduPilot's for the board `platform`. Progress in firmwareState. */
  firmwareInstallBootloader: (from: { path: string } | { platform: string }) =>
    call("firmware_install_bootloader", { path: "path" in from ? from.path : null, platform: "platform" in from ? from.platform : null }),

  // VEHICLE > DroneCAN (src-tauri/src/dronecan.rs): one CAN session, polled by the page.
  dronecanConnect: (options: CanConnectOptions) => call("dronecan_connect", { options }),
  dronecanDisconnect: () => call("dronecan_disconnect"),
  dronecanState: () => call("dronecan_state"),
  /** Every message type heard, per node. */
  dronecanInspector: () => call("dronecan_inspector"),
  dronecanInspect: (node: number, typeName: string, kind: CanTransferKind) => call("dronecan_inspect", { node, typeName, kind }),
  dronecanStats: () => call("dronecan_stats"),
  dronecanMessageTypes: () => call("dronecan_message_types"),
  /** MAVLink CAN: forward only these data type ids (null: everything). */
  dronecanSetFilter: (ids: number[] | null) => call("dronecan_set_filter", { ids }),
  dronecanParamsRead: (node: number) => call("dronecan_params_read", { node }),
  dronecanParamsCancel: () => call("dronecan_params_cancel"),
  dronecanParamSet: (node: number, name: string, value: CanParamValue) => call("dronecan_param_set", { node, name, value }),
  /** Save the node's parameters to flash, or erase them (defaults after a restart). */
  dronecanParamOpcode: (node: number, opcode: CanParamOpcode) => call("dronecan_param_opcode", { node, opcode }),
  dronecanRestart: (node: number) => call("dronecan_restart", { node }),
  /** Update a node from a file or a URL; progress in the state's `update`. */
  dronecanUpdate: (node: number, from: { path: string } | { url: string; label: string }) =>
    call("dronecan_update", {
      node,
      path: "path" in from ? from.path : null,
      url: "url" in from ? from.url : null,
      label: "label" in from ? from.label : null,
    }),
  dronecanUpdateCancel: () => call("dronecan_update_cancel"),
  dronecanFindUpdate: (node: number, beta: boolean) => call("dronecan_find_update", { node, beta }),
  dronecanCheckUpdates: (on: boolean) => call("dronecan_check_updates", { on }),
  dronecanPassthroughStart: (kind: CanPassthroughKind, node: number | null, port: number, baud: number) =>
    call("dronecan_passthrough_start", { kind, node, port, baud }),
  dronecanPassthroughStop: () => call("dronecan_passthrough_stop"),

  // VEHICLE > Passthrough (src-tauri/src/passthrough.rs), polled by the page.
  passthroughState: () => call("passthrough_state"),
  /** The autopilot's COM port MCS is on, and the same board's second one. */
  passthroughPorts: () => call("passthrough_ports"),
  passthroughStart: (options: PassthroughOptions) => call("passthrough_start", { options }),
  /** Connect again (unless connected already) and put the parameters back; goes on after it answers. */
  passthroughFinish: () => call("passthrough_finish"),
  /** Keep the parameters as they are now and forget the old values. */
  passthroughForget: () => call("passthrough_forget"),
  /** Ground elevation (m AMSL) per point, null where unknown, from the terrain chosen for
   *  `purpose` (core/terrainSource.ts); missing tiles start downloading. */
  terrainElevations: (points: [number, number][], purpose: TerrainUse) => call("terrain_elevations", { points, purpose }),
  /** Ground elevation at one point, from the terrain chosen for `purpose`; `fetch` downloads its
   *  tile if missing (when allowed). */
  terrainAt: (lat: number, lon: number, fetch: boolean, purpose: TerrainUse) => call("terrain_at", { lat, lon, fetch, purpose }),
  /** Lowest / highest ground in a map view (degrees; `level`: the tile level shown), for the
   *  Terrain overlay's color scale; never downloads. */
  terrainRange: (west: number, south: number, east: number, north: number, level: number) => call("terrain_range", { west, south, east, north, level }),
  /** The 3D Flight Map's Antenna LOS: `paths` (lat, lon, m AMSL) resampled along them, each point
   *  checked for terrain between it and the antenna; missing terrain starts downloading
   *  (`pending`: ask again). */
  antennaLos: (antenna: LosAntenna, radio: LosRadio, paths: [number, number, number][][]) => call("antenna_los", { antenna, radio, paths }),
  /** Lowest / highest ground within `radius` m of a point (the view's, terrainRadius.ts), and how
   *  much of it has terrain (3D views). */
  terrainRangeAround: (lat: number, lon: number, radius: number, level: number) => call("terrain_range_around", { lat, lon, radius, level }),
  /** Data folder for map tiles + terrain: null = Mission Planner's. */
  setDataDir: (dir: string | null) => call("set_data_dir", { dir }),
  /** Which terrain answers ground heights, and where the other fills gaps (core/terrainSource.ts). */
  setTerrainSettings: (settings: TerrainSettings) => call("set_terrain_settings", { settings }),
  /** How much memory loaded SRTM squares may take, MB (core/terrainMemory.ts). */
  setTerrainMemory: (megabytes: number) => call("set_terrain_memory", { megabytes }),

  // Telemetry logs (src-tauri/src/tlog.rs). A log is played with `connect({ kind: "tlog", path })`
  // and stopped with `disconnect`, like any link.
  /** Record a telemetry log of each connection (or not) into `dir` (null: Documents\MCS\logs);
   *  applies from the next connection. */
  setTlogRecording: (enabled: boolean, dir: string | null) => call("set_tlog_recording", { enabled, dir }),
  /** The log being recorded and the one being played (later changes come as `tlog` events). */
  tlogState: () => call("tlog_state"),
  tlogSetPlaying: (playing: boolean) => call("tlog_set_playing", { playing }),
  /** Show the log from `position` seconds after its start. */
  tlogSeek: (position: number) => call("tlog_seek", { position }),
  tlogPlay: (path: string, position: number, playing: boolean) => call("tlog_play", { path, position, playing }),
  /** 1 = as recorded (0.1 to 100). */
  tlogSetSpeed: (speed: number) => call("tlog_set_speed", { speed }),
  // Flight logs (.bin, .ulg, .tlog) on the LOG REVIEW screen (src-tauri/src/review.rs): one open at a time.
  /** Open a log (closing the one open); everything the screen lists comes back at once. */
  reviewOpen: (path: string, seq: number) => call("review_open", { path, seq }),
  reviewClose: (seq: number) => call("review_close", { seq }),
  /** Fields' values over [from, to] (seconds from the log's start), thinned for `columns` pixels. */
  reviewSeries: (ids: string[], from: number, to: number, columns: number) => call("review_series", { ids, from, to, columns }),
  /** Each field over [from, to] summed up, with its straight-line fit. */
  reviewFit: (ids: string[], from: number, to: number) => call("review_fit", { ids, from, to }),
  /** Link a .tlog of the same flight to the open .bin: the severity of its texts. */
  reviewLinkTlog: (path: string) => call("review_link_tlog", { path }),
  reviewFindTlogs: () => call("review_find_tlogs"),
  reviewFieldDocs: () => call("review_field_docs"),
  /** Parameter documentation for the open log's firmware and release. */
  reviewParamDocs: () => call("review_param_docs"),
  /** A .bin, .ulg or .tlog MCS was started with (Open with), once. */
  reviewStartupFile: () => call("review_startup_file"),

  // SIMULATE
  sitlStart: (options: SitlOptions) => call("sitl_start", { options }),
  sitlStop: () => call("sitl_stop"),
  sitlStatus: () => call("sitl_status"),
  sitlFrames: () => call("sitl_frames"),
  startupScreen: () => call("startup_screen"),
  /** The UI's startup marks (src/core/startup.ts); written out only when MCS_STARTUP_REPORT is set. */
  startupReport: (ui: StartupMark[]) => call("startup_report", { ui }),
  // System log, issue reports
  /** System log lines after `after` (a line's `seq`), or every kept line. */
  systemLog: (after?: number) => call("system_log", { after: after ?? null }),
  /** Add a line from the UI to the system log (panel crashes, uncaught errors). */
  systemLogWrite: (level: LogLevel, text: string) => call("system_log_write", { level, text }),
  /** The crash the main window's page was reloaded after, once (page_crash.rs). */
  takePageCrash: () => call("take_page_crash"),
  debugInfo: () => call("debug_info"),
  /** The extra value sources telemetry carries from now on (VehicleState.sources; generated/sources.ts). */
  watchSources: (ids: string[]) => call("watch_sources", { ids }),
  /** Names of the values a vehicle sent by name (NAMED_VALUE_FLOAT / INT). */
  namedValues: (sysid: number) => call("named_values", { sysid }),
  /** New samples of the values a live graph shows: asking is what records them (crates/mcs-vehicle graphs.rs). */
  graphSamples: (request: GraphRequest) => call("graph_samples", { request }),
  /** MAVLink Inspector: every message type on the link, with field values for the `open` ones. */
  mavlinkInspector: (open: InspectorKey[]) => call("mavlink_inspector", { open }),
  /** Link Stats: bytes, packets, losses, gaps and radio levels of the open link, with history. */
  linkStats: () => call("link_stats"),
  /** Start the link stats over, if they are still the counting `epoch` shown (false: not cleared). */
  linkStatsReset: (epoch: number) => call("link_stats_reset", { epoch }),

  // Plugins (src-tauri/src/plugins.rs, crates/mcs-plugin)
  /** Every plugin: the user's (SYSTEM > Plugins) and the ones in MCS's plugins folder. */
  pluginsList: () => call("plugins_list"),
  /** MCS's own plugins folder. */
  pluginsFolder: () => call("plugins_folder"),
  /** Add the plugin in a folder (with an mcs-plugin.json); it starts turned on. */
  pluginAdd: (dir: string) => call("plugin_add", { dir }),
  pluginRemove: (dir: string) => call("plugin_remove", { dir }),
  pluginSetEnabled: (dir: string, enabled: boolean) => call("plugin_set_enabled", { dir, enabled }),
  /** The user's param values, numbers in SI; a param left out goes back to its default. */
  pluginSetValues: (dir: string, values: Record<string, PluginParamValue>) => call("plugin_set_values", { dir, values }),
  /** Run plugin `id` (with the PLAN mission when it reads one); progress as `plugin-progress` events. */
  pluginRun: (id: string, mission: Mission | null) => call("plugin_run", { id, mission }),
  pluginCancel: (id: string) => call("plugin_cancel", { id }),
  /** The permissions granted (a running service is stopped: it started with the old ones). */
  pluginSetGranted: (dir: string, granted: PluginPermission[]) => call("plugin_set_granted", { dir, granted }),
  pluginSetAutostart: (dir: string, autostart: boolean) => call("plugin_set_autostart", { dir, autostart }),
  /** Its vehicle commands go without asking each time (arm / disarm still ask). */
  pluginSetSendWithoutAsking: (dir: string, on: boolean) => call("plugin_set_send_without_asking", { dir, on }),
  pluginSetSendWithoutAskingArmed: (dir: string, on: boolean) => call("plugin_set_send_without_asking_armed", { dir, on }),
  /** A plugin page's vehicle command; resolves with what became of it (after the user's answer when asked). */
  pluginPageCommand: (id: string, command: PluginCommand) => call("plugin_page_command", { id, command }),
  /** The running services (later changes come as `plugin-service` events). */
  pluginServices: () => call("plugin_services"),
  pluginServiceStart: (id: string) => call("plugin_service_start", { id }),
  pluginServiceStop: (id: string) => call("plugin_service_stop", { id }),
  /** The PLAN mission changed: for services that subscribed to it. */
  pluginsMission: (mission: Mission | null) => call("plugins_mission", { mission }),
  /** A plugin page's message for its service. */
  pluginPageToService: (id: string, data: unknown) => call("plugin_page_to_service", { id, data }),
  /** The user dragged a marker of plugin `id`'s service. */
  pluginMarkerMoved: (id: string, marker: string, lat: number, lon: number) => call("plugin_marker_moved", { id, marker, lat, lon }),
};

/** Base URL of plugin pages (`PluginRunResult.page` goes after it). */
export const PLUGIN_BASE = navigator.userAgent.includes("Windows") ? "http://mcsplugin.localhost" : "mcsplugin://localhost";

/** Base URL of the video files a `<video>` plays (`video_open`'s number goes after it). */
export const VIDEO_BASE = navigator.userAgent.includes("Windows") ? "http://mcsvideo.localhost" : "mcsvideo://localhost";

/** Base URL of the custom tile protocol (Windows serves custom schemes as http://<scheme>.localhost). */
export const TILE_BASE = navigator.userAgent.includes("Windows") ? "http://mcstile.localhost" : "mcstile://localhost";
