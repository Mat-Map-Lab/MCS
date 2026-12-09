// VEHICLE screen: the only screen that talks to the vehicle's setup (SYSTEM is MCS on this PC):
// its hardware pages (Mission Planner's Initial Setup), then every parameter (Full Parameter Tree,
// your Param Groups) and its files (MAVFTP). A list of pages on the left and the chosen page on
// the right, like SYSTEM; pages are entries in PAGES.
import { Suspense, lazy } from "react";
import { useSetting } from "../core/settings";
import { useThrottledStore } from "../core/store";
import { vehicleStore } from "../core/telemetry";
import { fromAutopilot, paramStore } from "../vehicle/paramStore";
import { type PageStatus, pageStatus } from "../vehicle/setupStatus";
import { PanelErrorBoundary } from "./PanelErrorBoundary";

// Not needed at startup: loaded when the page is first opened.
const ServoOutput = lazy(() => import("../vehicle/ServoOutput").then((m) => ({ default: m.ServoOutput })));
const AccelCalibration = lazy(() => import("../vehicle/AccelCalibration").then((m) => ({ default: m.AccelCalibration })));
const CompassCalibration = lazy(() => import("../vehicle/CompassCalibration").then((m) => ({ default: m.CompassCalibration })));
const RadioCalibration = lazy(() => import("../vehicle/RadioCalibration").then((m) => ({ default: m.RadioCalibration })));
const BatteryMonitor = lazy(() => import("../vehicle/BatteryMonitor").then((m) => ({ default: m.BatteryMonitor })));
import { FullParamTree } from "../vehicle/FullParamTree"; // in the startup bundle already (the panel registry)
import { ParamGroupsPanel } from "../vehicle/ParamGroupsPanel"; // in the startup bundle already (the panel registry)
const VehicleFiles = lazy(() => import("../vehicle/VehicleFiles").then((m) => ({ default: m.VehicleFiles })));

interface VehiclePage {
  id: string;
  label: string;
  description: string;
  page: () => React.ReactElement;
}

// Mission Planner's order (Initial Setup > Mandatory Hardware, then Optional Hardware), then the
// pages for any vehicle (PX4 and other components too): parameters and files.
const PAGES: VehiclePage[] = [
  { id: "accel", label: "Accelerometer", description: "Six-position calibration, level, gyros, barometer", page: () => <AccelCalibration /> },
  { id: "compass", label: "Compass", description: "Priorities, orientation, onboard and large-vehicle calibration", page: () => <CompassCalibration /> },
  { id: "radio", label: "Radio Calibration", description: "Stick and switch ranges, reverse, mode switch, channel options", page: () => <RadioCalibration /> },
  { id: "servo", label: "Servo Output", description: "Each output's function, reverse, min / trim / max, live position", page: () => <ServoOutput /> },
  { id: "battery", label: "Battery Monitor", description: "Monitor type, sensor scaling and calibration, failsafes", page: () => <BatteryMonitor /> },
  { id: "params", label: "Full Parameter Tree", description: "Every parameter, grouped by prefix", page: () => <FullParamTree /> },
  { id: "paramGroups", label: "Param Groups", description: "Your own parameter groups, to tune together", page: () => <ParamGroupsPanel /> },
  { id: "ftp", label: "MAVFTP", description: "Files on the vehicle: logs, scripts, system reports", page: () => <VehicleFiles /> },
];

export function VehicleView() {
  const [current, setCurrent] = useSetting<string>("vehicle.page", "accel");
  const page = PAGES.find((p) => p.id === current) ?? PAGES[0];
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
          <button key={p.id} className={`layout-nav-item ${p.id === page.id ? "active" : ""}`} onClick={() => setCurrent(p.id)}>
            <span className="layout-nav-label">{p.label}</span>
            <span className="layout-nav-desc">{p.description}</span>
            {ours && <NavStatus status={pageStatus(p.id, get)} />}
          </button>
        ))}
      </nav>
      <section className="layout-body">
        <PanelErrorBoundary name={page.label} key={page.id}>
          <Suspense fallback={<div className="panel-empty">Loading…</div>}>
            <Page />
          </Suspense>
        </PanelErrorBoundary>
      </section>
    </div>
  );
}

function NavStatus({ status }: { status: PageStatus | null }) {
  if (!status) return null;
  return <span className={`setup-nav-status ${status.level}`}>{status.level === "ok" ? "✓ " : status.level === "warn" ? "⚠ " : ""}{status.text}</span>;
}
