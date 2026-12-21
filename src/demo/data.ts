// The web demo's made-up vehicle data: the plane's flight modes, its parameters and a small
// parameter dictionary. Data only; the demo's behavior is in vehicle.ts.
import type { MetaSet, ModeInfo, Param, ParamMeta } from "../core/types";

/** ArduPlane's modes the demo plane flies (numbers and names as crates/mcs-vehicle/src/modes.rs
 *  has them; the Q modes are left out: it isn't a VTOL). */
export const MODES: ModeInfo[] = [
  { number: 0, name: "Manual" },
  { number: 1, name: "Circle" },
  { number: 2, name: "Stabilize" },
  { number: 3, name: "Training" },
  { number: 4, name: "Acro" },
  { number: 5, name: "FBWA" },
  { number: 6, name: "FBWB" },
  { number: 7, name: "Cruise" },
  { number: 10, name: "Auto" },
  { number: 11, name: "RTL" },
  { number: 12, name: "Loiter" },
  { number: 13, name: "Takeoff" },
  { number: 15, name: "Guided" },
];

export const MODE = { MANUAL: 0, CIRCLE: 1, AUTO: 10, RTL: 11, LOITER: 12, TAKEOFF: 13, GUIDED: 15 } as const;

export const modeName = (n: number) => MODES.find((m) => m.number === n)?.name ?? `Mode(${n})`;

// MAV_PARAM_TYPE: 2 uint8 … 6 int32, 9 float.
const INT8 = 2,
  INT16 = 4,
  INT32 = 6,
  FLOAT = 9;

/** The plane's parameters: [name, value, type, default] (a few of ArduPlane's ~1,000). */
const PARAMS: [string, number, number, number][] = [
  ["AIRSPEED_CRUISE", 18, FLOAT, 22],
  ["AIRSPEED_MAX", 28, FLOAT, 30],
  ["AIRSPEED_MIN", 12, FLOAT, 9],
  ["AIRSPEED_STALL", 9, FLOAT, 0],
  ["ARMING_CHECK", 1, INT32, 1],
  ["ARMING_REQUIRE", 1, INT8, 1],
  ["ARSPD_TYPE", 1, INT8, 0],
  ["BATT_CAPACITY", 5000, INT32, 3300],
  ["BATT_CRT_VOLT", 13.6, FLOAT, 0],
  ["BATT_FS_CRT_ACT", 1, INT8, 0],
  ["BATT_FS_LOW_ACT", 2, INT8, 0],
  ["BATT_LOW_VOLT", 14.2, FLOAT, 10.5],
  ["BATT_MONITOR", 4, INT8, 0],
  ["COMPASS_USE", 1, INT8, 1],
  ["FENCE_ACTION", 1, INT8, 1],
  ["FENCE_ALT_MAX", 400, FLOAT, 100],
  ["FENCE_ENABLE", 0, INT8, 0],
  ["FENCE_TYPE", 6, INT8, 7],
  ["FLTMODE1", 10, INT8, 11],
  ["FLTMODE2", 11, INT8, 11],
  ["FLTMODE3", 12, INT8, 12],
  ["FLTMODE4", 5, INT8, 5],
  ["FLTMODE5", 2, INT8, 2],
  ["FLTMODE6", 0, INT8, 0],
  ["FLTMODE_CH", 8, INT8, 8],
  ["FS_LONG_ACTN", 1, INT8, 0],
  ["FS_SHORT_ACTN", 0, INT8, 0],
  ["LIM_PITCH_MAX", 20, FLOAT, 20],
  ["LIM_PITCH_MIN", -25, FLOAT, -25],
  ["LIM_ROLL_CD", 4500, FLOAT, 4500],
  ["RTL_AUTOLAND", 0, INT8, 0],
  ["RTL_ALTITUDE", 100, FLOAT, 100],
  ["RTL_RADIUS", 0, INT16, 0],
  ["SERVO1_FUNCTION", 4, INT16, 4],
  ["SERVO2_FUNCTION", 19, INT16, 19],
  ["SERVO3_FUNCTION", 70, INT16, 70],
  ["SERVO4_FUNCTION", 21, INT16, 21],
  ["SYSID_MYGCS", 255, INT16, 255],
  ["SYSID_THISMAV", 1, INT16, 1],
  ["TECS_CLMB_MAX", 5, FLOAT, 5],
  ["TECS_SINK_MAX", 5, FLOAT, 5],
  ["TERRAIN_ENABLE", 1, INT8, 1],
  ["TERRAIN_FOLLOW", 0, INT32, 0],
  ["THR_MAX", 100, INT8, 100],
  ["THR_MIN", 0, INT8, 0],
  ["TKOFF_ALT", 50, FLOAT, 50],
  ["TKOFF_THR_MINSPD", 0, FLOAT, 0],
  ["WP_LOITER_RAD", 60, INT16, 60],
  ["WP_MAX_RADIUS", 0, INT16, 0],
  ["WP_RADIUS", 40, INT16, 90],
];

/** The values now (the demo plane reads them as it flies: WP_LOITER_RAD, RTL_ALTITUDE…). */
const values = new Map(PARAMS.map(([n, v]) => [n, v]));

/** Every parameter back to its default (SIMULATE's Reset parameters). */
export function resetParams() {
  for (const [n, , , def] of PARAMS) values.set(n, def);
}

export const paramValue = (name: string): number | undefined => values.get(name);

export function setParam(name: string, value: number): number {
  if (!values.has(name)) throw `${name}: no such parameter`;
  values.set(name, value);
  return value;
}

export const paramList = (): Param[] => PARAMS.map(([name, , ptype, def]) => ({ name, value: values.get(name) ?? def, ptype, default: def }));

const meta = (displayName: string, description: string, units = "", over: Partial<ParamMeta> = {}): ParamMeta => ({
  displayName,
  description,
  units,
  range: null,
  increment: null,
  values: [],
  bitmask: [],
  readOnly: false,
  rebootRequired: false,
  user: "Standard",
  ...over,
});
const MODE_VALUES: [number, string][] = MODES.map((m) => [m.number, m.name]);
const flightMode = (n: number) => meta(`Flight mode ${n}`, `Flight mode for switch position ${n}.`, "", { values: MODE_VALUES });

/** A small parameter dictionary for the demo (the desktop app downloads ArduPilot's own). */
export const META: MetaSet = {
  source: "MCS web demo",
  docsMatch: "exact",
  docsVersion: "4.6.2",
  vehicleVersion: "4.6.2",
  fileDate: "",
  params: {
    AIRSPEED_CRUISE: meta("Target cruise airspeed", "Target cruise airspeed in m/s in automatic throttle modes.", "m/s", { range: [5, 50], increment: 0.1 }),
    AIRSPEED_MAX: meta("Maximum airspeed", "Maximum airspeed demanded in automatic throttle modes.", "m/s", { range: [5, 100] }),
    AIRSPEED_MIN: meta("Minimum airspeed", "Minimum airspeed demanded in automatic throttle modes.", "m/s", { range: [5, 100] }),
    AIRSPEED_STALL: meta("Stall airspeed", "Stall speed used for stall prevention and landing; 0 uses AIRSPEED_MIN.", "m/s", { range: [5, 75] }),
    ARMING_CHECK: meta("Arm checks to perform (bitmask)", "Checks done before arming the motor.", "", {
      bitmask: [
        [0, "All"],
        [1, "Barometer"],
        [2, "Compass"],
        [3, "GPS lock"],
        [4, "INS"],
        [5, "Parameters"],
        [6, "RC Channels"],
      ],
    }),
    ARMING_REQUIRE: meta("Require arming motors", "Arming is required before the throttle works.", "", {
      values: [
        [0, "Disabled"],
        [1, "Yes"],
      ],
    }),
    ARSPD_TYPE: meta("Airspeed type", "The type of airspeed sensor.", "", {
      values: [
        [0, "None"],
        [1, "I2C-MS4525D0"],
        [2, "Analog"],
      ],
      rebootRequired: true,
    }),
    BATT_CRT_VOLT: meta("Critical battery voltage", "Battery voltage that triggers a critical battery failsafe.", "V", { increment: 0.1 }),
    BATT_FS_CRT_ACT: meta("Critical battery failsafe action", "What to do on a critical battery failsafe.", "", {
      values: [
        [0, "None"],
        [1, "RTL"],
        [2, "Land"],
        [3, "Terminate"],
      ],
    }),
    BATT_MONITOR: meta("Battery monitoring", "How the battery is measured.", "", {
      values: [
        [0, "Disabled"],
        [3, "Analog Voltage Only"],
        [4, "Analog Voltage and Current"],
      ],
      rebootRequired: true,
    }),
    COMPASS_USE: meta("Use compass for yaw", "Enable or disable the first compass for heading.", "", {
      values: [
        [0, "Disabled"],
        [1, "Enabled"],
      ],
    }),
    FENCE_ACTION: meta("Fence action", "What to do on a fence breach.", "", {
      values: [
        [0, "Report only"],
        [1, "RTL"],
        [6, "Guided"],
      ],
    }),
    FENCE_TYPE: meta("Fence type", "Which fences are on.", "", {
      bitmask: [
        [0, "Max altitude"],
        [1, "Circle"],
        [2, "Polygon"],
        [3, "Min altitude"],
      ],
    }),
    FLTMODE_CH: meta("Flight mode channel", "RC channel that picks the flight mode.", "", { range: [1, 16] }),
    FS_LONG_ACTN: meta("Long failsafe action", "What to do on a long (20 s) RC or GCS failsafe.", "", {
      values: [
        [0, "Continue"],
        [1, "RTL"],
        [2, "Glide"],
      ],
    }),
    FS_SHORT_ACTN: meta("Short failsafe action", "What to do on a short (1.5 s) RC or GCS failsafe.", "", {
      values: [
        [0, "Circle"],
        [1, "Circle"],
        [2, "FBWA"],
        [3, "Disable"],
      ],
    }),
    LIM_PITCH_MAX: meta("Maximum pitch angle", "Maximum pitch up in stabilized modes.", "deg", { range: [0, 90] }),
    LIM_PITCH_MIN: meta("Minimum pitch angle", "Maximum pitch down in stabilized modes.", "deg", { range: [-90, 0] }),
    RTL_AUTOLAND: meta("RTL auto land", "Land after RTL using a DO_LAND_START in the mission.", "", {
      values: [
        [0, "Disable"],
        [1, "Fly home then land"],
        [2, "Go directly to landing sequence"],
      ],
    }),
    RTL_RADIUS: meta("RTL loiter radius", "Radius of the loiter circle in RTL; 0 uses WP_LOITER_RAD.", "m", { range: [-32767, 32767] }),
    SERVO1_FUNCTION: meta("Servo output function", "What servo output 1 drives.", "", {
      values: [
        [4, "Aileron"],
        [19, "Elevator"],
        [21, "Rudder"],
        [70, "Throttle"],
      ],
    }),
    SERVO2_FUNCTION: meta("Servo output function", "What servo output 2 drives.", "", {
      values: [
        [4, "Aileron"],
        [19, "Elevator"],
        [21, "Rudder"],
        [70, "Throttle"],
      ],
    }),
    SERVO3_FUNCTION: meta("Servo output function", "What servo output 3 drives.", "", {
      values: [
        [4, "Aileron"],
        [19, "Elevator"],
        [21, "Rudder"],
        [70, "Throttle"],
      ],
    }),
    SERVO4_FUNCTION: meta("Servo output function", "What servo output 4 drives.", "", {
      values: [
        [4, "Aileron"],
        [19, "Elevator"],
        [21, "Rudder"],
        [70, "Throttle"],
      ],
    }),
    SYSID_MYGCS: meta("Ground station MAVLink system ID", "The system ID of the ground station this vehicle answers.", "", { range: [1, 255] }),
    TECS_CLMB_MAX: meta("Maximum climb rate", "Maximum rate of climb the speed / height controller asks for.", "m/s", { range: [0.1, 20] }),
    TECS_SINK_MAX: meta("Maximum descent rate", "Maximum rate of descent the speed / height controller asks for.", "m/s", { range: [0, 20] }),
    TERRAIN_FOLLOW: meta("Use terrain following", "Which modes follow the terrain (bitmask).", "", {
      bitmask: [
        [0, "FBWB"],
        [1, "Cruise"],
        [2, "Auto"],
        [3, "RTL"],
      ],
    }),
    THR_MAX: meta("Maximum throttle", "Maximum throttle percentage in automatic modes.", "%", { range: [0, 100] }),
    THR_MIN: meta("Minimum throttle", "Minimum throttle percentage in automatic modes.", "%", { range: [-100, 100] }),
    TKOFF_THR_MINSPD: meta("Takeoff throttle min speed", "Ground speed the plane must reach before the throttle opens (catapult launch).", "m/s", {
      range: [0, 30],
    }),
    WP_MAX_RADIUS: meta("Waypoint maximum radius", "Largest distance at which a waypoint counts as reached; 0 = no limit.", "m", { range: [0, 32767] }),
    BATT_CAPACITY: meta("Battery capacity", "Capacity of the battery in mAh when full.", "mAh"),
    BATT_LOW_VOLT: meta("Low battery voltage", "Battery voltage that triggers a low battery failsafe.", "V", { increment: 0.1 }),
    BATT_FS_LOW_ACT: meta("Low battery failsafe action", "What to do on a low battery failsafe.", "", {
      values: [
        [0, "None"],
        [1, "RTL"],
        [2, "Land"],
        [3, "Terminate"],
      ],
    }),
    FENCE_ENABLE: meta("Fence enable/disable", "Allows you to enable (1) or disable (0) the fence.", "", {
      values: [
        [0, "Disabled"],
        [1, "Enabled"],
      ],
    }),
    FENCE_ALT_MAX: meta("Fence maximum altitude", "Maximum altitude allowed before the fence breaches.", "m", { range: [10, 1000] }),
    FLTMODE1: flightMode(1),
    FLTMODE2: flightMode(2),
    FLTMODE3: flightMode(3),
    FLTMODE4: flightMode(4),
    FLTMODE5: flightMode(5),
    FLTMODE6: flightMode(6),
    LIM_ROLL_CD: meta("Maximum bank angle", "Maximum bank angle commanded in modes with stabilized limits.", "cdeg", { range: [0, 9000] }),
    RTL_ALTITUDE: meta("RTL altitude", "Return to launch target altitude above home.", "m", { range: [-1, 1000] }),
    SYSID_THISMAV: meta("MAVLink system ID of this vehicle", "Allows setting an individual system id for this vehicle.", "", {
      range: [1, 255],
      rebootRequired: true,
    }),
    TERRAIN_ENABLE: meta("Terrain data enable", "Enable terrain data.", "", {
      values: [
        [0, "Disable"],
        [1, "Enable"],
      ],
    }),
    TKOFF_ALT: meta("Takeoff mode altitude", "Altitude above home that TAKEOFF mode climbs to.", "m", { range: [0, 200] }),
    WP_LOITER_RAD: meta("Waypoint loiter radius", "Radius of loiter circles; negative circles counter-clockwise.", "m", { range: [-32767, 32767] }),
    WP_RADIUS: meta("Waypoint radius", "How close the plane has to get to a waypoint before moving on.", "m", { range: [1, 32767] }),
  },
};
