// VEHICLE screen: everything set on the aircraft itself (SETTINGS, SystemView, is this
// program on this PC): a preflight check, its calibrations, configuration and tests (Mission
// Planner's Initial Setup), every parameter and its files. Pages are entries in GROUPS, by what
// the user is doing, shown by SetupScreen.
import { lazyRetry } from "../core/lazyRetry";
import { DEMO } from "../core/platform";
import { useSetting } from "../core/settings";
import { useThrottledStore } from "../core/store";
import { vehicleStore } from "../core/telemetry";
import { FullParamTree } from "../vehicle/FullParamTree"; // shared with the Parameters module (panels/registry)
import { ParamGroupsPanel } from "../vehicle/ParamGroupsPanel"; // shared with the Param Groups module
import { fromAutopilot, paramStore } from "../vehicle/paramStore";
import { preflightStatus } from "../vehicle/prearmFixes";
import { STATUS_PAGES, pageStatus } from "../vehicle/setupStatus";
import { VEHICLE_HOME } from "./navigation";
import { type SetupGroup, SetupScreen } from "./SetupScreen";
import { vehicleShort } from "./VehicleTitle";

// Not needed at startup: loaded when the page is first opened.
const loading = <div className="panel-empty">Loading…</div>;
const PreflightPage = lazyRetry(() => import("../vehicle/Preflight").then((m) => m.Preflight), loading).component;
const ServoOutput = lazyRetry(() => import("../vehicle/ServoOutput").then((m) => m.ServoOutput), loading).component;
const AccelCalibration = lazyRetry(() => import("../vehicle/AccelCalibration").then((m) => m.AccelCalibration), loading).component;
const CompassCalibration = lazyRetry(() => import("../vehicle/CompassCalibration").then((m) => m.CompassCalibration), loading).component;
const RadioCalibration = lazyRetry(() => import("../vehicle/RadioCalibration").then((m) => m.RadioCalibration), loading).component;
const HardwareId = lazyRetry(() => import("../vehicle/HardwareId").then((m) => m.HardwareId), loading).component;
const MotorTest = lazyRetry(() => import("../vehicle/MotorTest").then((m) => m.MotorTest), loading).component;
const Failsafes = lazyRetry(() => import("../vehicle/Failsafes").then((m) => m.Failsafes), loading).component;
const Tuning = lazyRetry(() => import("../vehicle/Tuning").then((m) => m.Tuning), loading).component;
const BatteryMonitor = lazyRetry(() => import("../vehicle/BatteryMonitor").then((m) => m.BatteryMonitor), loading).component;
const DroneCan = lazyRetry(() => import("../vehicle/DroneCan").then((m) => m.DroneCan), loading).component;
const InstallFirmware = lazyRetry(() => import("../vehicle/InstallFirmware").then((m) => m.InstallFirmware), loading).component;
const VehicleFiles = lazyRetry(() => import("../vehicle/VehicleFiles").then((m) => m.VehicleFiles), loading).component;

/** The web demo's mark. `closed` pages are listed, not opened (its pretend plane has no files,
 *  CAN bus or USB port); the others open, but their calibrations or motor spins need the desktop app. */
const inDemo = (closed = false) => (DEMO ? { notInDemo: true, closed } : {});

const GROUPS: SetupGroup[] = [
  {
    label: "Preflight",
    pages: [
      {
        id: "preflight",
        label: "Preflight check",
        description: "What stops it arming and what to look at before a flight, with the page that fixes it",
        keywords: "pre-arm prearm ready arming ekf vibration battery checklist",
        page: PreflightCheck,
      },
    ],
  },
  {
    label: "Calibrate",
    pages: [
      {
        id: "accel",
        label: "Accelerometer",
        description: "Six-position calibration, level, gyros, barometer",
        keywords: "imu",
        page: () => <AccelCalibration />,
        ...inDemo(),
      },
      {
        id: "compass",
        label: "Compass",
        description: "Priorities, orientation, onboard and large-vehicle calibration",
        keywords: "magnetometer",
        page: () => <CompassCalibration />,
        ...inDemo(),
      },
      {
        id: "radio",
        label: "Radio Calibration",
        description: "Stick and switch ranges, reverse, mode switch, channel options",
        keywords: "rc transmitter receiver spektrum bind",
        page: () => <RadioCalibration />,
        ...inDemo(),
      },
    ],
  },
  {
    label: "Configure",
    pages: [
      {
        id: "servo",
        label: "Servo Output",
        description: "Each output's function, reverse, min / trim / max, live position",
        keywords: "pwm",
        page: () => <ServoOutput />,
      },
      {
        id: "failsafes",
        label: "Failsafes",
        description: "Radio, GCS, EKF, battery and geofence: what trips each, what happens",
        keywords: "lost link rtl",
        page: () => <Failsafes />,
      },
      {
        id: "battery",
        label: "Battery Monitor",
        description: "Monitor type, sensor scaling and calibration, failsafes",
        keywords: "voltage current power",
        page: () => <BatteryMonitor />,
      },
    ],
  },
  {
    label: "Tune",
    pages: [
      {
        id: "tuning",
        label: "Tuning",
        description: "PID loops, attitude, navigation (L1), speed and height (TECS), position control, pilot feel",
        keywords: "pid gains rate attitude navl1 l1 tecs psc wpnav loiter autotune filter input shaping",
        page: () => <Tuning />,
      },
    ],
  },
  {
    label: "Test",
    pages: [
      {
        id: "motors",
        label: "Motor Test",
        description: "Spin each motor: order and direction, with the frame's diagram",
        keywords: "propeller esc",
        page: () => <MotorTest />,
        ...inDemo(),
      },
    ],
  },
  {
    label: "Parameters",
    pages: [
      {
        id: "params",
        label: "Full Parameter Tree",
        description: "Every parameter, grouped by prefix",
        keywords: "settings tuning",
        page: () => <FullParamTree />,
      },
      {
        id: "paramGroups",
        label: "Param Groups",
        description: "Your own parameter groups, to tune together",
        keywords: "favorites",
        page: () => <ParamGroupsPanel />,
      },
    ],
  },
  {
    label: "Hardware & files",
    pages: [
      {
        id: "hwid",
        label: "Hardware ID",
        description: "Sensors found: chip, protocol, bus, address, device id",
        page: () => <HardwareId />,
      },
      {
        id: "dronecan",
        label: "DroneCAN / UAVCAN",
        description: "CAN devices: node list, parameters, firmware updates, inspector",
        page: () => <DroneCan />,
        ...inDemo(true),
      },
      {
        id: "ftp",
        label: "MAVFTP",
        description: "Files on the vehicle: logs, scripts, system reports",
        keywords: "download sd card",
        page: () => <VehicleFiles />,
        ...inDemo(true),
      },
      // Last: rarely needed, and the one page that erases the board.
      {
        id: "firmware",
        label: "Install Firmware",
        description: "ArduPilot's published firmware, or an .apj / .px4 file, onto the flight controller over USB",
        keywords: "flash bootloader dfu update apj px4",
        page: () => <InstallFirmware />,
        ...inDemo(true),
      },
    ],
  },
];
const LABELS = new Map(GROUPS.flatMap((g) => g.pages.map((p) => [p.id, p.label])));

/** The shown vehicle, and each page's status from its autopilot's parameters. */
function useStatuses() {
  const params = useThrottledStore(paramStore, 500);
  const vehicle = useThrottledStore(vehicleStore, 500);
  const ours = fromAutopilot(params, vehicle) || (!vehicle?.connected && params.component === null && params.params.length > 0);
  const get = (name: string) => params.byName.get(name)?.value;
  const items = STATUS_PAGES.map((id) => ({ id, label: LABELS.get(id) ?? id, status: ours ? pageStatus(id, get) : null }));
  return { vehicle, items, checked: ours };
}

function PreflightCheck() {
  const { items, checked } = useStatuses();
  return <PreflightPage items={items} checked={checked} />;
}

export function VehicleView() {
  const [current, setCurrent] = useSetting<string>("vehicle.page", VEHICLE_HOME);
  const { vehicle, items } = useStatuses();
  const preflight = preflightStatus(
    items.map((i) => i.status),
    vehicle,
  );
  return (
    <SetupScreen
      kind="vehicle"
      title="Vehicle"
      subject={vehicleShort(vehicle)}
      groups={GROUPS}
      current={current}
      onSelect={setCurrent}
      status={(id) => (id === "preflight" ? preflight : (items.find((i) => i.id === id)?.status ?? null))}
    />
  );
}
