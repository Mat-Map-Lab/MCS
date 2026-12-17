// VEHICLE screen: the only screen that talks to the vehicle's setup (SYSTEM is MCS on this PC):
// its hardware pages (Mission Planner's Initial Setup), then every parameter (Full Parameter Tree,
// your Param Groups) and its files (MAVFTP). A list of pages on the left and the chosen page on
// the right, like SYSTEM; pages are entries in PAGES.
import { lazyRetry } from "../core/lazyRetry";
import { DEMO } from "../core/platform";
import { NOT_IN_DEMO_TITLE, NotInDemoTag } from "./NotInDemo";
import { useSetting } from "../core/settings";
import { useThrottledStore } from "../core/store";
import { vehicleStore } from "../core/telemetry";
import { fromAutopilot, paramStore } from "../vehicle/paramStore";
import { type PageStatus, pageStatus } from "../vehicle/setupStatus";
import { PanelErrorBoundary } from "./PanelErrorBoundary";

// Not needed at startup: loaded when the page is first opened.
const ServoOutput = lazyRetry(() => import("../vehicle/ServoOutput").then((m) => m.ServoOutput), <div className="panel-empty">Loading…</div>).component;
const AccelCalibration = lazyRetry(
  () => import("../vehicle/AccelCalibration").then((m) => m.AccelCalibration),
  <div className="panel-empty">Loading…</div>,
).component;
const CompassCalibration = lazyRetry(
  () => import("../vehicle/CompassCalibration").then((m) => m.CompassCalibration),
  <div className="panel-empty">Loading…</div>,
).component;
const RadioCalibration = lazyRetry(
  () => import("../vehicle/RadioCalibration").then((m) => m.RadioCalibration),
  <div className="panel-empty">Loading…</div>,
).component;
const HardwareId = lazyRetry(() => import("../vehicle/HardwareId").then((m) => m.HardwareId), <div className="panel-empty">Loading…</div>).component;
const MotorTest = lazyRetry(() => import("../vehicle/MotorTest").then((m) => m.MotorTest), <div className="panel-empty">Loading…</div>).component;
const Failsafes = lazyRetry(() => import("../vehicle/Failsafes").then((m) => m.Failsafes), <div className="panel-empty">Loading…</div>).component;
const BatteryMonitor = lazyRetry(
  () => import("../vehicle/BatteryMonitor").then((m) => m.BatteryMonitor),
  <div className="panel-empty">Loading…</div>,
).component;
import { FullParamTree } from "../vehicle/FullParamTree"; // shared with the Parameters module (panels/registry)
import { ParamGroupsPanel } from "../vehicle/ParamGroupsPanel"; // shared with the Param Groups module
const DroneCan = lazyRetry(() => import("../vehicle/DroneCan").then((m) => m.DroneCan), <div className="panel-empty">Loading…</div>).component;
const InstallFirmware = lazyRetry(
  () => import("../vehicle/InstallFirmware").then((m) => m.InstallFirmware),
  <div className="panel-empty">Loading…</div>,
).component;
const VehicleFiles = lazyRetry(() => import("../vehicle/VehicleFiles").then((m) => m.VehicleFiles), <div className="panel-empty">Loading…</div>).component;

interface VehiclePage {
  id: string;
  label: string;
  description: string;
  page: () => React.ReactElement;
  /** The web demo: "page" (listed, not opened: its pretend plane has no files or CAN bus), or
   *  "calibration" / "motorTest" (the page opens, its settings work, its calibrations or motor
   *  spins need the desktop app). */
  notInDemo?: "page" | "calibration" | "motorTest";
}

// Mission Planner's order (Initial Setup > Mandatory Hardware, then Optional Hardware), then the pages for any vehicle
// (PX4 and other components too): parameters, CAN devices and files. Install Firmware, first in Mission Planner, is last
// here: rarely needed, and the one page that erases the board.
const PAGES: VehiclePage[] = [
  {
    id: "accel",
    label: "Accelerometer",
    description: "Six-position calibration, level, gyros, barometer",
    page: () => <AccelCalibration />,
    notInDemo: "calibration",
  },
  {
    id: "compass",
    label: "Compass",
    description: "Priorities, orientation, onboard and large-vehicle calibration",
    page: () => <CompassCalibration />,
    notInDemo: "calibration",
  },
  {
    id: "radio",
    label: "Radio Calibration",
    description: "Stick and switch ranges, reverse, mode switch, channel options",
    page: () => <RadioCalibration />,
    notInDemo: "calibration",
  },
  { id: "servo", label: "Servo Output", description: "Each output's function, reverse, min / trim / max, live position", page: () => <ServoOutput /> },
  {
    id: "motors",
    label: "Motor Test",
    description: "Spin each motor: order and direction, with the frame's diagram",
    page: () => <MotorTest />,
    notInDemo: "motorTest",
  },
  { id: "failsafes", label: "Failsafes", description: "Radio, GCS, EKF, battery and geofence: what trips each, what happens", page: () => <Failsafes /> },
  { id: "battery", label: "Battery Monitor", description: "Monitor type, sensor scaling and calibration, failsafes", page: () => <BatteryMonitor /> },
  { id: "hwid", label: "Hardware ID", description: "Sensors found: chip, protocol, bus, address, device id", page: () => <HardwareId /> },
  { id: "params", label: "Full Parameter Tree", description: "Every parameter, grouped by prefix", page: () => <FullParamTree /> },
  { id: "paramGroups", label: "Param Groups", description: "Your own parameter groups, to tune together", page: () => <ParamGroupsPanel /> },
  {
    id: "dronecan",
    label: "DroneCAN / UAVCAN",
    description: "CAN devices: node list, parameters, firmware updates, inspector",
    page: () => <DroneCan />,
    notInDemo: "page",
  },
  { id: "ftp", label: "MAVFTP", description: "Files on the vehicle: logs, scripts, system reports", page: () => <VehicleFiles />, notInDemo: "page" },
  {
    id: "firmware",
    label: "Install Firmware",
    description: "ArduPilot's published firmware, or an .apj / .px4 file, onto the flight controller over USB",
    page: () => <InstallFirmware />,
    notInDemo: "page",
  },
];

const closed = (p: VehiclePage) => DEMO && p.notInDemo === "page";

export function VehicleView() {
  const [current, setCurrent] = useSetting<string>("vehicle.page", "accel");
  const page = PAGES.find((p) => p.id === current && !closed(p)) ?? PAGES.find((p) => !closed(p)) ?? PAGES[0];
  const Page = page.page;
  // Each page's calibration status from the autopilot's parameters.
  const params = useThrottledStore(paramStore, 500);
  const vehicle = useThrottledStore(vehicleStore, 500);
  const ours = fromAutopilot(params, vehicle) || (!vehicle?.connected && params.component === null && params.params.length > 0);
  const get = (name: string) => params.byName.get(name)?.value;
  return (
    <div className="layout-screen">
      <nav className="layout-nav">
        <div className="layout-nav-title">Vehicle</div>
        {PAGES.map((p) => (
          <button
            key={p.id}
            className={`layout-nav-item ${p.id === page.id ? "active" : ""}`}
            disabled={closed(p)}
            title={closed(p) ? NOT_IN_DEMO_TITLE : undefined}
            onClick={() => setCurrent(p.id)}
          >
            <span className="layout-nav-label">{p.label}</span>
            <span className="layout-nav-desc">{p.description}</span>
            {DEMO && p.notInDemo === "page" && <NotInDemoTag />}
            {DEMO && p.notInDemo === "calibration" && <NotInDemoTag text="Calibration not available in web demo" />}
            {DEMO && p.notInDemo === "motorTest" && <NotInDemoTag text="Motor test not available in web demo" />}
            {ours && <NavStatus status={pageStatus(p.id, get)} />}
          </button>
        ))}
      </nav>
      <section className="layout-body">
        <PanelErrorBoundary name={page.label} key={page.id}>
          <Page />
        </PanelErrorBoundary>
      </section>
    </div>
  );
}

function NavStatus({ status }: { status: PageStatus | null }) {
  if (!status) return null;
  return (
    <span className={`setup-nav-status ${status.level}`}>
      {status.level === "ok" ? "✓ " : status.level === "warn" ? "⚠ " : ""}
      {status.text}
    </span>
  );
}
