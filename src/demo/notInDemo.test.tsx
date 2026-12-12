// Component tests: the web demo lists the SYSTEM / VEHICLE pages and the settings it can't run,
// marked "Not available in web demo" and not opened (issue #112), so the desktop app's features
// are still seen there.
import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { startApp } from "../test/harness";

vi.mock("../core/platform", async (importActual) => ({
  ...(await importActual<typeof import("../core/platform")>()),
  WEB: true,
  DEMO: true,
  PLANNER: false,
}));

const navLabels = () => [...document.querySelectorAll(".layout-nav-label")].map((e) => e.textContent);
const navButton = (label: string) => screen.getByText(label).closest("button")!;

describe("the web demo's pages it can't run", () => {
  it("SYSTEM lists every page; Buttons & Switches, Logic Functions and Plugins are marked and not opened", async () => {
    await startApp();
    const { SystemView } = await import("../shell/SystemView");
    render(<SystemView />);
    expect(navLabels()).toEqual(["Buttons & Switches", "Logic Functions", "Plugins", "Settings"]);
    for (const label of ["Buttons & Switches", "Logic Functions", "Plugins"]) {
      expect(navButton(label).disabled).toBe(true);
      expect(navButton(label).textContent).toContain("Not available in web demo");
    }
    expect(navButton("Settings").disabled).toBe(false);
    expect(navButton("Settings").className).toContain("active");
    // Settings names the desktop app's other settings, marked too.
    expect(screen.getByText("In the desktop app")).toBeInTheDocument();
    expect(screen.getByText("Telemetry logs")).toBeInTheDocument();
    fireEvent.click(navButton("Plugins"));
    expect(navButton("Settings").className).toContain("active");
  });

  it("VEHICLE marks MAVFTP (not opened) and the calibrations (the pages still open)", async () => {
    Element.prototype.scrollTo ??= () => {};
    await startApp();
    const { VehicleView } = await import("../shell/VehicleView");
    render(<VehicleView />);
    expect(navLabels()).toEqual(["Accelerometer", "Compass", "Radio Calibration", "Servo Output", "Battery Monitor", "Full Parameter Tree", "Param Groups", "MAVFTP"]);
    expect(navButton("MAVFTP").disabled).toBe(true);
    expect(navButton("MAVFTP").textContent).toContain("Not available in web demo");
    for (const label of ["Accelerometer", "Compass", "Radio Calibration"]) {
      expect(navButton(label).disabled).toBe(false);
      expect(navButton(label).textContent).toContain("Calibration not available in web demo");
    }
    expect(navButton("Servo Output").textContent).not.toContain("web demo");
  });

  it("the map menus list Google / Bing (and Hybrid) and the Rust-made overlays greyed out, never chosen", async () => {
    await startApp();
    const { MapTypeControls } = await import("../panels/map/baseMap");
    render(<MapTypeControls />);
    const options = (label: string) => [...screen.getByLabelText<HTMLSelectElement>(label).options].map((o) => [o.text, o.disabled]);
    expect(options("Map type")).toContainEqual(["Hybrid (Not available in web demo)", true]);
    expect(options("Map source")).toEqual([
      ["Open (Sentinel-2, USGS)", false],
      ["Google (Not available in web demo)", true],
      ["Bing (Not available in web demo)", true],
    ]);
    expect(screen.getByLabelText<HTMLSelectElement>("Map source").disabled).toBe(false);
    expect(options("Map overlay")).toEqual([
      ["No overlay", false],
      ["Sectional", false],
      ["IEM Radar (Not available in web demo)", true],
      ["NOAA Radar (Not available in web demo)", true],
      ["Terrain (Not available in web demo)", true],
    ]);
  });

  it("modules that need the desktop app show a panel saying so; the others are themselves", async () => {
    const { MODULES } = await import("../panels/registry");
    expect(MODULES.filter((m) => m.notInDemo).map((m) => m.id)).toEqual(["tlog", "logicControls", "mavlinkInspector"]);
    for (const m of MODULES.filter((m) => m.notInDemo)) {
      const { unmount } = render(<m.component />);
      expect(screen.getByText(m.title)).toBeInTheDocument();
      expect(screen.getByText("Not available in web demo")).toBeInTheDocument();
      unmount();
    }
    expect(MODULES.find((m) => m.id === "quick")!.component.name).not.toBe("NotInDemoPanel");
  });
});
