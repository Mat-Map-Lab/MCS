// The joystick's UI side: the setup Rust gets (with the vehicle's RC ranges), the checks that
// refuse before Rust is asked, what a stop shows, device buttons pressing Actions tab buttons with
// their confirmation, and the panel's On / Off.
import { act, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { JoystickConfig, JoystickSnapshot, PadInfo } from "../core/types";
import { type App, startApp, vehicle } from "../test/harness";
import { vehicleChecks } from "./checks";

const stick = (input: number, channel: number, reverse = false, device = "xinput:0") => ({ device, input, lever: false, target: { kind: "channel", channel }, reverse, expo: 0, deadzone: 5 });
/** Rust's Plane preset for an XInput gamepad (mapping.rs `JoystickConfig::preset`). */
const PLANE = {
  output: "rcOverride",
  axes: [stick(2, 1), stick(3, 2, true), stick(1, 3), stick(0, 4)],
  buttons: [{ device: "xinput:0", button: 6, action: { kind: "joystickOff" } }],
} as JoystickConfig;

const GAMEPAD: PadInfo = {
  id: "xinput:0", name: "Xbox-style gamepad 1", kind: "gamepad",
  axes: ["Left stick ↔", "Left stick ↕", "Right stick ↔", "Right stick ↕", "Left trigger", "Right trigger"].map((name, i) => ({ name, lever: i >= 4 })),
  buttons: ["A", "B", "X", "Y", "LB", "RB", "Back", "Start", "Left stick click", "Right stick click", "D-pad up", "D-pad down", "D-pad left", "D-pad right"],
};
const VKB: PadInfo = {
  id: "hid:231d:0205", name: "VKBsim Gladiator EVO L SEM", kind: "joystick",
  axes: [{ name: "X axis", lever: false }, { name: "Y axis", lever: false }, { name: "Z axis", lever: true }],
  buttons: Array.from({ length: 70 }, (_, i) => `Button ${i + 1}`),
};

const PEDALS: PadInfo = {
  id: "hid:346e:1200:1D91", name: "MOZA MRP Rudder Pedals", kind: "joystick",
  axes: [{ name: "Rx axis", lever: false }, { name: "Ry axis", lever: false }, { name: "Rz axis", lever: false }],
  buttons: [],
};

const PARAMS: Record<string, number> = {
  RC1_MIN: 1100, RC1_TRIM: 1500, RC1_MAX: 1900, RC2_MIN: 1100, RC2_TRIM: 1500, RC2_MAX: 1900,
  RC3_MIN: 1000, RC3_TRIM: 1000, RC3_MAX: 2000, RC4_MIN: 1100, RC4_TRIM: 1520, RC4_MAX: 1900,
  MAV_GCS_SYSID: 255, RC_OVERRIDE_TIME: 3, RC_OPTIONS: 0, FLTMODE_CH: 8,
};

const SNAP: JoystickSnapshot = { devices: [GAMEPAD, VKB], pads: { "xinput:0": { axes: [0, 0, 0, 0, -1, -1], buttons: Array(14).fill(false) } }, active: null, output: null, lastStop: null, blocked: null };

function boot(params: Record<string, number> = PARAMS, snap: Partial<JoystickSnapshot> | (() => Partial<JoystickSnapshot>) = {}, onCmd?: (cmd: string) => unknown) {
  return startApp({
    reply: (cmd, a) => {
      // A test's own answer (undefined: the usual one).
      const own = onCmd?.(cmd);
      if (own !== undefined) return own;
      if (cmd === "joystick_preset") return PLANE;
      if (cmd === "joystick_state") return { ...SNAP, ...(typeof snap === "function" ? snap() : snap) };
      if (cmd === "get_modes") return [{ number: 10, name: "Auto" }, { number: 11, name: "RTL" }, { number: 12, name: "Loiter" }];
      if (cmd === "param_read") {
        const v = params[a.name as string];
        if (v === undefined) throw new Error("no such parameter");
        return v;
      }
      return undefined;
    },
  });
}

async function started(app: App) {
  const js = await import("./joystick");
  await js.startJoystickEvents();
  await app.sendTelemetry(vehicle());
  await vi.waitFor(() => expect(app.commands().some((c) => c.cmd === "joystick_set_config" && c.args.config)).toBe(true));
  return js;
}

/** The joystick on for vehicle 1 (device buttons work only then). */
const turnedOn = (app: App) => app.emit("joystick", { kind: "started", sysid: 1 });

afterEach(() => {
  vi.useRealTimers();
  localStorage.clear();
});

describe("joystick setup and On", () => {
  it("reads the RC ranges by name, then turns it on with the setup it checked, ranges included", async () => {
    const app = await boot();
    const js = await started(app);
    await js.startJoystick(1);
    const reads = app.commands().filter((c) => c.cmd === "param_read").map((c) => c.args.name);
    expect(reads).toEqual(expect.arrayContaining(["RC1_MIN", "RC3_TRIM", "RC4_MAX", "RC_OVERRIDE_TIME", "FLTMODE_CH"]));
    expect(app.commands().some((c) => c.cmd === "param_read_all" || c.cmd === "params_download")).toBe(false);
    const start = app.commands().at(-1)!;
    expect(start.cmd).toBe("joystick_start");
    expect(start.args.sysid).toBe(1);
    expect((start.args.config as JoystickConfig).axes.map((a) => a.range)).toEqual([
      { min: 1100, trim: 1500, max: 1900 }, { min: 1100, trim: 1500, max: 1900 }, { min: 1000, trim: 1000, max: 2000 }, { min: 1100, trim: 1520, max: 1900 },
    ]);
  });

  it("a confirmation given for one vehicle never turns it on for another", async () => {
    const app = await boot();
    const js = await started(app);
    await expect(js.startJoystick(2)).rejects.toThrow("another vehicle is selected");
    expect(app.commands().some((c) => c.cmd === "joystick_start")).toBe(false);
  });

  it("a setup that can't be read (an imported profile) is ignored: MCS's default is used", async () => {
    localStorage.setItem("mcs.joystick.setups.v3", JSON.stringify({ plane: { axes: null, buttons: [] } }));
    const app = await boot();
    const js = await started(app);
    expect(js.isSaved("plane")).toBe(false);
    expect(js.setupFor("plane")).toEqual(PLANE);
  });

  it("refuses when the vehicle's mode channel couldn't be read", async () => {
    const { FLTMODE_CH: _, ...noModeChannel } = PARAMS;
    const app = await boot(noModeChannel);
    const js = await started(app);
    await expect(js.startJoystick(1)).rejects.toThrow("FLTMODE_CH");
    expect(app.commands().some((c) => c.cmd === "joystick_start")).toBe(false);
  });

  it("a setup edited while the start was on its way is sent after it (which turns it off in Rust)", async () => {
    let edit = () => {};
    const app = await boot(PARAMS, {}, (cmd) => {
      if (cmd === "joystick_start") edit();
    });
    const js = await started(app);
    edit = () => js.saveSetup("plane", { ...PLANE, axes: PLANE.axes.slice(0, 3) });
    await js.startJoystick(1);
    const after = app.commands().slice(app.commands().findIndex((c) => c.cmd === "joystick_start"));
    const pushedAfter = after.filter((c) => c.cmd === "joystick_set_config").at(-1)?.args.config as JoystickConfig | undefined;
    expect(pushedAfter?.axes.length).toBe(3);
  });

  it("refuses before asking Rust when the vehicle ignores overrides", async () => {
    const app = await boot({ ...PARAMS, RC_OPTIONS: 2 });
    const js = await started(app);
    await expect(js.startJoystick(1)).rejects.toThrow("Ignore MAVLink Overrides");
    expect(app.commands().some((c) => c.cmd === "joystick_start")).toBe(false);
  });

  it("a stop by itself is in Messages and a toast; the store follows", async () => {
    const app = await boot();
    const js = await started(app);
    await app.emit("joystick", { kind: "started", sysid: 1 });
    expect(js.joystickStore.get().active).toBe(1);
    await app.emit("joystick", { kind: "stopped", sysid: 1, reason: "padLost", detail: "the game controller was unplugged or stopped answering" });
    expect(js.joystickStore.get()).toEqual({ active: null, stopped: { reason: "padLost", detail: "the game controller was unplugged or stopped answering" } });
    expect(app.telemetry.messagesStore.get().map((m) => m.text)).toContain("Joystick off: the game controller was unplugged (the game controller was unplugged or stopped answering)");
    expect(document.body.textContent).toContain("Joystick off: the game controller was unplugged");
  });

  it("saved setups never keep the vehicle's ranges", async () => {
    const app = await boot();
    const js = await started(app);
    js.saveSetup("plane", { ...PLANE, axes: [{ ...PLANE.axes[0], range: { min: 1, trim: 2, max: 3 } }] });
    expect(JSON.parse(localStorage.getItem("mcs.joystick.setups.v3")!).plane.axes[0].range).toBeUndefined();
  });
});

describe("vehicle checks", () => {
  const get = (p: Record<string, number>) => (n: string) => ({ ...PARAMS, ...p })[n];
  const texts = (p: Record<string, number>, c = PLANE, gcs = 255) => vehicleChecks("plane", c, get(p), gcs).problems;

  it("refuses what makes overrides useless or dangerous", () => {
    expect(texts({ RC_OVERRIDE_TIME: 0 })).toContainEqual({ level: "error", text: "The vehicle ignores RC overrides: RC_OVERRIDE_TIME is 0." });
    expect(texts({ MAV_GCS_SYSID: 252 })[0]).toMatchObject({ level: "error" });
    // A range of GCS ids (MAV_GCS_SYSID_HI): no verdict from the id.
    expect(texts({ MAV_GCS_SYSID: 252, MAV_GCS_SYSID_HI: 255 }).some((x) => x.level === "error")).toBe(false);
    expect(texts({}, { ...PLANE, axes: [...PLANE.axes, stick(4, 8)] } as JoystickConfig).some((x) => x.level === "error" && x.text.includes("flight mode channel"))).toBe(true);
    expect(texts({ RC_OVERRIDE_TIME: -1 })[0]).toMatchObject({ level: "warn" });
    expect(texts({}).every((x) => x.level === "ok")).toBe(true);
  });

  it("Sub: the pilot input failsafe", () => {
    const sub = { ...PLANE, output: "manualControl", axes: [] } as JoystickConfig;
    const off = vehicleChecks("sub", sub, (n) => ({ FS_PILOT_INPUT: 0 })[n], 255).problems;
    expect(off[0].level).toBe("warn");
    const on = vehicleChecks("sub", sub, (n) => ({ FS_PILOT_INPUT: 2, FS_PILOT_TIMEOUT: 3 })[n], 255).problems;
    expect(on[0].text).toContain("disarms");
  });
});

describe("device buttons press Actions tab buttons with their confirmation", () => {
  it("Click twice: the second press within 3 s arms", async () => {
    const app = await boot();
    await started(app);
    await turnedOn(app);
    const { onPadButton } = await import("./padActions");
    const t0 = Date.now();
    await onPadButton("xinput:0|0", "A", "arm", true, t0);
    expect(app.commands().some((c) => c.cmd === "arm")).toBe(false);
    await onPadButton("xinput:0|0", "A", "arm", false, t0 + 100);
    await onPadButton("xinput:0|0", "A", "arm", true, t0 + 500);
    expect(app.commands().filter((c) => c.cmd === "arm")).toEqual([{ cmd: "arm", args: { sysid: 1, arm: true, force: false } }]);
  });

  it("Click twice: a second press too late asks again", async () => {
    const app = await boot();
    await started(app);
    await turnedOn(app);
    const { onPadButton } = await import("./padActions");
    const t0 = Date.now();
    await onPadButton("xinput:0|0", "A", "arm", true, t0);
    await onPadButton("xinput:0|0", "A", "arm", true, t0 + 4000);
    expect(app.commands().some((c) => c.cmd === "arm")).toBe(false);
  });

  it("Click, then hold: letting go early cancels; holding sends", async () => {
    localStorage.setItem("mcs.confirm.styles.v1", JSON.stringify({ rtl: { mode: "hold", holdMs: 1000 } }));
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const app = await boot();
    await started(app);
    await turnedOn(app);
    const { onPadButton } = await import("./padActions");
    // Quick mode 3 of ArduPlane is RTL.
    app.calls.length = 0;
    await onPadButton("xinput:0|1", "B", "mode:quick:2", true);
    await act(() => vi.advanceTimersByTimeAsync(500));
    await onPadButton("xinput:0|1", "B", "mode:quick:2", false);
    await act(() => vi.advanceTimersByTimeAsync(1000));
    expect(app.commands().some((c) => c.cmd === "rtl")).toBe(false);
    await onPadButton("xinput:0|1", "B", "mode:quick:2", true);
    await act(() => vi.advanceTimersByTimeAsync(1100));
    expect(app.commands().filter((c) => c.cmd === "rtl")).toEqual([{ cmd: "rtl", args: { sysid: 1 } }]);
  });

  it("turning it off drops a hold in progress, even when it is on again before the hold ends", async () => {
    localStorage.setItem("mcs.confirm.styles.v1", JSON.stringify({ rtl: { mode: "hold", holdMs: 1000 } }));
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const app = await boot();
    await started(app);
    await turnedOn(app);
    // Through Rust's button event, as on the vehicle.
    await app.emit("joystick", { kind: "button", device: "xinput:0", button: 1, name: "B", pressed: true, item: "mode:quick:2" });
    await vi.waitFor(() => expect(document.body.textContent).toContain("Keep holding B"));
    await act(() => vi.advanceTimersByTimeAsync(300));
    await app.emit("joystick", { kind: "stopped", sysid: 1, reason: "user", detail: "turned off in MCS" });
    await turnedOn(app);
    await act(() => vi.advanceTimersByTimeAsync(1500));
    expect(app.commands().some((c) => c.cmd === "rtl")).toBe(false);
  });

  it("a press whose flight mode lookup is still out when it turns off (and on again) never runs", async () => {
    let answer: (modes: unknown) => void = () => {};
    const app = await boot(PARAMS, {}, (cmd) => (cmd === "get_modes" ? new Promise((r) => (answer = r)) : undefined));
    await started(app);
    await turnedOn(app);
    const { onPadButton } = await import("./padActions");
    const press = onPadButton("xinput:0|3", "Y", "mode:Loiter", true);
    await vi.waitFor(() => expect(app.commands().some((c) => c.cmd === "get_modes")).toBe(true));
    await app.emit("joystick", { kind: "stopped", sysid: 1, reason: "user", detail: "turned off in MCS" });
    await turnedOn(app);
    answer([{ number: 12, name: "Loiter" }]);
    await press;
    expect(app.commands().some((c) => c.cmd === "set_mode")).toBe(false);
  });

  it("a released button cancels a hold whose action was still being worked out", async () => {
    localStorage.setItem("mcs.confirm.styles.v1", JSON.stringify({ rtl: { mode: "hold", holdMs: 1000 } }));
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const app = await boot();
    await started(app);
    await turnedOn(app);
    const { onPadButton } = await import("./padActions");
    // The release arrives before the vehicle's modes do (the first press asks for them).
    const press = onPadButton("xinput:0|1", "B", "mode:quick:2", true);
    await onPadButton("xinput:0|1", "B", "mode:quick:2", false);
    await press;
    await act(() => vi.advanceTimersByTimeAsync(1500));
    expect(app.commands().some((c) => c.cmd === "rtl")).toBe(false);
  });

  it("buttons do nothing while it is off, or for a vehicle it doesn't drive", async () => {
    const app = await boot();
    await started(app);
    const { onPadButton } = await import("./padActions");
    await onPadButton("xinput:0|3", "Y", "mode:Loiter", true);
    await app.emit("joystick", { kind: "started", sysid: 2 });
    await onPadButton("xinput:0|3", "Y", "mode:Loiter", true);
    expect(app.commands().some((c) => c.cmd === "set_mode")).toBe(false);
    expect(app.telemetry.messagesStore.get().map((m) => m.text).join("\n")).toContain("drives vehicle 2");
  });

  it("Allow while armed off: refused while armed", async () => {
    localStorage.setItem("mcs.confirm.styles.v1", JSON.stringify({ rebootVehicle: { mode: "none", holdMs: 3000, allowArmed: false } }));
    const app = await boot();
    await started(app);
    await turnedOn(app);
    await app.sendTelemetry(vehicle({ armed: true }));
    const { onPadButton } = await import("./padActions");
    await onPadButton("xinput:0|3", "Y", "reboot", true);
    expect(app.commands().some((c) => c.cmd === "setup_command")).toBe(false);
    expect(app.telemetry.messagesStore.get().map((m) => m.text).join("\n")).toContain("works only while the vehicle is disarmed");
  });
});

describe("Joystick panel", () => {
  it("turns on after the confirmation, and can't be edited while on", async () => {
    const app = await boot();
    const js = await started(app);
    const { JoystickPanel } = await import("../panels/joystick/JoystickPanel");
    render(<JoystickPanel />);
    const on = await screen.findByText("Turn joystick on");
    fireEvent.click(on);
    expect(app.commands().some((c) => c.cmd === "joystick_start")).toBe(false);
    fireEvent.click(screen.getByText("Drive with the joystick?"));
    await vi.waitFor(() => expect(app.commands().some((c) => c.cmd === "joystick_start")).toBe(true));

    await act(() => app.emit("joystick", { kind: "started", sysid: 1 }));
    expect(js.joystickStore.get().active).toBe(1);
    const off = await screen.findByText("Joystick ON · Turn off");
    expect((screen.getAllByRole("combobox").at(-1) as HTMLSelectElement).disabled).toBe(true);
    fireEvent.click(off);
    expect(app.commands().at(-1)?.cmd).toBe("joystick_stop");
  });
});

describe("several devices", () => {
  it("devices plugged in or out reach the store, and MCS's default is asked again", async () => {
    const app = await boot();
    const js = await started(app);
    expect(js.devicesStore.get().map((d) => d.id)).toEqual(["xinput:0", "hid:231d:0205"]);
    expect(js.setupFor("plane")).toEqual(PLANE);
    const asked = app.commands().filter((c) => c.cmd === "joystick_preset").length;
    await app.emit("joystick", { kind: "devices", devices: [VKB] });
    expect(js.devicesStore.get()).toEqual([VKB]);
    js.setupFor("plane");
    expect(app.commands().filter((c) => c.cmd === "joystick_preset").length).toBe(asked + 1);
  });

  it("a setup turned on is kept, so a device plugged in later never changes it", async () => {
    const app = await boot();
    const js = await started(app);
    expect(js.isSaved("plane")).toBe(false);
    await js.startJoystick(1);
    expect(js.isSaved("plane")).toBe(true);
    await app.emit("joystick", { kind: "devices", devices: [GAMEPAD, VKB, PEDALS] });
    expect(js.setupFor("plane")).toEqual(PLANE);
  });

  it("the panel puts each axis on any device, shows each one's live value, and binds a button pressed on any of them", async () => {
    let held: string[] = ["hid:231d:0205|55"];
    const readings = () => ({
      "xinput:0": { axes: [0, 0, 0, 0, -1, -1], buttons: Array.from({ length: 14 }, (_, i) => held.includes(`xinput:0|${i}`)) },
      [VKB.id]: { axes: [0, 0.5, -1], buttons: Array.from({ length: 70 }, (_, i) => held.includes(`${VKB.id}|${i}`)) },
      [PEDALS.id]: { axes: [-1, -1, -0.5], buttons: [] },
    });
    const app = await boot(PARAMS, () => ({ devices: [GAMEPAD, VKB, PEDALS], pads: readings() }));
    const js = await started(app);
    await app.emit("joystick", { kind: "devices", devices: [GAMEPAD, VKB, PEDALS] });
    js.saveSetup("plane", { output: "rcOverride", axes: [stick(0, 1, false, VKB.id), stick(1, 2, true, VKB.id), stick(2, 4, false, PEDALS.id)], buttons: [] } as JoystickConfig);
    const { JoystickPanel } = await import("../panels/joystick/JoystickPanel");
    render(<JoystickPanel />);
    await screen.findByDisplayValue("MOZA MRP Rudder Pedals › Rz axis");
    expect(screen.getAllByDisplayValue("VKBsim Gladiator EVO L SEM › Y axis").length).toBe(1);
    expect(document.body.textContent).toContain("Devices plugged in: Xbox-style gamepad 1, VKBsim Gladiator EVO L SEM, MOZA MRP Rudder Pedals");
    // Each row's live value comes from its own device.
    await vi.waitFor(() => expect(document.querySelectorAll(".js-bar")[2].getAttribute("title")).toBe("-0.50"));
    expect(document.querySelectorAll(".js-bar")[1].getAttribute("title")).toBe("0.50");

    // Moving the yaw row to the gamepad's right stick.
    fireEvent.change(document.querySelectorAll(".js-axis")[2], { target: { value: "xinput:0|2" } });
    expect(js.setupFor("plane")?.axes[2]).toMatchObject({ device: "xinput:0", input: 2, lever: false });

    await vi.waitFor(() => expect(document.querySelector(".js-held")?.textContent).toBe("Held now: VKBsim Gladiator EVO L SEM › Button 56"));
    // A latched switch held all along isn't picked; the button pressed next, on any device, is.
    fireEvent.click(screen.getByText("+ Add button"));
    await new Promise((r) => setTimeout(r, 250));
    held = ["hid:231d:0205|55", "xinput:0|1"];
    const add = () => document.querySelector(".js-add select") as HTMLSelectElement;
    await vi.waitFor(() => expect(add().value).toBe("xinput:0|1"));
    fireEvent.change(document.querySelectorAll(".js-add select")[1], { target: { value: "off" } });
    await vi.waitFor(() => expect(js.setupFor("plane")?.buttons).toEqual([{ device: "xinput:0", button: 1, action: { kind: "joystickOff" } }]));
    expect(document.body.textContent).toContain("Xbox-style gamepad 1 › B");
  });

  it("a device the setup uses that isn't plugged in is still shown, marked", async () => {
    const app = await boot(PARAMS, { devices: [GAMEPAD] });
    const js = await started(app);
    js.saveSetup("plane", { output: "rcOverride", axes: [stick(2, 4, false, PEDALS.id)], buttons: [] } as JoystickConfig);
    const { JoystickPanel } = await import("../panels/joystick/JoystickPanel");
    render(<JoystickPanel />);
    await screen.findByDisplayValue(`${PEDALS.id} › Axis 3`);
    expect(document.querySelector(`optgroup[label="${PEDALS.id} (not plugged in)"]`)).not.toBeNull();
  });
});

describe("Detect: move an axis to put it on a row", () => {
  it("takes the axis moved furthest, at least a quarter of its travel, on any device", async () => {
    const { movedAxis } = await import("../panels/joystick/JoystickPanel");
    const rest = { a: { axes: [0, 0, -1], buttons: [] }, b: { axes: [0], buttons: [] } };
    expect(movedAxis(rest, { a: { axes: [0.2, -0.3, -1], buttons: [] }, b: { axes: [0.1], buttons: [] } })).toBeNull();
    expect(movedAxis(rest, { a: { axes: [0.6, 0, 0.5], buttons: [] }, b: { axes: [0], buttons: [] } })).toEqual(["a", 2]);
    expect(movedAxis(rest, { a: { axes: [0, 0, -1], buttons: [] }, b: { axes: [-0.7], buttons: [] } })).toEqual(["b", 0]);
    // A device not there at the start isn't compared.
    expect(movedAxis({}, rest)).toBeNull();
  });

  it("the row's Detect button waits for a move; jitter doesn't count; Esc cancels", async () => {
    let vkb = [0, 0, -1];
    let pedals = [-1, -1, 0];
    const app = await boot(PARAMS, () => ({
      devices: [GAMEPAD, VKB, PEDALS],
      pads: { [VKB.id]: { axes: vkb, buttons: Array(70).fill(false) }, [PEDALS.id]: { axes: pedals, buttons: [] } },
    }));
    const js = await started(app);
    await app.emit("joystick", { kind: "devices", devices: [GAMEPAD, VKB, PEDALS] });
    js.saveSetup("plane", { output: "rcOverride", axes: [stick(0, 1, false, VKB.id), stick(1, 3, false, VKB.id)], buttons: [] } as JoystickConfig);
    const { JoystickPanel } = await import("../panels/joystick/JoystickPanel");
    render(<JoystickPanel />);
    const detect = () => [...document.querySelectorAll(".js-detect")] as HTMLButtonElement[];
    await vi.waitFor(() => expect(detect()[1].disabled).toBe(false));
    const width = detect()[1].className;

    fireEvent.click(detect()[1]);
    expect(detect()[1].textContent).toBe("Move it…");
    expect(detect()[1].className).toBe(width);
    vkb = [0.1, 0.15, -0.9];
    await new Promise((r) => setTimeout(r, 300));
    expect(js.setupFor("plane")?.axes[1]).toMatchObject({ device: VKB.id, input: 1 });
    // The throttle lever pushed up: the row takes it, as a lever.
    vkb = [0.1, 0.15, 0.8];
    await vi.waitFor(() => expect(js.setupFor("plane")?.axes[1]).toMatchObject({ device: VKB.id, input: 2, lever: true }));
    expect(detect()[1].textContent).toBe("Detect");

    // Esc cancels: a later move changes nothing.
    fireEvent.click(detect()[0]);
    fireEvent.keyDown(window, { key: "Escape" });
    expect(detect()[0].textContent).toBe("Detect");
    pedals = [-1, -1, 0.9];
    await new Promise((r) => setTimeout(r, 300));
    expect(js.setupFor("plane")?.axes[0]).toMatchObject({ device: VKB.id, input: 0 });

    // A new row waits for a move by itself: the pedals' rudder.
    fireEvent.click(screen.getByText("+ Add axis"));
    expect(detect()[2].textContent).toBe("Move it…");
    pedals = [-1, -1, 0];
    await vi.waitFor(() => expect(js.setupFor("plane")?.axes[2]).toMatchObject({ device: PEDALS.id, input: 2, lever: false }));
  });
});

describe("flight modes on joystick buttons", () => {
  it("the Does list offers every flight mode; a bound one sets that mode", async () => {
    const app = await boot();
    const js = await started(app);
    const { JoystickPanel } = await import("../panels/joystick/JoystickPanel");
    render(<JoystickPanel />);
    fireEvent.click(await screen.findByText("+ Add button"));
    await screen.findByText("Mode Loiter", { selector: ".js-add option" });
    expect([...document.querySelectorAll('.js-add optgroup[label^="Flight modes"] option')].map((o) => o.textContent)).toEqual(["Mode Auto", "Mode RTL", "Mode Loiter"]);
    fireEvent.change(document.querySelectorAll(".js-add select")[1], { target: { value: "bank:mode:Loiter" } });
    await vi.waitFor(() => expect(js.setupFor("plane")?.buttons).toContainEqual({ device: "xinput:0", button: 0, action: { kind: "bank", item: "mode:Loiter" } }));
    // The bound row shows it.
    await screen.findByDisplayValue("Mode Loiter");

    const { onPadButton, padItemLabel } = await import("./padActions");
    expect(padItemLabel("mode:Loiter")).toBe("Mode Loiter");
    await turnedOn(app);
    await onPadButton("xinput:0|0", "A", "mode:Loiter", true);
    expect(app.commands().filter((c) => c.cmd === "set_mode")).toEqual([{ cmd: "set_mode", args: { sysid: 1, mode: 12 } }]);
  });

  it("with no vehicle, the modes are the picked kind's", async () => {
    const app = await startApp({ reply: (cmd, a) => (cmd === "joystick_preset" ? PLANE : cmd === "joystick_state" ? SNAP : cmd === "modes_for" ? (a.firmware === "ArduRover" ? [{ number: 0, name: "Manual" }, { number: 4, name: "Hold" }] : []) : undefined) });
    const js = await import("./joystick");
    await js.startJoystickEvents();
    const { JoystickPanel } = await import("../panels/joystick/JoystickPanel");
    render(<JoystickPanel />);
    fireEvent.click(await screen.findByText("+ Add button"));
    await screen.findByText("Mode Hold", { selector: ".js-add option" });
    expect(app.commands().some((c) => c.cmd === "modes_for" && c.args.firmware === "ArduRover")).toBe(true);
  });
});

describe("buttons section: + Add button and ✕", () => {
  it("+ Add button opens the row, which closes once the button has a job; ✕ cancels it or removes a button", async () => {
    const app = await boot();
    const js = await started(app);
    const { JoystickPanel } = await import("../panels/joystick/JoystickPanel");
    render(<JoystickPanel />);
    const add = await screen.findByText("+ Add button");
    expect(document.querySelector(".js-add")).toBeNull();

    fireEvent.click(add);
    expect(document.querySelector(".js-add")).not.toBeNull();
    expect((add as HTMLButtonElement).disabled).toBe(true);
    fireEvent.click(document.querySelector(".js-add .js-x")!);
    expect(document.querySelector(".js-add")).toBeNull();

    fireEvent.click(add);
    fireEvent.change(document.querySelectorAll(".js-add select")[1], { target: { value: "bank:arm" } });
    await vi.waitFor(() => expect(js.setupFor("plane")?.buttons).toContainEqual({ device: "xinput:0", button: 0, action: { kind: "bank", item: "arm" } }));
    expect(document.querySelector(".js-add")).toBeNull();

    // ✕ on the Back row (Joystick off) removes it; the A row stays.
    const rows = [...document.querySelectorAll(".js-buttons tbody tr")];
    const back = rows.find((r) => r.textContent?.includes("› Back"))!;
    fireEvent.click(back.querySelector(".js-x")!);
    await vi.waitFor(() => expect(js.setupFor("plane")?.buttons).toEqual([{ device: "xinput:0", button: 0, action: { kind: "bank", item: "arm" } }]));
  });
});
