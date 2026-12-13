// VEHICLE > Motor Test: the spin buttons send MAV_CMD_DO_MOTOR_TEST by test letter only after
// confirming; the vehicle's armed state is the truth (a test arms it): a new test starts only from
// disarmed, Stop works meanwhile and counts only once the vehicle disarms; refusals reach the user.
// Fake timers: every delay (stop settle and confirmation, the store throttles) is advanced here.
import { act, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { Param, SetupCommand, VehicleState } from "../core/types";
import { startApp, vehicle, type App } from "../test/harness";
import { STOP_CONFIRM_MS, STOP_SETTLE_MS } from "./MotorTest";

let app: App;
let refuse: string | null = null;
/** Set: motor test starts wait for it before the vehicle answers (a slow or lost ACK). */
let hold: Promise<void> | null = null;
/** The same for Stop. */
let holdStop: Promise<void> | null = null;

const settle = (ms = 0) => act(() => vi.advanceTimersByTimeAsync(ms));
/** Time passing in 100 ms steps, each committed, as it does for real: one long jump inside act()
 *  would let the page's checks see only its end. */
const advance = async (ms: number) => {
  for (let t = 0; t < ms; t += 100) await settle(Math.min(100, ms - t));
};

async function start(params: Record<string, number>, v: VehicleState) {
  localStorage.clear();
  vi.useFakeTimers();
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
  await settle(300);
}

afterEach(() => {
  vi.useRealTimers();
});

const telemetry = async (v: VehicleState) => {
  await app.sendTelemetry(v);
  await settle(300); // the page's throttled stores
};
const sent = () => app.commands().filter((c) => c.cmd === "setup_command").map((c) => c.args.command);
const copter = (over: Partial<VehicleState> = {}) => vehicle({ firmware: "ArduCopter", vehicleClass: "copter", mavType: 2, ...over });
const QUAD_X = { FRAME_CLASS: 1, FRAME_TYPE: 1 };
const toasts = () => [...document.querySelectorAll(".toast")].map((t) => t.textContent);
const button = (text: string) => screen.getByText(text).closest("button")!;
const twice = async (label: string, confirm: string) => {
  fireEvent.click(screen.getByText(label));
  fireEvent.click(screen.getByText(confirm));
  await settle();
};
/** Spin A and let the vehicle report the test running (armed). */
const spinA = async () => {
  await twice("Spin A (Motor 1)", "Spin A? Props off?");
  await telemetry(copter({ armed: true }));
};

describe("Motor Test page", () => {
  it("shows the frame and the prop warning; a spin button asks first, then sends the test", async () => {
    await start(QUAD_X, copter());
    expect(screen.getByText("Frame: Quad X")).toBeInTheDocument();
    expect(screen.getByRole("alert")).toHaveTextContent("Remove all propellers");
    expect(screen.getByRole("img", { name: "Quad X motor layout" })).toBeInTheDocument();

    fireEvent.change(screen.getByLabelText("Throttle"), { target: { value: "8" } });
    fireEvent.click(screen.getByText("Spin B (Motor 4)"));
    expect(sent()).toEqual([]); // not on the first click
    fireEvent.click(screen.getByText("Spin B? Props off?"));
    await settle();
    expect(sent()).toEqual([{ kind: "motorTest", motor: 2, throttle: 8, duration: 2, count: 1 }]);
    // Running (the test armed the vehicle): the others wait, no "disarm first", Stop works.
    await telemetry(copter({ armed: true }));
    expect(screen.getByText(/Spinning B \(Motor 4\)/)).toBeInTheDocument();
    expect(button("Spin A (Motor 1)")).toBeDisabled();
    expect(screen.queryByText(/disarm it first/)).not.toBeInTheDocument();
    expect(button("■ Stop")).toBeEnabled();
  });

  it("Stop counts only once the vehicle reports disarmed, not on its 'accepted'", async () => {
    await start(QUAD_X, copter());
    await spinA();
    fireEvent.click(screen.getByText("■ Stop"));
    await settle();
    expect(sent()).toContainEqual({ kind: "motorTestStop" });
    expect(screen.getByText("Stopping…")).toBeInTheDocument();
    // A disarmed report from before the stop can't count: still waiting at the settle time.
    await telemetry(copter({ armed: false }));
    expect(toasts()).not.toContain("Motor test stopped");
    await advance(STOP_SETTLE_MS + 300); // + one check tick
    expect(toasts()).toContain("Motor test stopped");
    expect(screen.queryByText(/Spinning|Stopping/)).not.toBeInTheDocument();
    expect(button("Spin A (Motor 1)")).toBeEnabled();
  });

  it("a Stop the vehicle accepted but that didn't disarm it says so; a later disarm still clears the test", async () => {
    await start({ ...QUAD_X }, copter());
    fireEvent.change(screen.getByLabelText("Duration"), { target: { value: "60" } });
    await spinA();
    fireEvent.click(screen.getByText("■ Stop"));
    await advance(STOP_CONFIRM_MS + 300);
    expect(toasts()).toContain("Stop not confirmed: the vehicle still reports armed. Press Stop again.");
    expect(toasts()).not.toContain("Motor test stopped");
    expect(screen.getByText(/Spinning A/)).toBeInTheDocument();
    expect(button("Spin B (Motor 4)")).toBeDisabled();
    // The vehicle disarms later (the test ended or the stop got through): not spinning any more.
    await telemetry(copter({ armed: false }));
    expect(screen.queryByText(/Spinning A/)).not.toBeInTheDocument();
    expect(button("Spin B (Motor 4)")).toBeEnabled();
  });

  it("Stop works while a start waits for its answer, and that late answer doesn't bring the test back", async () => {
    await start(QUAD_X, copter());
    let release!: () => void;
    hold = new Promise((r) => (release = r));
    await twice("Spin A (Motor 1)", "Spin A? Props off?");
    expect(sent()).toHaveLength(1);
    expect(button("■ Stop")).toBeEnabled();
    fireEvent.click(screen.getByText("■ Stop"));
    await settle();
    expect(sent()).toContainEqual({ kind: "motorTestStop" });
    release();
    await settle();
    expect(screen.queryByText(/Spinning/)).not.toBeInTheDocument();
    // Spins wait until the stop is confirmed (the vehicle reports disarmed).
    expect(button("Spin A (Motor 1)")).toBeDisabled();
    await advance(STOP_SETTLE_MS + 300); // + one check tick
    expect(toasts()).toContain("Motor test stopped");
    expect(button("Spin A (Motor 1)")).toBeEnabled();
  });

  it("no new test while a Stop waits for its answer", async () => {
    await start(QUAD_X, copter());
    let release!: () => void;
    holdStop = new Promise((r) => (release = r));
    fireEvent.click(screen.getByText("■ Stop"));
    await settle();
    expect(button("Spin A (Motor 1)")).toBeDisabled();
    expect(button("Spin all in sequence")).toBeDisabled();
    release();
    await advance(STOP_SETTLE_MS + 300); // + one check tick
    expect(button("Spin A (Motor 1)")).toBeEnabled();
  });

  it("armed with no test of ours (a start whose answer was lost): may be running, Stop offered, no new test", async () => {
    await start(QUAD_X, copter());
    refuse = "no answer";
    await twice("Spin A (Motor 1)", "Spin A? Props off?");
    expect(toasts()).toContain("Motor test A: no answer. The test may have started: watch the motors and use Stop");
    await telemetry(copter({ armed: true }));
    expect(screen.getByText("The vehicle is armed (a motor test arms it too): Stop, or disarm it first.")).toBeInTheDocument();
    expect(button("Spin A (Motor 1)")).toBeDisabled();
    expect(button("■ Stop")).toBeEnabled();
  });

  it("a Stop answered after another vehicle was picked doesn't touch that vehicle's page", async () => {
    await start(QUAD_X, copter());
    let release!: () => void;
    holdStop = new Promise((r) => (release = r));
    fireEvent.click(screen.getByText("■ Stop"));
    await settle();
    expect(sent()).toContainEqual({ kind: "motorTestStop" });
    await telemetry(copter({ sysid: 2 }));
    release();
    await advance(STOP_SETTLE_MS + 500);
    expect(screen.queryByText("Stopping…")).not.toBeInTheDocument();
    expect(toasts()).not.toContain("Motor test stopped");
  });

  it("all in sequence: one test from A over every motor", async () => {
    await start({ FRAME_CLASS: 2, FRAME_TYPE: 1 }, copter());
    expect(screen.getByText("Frame: Hexa X")).toBeInTheDocument();
    await twice("Spin all in sequence", "Spin all? Props off?");
    expect(sent()).toEqual([{ kind: "motorTest", motor: 1, throttle: 5, duration: 2, count: 6 }]);
  });

  it("refuses while armed", async () => {
    await start(QUAD_X, copter({ armed: true }));
    expect(screen.getByText("The vehicle is armed (a motor test arms it too): Stop, or disarm it first.")).toBeInTheDocument();
    expect(button("Spin A (Motor 1)")).toBeDisabled();
    expect(button("Spin all in sequence")).toBeDisabled();
  });

  it("the vehicle's refusal is a toast", async () => {
    await start(QUAD_X, copter());
    refuse = "failed: Motor Test: vehicle not landed";
    await twice("Spin A (Motor 1)", "Spin A? Props off?");
    expect(toasts()).toContain("Motor test A: failed: Motor Test: vehicle not landed");
    expect(screen.queryByText(/Spinning/)).not.toBeInTheDocument();
  });

  it("another vehicle's kept parameters don't label this one's motors", async () => {
    await start(QUAD_X, copter());
    expect(screen.getByText("Frame: Quad X")).toBeInTheDocument();
    await telemetry(copter({ sysid: 2 }));
    expect(screen.getByText(/Read this vehicle's parameters first/)).toBeInTheDocument();
    expect(screen.queryByText("Frame: Quad X")).not.toBeInTheDocument();
    expect(screen.queryByText(/^Spin A/)).not.toBeInTheDocument();
  });

  it("QuadPlane: Q_FRAME_*, at most 30 s per motor", async () => {
    await start({ Q_ENABLE: 1, Q_FRAME_CLASS: 1, Q_FRAME_TYPE: 1 }, vehicle({ firmware: "ArduPlane" }));
    expect(screen.getByText("Frame: Quad X")).toBeInTheDocument();
    fireEvent.change(screen.getByLabelText("Duration"), { target: { value: "45" } });
    expect(screen.getByText("Duration is above 0 and at most 30 s on a QuadPlane")).toBeInTheDocument();
    expect(button("Spin A (Motor 1)")).toBeDisabled();
  });

  it("no motor test for a plane without VTOL motors", async () => {
    await start({ Q_ENABLE: 0, SERVO1_FUNCTION: 4 }, vehicle({ firmware: "ArduPlane" }));
    expect(screen.getByText(/this plane has no VTOL motors/)).toBeInTheDocument();
  });
});

describe("which motor spins when", () => {
  it("each motor runs its duration, then rests half that", async () => {
    const { spinningNow } = await import("./MotorTest");
    const r = { first: 1, count: 3, duration: 2, start: 0 };
    expect([0, 1999, 2000, 3000, 3500, 6100, 7000, 9000].map((t) => spinningNow(r, t))).toEqual([1, 1, null, 2, 2, 3, 3, null]);
  });
});
