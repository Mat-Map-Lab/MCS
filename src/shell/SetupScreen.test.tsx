// The two setup screens: VEHICLE and SETTINGS never share a page, Find finds a page by what
// is on it, Preflight check links each problem to the page that fixes it, and screen lists saved
// before LAYOUT became part of SETTINGS still work.
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { beforeEach, describe, expect, it } from "vitest";
import { startApp, vehicle } from "../test/harness";
import type { ScreenEntry } from "./screens";

const labels = () => [...document.querySelectorAll(".layout-nav-label")].map((e) => e.textContent);
const groups = () =>
  within(screen.getByRole("navigation"))
    .getAllByRole("group")
    .map((g) => g.getAttribute("aria-label"));
const find = () => screen.getByRole("searchbox", { name: /^Find a page/ });
const title = () => document.querySelector(".setup-page-head h2")?.textContent;

beforeEach(() => {
  localStorage.clear();
  Element.prototype.scrollTo ??= () => {};
});

describe("VEHICLE and SETTINGS", () => {
  it("keep the vehicle's pages and this program's apart, each saying what it changes", async () => {
    const app = await startApp();
    await app.sendTelemetry(vehicle({ firmware: "ArduPlane", sysid: 7 }));
    const { VehicleView } = await import("./VehicleView");
    const { SystemView } = await import("./SystemView");
    const v = render(<VehicleView />);
    expect(groups()).toEqual(["Preflight", "Calibrate", "Configure", "Tune", "Test", "Parameters", "Hardware & files"]);
    expect(screen.getByText(/^ArduPlane.* · ID 7$/)).toBeInTheDocument();
    const vehiclePages = labels();
    v.unmount();
    render(<SystemView />);
    expect(groups()).toEqual(["Controls", "Display", "Connections", "Program"]);
    expect(screen.getByText("This program on this PC, not the vehicle")).toBeInTheDocument();
    expect(labels().filter((l) => vehiclePages.includes(l))).toEqual([]);
  });

  it("find a page by what is on it, forgiving a typo; Enter opens the best, Escape shows all", async () => {
    await startApp();
    const { VehicleView } = await import("./VehicleView");
    render(<VehicleView />);
    const all = labels();
    fireEvent.change(find(), { target: { value: "vibration" } });
    expect(labels()[0]).toBe("Preflight check");
    expect(labels().length).toBeLessThan(4);
    fireEvent.change(find(), { target: { value: "magnetometer" } });
    expect(labels()[0]).toBe("Compass");
    fireEvent.change(find(), { target: { value: "failsaef" } });
    expect(labels()[0]).toBe("Failsafes");
    fireEvent.keyDown(find(), { key: "Enter" });
    expect(title()).toBe("Failsafes");
    expect(labels()).toEqual(all);
    fireEvent.change(find(), { target: { value: "qqqq" } });
    expect(screen.getByText("No page matches.")).toBeInTheDocument();
    fireEvent.keyDown(find(), { key: "Escape" });
    expect(labels()).toEqual(all);
  });

  it("SETTINGS has what LAYOUT had, found by its old name", async () => {
    await startApp();
    const { SystemView } = await import("./SystemView");
    render(<SystemView />);
    expect(labels()).toEqual(expect.arrayContaining(["AHRS / HUD", "Actions tab", "Confirmations", "ADS-B traffic", "Profiles"]));
    fireEvent.change(find(), { target: { value: "layout" } });
    expect(labels()).toEqual(expect.arrayContaining(["AHRS / HUD", "Actions tab"]));
  });
});

describe("Preflight check", () => {
  it("lists the pre-arm failures; Fix opens the page that fixes one, and only where there is one", async () => {
    const app = await startApp();
    await app.sendTelemetry(vehicle({ connected: true, armed: false, prearmOk: false }));
    const { VehicleView } = await import("./VehicleView");
    const { screenStore } = await import("./navigation");
    render(<VehicleView />);
    await waitFor(() => expect(screen.getByText("Ready to arm")).toBeInTheDocument());
    app.telemetry.logMessage("PreArm: Compass not calibrated", 2, 1, "vehicle");
    app.telemetry.logMessage("PreArm: Logging failed", 2, 1, "vehicle");
    const item = (text: RegExp) => screen.getByText(text, { selector: "li" });
    await waitFor(() => expect(item(/Logging failed/)).toBeInTheDocument());
    expect(within(item(/Logging failed/)).queryByRole("button")).toBeNull();
    fireEvent.click(within(item(/Compass not calibrated/)).getByRole("button", { name: /Fix/ }));
    expect(title()).toBe("Compass");
    expect(screenStore.get()).toBe("vehicle");
  });

  it("says ready only for checks that ran, on a vehicle still heard", async () => {
    const app = await startApp();
    const { PrearmPanel } = await import("../panels/hud/HudPopups");
    await app.sendTelemetry(vehicle({ prearmOk: true }));
    render(<PrearmPanel />);
    const pass = () => screen.queryByText("All pre-arm checks pass.");
    await waitFor(() => expect(pass()).toBeInTheDocument());
    await app.sendTelemetry(vehicle({ prearmOk: true, prearmEnabled: false }));
    await waitFor(() => expect(screen.getByText(/isn't running pre-arm checks/)).toBeInTheDocument());
    expect(pass()).toBeNull();
    await app.sendTelemetry(vehicle({ prearmOk: true, connected: false }));
    await waitFor(() => expect(screen.getByText(/^No data from the vehicle/)).toBeInTheDocument());
    expect(pass()).toBeNull();
  });

  it("doesn't say there is nothing to check when the parameters are another vehicle's", async () => {
    const app = await startApp();
    await app.sendTelemetry(vehicle({ sysid: 2 }));
    const { paramStore } = await import("../vehicle/paramStore");
    const p = { name: "BATT_MONITOR", value: 4 } as never;
    paramStore.update((s) => ({ ...s, sysid: 1, params: [p], byName: new Map([["BATT_MONITOR", p]]) }));
    const { VehicleView } = await import("./VehicleView");
    render(<VehicleView />);
    await waitFor(() => expect(screen.getByText(/^Setup not checked: these parameters weren't read/)).toBeInTheDocument());
    expect(screen.queryByText(/Nothing to check/)).toBeNull();
  });
});

describe("a screen list saved with LAYOUT in it", () => {
  const save = (...list: Partial<ScreenEntry>[]) => localStorage.setItem("mcs.screens.v1", JSON.stringify(list));
  const load = async () => {
    await startApp();
    return import("./screens");
  };

  it("loads without it, the pages under their new names, in the order saved", async () => {
    save({ id: "system", label: "SYSTEM" }, { id: "layout", label: "LAYOUT" }, { id: "data", label: "FLY" }, { id: "vehicle", label: "VEHICLE" });
    const S = await load();
    const list = S.screensStore.get();
    expect(list.some((s) => s.id === "layout")).toBe(false);
    expect(list.filter((s) => ["system", "data", "vehicle"].includes(s.id)).map((s) => s.label)).toEqual(["SETTINGS", "FLY", "VEHICLE"]);
    // Saved logic functions may still switch to LAYOUT.
    expect(S.currentScreenId("layout")).toBe("system");
    expect(S.currentScreenId("data")).toBe("data");
    expect(S.currentScreenId("toString")).toBe("toString");
  });

  it("shows SETTINGS when LAYOUT was shown and SYSTEM hidden; hidden when both were", async () => {
    save({ id: "system", hidden: true }, { id: "layout" });
    expect((await load()).screenById("system")?.hidden).toBe(false);
    save({ id: "system", hidden: true }, { id: "layout", hidden: true });
    expect((await load()).screenById("system")?.hidden).toBe(true);
  });
});
