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
  | { kind: "udpIn"; port: number }
  | { kind: "udpOut"; host: string; port: number }
  | { kind: "tcpOut"; host: string; port: number };
