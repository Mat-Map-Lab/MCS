// VEHICLE > Motor Test: the spin buttons send MAV_CMD_DO_MOTOR_TEST by test letter only after
// confirming, the page refuses while armed (but not during its own test, which arms the motors),
// Stop works meanwhile, and a refusal reaches the user.
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import type { Param, SetupCommand, VehicleState } from "../core/types";
import { startApp, vehicle, type App } from "../test/harness";

let app: App;
let refuse: string | null = null;
/** Set: motor test starts wait for it before the vehicle answers (a slow or lost ACK). */
let hold: Promise<void> | null = null;
/** The same for Stop. */
let holdStop: Promise<void> | null = null;

async function start(params: Record<string, number>, v: VehicleState) {
  const list: Param[] = Object.entries(params).map(([name, value]) => ({ name, value, ptype: 4, default: null }));
  refuse = null;
  hold = null;
  holdStop = null;
  app = await startApp({
    reply: (cmd, a) => {
      if (cmd === "params_download") return { params: list, hasDefaults: false, via: "ftp" };
      if (cmd === "param_meta") return { source: "test", params: {} };
      if (cmd === "setup_command") {
        const kind = (a.command as SetupCommand).kind;
        if (hold && kind === "motorTest") return hold.then(() => "accepted");
        if (holdStop && kind === "motorTestStop") return holdStop.then(() => "accepted");
        if (refuse) throw refuse;
        return "accepted";
      }
      return undefined;
    },
  });
  await app.sendTelemetry(v);
  const ps = await import("./paramStore");
  await ps.refreshParams({ sysid: v.sysid, compid: v.compid });
  const { MotorTest } = await import("./MotorTest");
  render(<MotorTest />);
}

const sent = () => app.commands().filter((c) => c.cmd === "setup_command").map((c) => c.args.command);
const copter = (over: Partial<VehicleState> = {}) => vehicle({ firmware: "ArduCopter", vehicleClass: "copter", mavType: 2, ...over });
const QUAD_X = { FRAME_CLASS: 1, FRAME_TYPE: 1 };
const toasts = () => [...document.querySelectorAll(".toast")].map((t) => t.textContent);

describe("Motor Test page", () => {
  it("shows the frame and the prop warning; a spin button asks first, then sends the test", async () => {
    await start(QUAD_X, copter());
    await waitFor(() => expect(screen.getByText("Frame: Quad X")).toBeInTheDocument());
    expect(screen.getByRole("alert")).toHaveTextContent("Remove all propellers");
    expect(screen.getByRole("img", { name: "Quad X motor layout" })).toBeInTheDocument();

    fireEvent.change(screen.getByLabelText("Throttle"), { target: { value: "8" } });
    fireEvent.click(screen.getByText("Spin B (Motor 4)"));
    expect(sent()).toEqual([]); // not on the first click
    fireEvent.click(screen.getByText("Spin B? Props off?"));
    await waitFor(() => expect(sent()).toEqual([{ kind: "motorTest", motor: 2, throttle: 8, duration: 2, count: 1 }]));
    // Running: the other buttons wait, Stop works even though the test armed the vehicle.
    await waitFor(() => expect(screen.getByText(/Spinning B \(Motor 4\)/)).toBeInTheDocument());
    await app.sendTelemetry(copter({ armed: true }));
    expect(screen.getByText("Spin A (Motor 1)").closest("button")).toBeDisabled();
    expect(screen.queryByText(/disarm it first/)).not.toBeInTheDocument();
    fireEvent.click(screen.getByText("■ Stop"));
    await waitFor(() => expect(sent()).toContainEqual({ kind: "motorTestStop" }));
    // "Accepted" alone isn't proof (a start's late answer answers a stop too): stopped once the
    // vehicle reports disarmed.
    await waitFor(() => expect(screen.getByText("Stopping…")).toBeInTheDocument());
    expect(toasts()).not.toContain("Motor test stopped");
    await app.sendTelemetry(copter({ armed: false }));
    await waitFor(() => expect(toasts()).toContain("Motor test stopped"), { timeout: 3000 });
    expect(screen.queryByText(/Spinning|Stopping/)).not.toBeInTheDocument();
  });

  it("a Stop the vehicle accepted but that didn't disarm it says so", async () => {
    await start(QUAD_X, copter());
    await waitFor(() => expect(screen.getByText("Frame: Quad X")).toBeInTheDocument());
    fireEvent.click(screen.getByText("Spin A (Motor 1)"));
    fireEvent.click(screen.getByText("Spin A? Props off?"));
    await waitFor(() => expect(screen.getByText(/Spinning A/)).toBeInTheDocument());
    await app.sendTelemetry(copter({ armed: true }));
    fireEvent.click(screen.getByText("■ Stop"));
    await waitFor(() => expect(toasts()).toContain("Stop not confirmed: the vehicle still reports armed. Press Stop again."), { timeout: 6000 });
    expect(toasts()).not.toContain("Motor test stopped");
  }, 10_000);

  it("a Stop answered after another vehicle was picked doesn't touch that vehicle's page", async () => {
    await start(QUAD_X, copter());
    await waitFor(() => expect(screen.getByText("Frame: Quad X")).toBeInTheDocument());
    let release!: () => void;
    holdStop = new Promise((r) => (release = r));
    fireEvent.click(screen.getByText("■ Stop"));
    await waitFor(() => expect(sent()).toContainEqual({ kind: "motorTestStop" }));
    await app.sendTelemetry(copter({ sysid: 2 }));
    release();
    await new Promise((r) => setTimeout(r, 2000));
    expect(screen.queryByText("Stopping…")).not.toBeInTheDocument();
    expect(toasts()).not.toContain("Motor test stopped");
  });

  it("all in sequence: one test from A over every motor", async () => {
    await start({ FRAME_CLASS: 2, FRAME_TYPE: 1 }, copter());
    await waitFor(() => expect(screen.getByText("Frame: Hexa X")).toBeInTheDocument());
    fireEvent.click(screen.getByText("Spin all in sequence"));
    fireEvent.click(screen.getByText("Spin all? Props off?"));
    await waitFor(() => expect(sent()).toEqual([{ kind: "motorTest", motor: 1, throttle: 5, duration: 2, count: 6 }]));
  });

  it("refuses while armed", async () => {
    await start(QUAD_X, copter({ armed: true }));
    await waitFor(() => expect(screen.getByText("The vehicle is armed: disarm it first.")).toBeInTheDocument());
    expect(screen.getByText("Spin A (Motor 1)").closest("button")).toBeDisabled();
    expect(screen.getByText("Spin all in sequence").closest("button")).toBeDisabled();
  });

  it("the vehicle's refusal is a toast", async () => {
    await start(QUAD_X, copter());
    await waitFor(() => expect(screen.getByText("Frame: Quad X")).toBeInTheDocument());
    refuse = "failed: Motor Test: vehicle not landed";
    fireEvent.click(screen.getByText("Spin A (Motor 1)"));
    fireEvent.click(screen.getByText("Spin A? Props off?"));
    await waitFor(() => expect(document.querySelector(".toast")).toHaveTextContent("Motor test A: failed: Motor Test: vehicle not landed"));
    expect(screen.queryByText(/Spinning/)).not.toBeInTheDocument();
  });

  it("Stop works while a start waits for its answer, and that late answer doesn't bring the test back", async () => {
    await start(QUAD_X, copter());
    await waitFor(() => expect(screen.getByText("Frame: Quad X")).toBeInTheDocument());
    let release!: () => void;
    hold = new Promise((r) => (release = r));
    fireEvent.click(screen.getByText("Spin A (Motor 1)"));
    fireEvent.click(screen.getByText("Spin A? Props off?"));
    await waitFor(() => expect(sent()).toHaveLength(1));
    const stopButton = screen.getByText("■ Stop").closest("button")!;
    expect(stopButton).toBeEnabled();
    fireEvent.click(stopButton);
    await waitFor(() => expect(sent()).toContainEqual({ kind: "motorTestStop" }));
    release();
    await new Promise((r) => setTimeout(r, 50));
    expect(screen.queryByText(/Spinning/)).not.toBeInTheDocument();
    // Spins wait until the stop is confirmed (the vehicle reports disarmed).
    await waitFor(() => expect(toasts()).toContain("Motor test stopped"), { timeout: 3000 });
    expect(screen.getByText("Spin A (Motor 1)").closest("button")).toBeEnabled();
  });

  it("another vehicle's kept parameters don't label this one's motors", async () => {
    await start(QUAD_X, copter());
    await waitFor(() => expect(screen.getByText("Frame: Quad X")).toBeInTheDocument());
    await app.sendTelemetry(copter({ sysid: 2 }));
    await waitFor(() => expect(screen.getByText(/Read this vehicle's parameters first/)).toBeInTheDocument());
    expect(screen.queryByText("Frame: Quad X")).not.toBeInTheDocument();
    expect(screen.queryByText(/^Spin A/)).not.toBeInTheDocument();
  });

  it("QuadPlane: at most 30 s per motor", async () => {
    await start({ Q_ENABLE: 1, Q_FRAME_CLASS: 1, Q_FRAME_TYPE: 1 }, vehicle({ firmware: "ArduPlane" }));
    await waitFor(() => expect(screen.getByText("Frame: Quad X")).toBeInTheDocument());
    fireEvent.change(screen.getByLabelText("Duration"), { target: { value: "45" } });
    expect(screen.getByText("Duration is above 0 and at most 30 s on a QuadPlane")).toBeInTheDocument();
    expect(screen.getByText("Spin A (Motor 1)").closest("button")).toBeDisabled();
  });

  it("a QuadPlane uses Q_FRAME_*; a plain plane gets an explanation", async () => {
    await start({ Q_ENABLE: 1, Q_FRAME_CLASS: 1, Q_FRAME_TYPE: 0 }, vehicle({ firmware: "ArduPlane" }));
    await waitFor(() => expect(screen.getByText("Frame: Quad +")).toBeInTheDocument());
  });

  it("no motor test for a plane without VTOL motors", async () => {
    await start({ Q_ENABLE: 0, SERVO1_FUNCTION: 4 }, vehicle({ firmware: "ArduPlane" }));
    await waitFor(() => expect(screen.getByText(/this plane has no VTOL motors/)).toBeInTheDocument());
  });
});

describe("which motor spins when", () => {
  it("each motor runs its duration, then rests half that", async () => {
    const { spinningNow } = await import("./MotorTest");
    const r = { first: 1, count: 3, duration: 2, start: 0 };
    expect([0, 1999, 2000, 3000, 3500, 6100, 7000, 9000].map((t) => spinningNow(r, t))).toEqual([1, 1, null, 2, 2, 3, 3, null]);
  });
});

