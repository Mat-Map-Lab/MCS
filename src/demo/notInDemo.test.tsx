// Component tests: the web demo lists the SYSTEM / VEHICLE pages and the settings it can't run,
// marked "Not available in the web demo" and not opened (issue #112), so the desktop app's features
// are still seen there.
import { fireEvent, render, screen, within } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { startApp } from "../test/harness";

vi.mock("../core/platform", async (importActual) => ({
  ...(await importActual<typeof import("../core/platform")>()),
  WEB: true,
  DEMO: true,
  PLANNER: false,
}));

const navLabels = () => [...document.querySelectorAll(".layout-nav-label")].map((e) => e.textContent);
const navButton = (label: string) => within(screen.getByRole("navigation")).getByText(label).closest("button")!;

describe("the web demo's pages it can't run", () => {
  it("SETTINGS lists every page; the ones that need the PC are marked and not opened", async () => {
    await startApp();
    const { SystemView } = await import("../shell/SystemView");
    render(<SystemView />);
    expect(navLabels()).toEqual([
      "Buttons & Switches",
      "Logic Functions",
      "Actions tab",
      "Confirmations",
      "AHRS / HUD",
      "ADS-B traffic",
      "GCS Relay",
      "RTK / GPS Inject",
      "Video streams",
      "Online services",
      "General",
      "Profiles",
      "Plugins",
    ]);
    for (const label of ["Buttons & Switches", "Logic Functions", "GCS Relay", "RTK / GPS Inject", "Video streams", "Online services", "Plugins"]) {
      expect(navButton(label).disabled).toBe(true);
      expect(navButton(label).textContent).toContain("Not available in the web demo");
    }
    for (const label of ["General", "Actions tab", "Confirmations", "AHRS / HUD", "ADS-B traffic", "Profiles"]) {
      expect(navButton(label).disabled).toBe(false);
      expect(navButton(label).textContent).not.toContain("web demo");
    }
    expect(navButton("General").className).toContain("active");
    // Settings names the desktop app's other settings, marked too.
    expect(screen.getByText("In the desktop app")).toBeInTheDocument();
    expect(screen.getByText("Telemetry logs")).toBeInTheDocument();
    expect(screen.getByText("Spoken alerts")).toBeInTheDocument();
    // The demo has a vehicle: its GCS ID is set here (and in VEHICLE > Failsafes), not listed.
    expect(screen.getByText("This GCS ID")).toBeInTheDocument();
    fireEvent.click(navButton("Plugins"));
    expect(navButton("General").className).toContain("active");
  });

  it("VEHICLE marks Install Firmware, DroneCAN, Passthrough and MAVFTP (not opened), the calibrations and motor test (the pages still open)", async () => {
    Element.prototype.scrollTo ??= () => {};
    await startApp();
    const { VehicleView } = await import("../shell/VehicleView");
    render(<VehicleView />);
    expect(navLabels()).toEqual([
      "Preflight check",
      "Accelerometer",
      "Compass",
      "Radio Calibration",
      "ESC Calibration",
      "Servo Output",
      "Failsafes",
      "Battery Monitor",
      "OSD",
      "Tuning",
      "Motor Test",
      "Full Parameter Tree",
      "Param Groups",
      "Hardware ID",
      "DroneCAN / UAVCAN",
      "Passthrough",
      "MAVFTP",
      "Install Firmware",
    ]);
    for (const label of ["Install Firmware", "DroneCAN / UAVCAN", "Passthrough", "MAVFTP"]) {
      expect(navButton(label).disabled).toBe(true);
      expect(navButton(label).textContent).toContain("Not available in the web demo");
    }
    expect(navButton("Motor Test").disabled).toBe(false);
    expect(navButton("Motor Test").textContent).toContain("Not available in the web demo");
    for (const label of ["Accelerometer", "Compass", "Radio Calibration", "ESC Calibration"]) {
      expect(navButton(label).disabled).toBe(false);
      expect(navButton(label).textContent).toContain("Not available in the web demo");
    }
    for (const label of ["Servo Output", "Failsafes", "Hardware ID"]) expect(navButton(label).textContent).not.toContain("web demo");
  });

  it("the map menus list Google / Bing (and Hybrid) and the Rust-made overlays greyed out, never chosen", async () => {
    await startApp();
    const { MapTypeControls } = await import("../panels/map/baseMap");
    render(<MapTypeControls />);
    const options = (label: string) => [...screen.getByLabelText<HTMLSelectElement>(label).options].map((o) => [o.text, o.disabled]);
    expect(options("Base map")).toContainEqual(["Hybrid (Not available in the web demo)", true]);
    expect(options("Map source")).toEqual([
      ["Open (Sentinel-2, USGS)", false],
      ["Google (Not available in the web demo)", true],
      ["Bing (Not available in the web demo)", true],
    ]);
    expect(screen.getByLabelText<HTMLSelectElement>("Map source").disabled).toBe(false);
    expect(options("Map overlay")).toEqual([
      ["No overlay", false],
      ["Sectional", false],
      ["IEM Radar (Not available in the web demo)", true],
      ["NOAA Radar (Not available in the web demo)", true],
      ["Terrain (Not available in the web demo)", true],
    ]);
  });

  it("modules that need the desktop app show a panel saying so; the others are themselves", async () => {
    const { MODULES } = await import("../panels/registry");
    expect(MODULES.filter((m) => m.notInDemo).map((m) => m.id)).toEqual([
      "tlog",
      "linkStats",
      "video",
      "logicControls",
      "joystick",
      "logGraph",
      "logParams",
      "logMessages",
      "mavlinkInspector",
    ]);
    for (const m of MODULES.filter((m) => m.notInDemo)) {
      const { unmount } = render(<m.component />);
      expect(screen.getByText(m.title)).toBeInTheDocument();
      expect(screen.getByText("Not available in the web demo")).toBeInTheDocument();
      unmount();
    }
    expect(MODULES.find((m) => m.id === "quick")!.component.name).not.toBe("NotInDemoPanel");
  });

  it("REVIEW is listed (shell/App.tsx shows the not-in-demo panel there)", async () => {
    const { defaultScreens } = await import("../shell/screens");
    expect(defaultScreens().map((s) => s.id)).toContain("logReview");
  });
});
