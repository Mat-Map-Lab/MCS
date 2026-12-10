// Ready-made MAVLink commands for "Send a MAVLink command" (SYSTEM > Buttons & Switches, Logic
// Functions) and the Actions tab's Do Action list: picking one fills in the command number and P1-P7. Numbers and parameter meanings
// are from the MAVLink definitions (common.xml, ardupilotmega.xml); only the numbers are stored,
// so a list change never changes a saved button.

export interface CommonCommand {
  label: string;
  command: number;
  /** P1-P7. */
  params: [number, number, number, number, number, number, number];
  hint: string;
}

const p = (...v: number[]): CommonCommand["params"] => [0, 1, 2, 3, 4, 5, 6].map((i) => v[i] ?? 0) as CommonCommand["params"];

export const COMMON_COMMANDS: CommonCommand[] = [
  { label: "Reboot autopilot", command: 246, params: p(1), hint: "PREFLIGHT_REBOOT_SHUTDOWN, P1 = 1 (reboot). ArduPilot refuses while armed." },
  { label: "Reboot autopilot to bootloader", command: 246, params: p(3), hint: "PREFLIGHT_REBOOT_SHUTDOWN, P1 = 3 (bootloader, for firmware loading)" },
  { label: "Calibrate barometer (ground pressure)", command: 241, params: p(0, 0, 1), hint: "PREFLIGHT_CALIBRATION, P3 = 1. On the ground only." },
  { label: "Calibrate gyros", command: 241, params: p(1), hint: "PREFLIGHT_CALIBRATION, P1 = 1. Keep the vehicle still." },
  { label: "Calibrate airspeed", command: 241, params: p(0, 0, 0, 0, 0, 2), hint: "PREFLIGHT_CALIBRATION, P6 = 2 (ArduPilot)" },
  { label: "Start mission", command: 300, params: p(), hint: "MISSION_START: from the first item (Copter / Rover in Auto, after arming)" },
  { label: "Return to launch", command: 20, params: p(), hint: "NAV_RETURN_TO_LAUNCH" },
  { label: "Loiter here", command: 17, params: p(), hint: "NAV_LOITER_UNLIM: loiter at the current position (ArduPilot: switches to Loiter)" },
  { label: "Pause (hold position)", command: 193, params: p(0), hint: "DO_PAUSE_CONTINUE, P1 = 0" },
  { label: "Continue", command: 193, params: p(1), hint: "DO_PAUSE_CONTINUE, P1 = 1" },
  { label: "Go to the landing sequence", command: 189, params: p(), hint: "DO_LAND_START: jumps to the mission's DO_LAND_START item" },
  { label: "Set home here", command: 179, params: p(1), hint: "DO_SET_HOME, P1 = 1 (the vehicle's current position)" },
  { label: "VTOL: transition to hover", command: 3000, params: p(3), hint: "DO_VTOL_TRANSITION, P1 = 3 (multicopter state)" },
  { label: "VTOL: transition to forward flight", command: 3000, params: p(4), hint: "DO_VTOL_TRANSITION, P1 = 4 (fixed-wing state)" },
  { label: "Geofence on", command: 207, params: p(1), hint: "DO_FENCE_ENABLE, P1 = 1" },
  { label: "Geofence off", command: 207, params: p(0), hint: "DO_FENCE_ENABLE, P1 = 0" },
  { label: "Take a picture", command: 203, params: p(0, 0, 0, 0, 1), hint: "DO_DIGICAM_CONTROL, P5 = 1 (shoot)" },
  { label: "Gripper: release", command: 211, params: p(1, 0), hint: "DO_GRIPPER, P1 = gripper 1, P2 = 0 (release)" },
  { label: "Gripper: grab", command: 211, params: p(1, 1), hint: "DO_GRIPPER, P1 = gripper 1, P2 = 1 (grab)" },
  { label: "Parachute: release", command: 208, params: p(2), hint: "DO_PARACHUTE, P1 = 2 (release)" },
  { label: "Engine start", command: 223, params: p(1), hint: "DO_ENGINE_CONTROL, P1 = 1" },
  { label: "Engine stop", command: 223, params: p(0), hint: "DO_ENGINE_CONTROL, P1 = 0" },
  { label: "Battery 1: reset to full", command: 42651, params: p(1, 100), hint: "BATTERY_RESET, P1 = battery mask (1 = first), P2 = 100 %" },
  { label: "ADS-B out: ident", command: 10001, params: p(), hint: "DO_ADSB_OUT_IDENT. Only when air traffic control asks for it." },
  { label: "Scripting: stop and restart", command: 42701, params: p(3), hint: "SCRIPTING (ArduPilot), P1 = 3: stops the Lua scripts and starts them again" },
  { label: "Scripting: stop", command: 42701, params: p(2), hint: "SCRIPTING (ArduPilot), P1 = 2: stops the Lua scripts" },
  { label: "High latency telemetry on", command: 2600, params: p(1), hint: "CONTROL_HIGH_LATENCY, P1 = 1" },
  { label: "High latency telemetry off", command: 2600, params: p(0), hint: "CONTROL_HIGH_LATENCY, P1 = 0" },
  { label: "Format the SD card", command: 526, params: p(1, 1), hint: "STORAGE_FORMAT, P1 = 1 (first card), P2 = 1. Erases everything on it, the logs included." },
  { label: "Auxiliary function (RCx_OPTION)", command: 218, params: p(0, 2), hint: "DO_AUX_FUNCTION (ArduPilot): P1 = the function's RCx_OPTION number, P2 = 0 low / 1 middle / 2 high" },
  { label: "Flight termination", command: 185, params: p(1), hint: "DO_FLIGHTTERMINATION, P1 = 1. Stops the motors in flight: the vehicle falls." },
];

/** The common command these numbers are, if any (P1-P7 compared too, except for the
 *  auxiliary function, whose P1 / P2 are the user's). */
export function commonCommandOf(command: number, params: number[]): CommonCommand | undefined {
  return COMMON_COMMANDS.find(
    (c) => c.command === command && (c.command === 218 || c.params.every((v, i) => (params[i] ?? 0) === v)),
  );
}

/** The Actions tab's Do Action list: the ones complete as they are (an auxiliary function needs
 *  its number first). */
export const DO_ACTIONS = COMMON_COMMANDS.filter((c) => c.command !== 218);
