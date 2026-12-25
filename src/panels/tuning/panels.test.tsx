// Component tests: DATA > Data Graph and Gyro / Accel on a mocked backend.
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import type { GraphRequest, GraphSamples } from "../../core/types";
import { startApp, vehicle } from "../../test/harness";

beforeEach(() => {
  localStorage.clear();
  globalThis.ResizeObserver ??= class {
    observe() {}
    unobserve() {}
    disconnect() {}
  } as typeof ResizeObserver;
});
afterEach(cleanup);

/** Every value asked for has one sample, now: what `values` says (none: not sent). */
async function open(values: Record<string, number>) {
  const samples = ({ ids, after }: GraphRequest): GraphSamples => ({
    epoch: 1,
    now: 1000,
    next: 1,
    series: ids.map((id) => (id in values && after < 1 ? { t: [1000], v: [values[id]] } : { t: [], v: [] })),
  });
  const app = await startApp({ reply: (cmd, args) => (cmd === "graph_samples" ? samples(args.request as GraphRequest) : undefined) });
  await app.sendTelemetry(vehicle());
  const settings = await import("../../core/settings");
  const asked = () => app.calls.filter((c) => c.cmd === "graph_samples").map((c) => c.args.request as GraphRequest);
  return { app, settings, asked };
}

describe("Data Graph", () => {
  it("graphs the values picked, one graph per unit, each with its number", async () => {
    const { asked, settings } = await open({ pitch: 3.25, navPitch: 4, throttle: 55 });
    const { TuningPanel } = await import("./TuningPanel");
    render(<TuningPanel />);
    await waitFor(() => expect(asked()[0]?.ids).toEqual(["pitch", "navPitch"]));
    expect(await screen.findByText("4.0")).toBeTruthy();
    expect(await screen.findAllByRole("img")).toHaveLength(1);

    fireEvent.click(screen.getByRole("button", { name: "＋ Values" }));
    fireEvent.change(screen.getByLabelText("Find a source"), { target: { value: "throttle" } });
    fireEvent.click((await screen.findAllByRole("button", { name: "Throttle" }))[0]);
    await waitFor(() => expect(asked()[asked().length - 1].ids).toEqual(["pitch", "navPitch", "throttle"]));
    expect(await screen.findAllByRole("img")).toHaveLength(2);

    fireEvent.click(screen.getByRole("button", { name: /^Remove Demanded pitch/ }));
    await waitFor(() => expect(asked()[asked().length - 1].ids).toEqual(["pitch", "throttle"]));
    // Throttle keeps its color.
    expect(settings.getSetting("tuning.series.v1", null)).toEqual([
      { id: "pitch", color: 0 },
      { id: "throttle", color: 2 },
    ]);
  });

  it("Clear takes every value off the graph", async () => {
    const { settings } = await open({ pitch: 1, navPitch: 2 });
    const { TuningPanel } = await import("./TuningPanel");
    render(<TuningPanel />);
    fireEvent.click(screen.getByRole("button", { name: "Clear" }));
    expect(await screen.findByText(/^Pick the values to graph/)).toBeTruthy();
    expect(screen.queryAllByRole("img")).toHaveLength(0);
    expect(settings.getSetting("tuning.series.v1", null)).toEqual([]);
    expect(screen.getByRole("button", { name: "Clear" })).toHaveProperty("disabled", true);
  });

  it("says why a value has no line; a hidden panel asks the vehicle for no rate", async () => {
    const { asked } = await open({});
    const { TuningPanel } = await import("./TuningPanel");
    render(<TuningPanel />);
    fireEvent.change(screen.getByLabelText("Message rate"), { target: { value: "50" } });
    expect(await screen.findByText(/^Not received from the vehicle yet: Pitch/)).toBeTruthy();
    fireEvent.change(screen.getByLabelText("Show a set"), { target: { value: "Roll PID: terms" } });
    expect(await screen.findByText(/GCS_PID_MASK/)).toBeTruthy();
    // jsdom lays nothing out: the panel has no width, as on a hidden screen.
    expect(asked().every((r) => r.hz === null)).toBe(true);
  });

  it("on screen it asks for the rate picked, and not while a log plays", async () => {
    const { asked, app } = await open({});
    const { TuningPanel } = await import("./TuningPanel");
    const { container } = render(<TuningPanel />);
    Object.defineProperty(container.querySelector(".live-graphs"), "clientWidth", { value: 400 });
    fireEvent.change(screen.getByLabelText("Message rate"), { target: { value: "25" } });
    await waitFor(() => expect(asked()[asked().length - 1].hz).toBe(25), { timeout: 3000 });
    await act(() => app.emit("link-status", { link: 1, connected: true, description: "log", error: null, playback: true, reconnecting: false }));
    await waitFor(() => expect(asked()[asked().length - 1].hz).toBeNull());
    expect(screen.getByLabelText("Message rate")).toHaveProperty("disabled", true);
  });
});

describe("Gyro / Accel", () => {
  const imu = (n: number, gyroX: number) =>
    Object.fromEntries(["Gyro", "Acc"].flatMap((s) => ["X", "Y", "Z"].map((a) => [`imu${n}${s}${a}`, s === "Gyro" && a === "X" ? gyroX : 0])));

  it("unticked, marks the one that disagrees", async () => {
    await open({ ...imu(1, 0.1), ...imu(2, -0.1), ...imu(3, 8) });
    const { ImuPanel } = await import("./ImuPanel");
    render(<ImuPanel />);
    fireEvent.click(screen.getByRole("checkbox", { name: "ArduPilot check" }));
    expect(await screen.findByText("⚠ spread 8.10 (IMU 3)")).toBeTruthy();
    // Each axis draws at its own moment.
    await waitFor(() => expect(screen.getAllByText("spread 0.00")).toHaveLength(5));
    fireEvent.change(screen.getByLabelText("What is graphed"), { target: { value: "differences" } });
    expect(await screen.findByText("+7.90")).toBeTruthy();
  });

  it("ArduPilot check, on by default: says what the pre-arm check would; unticking is remembered", async () => {
    const { settings } = await open({ ...imu(1, 0.1), ...imu(2, -0.1), ...imu(3, 8) });
    const { ImuPanel } = await import("./ImuPanel");
    render(<ImuPanel />);
    const box = screen.getByRole("checkbox", { name: "ArduPilot check" });
    expect(box).toHaveProperty("checked", true);
    expect(box.closest("label")?.title).toMatch(/every sample, no averaging/);
    expect(await screen.findByText("⚠ Gyros inconsistent")).toBeTruthy();
    expect(screen.getByText("✓ Accels consistent")).toBeTruthy();
    expect(screen.getByText("3: 7.90 / 5.00")).toBeTruthy();
    expect(screen.getByText("3: 0.00 / 2.25")).toBeTruthy();
    expect(screen.queryByText(/spread/)).toBeNull();
    fireEvent.click(box);
    expect(await screen.findByText("⚠ spread 8.10 (IMU 3)")).toBeTruthy();
    expect(settings.getSetting("imu.apCheck", true)).toBe(false);
  });

  it("one IMU: nothing to compare", async () => {
    await open(imu(1, 0.1));
    const { ImuPanel } = await import("./ImuPanel");
    render(<ImuPanel />);
    expect(await screen.findByText(/reports only IMU 1/)).toBeTruthy();
  });
});
