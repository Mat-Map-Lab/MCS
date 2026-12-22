// VEHICLE > Install Firmware: what it sends to Rust for each source (a published build, a file)
// and each way of finding the board, the parameter copy before an update, what blocks the
// button, and the progress it shows. The bootloader: the autopilot's own update, and an install
// through the chip's DFU mode.
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import type { FirmwareBuild, FirmwareFileInfo, FlashState } from "../core/types";
import { type App, startApp, vehicle } from "../test/harness";

const INFO: FirmwareFileInfo = { boardId: 140, boardRevision: 0, summary: "CubeOrange", gitIdentity: "d9c5097c", size: 1_500_000, externalFlash: false };
const IDLE: FlashState = { job: "firmware", phase: "idle", file: null, port: null, board: null, done: 0, total: 0, message: null, erased: false };

const BUILDS: FirmwareBuild[] = [
  {
    platform: "CubeOrange",
    boardId: 140,
    brandName: "CubePilot Cube Orange",
    version: "4.6.2",
    gitSha: "abc",
    url: "https://firmware.ardupilot.org/Copter/stable/CubeOrange/arducopter.apj",
  },
  {
    platform: "MatekH743",
    boardId: 1013,
    brandName: null,
    version: "4.6.2",
    gitSha: "abc",
    url: "https://firmware.ardupilot.org/Copter/stable/MatekH743/arducopter.apj",
  },
];

let app: App;
afterEach(() => {
  cleanup();
  localStorage.clear();
});

/** The page on "Published by ArduPilot" (its default). */
async function openPublished(opts: { connected?: boolean; builds?: (args: Record<string, unknown>) => FirmwareBuild[] | Error } = {}) {
  app = await startApp({
    connected: opts.connected ?? false,
    reply: (cmd, args) => {
      if (cmd === "firmware_builds") {
        const b = opts.builds?.(args) ?? BUILDS;
        if (b instanceof Error) throw b;
        return b;
      }
      if (cmd === "firmware_versions") return args.vehicle === "copter" ? ["4.7.3", "4.5.7"] : ["4.5.7"];
      if (cmd === "firmware_state") return IDLE;
      if (cmd === "list_ports") return [];
      return undefined;
    },
  });
  const { InstallFirmware } = await import("./InstallFirmware");
  render(<InstallFirmware />);
}

/** The page on "From a file", with a file chosen. */
async function open(
  opts: {
    connected?: boolean;
    info?: FirmwareFileInfo;
    state?: () => FlashState | Promise<FlashState>;
    save?: string | null | (() => Promise<string | null>);
    whileSaving?: () => void;
  } = {},
) {
  app = await startApp({
    connected: opts.connected ?? false,
    reply: (cmd) => {
      if (cmd === "plugin:dialog|open") return "C:\\fw\\arducopter.apj";
      if (cmd === "plugin:dialog|save") {
        opts.whileSaving?.();
        if (typeof opts.save === "function") return opts.save();
        return opts.save === undefined ? "C:\\fw\\before.param" : opts.save;
      }
      if (cmd === "firmware_file_info") return opts.info ?? INFO;
      if (cmd === "firmware_state") return opts.state?.() ?? IDLE;
      if (cmd === "list_ports")
        return [
          { name: "COM3", description: "SiK radio" },
          { name: "COM7", description: "CubeOrange-BL" },
        ];
      return undefined;
    },
  });
  const { InstallFirmware } = await import("./InstallFirmware");
  render(<InstallFirmware />);
  fireEvent.click(screen.getByLabelText("From a file"));
  fireEvent.click(screen.getByText("Choose file…"));
  await waitFor(() => expect(screen.getByText(/CubeOrange \(board id 140\), git d9c5097c/)).toBeInTheDocument());
}

const load = async () => {
  const button = screen.getByText("Load firmware").closest("button")!;
  fireEvent.click(button);
  fireEvent.click(button); // the confirmation's second click
};
const flashCalls = () =>
  app
    .commands()
    .filter((c) => c.cmd === "firmware_flash")
    .map((c) => c.args);

describe("Install Firmware: published firmware", () => {
  it("lists the boards for the vehicle and release, then loads the build picked", async () => {
    await openPublished();
    await waitFor(() => expect(screen.getByRole("option", { name: "CubeOrange (CubePilot Cube Orange)" })).toBeInTheDocument());
    expect(app.commands().find((c) => c.cmd === "firmware_builds")?.args).toEqual({ vehicle: "copter", release: "stable" });
    expect(screen.getByText("Load firmware").closest("button")).toBeDisabled(); // no board yet
    fireEvent.change(screen.getByLabelText("Board"), { target: { value: "MatekH743" } });
    expect(screen.getByText(/MatekH743, version 4\.6\.2, board id 1013/)).toBeInTheDocument();
    await load();
    await waitFor(() => expect(flashCalls()).toEqual([{ path: null, build: BUILDS[1], sysid: null, link: null }]));

    fireEvent.change(screen.getByLabelText("Release"), { target: { value: "beta" } });
    fireEvent.change(screen.getByLabelText("Vehicle"), { target: { value: "plane" } });
    await waitFor(() =>
      expect(
        app
          .commands()
          .filter((c) => c.cmd === "firmware_builds")
          .at(-1)?.args,
      ).toEqual({ vehicle: "plane", release: "beta" }),
    );
  });

  it("lists the vehicle's stable versions under the releases, and loads one version's build", async () => {
    const old = { ...BUILDS[0], version: "4.5.7", url: "https://firmware.ardupilot.org/Copter/stable-4.5.7/CubeOrange/arducopter.apj" };
    await openPublished({ builds: (args) => (JSON.stringify(args.release).includes("4.5.7") ? [old] : BUILDS) });
    await waitFor(() => expect(screen.getByRole("option", { name: "4.7.3" })).toBeInTheDocument());
    fireEvent.change(screen.getByLabelText("Release"), { target: { value: "v4.5.7" } });
    await waitFor(() =>
      expect(
        app
          .commands()
          .filter((c) => c.cmd === "firmware_builds")
          .at(-1)?.args,
      ).toEqual({ vehicle: "copter", release: { version: "4.5.7" } }),
    );
    await waitFor(() => expect(screen.getByRole("option", { name: "CubeOrange (CubePilot Cube Orange)" })).toBeInTheDocument());
    fireEvent.change(screen.getByLabelText("Board"), { target: { value: "CubeOrange" } });
    expect(screen.getByText(/CubeOrange, version 4\.5\.7/)).toBeInTheDocument();
    await load();
    await waitFor(() => expect(flashCalls()).toEqual([{ path: null, build: old, sysid: null, link: null }]));
  });

  it("a version the vehicle has none of stays chosen, and says there is no firmware for it", async () => {
    localStorage.setItem("mcs.firmware.release", JSON.stringify({ version: "4.7.3" })); // as useSetting saves it
    localStorage.setItem("mcs.firmware.vehicle", JSON.stringify("sub"));
    await openPublished({ builds: () => [] });
    await waitFor(() => expect(screen.getByText(/ArduPilot publishes no Sub firmware for version 4\.7\.3/)).toBeInTheDocument());
    expect((screen.getByLabelText("Release") as HTMLSelectElement).value).toBe("v4.7.3");
    expect(screen.getByText("Load firmware").closest("button")).toBeDisabled();
  });

  it("picks the connected autopilot's vehicle and board (its banner)", async () => {
    await openPublished({ connected: true });
    await act(() => app.sendTelemetry(vehicle({ vehicleClass: "copter", board: "CubeOrange 0035003B 34395106 35333839" })));
    await waitFor(() => expect((screen.getByLabelText("Board") as HTMLSelectElement).value).toBe("CubeOrange"));
    await load();
    await waitFor(() => expect(flashCalls()).toEqual([{ path: null, build: BUILDS[0], sysid: 1, link: 1 }]));
  });

  it("offline: says why there is no list, and loads nothing", async () => {
    await openPublished({ builds: () => new Error("ArduPilot firmware manifest: MCS is offline") });
    await waitFor(() => expect(screen.getByText(/MCS is offline/)).toBeInTheDocument());
    expect(screen.getByText("Load firmware").closest("button")).toBeDisabled();
  });

  it('a page left on "From a file" never reads the firmware list', async () => {
    localStorage.setItem("mcs.firmware.source", JSON.stringify("file")); // as useSetting saves it
    await open();
    expect(app.commands().some((c) => c.cmd === "firmware_builds")).toBe(false);
  });
});

describe("Install Firmware: from a file", () => {
  it("without a vehicle: no port to choose, Rust looks for the board", async () => {
    await open();
    expect(screen.queryByLabelText(/Bootloader port/)).toBeNull();
    expect(screen.getByText(/MCS looks for the board when you press Load firmware/)).toBeInTheDocument();
    await load();
    await waitFor(() => expect(flashCalls()).toEqual([{ path: "C:\\fw\\arducopter.apj", build: null, sysid: null, link: null }]));
    expect(app.calls.some((c) => c.cmd === "plugin:dialog|save")).toBe(false);
    expect(app.calls.some((c) => c.cmd === "list_ports")).toBe(false);
  });

  it("while looking, says why a board found was not used", async () => {
    const { flashText } = await import("./InstallFirmware");
    const s: FlashState = { ...IDLE, phase: "waiting", message: "The autopilot on COM11 is armed: disarm it to load firmware." };
    expect(flashText(s)).toBe("Looking for the board: plug in its USB cable… The autopilot on COM11 is armed: disarm it to load firmware.");
    expect(flashText({ ...s, phase: "restarting", message: null })).toBe("Restarting the autopilot into its bootloader…");
  });

  it("with a vehicle: saves the parameters first, then restarts that vehicle into its bootloader", async () => {
    await open({ connected: true });
    await act(() => app.sendTelemetry(vehicle()));
    const ps = await import("./paramStore");
    const p = { name: "ARSPD_USE", value: 1, paramType: 9, index: 0, count: 1 } as unknown as import("../core/types").Param;
    // An edit not sent yet: the copy keeps the vehicle's value, and the edit stays pending.
    act(() =>
      ps.paramStore.set({
        ...ps.paramStore.get(),
        sysid: 1,
        compid: 1,
        link: 1,
        component: null,
        params: [p],
        byName: new Map([["ARSPD_USE", p]]),
        pending: new Map([["ARSPD_USE", 0]]),
      }),
    );
    await waitFor(() => expect(screen.getByText("Save the parameters to a file first")).toBeInTheDocument());
    await load();
    await waitFor(() => expect(flashCalls()).toEqual([{ path: "C:\\fw\\arducopter.apj", build: null, sysid: 1, link: 1 }]));
    const cmds = app.commands().map((c) => c.cmd);
    expect(cmds.indexOf("params_save_file")).toBeGreaterThan(-1);
    expect(cmds.indexOf("params_save_file")).toBeLessThan(cmds.indexOf("firmware_flash"));
    expect(app.commands().find((c) => c.cmd === "params_save_file")?.args.params).toEqual([["ARSPD_USE", 1]]);
    expect(ps.paramStore.get().pending.get("ARSPD_USE")).toBe(0);
  });

  it("no update when the parameter copy's dialog is closed", async () => {
    await open({ connected: true, save: null });
    await act(() => app.sendTelemetry(vehicle()));
    const ps = await import("./paramStore");
    const p = { name: "ARSPD_USE", value: 1 } as unknown as import("../core/types").Param;
    act(() => ps.paramStore.set({ ...ps.paramStore.get(), sysid: 1, compid: 1, link: 1, component: null, params: [p], byName: new Map([["ARSPD_USE", p]]) }));
    await waitFor(() => expect(screen.getByText("Save the parameters to a file first")).toBeInTheDocument());
    await load();
    await waitFor(() => expect(app.calls.some((c) => c.cmd === "plugin:dialog|save")).toBe(true));
    expect(flashCalls()).toEqual([]);
  });

  it("no update when the parameter list is replaced while the copy's dialog is open", async () => {
    let replaceList = () => {};
    await open({ connected: true, whileSaving: () => replaceList() });
    await act(() => app.sendTelemetry(vehicle()));
    const fresh = await import("./paramStore"); // the app's (startApp loads the modules again)
    replaceList = () => fresh.paramStore.set({ ...fresh.paramStore.get(), generation: fresh.paramStore.get().generation + 1 });
    const p = { name: "ARSPD_USE", value: 1 } as unknown as import("../core/types").Param;
    act(() =>
      fresh.paramStore.set({ ...fresh.paramStore.get(), sysid: 1, compid: 1, link: 1, component: null, params: [p], byName: new Map([["ARSPD_USE", p]]) }),
    );
    await waitFor(() => expect(screen.getByText("Save the parameters to a file first")).toBeInTheDocument());
    await load();
    await waitFor(() => expect(app.calls.some((c) => c.cmd === "plugin:dialog|save")).toBe(true));
    await act(async () => {});
    expect(app.commands().some((c) => c.cmd === "params_save_file")).toBe(false);
    expect(flashCalls()).toEqual([]);
  });

  /** The parameter list as read from the connected vehicle. */
  const readParams = async () => {
    const ps = await import("./paramStore");
    const p = { name: "ARSPD_USE", value: 1 } as unknown as import("../core/types").Param;
    act(() => ps.paramStore.set({ ...ps.paramStore.get(), sysid: 1, compid: 1, link: 1, component: null, params: [p], byName: new Map([["ARSPD_USE", p]]) }));
    await waitFor(() => expect(screen.getByText("Save the parameters to a file first")).toBeInTheDocument());
  };

  it("nothing else can start while the parameter copy is being saved, also after leaving the page", async () => {
    let choose: (path: string | null) => void = () => {};
    await open({ connected: true, save: () => new Promise<string | null>((r) => (choose = r)) });
    await act(() => app.sendTelemetry(vehicle()));
    await readParams();
    expect(screen.getByText("Update bootloader").closest("button")).toBeEnabled();
    await load();
    await waitFor(() => expect(screen.getByText("Update bootloader").closest("button")).toBeDisabled());
    expect(screen.getByText("Load firmware").closest("button")).toBeDisabled();
    cleanup();
    const { InstallFirmware } = await import("./InstallFirmware");
    render(<InstallFirmware />);
    expect(screen.getByText("Update bootloader").closest("button")).toBeDisabled();
    // Closing the dialog ends it.
    await act(async () => choose(null));
    await waitFor(() => expect(screen.getByText("Update bootloader").closest("button")).toBeEnabled());
    expect(flashCalls()).toEqual([]);
  });

  it("another link between the first click and the confirmation: the confirmation starts over", async () => {
    await open({ connected: true });
    await act(() => app.sendTelemetry(vehicle()));
    const button = () => screen.getByText("Load firmware").closest("button")!;
    await waitFor(() => expect(button()).toBeEnabled());
    fireEvent.click(button());
    const { linkStore } = await import("../core/telemetry");
    act(() => linkStore.set({ ...linkStore.get(), link: 2 }));
    // The vehicle shown is the old link's until this link's is heard.
    expect(button()).toBeDisabled();
    expect(button()).toHaveAttribute("title", "The connection changed: waiting for the vehicle");
    expect(screen.getByText("Update bootloader").closest("button")).toBeDisabled();
    await act(() => app.sendTelemetry(vehicle()));
    await waitFor(() => expect(button()).toBeEnabled());
    fireEvent.click(button()); // the first click of a new confirmation
    await act(async () => {});
    expect(flashCalls()).toEqual([]);
    fireEvent.click(button());
    await waitFor(() => expect(flashCalls()).toEqual([{ path: "C:\\fw\\arducopter.apj", build: null, sysid: 1, link: 2 }]));
  });

  it("once Rust has the update, nothing else can start until its state could be read", async () => {
    let s: FlashState | Error = IDLE;
    await open({
      connected: true,
      state: () => {
        if (s instanceof Error) throw s;
        return s;
      },
    });
    await act(() => app.sendTelemetry(vehicle()));
    const update = () => screen.getByText("Update bootloader").closest("button")!;
    await waitFor(() => expect(update()).toBeEnabled());
    s = new Error("not now");
    const asked = () => app.commands().filter((c) => c.cmd === "firmware_state").length;
    const before = asked();
    await load();
    await waitFor(() => expect(asked()).toBeGreaterThan(before + 1)); // failed, and asked again
    expect(update()).toBeDisabled();
    s = { ...IDLE, phase: "erase", erased: true };
    await waitFor(() => expect(screen.getByText(/Erasing the old firmware/)).toBeInTheDocument());
    expect(update()).toBeDisabled();
  });

  it("an answer from before the update started doesn't hide that it runs", async () => {
    let hold = false;
    const answers: ((s: FlashState) => void)[] = [];
    await open({ connected: true, state: () => (hold ? new Promise<FlashState>((r) => answers.push(r)) : IDLE) });
    await act(() => app.sendTelemetry(vehicle()));
    cleanup();
    // The page opened again: its first question is still unanswered when the update starts.
    hold = true;
    const { InstallFirmware } = await import("./InstallFirmware");
    render(<InstallFirmware />);
    fireEvent.click(screen.getByText("Choose file…"));
    await waitFor(() => expect(screen.getByText("Load firmware").closest("button")).toBeEnabled());
    await waitFor(() => expect(answers).toHaveLength(1));
    await load();
    await waitFor(() => expect(answers).toHaveLength(2));
    // Both answers at once, the old one last, before the page has drawn the new state. Later
    // questions stay unanswered: no poll puts it right.
    await act(async () => {
      answers[1]({ ...IDLE, phase: "erase", erased: true });
      answers[0](IDLE);
    });
    expect(screen.getByText(/Erasing the old firmware/)).toBeInTheDocument();
    expect(screen.getByText("Update bootloader").closest("button")).toBeDisabled();
  });

  it("blocked while armed, and for a file with an external flash image", async () => {
    await open({ connected: true });
    await act(() => app.sendTelemetry(vehicle({ armed: true })));
    await waitFor(() => expect(screen.getByText("Load firmware").closest("button")).toBeDisabled());
    cleanup();

    await open({ info: { ...INFO, externalFlash: true } });
    expect(screen.getByText("Load firmware").closest("button")).toBeDisabled();
    expect(screen.getByText(/MCS cannot load those yet/)).toBeInTheDocument();
  });

  it("shows the progress, then the result", async () => {
    let s: FlashState = IDLE;
    await open({ state: () => s });
    s = { ...IDLE, phase: "program", file: "arducopter.apj", port: "COM7", done: 750_000, total: 1_500_000, erased: true };
    await load();
    await waitFor(() => expect(screen.getByText("Writing… 50%")).toBeInTheDocument());
    expect(screen.getByText("Cancel")).toBeInTheDocument();
    s = {
      ...s,
      phase: "failed",
      message:
        "The board's flash does not match the file. The board's old firmware was erased and it stays in its bootloader (it cannot start a partial image): flash it again.",
    };
    await waitFor(() => expect(screen.getByText(/stays in its bootloader/)).toHaveClass("bad-text"));
    expect(screen.queryByText("Cancel")).toBeNull();
  });
});

describe("Install Firmware: bootloader", () => {
  const DFU = { product: "STM32  BOOTLOADER", serial: "3577", driver: "WinUSB", problem: null };

  async function openBl(opts: { connected?: boolean; dfu?: () => unknown; state?: () => FlashState; setup?: () => string | Error | Promise<string> } = {}) {
    app = await startApp({
      connected: opts.connected ?? false,
      reply: (cmd) => {
        if (cmd === "firmware_builds") return BUILDS;
        if (cmd === "firmware_state") return opts.state?.() ?? IDLE;
        if (cmd === "firmware_dfu_devices") return opts.dfu?.() ?? [];
        if (cmd === "plugin:dialog|open") return "C:\\fw\\CubeOrange_bl.bin";
        if (cmd === "setup_command") {
          const r = opts.setup?.() ?? "accepted";
          if (r instanceof Error) throw r;
          return r;
        }
        if (cmd === "list_ports") return [];
        return undefined;
      },
    });
    const { InstallFirmware } = await import("./InstallFirmware");
    render(<InstallFirmware />);
  }
  const twice = (label: string) => {
    const b = screen.getByText(label).closest("button")!;
    fireEvent.click(b);
    fireEvent.click(b);
  };

  it("asks the connected ArduPilot to update its own bootloader, and shows its answer", async () => {
    await openBl({ connected: true });
    await act(() => app.sendTelemetry(vehicle()));
    await waitFor(() => expect(screen.getByText("Update bootloader").closest("button")).toBeEnabled());
    twice("Update bootloader");
    await waitFor(() => expect(screen.getByText(/bootloader is up to date/)).toHaveClass("ok-text"));
    expect(app.commands().find((c) => c.cmd === "setup_command")?.args).toEqual({ sysid: 1, command: { kind: "flashBootloader" } });
    cleanup();

    await openBl({ connected: true, setup: () => new Error("failed") });
    await act(() => app.sendTelemetry(vehicle()));
    await waitFor(() => expect(screen.getByText("Update bootloader").closest("button")).toBeEnabled());
    twice("Update bootloader");
    await waitFor(() => expect(screen.getByText(/did not update its bootloader: failed/)).toHaveClass("bad-text"));
  });

  it("while the autopilot writes its bootloader, nothing else can start", async () => {
    let answer: (r: string) => void = () => {};
    await openBl({ connected: true, setup: () => new Promise<string>((r) => (answer = r)) });
    await act(() => app.sendTelemetry(vehicle()));
    await waitFor(() => expect(screen.getByText("Update bootloader").closest("button")).toBeEnabled());
    await waitFor(() => expect(screen.getAllByRole("option", { name: /^CubeOrange/ }).length).toBeGreaterThan(0));
    fireEvent.change(screen.getByLabelText("Board"), { target: { value: "CubeOrange" } });
    await waitFor(() => expect(screen.getByText("Load firmware").closest("button")).toBeEnabled());
    expect(screen.getByText("Install bootloader").closest("button")).toBeEnabled();
    twice("Update bootloader");
    await waitFor(() => expect(screen.getByText(/Writing… keep the board powered/)).toBeInTheDocument());
    expect(screen.getByText("Load firmware").closest("button")).toBeDisabled();
    expect(screen.getByText("Install bootloader").closest("button")).toBeDisabled();
    // Leaving the page and coming back: still writing, still held back.
    cleanup();
    const { InstallFirmware } = await import("./InstallFirmware");
    render(<InstallFirmware />);
    expect(screen.getByText(/Writing… keep the board powered/)).toBeInTheDocument();
    expect(screen.getByText("Load firmware").closest("button")).toBeDisabled();
    expect(screen.getByText("Update bootloader").closest("button")).toBeDisabled();
    await act(async () => answer("accepted"));
    await waitFor(() => expect(screen.getByText(/bootloader is up to date/)).toBeInTheDocument());
  });

  it("no bootloader update without an ArduPilot, or while armed", async () => {
    await openBl();
    expect(screen.getByText("Update bootloader").closest("button")).toBeDisabled();
    cleanup();
    await openBl({ connected: true });
    await act(() => app.sendTelemetry(vehicle({ firmware: "Px4" })));
    await waitFor(() => expect(screen.getByText("Update bootloader").closest("button")).toHaveAttribute("title", "Only ArduPilot updates its own bootloader"));
    expect(screen.getByText("Update bootloader").closest("button")).toBeDisabled();
    await act(() => app.sendTelemetry(vehicle({ armed: true })));
    await waitFor(() => expect(screen.getByText("Update bootloader").closest("button")).toHaveAttribute("title", "Disarm the vehicle first"));
  });

  it("installs ArduPilot's bootloader for the board picked through DFU mode", async () => {
    await openBl({ dfu: () => [DFU] });
    await waitFor(() => expect(screen.getByText(/Board in DFU mode: STM32 BOOTLOADER/)).toBeInTheDocument());
    expect(screen.getByText("Install bootloader").closest("button")).toBeDisabled(); // no board yet
    await waitFor(() => expect(screen.getByLabelText("Bootloader board")).toBeEnabled());
    fireEvent.change(screen.getByLabelText("Bootloader board"), { target: { value: "CubeOrange" } });
    expect(screen.getByText("firmware.ardupilot.org/Tools/Bootloaders/CubeOrange_bl.bin")).toBeInTheDocument();
    twice("Install bootloader");
    await waitFor(() => expect(app.commands().find((c) => c.cmd === "firmware_install_bootloader")?.args).toEqual({ path: null, platform: "CubeOrange" }));
  });

  it("from a .bin file: says when Windows has no driver for DFU mode, and shows the read-back", async () => {
    let s: FlashState = IDLE;
    await openBl({ dfu: () => [{ ...DFU, driver: null, problem: "Windows has not given the board's DFU mode the WinUSB driver." }], state: () => s });
    fireEvent.click(screen.getByLabelText("From a .bin file"));
    await waitFor(() => expect(screen.getByText(/has not given the board's DFU mode the WinUSB driver/)).toHaveClass("bad-text"));
    fireEvent.click(screen.getByText("Choose bootloader file…"));
    await waitFor(() => expect(screen.getByText("CubeOrange_bl.bin")).toBeInTheDocument());
    s = { ...IDLE, job: "bootloader", phase: "verify", file: "CubeOrange_bl.bin", done: 20_000, total: 40_000, erased: true };
    twice("Install bootloader");
    await waitFor(() =>
      expect(app.commands().find((c) => c.cmd === "firmware_install_bootloader")?.args).toEqual({ path: "C:\\fw\\CubeOrange_bl.bin", platform: null }),
    );
    await waitFor(() => expect(screen.getByText(/Reading it back: comparing the chip's flash with the file… 50%/)).toBeInTheDocument());
    // The firmware section shows nothing of it.
    expect(screen.queryByText(/Writing…/)).toBeNull();
    s = { ...s, phase: "done" };
    await waitFor(() => expect(screen.getByText(/read back and matched/)).toHaveClass("ok-text"));
  });
});
