// Types mirrored from the Rust side (crates/mcs-core). Keep in sync with the serde structs.

export type Firmware = "ArduPlane" | "ArduCopter" | "ArduRover" | "ArduSub" | "Px4" | "Unknown";

export type VehicleClass = "plane" | "vtol" | "copter" | "heli" | "rover" | "boat" | "sub" | "other";

export interface Home {
  lat: number;
  lon: number;
  alt: number;
}

/** One vehicle's telemetry. Angles in degrees, distances in metres, speeds in m/s. */
export interface VehicleState {
  sysid: number;
  compid: number;
  firmware: Firmware;
  mavType: number;
  vehicleClass: VehicleClass;

  armed: boolean;
  modeNum: number;
  modeName: string;
  systemStatus: number;
  connected: boolean;
  msSinceHeartbeat: number;

  roll: number;
  pitch: number;
  yaw: number;

  lat: number;
  lon: number;
  hasPosition: boolean;
  altMsl: number;
  altRel: number;
  heading: number;
  groundspeed: number;
  airspeed: number;
  climb: number;
  throttle: number;

  wpDist: number;
  navBearing: number;
  targetBearing: number;
  xtrackError: number;
  altError: number;
  aspdError: number;
  currentWp: number;
  home: Home | null;

  gpsFix: number;
  gpsSats: number;
  gpsHdop: number;

  batteryVoltage: number;
  batteryCurrent: number;
  batteryRemaining: number;

  packetsReceived: number;
  packetsLost: number;
  linkQuality: number;
  /** SYS_STATUS pre-arm bit; null until reported. */
  prearmOk: boolean | null;
  /** Hardware safety switch: true = servos / motors live (safety off), false = safed; null when
   *  not reported (ArduPilot SYS_STATUS motor outputs). */
  outputsActive: boolean | null;
  ekf: EkfStatus | null;
  vibration: Vibration | null;
  radio: RadioStatus | null;
  /** Autopilot's wind estimate; null until reported. */
  wind: Wind | null;
  /** Angle of attack / sideslip in degrees (ArduPilot AOA_SSA); null until reported. */
  aoa: number | null;
  ssa: number | null;

  // For logic functions.
  /** RC inputs in µs, [0] = channel 1; empty until reported, 0 = no such channel. */
  rcChannels: number[];
  /** Servo outputs in µs, [0] = output 1; empty until reported. */
  servoOutputs: number[];
  /** Outside the fence now; null while no fence is reported. */
  fenceBreached: boolean | null;
  /** Last mission item reached (vehicle numbering). */
  lastWpReached: number | null;
  /** MAV_LANDED_STATE: 1 on ground, 2 in air, 3 taking off, 4 landing; null if not sent. */
  landedState: number | null;
}

/** Wind estimate: `direction` is degrees true the wind comes FROM; speeds m/s (speedZ + = up). */
export interface Wind {
  direction: number;
  speed: number;
  speedZ: number;
}

/** Normalised test ratios: < 0.5 good, 0.5-0.8 caution, > 0.8 bad. */
export interface EkfStatus {
  velocity: number;
  posHoriz: number;
  posVert: number;
  compass: number;
  terrain: number;
  flags: number;
}

/** m/s/s per axis + accelerometer clipping counts per IMU. */
export interface Vibration {
  x: number;
  y: number;
  z: number;
  clip0: number;
  clip1: number;
  clip2: number;
}

/** Telemetry radio levels in the radio's raw 0-255 units. */
export interface RadioStatus {
  rssi: number;
  remrssi: number;
  noise: number;
  remnoise: number;
  rxerrors: number;
  fixed: number;
  txbuf: number;
}

export interface Snapshot {
  version: number;
  vehicles: VehicleState[];
}

export interface StatusText {
  sysid: number;
  severity: number;
  text: string;
  time: number;
}

export interface CommandAck {
  sysid: number;
  command: string;
  result: string;
  accepted: boolean;
}

export interface LinkStatus {
  connected: boolean;
  description: string;
  error: string | null;
}

export interface PortInfo {
  name: string;
  description: string;
}

export interface ModeInfo {
  number: number;
  name: string;
}

export type LinkConfig =
  | { kind: "serial"; port: string; baud: number }
  | { kind: "udpIn"; port: number; localOnly?: boolean }
  | { kind: "udpOut"; host: string; port: number }
  | { kind: "tcpOut"; host: string; port: number };

// ---------------------------------------------------------------- missions (crates/mcs-core/src/mission*.rs)

/** One mission item. x/y = lat/lon for positional commands (else raw param5/6), z = alt (m). */
export interface MissionItem {
  command: number;
  frame: number;
  param1: number;
  param2: number;
  param3: number;
  param4: number;
  x: number;
  y: number;
  z: number;
  autocontinue: boolean;
}

/** Which of the vehicle's lists: mission, geofence or rally points (mission.rs MissionKind). */
export type MissionKind = "mission" | "fence" | "rally";

export interface Mission {
  home: MissionItem | null;
  items: MissionItem[];
}

export interface FieldDef {
  id: string;
  label: string;
  hint: string;
  defaultVisible: boolean;
}

export interface Choice {
  value: number;
  label: string;
}

/** Column `field` of a command is stored in parameter slot `slot` (1-4) for `vehicles`. */
export interface ParamMap {
  field: string;
  slot: 1 | 2 | 3 | 4;
  vehicles: number;
  choices: Choice[];
}

export interface CommandDef {
  id: number;
  name: string;
  description: string;
  /** Which list the command belongs in. */
  kind: MissionKind;
  vehicles: number;
  hasLocation: boolean;
  hasAlt: boolean;
  params: ParamMap[];
}

export interface Catalogue {
  fields: FieldDef[];
  commands: CommandDef[];
}

export interface TransferProgress {
  op: "download" | "upload";
  kind: MissionKind;
  done: number;
  total: number;
}

// ---------------------------------------------------------------- SITL (crates/mcs-core/src/sitl.rs)

export type SitlVehicle = "plane" | "quadPlane" | "copter" | "heli" | "rover" | "boat";
export type SitlChannel = "latest" | "beta" | "stable";

export interface SitlOptions {
  vehicle: SitlVehicle;
  channel: SitlChannel;
  homeLat: number;
  homeLon: number;
  homeAlt: number | null;
  heading: number;
  speedup: number;
  wipe: boolean;
  update: boolean;
  /** The user's own SITL program (.exe / .elf) to run instead of the downloaded one. */
  customBinary?: string | null;
  /** Appended to the SITL command line (as Mission Planner's "Extra command line"). */
  extraArgs?: string;
}

export type SitlEvent =
  | { kind: "status"; message: string; progress: number | null }
  | { kind: "started"; pid: number; command: string }
  | { kind: "exited"; message: string };

// ---------------------------------------------------------------- parameters (CONFIG)
export interface Param {
  name: string;
  value: number;
  /** MAV_PARAM_TYPE number (9 float, 6 int32, 4 int16, 2 int8…). */
  ptype: number;
  /** Firmware default when the vehicle reports it (ArduPilot via MAVFTP). */
  default: number | null;
}

export interface ParamSet {
  params: Param[];
  hasDefaults: boolean;
  via: "ftp" | "list";
}

export interface ParamMeta {
  displayName: string;
  description: string;
  units: string;
  range: [number, number] | null;
  increment: number | null;
  values: [number, string][];
  bitmask: [number, string][];
  readOnly: boolean;
  rebootRequired: boolean;
  user: string;
}

export interface MetaSet {
  source: string;
  params: Record<string, ParamMeta>;
}

// ---------------------------------------------------------------- VFR chart status (crates/mcs-core/src/tiles.rs)
/** Days are days since 1970-01-01 (UTC). */
export interface ChartStatus {
  /** Fetch day of the oldest chart tile shown since start-up; null = none shown yet. */
  oldestTileDay: number | null;
  /** Edition the FAA service says it holds; null = not known (offline). */
  serviceEditionDay: number | null;
  /** Edition in force today (56-day cycle). */
  currentEditionDay: number;
  cycleDays: number;
  today: number;
}

// ---------------------------------------------------------------- data folder (src-tauri/src/lib.rs)
export interface DataDirInfo {
  /** The data folder in use (holds gmapcache\TileDBv3\… and srtm\). */
  dir: string;
  /** Mission Planner's: %ProgramData%\Mission Planner. */
  defaultDir: string;
  exists: boolean;
  /** Map layers with tiles there; null = no map cache. */
  mapLayers: string[] | null;
  /** Terrain .hgt tiles; null = no srtm folder. */
  terrainTiles: number | null;
}

/** One terrain lookup (Rust `plan::TerrainAt`). */
export interface TerrainAt {
  /** m AMSL (0 over the ocean); null when not known (yet). */
  elevation: number | null;
  /** missing = not in the terrain folder and not fetched (zoomed out); offline = downloads off
   *  ("Online" unticked) or the network just failed. */
  status: "ok" | "ocean" | "downloading" | "missing" | "offline";
}

// ---------------------------------------------------------------- KML import (crates/mcs-core/src/kml.rs)
/** [latitude, longitude] in degrees. */
export type LatLon = [number, number];
export type KmlShape =
  | { type: "polygon"; name: string; outer: LatLon[]; holes: LatLon[][] }
  | { type: "line"; name: string; points: LatLon[] }
  | { type: "point"; name: string; lat: number; lon: number; alt: number };
