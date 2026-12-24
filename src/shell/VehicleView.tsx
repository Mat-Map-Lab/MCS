// VEHICLE screen: everything set on the aircraft itself (SETTINGS, SystemView, is this
// program on this PC): a preflight check, its calibrations, configuration and tests (Mission
// Planner's Initial Setup), every parameter and its files. Pages are entries in GROUPS, by what
// the user is doing, shown by SetupScreen.
import { useMemo } from "react";
import { t } from "@lingui/core/macro";
import { Trans } from "@lingui/react/macro";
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
const loading = (
  <div className="panel-empty">
    <Trans>Loading…</Trans>
  </div>
);
const PreflightPage = lazyRetry(() => import("../vehicle/Preflight").then((m) => m.Preflight), loading).component;
const ServoOutput = lazyRetry(() => import("../vehicle/ServoOutput").then((m) => m.ServoOutput), loading).component;
const AccelCalibration = lazyRetry(() => import("../vehicle/AccelCalibration").then((m) => m.AccelCalibration), loading).component;
const CompassCalibration = lazyRetry(() => import("../vehicle/CompassCalibration").then((m) => m.CompassCalibration), loading).component;
const RadioCalibration = lazyRetry(() => import("../vehicle/RadioCalibration").then((m) => m.RadioCalibration), loading).component;
const EscCalibration = lazyRetry(() => import("../vehicle/EscCalibration").then((m) => m.EscCalibration), loading).component;
const HardwareId = lazyRetry(() => import("../vehicle/HardwareId").then((m) => m.HardwareId), loading).component;
const MotorTest = lazyRetry(() => import("../vehicle/MotorTest").then((m) => m.MotorTest), loading).component;
const Failsafes = lazyRetry(() => import("../vehicle/Failsafes").then((m) => m.Failsafes), loading).component;
const OsdSetup = lazyRetry(() => import("../vehicle/OsdSetup").then((m) => m.OsdSetup), loading).component;
const Tuning = lazyRetry(() => import("../vehicle/Tuning").then((m) => m.Tuning), loading).component;
const BatteryMonitor = lazyRetry(() => import("../vehicle/BatteryMonitor").then((m) => m.BatteryMonitor), loading).component;
const DroneCan = lazyRetry(() => import("../vehicle/DroneCan").then((m) => m.DroneCan), loading).component;
const Passthrough = lazyRetry(() => import("../vehicle/Passthrough").then((m) => m.Passthrough), loading).component;
const InstallFirmware = lazyRetry(() => import("../vehicle/InstallFirmware").then((m) => m.InstallFirmware), loading).component;
const VehicleFiles = lazyRetry(() => import("../vehicle/VehicleFiles").then((m) => m.VehicleFiles), loading).component;

/** The web demo's mark. `closed` pages are listed, not opened (its pretend plane has no files,
 *  CAN bus or USB port); the others open, but their calibrations or motor spins need the desktop app. */
const inDemo = (closed = false) => (DEMO ? { notInDemo: true, closed } : {});

// A function: `t` runs when the screen is drawn, in the language of the moment.
const groups = (): SetupGroup[] => [
  {
    label: t`Preflight`,
    pages: [
      {
        id: "preflight",
        label: t`Preflight check`,
        description: t`What stops it arming and what to look at before a flight, with the page that fixes it`,
        keywords: t({ message: "pre-arm prearm ready arming ekf vibration battery checklist", comment: "search words for Find (not shown)" }),
        page: PreflightCheck,
      },
    ],
  },
  {
    label: t`Calibrate`,
    pages: [
      {
        id: "accel",
        label: t`Accelerometer`,
        description: t`Six-position calibration, level, gyros, barometer`,
        keywords: t({ message: "imu", comment: "search words for Find (not shown)" }),
        page: () => <AccelCalibration />,
        ...inDemo(),
      },
      {
        id: "compass",
        label: t`Compass`,
        description: t`Priorities, orientation, onboard and large-vehicle calibration`,
        keywords: t({ message: "magnetometer", comment: "search words for Find (not shown)" }),
        page: () => <CompassCalibration />,
        ...inDemo(),
      },
      {
        id: "radio",
        label: t`Radio Calibration`,
        description: t`Stick and switch ranges, reverse, mode switch, channel options`,
        keywords: t({ message: "rc transmitter receiver spektrum bind", comment: "search words for Find (not shown)" }),
        page: () => <RadioCalibration />,
        ...inDemo(),
      },
      {
        id: "esc",
        label: t`ESC Calibration`,
        description: t`Teach PWM ESCs the throttle range: Copter, QuadPlane, a plane's motor`,
        keywords: t({ message: "motor speed controller throttle pwm range endpoints", comment: "search words for Find (not shown)" }),
        page: () => <EscCalibration />,
        ...inDemo(),
      },
    ],
  },
  {
    label: t`Configure`,
    pages: [
      {
        id: "servo",
        label: t`Servo Output`,
        description: t`Each output's function, reverse, min / trim / max, live position`,
        keywords: t({ message: "pwm", comment: "search words for Find (not shown)" }),
        page: () => <ServoOutput />,
      },
      {
        id: "failsafes",
        label: t`Failsafes`,
        description: t`Radio, GCS, EKF, battery and geofence: what trips each, what happens`,
        keywords: t({ message: "lost link rtl", comment: "search words for Find (not shown)" }),
        page: () => <Failsafes />,
      },
      {
        id: "battery",
        label: t`Battery Monitor`,
        description: t`Monitor type, sensor scaling and calibration, failsafes`,
        keywords: t({ message: "voltage current power", comment: "search words for Find (not shown)" }),
        page: () => <BatteryMonitor />,
      },
      {
        id: "osd",
        label: "OSD",
        description: t`On-screen display over the FPV video: what each screen shows and where`,
        keywords: t({ message: "goggles overlay msp displayport dji walksnail hdzero max7456", comment: "search words for Find (not shown)" }),
        page: () => <OsdSetup />,
      },
    ],
  },
  {
    label: t`Tune`,
    pages: [
      {
        id: "tuning",
        label: t`Tuning`,
        description: t`PID loops, attitude, navigation (L1), speed and height (TECS), position control, pilot feel`,
        keywords: t({
          message: "pid gains rate attitude navl1 l1 tecs psc wpnav loiter autotune filter input shaping",
          comment: "search words for Find (not shown)",
        }),
        page: () => <Tuning />,
      },
    ],
  },
  {
    label: t`Test`,
    pages: [
      {
        id: "motors",
        label: t`Motor Test`,
        description: t`Spin each motor: order and direction, with the frame's diagram`,
        keywords: t({ message: "propeller esc", comment: "search words for Find (not shown)" }),
        page: () => <MotorTest />,
        ...inDemo(),
      },
    ],
  },
  {
    label: t`Parameters`,
    pages: [
      {
        id: "params",
        label: t`Full Parameter Tree`,
        description: t`Every parameter, grouped by prefix`,
        keywords: t({ message: "settings tuning", comment: "search words for Find (not shown)" }),
        page: () => <FullParamTree />,
      },
      {
        id: "paramGroups",
        label: t`Param Groups`,
        description: t`Your own parameter groups, to tune together`,
        keywords: t({ message: "favorites", comment: "search words for Find (not shown)" }),
        page: () => <ParamGroupsPanel />,
      },
    ],
  },
  {
    label: t`Hardware & files`,
    pages: [
      {
        id: "hwid",
        label: t`Hardware ID`,
        description: t`Sensors found: chip, protocol, bus, address, device id`,
        page: () => <HardwareId />,
      },
      {
        id: "dronecan",
        label: "DroneCAN / UAVCAN",
        description: t`CAN devices: node list, parameters, firmware updates, inspector`,
        page: () => <DroneCan />,
        ...inDemo(true),
      },
      {
        id: "passthrough",
        label: t`Passthrough`,
        description: t`Reach a telemetry radio or GPS wired to the autopilot from a program on this PC`,
        keywords: t({ message: "serial com port rfd900 sik radio u-center ublox gps here3 bridge", comment: "search words for Find (not shown)" }),
        page: () => <Passthrough />,
        ...inDemo(true),
      },
      {
        id: "ftp",
        label: "MAVFTP",
        description: t`Files on the vehicle: logs, scripts, system reports`,
        keywords: t({ message: "download sd card", comment: "search words for Find (not shown)" }),
        page: () => <VehicleFiles />,
        ...inDemo(true),
      },
      // Last: rarely needed, and the one page that erases the board.
      {
        id: "firmware",
        label: t`Install Firmware`,
        description: t`ArduPilot's published firmware, or an .apj / .px4 file, onto the flight controller over USB`,
        keywords: t({ message: "flash bootloader dfu update apj px4", comment: "search words for Find (not shown)" }),
        page: () => <InstallFirmware />,
        ...inDemo(true),
      },
    ],
  },
];

/** The shown vehicle, and each page's status from its autopilot's parameters. */
function useStatuses() {
  const params = useThrottledStore(paramStore, 500);
  const vehicle = useThrottledStore(vehicleStore, 500);
  const ours = fromAutopilot(params, vehicle) || (!vehicle?.connected && params.component === null && params.params.length > 0);
  const get = (name: string) => params.byName.get(name)?.value;
  const labels = useMemo(() => new Map(groups().flatMap((g) => g.pages.map((p) => [p.id, p.label]))), []);
  const items = STATUS_PAGES.map((id) => ({ id, label: labels.get(id) ?? id, status: ours ? pageStatus(id, get) : null }));
  return { vehicle, items, checked: ours };
}

function PreflightCheck() {
  const { items, checked } = useStatuses();
  return <PreflightPage items={items} checked={checked} />;
}

export function VehicleView() {
  const [current, setCurrent] = useSetting<string>("vehicle.page", VEHICLE_HOME);
  const { vehicle, items } = useStatuses();
  // Built once per language (main.tsx LocaleRoot draws the UI again on a change).
  const pageGroups = useMemo(groups, []);
  const preflight = preflightStatus(
    items.map((i) => i.status),
    vehicle,
  );
  return (
    <SetupScreen
      kind="vehicle"
      title={t`Vehicle`}
      subject={vehicleShort(vehicle)}
      groups={pageGroups}
      current={current}
      onSelect={setCurrent}
      status={(id) => (id === "preflight" ? preflight : (items.find((i) => i.id === id)?.status ?? null))}
    />
  );
}
