// VEHICLE > Install Firmware: what it sends to Rust for each source (a published build, a file)
// and each way of finding the board, the parameter copy before an update, what blocks the
// button, and the progress it shows.
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import type { FirmwareBuild, FirmwareFileInfo, FlashState } from "../core/types";
import { type App, startApp, vehicle } from "../test/harness";

const INFO: FirmwareFileInfo = { boardId: 140, boardRevision: 0, summary: "CubeOrange", gitIdentity: "d9c5097c", size: 1_500_000, externalFlash: false };
const IDLE: FlashState = { phase: "idle", file: null, port: null, board: null, done: 0, total: 0, message: null, erased: false };

const BUILDS: FirmwareBuild[] = [
  { platform: "CubeOrange", boardId: 140, brandName: "CubePilot Cube Orange", version: "4.6.2", gitSha: "abc", url: "https://firmware.ardupilot.org/Copter/stable/CubeOrange/arducopter.apj" },
  { platform: "MatekH743", boardId: 1013, brandName: null, version: "4.6.2", gitSha: "abc", url: "https://firmware.ardupilot.org/Copter/stable/MatekH743/arducopter.apj" },
];

let app: App;
afterEach(() => {
  cleanup();
  localStorage.clear();
});

/** The page on "Published by ArduPilot" (its default). */
async function openPublished(opts: { connected?: boolean; builds?: () => FirmwareBuild[] | Error } = {}) {
  app = await startApp({
    connected: opts.connected ?? false,
    reply: (cmd) => {
      if (cmd === "firmware_builds") {
        const b = opts.builds?.() ?? BUILDS;
        if (b instanceof Error) throw b;
        return b;
      }
      if (cmd === "firmware_state") return IDLE;
      if (cmd === "list_ports") return [];
      return undefined;
    },
  });
  const { InstallFirmware } = await import("./InstallFirmware");
  render(<InstallFirmware />);
}

/** The page on "From a file", with a file chosen. */
async function open(opts: { connected?: boolean; info?: FirmwareFileInfo; state?: () => FlashState; save?: string | null } = {}) {
  app = await startApp({
    connected: opts.connected ?? false,
    reply: (cmd) => {
      if (cmd === "plugin:dialog|open") return "C:\\fw\\arducopter.apj";
      if (cmd === "plugin:dialog|save") return opts.save === undefined ? "C:\\fw\\before.param" : opts.save;
      if (cmd === "firmware_file_info") return opts.info ?? INFO;
      if (cmd === "firmware_state") return opts.state?.() ?? IDLE;
      if (cmd === "list_ports") return [{ name: "COM3", description: "SiK radio" }, { name: "COM7", description: "CubeOrange-BL" }];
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
const flashCalls = () => app.commands().filter((c) => c.cmd === "firmware_flash").map((c) => c.args);

describe("Install Firmware: published firmware", () => {
  it("lists the boards for the vehicle and release, then loads the build picked", async () => {
    await openPublished();
    await waitFor(() => expect(screen.getByRole("option", { name: "CubeOrange (CubePilot Cube Orange)" })).toBeInTheDocument());
    expect(app.commands().find((c) => c.cmd === "firmware_builds")?.args).toEqual({ vehicle: "copter", release: "stable" });
    expect(screen.getByText("Load firmware").closest("button")).toBeDisabled(); // no board yet
    fireEvent.change(screen.getByLabelText("Board"), { target: { value: "MatekH743" } });
    expect(screen.getByText(/MatekH743, version 4\.6\.2, board id 1013/)).toBeInTheDocument();
    await load();
    await waitFor(() => expect(flashCalls()).toEqual([{ path: null, build: BUILDS[1], port: null, sysid: null }]));

    fireEvent.change(screen.getByLabelText("Release"), { target: { value: "beta" } });
    fireEvent.change(screen.getByLabelText("Vehicle"), { target: { value: "plane" } });
    await waitFor(() => expect(app.commands().filter((c) => c.cmd === "firmware_builds").at(-1)?.args).toEqual({ vehicle: "plane", release: "beta" }));
  });

  it("picks the connected autopilot's vehicle and board (its banner)", async () => {
    await openPublished({ connected: true });
    await act(() => app.sendTelemetry(vehicle({ vehicleClass: "copter", board: "CubeOrange 0035003B 34395106 35333839" })));
    await waitFor(() => expect((screen.getByLabelText("Board") as HTMLSelectElement).value).toBe("CubeOrange"));
    await load();
    await waitFor(() => expect(flashCalls()).toEqual([{ path: null, build: BUILDS[0], port: null, sysid: 1 }]));
  });

  it("offline: says why there is no list, and loads nothing", async () => {
    await openPublished({ builds: () => new Error("ArduPilot firmware manifest: MCS is offline") });
    await waitFor(() => expect(screen.getByText(/MCS is offline/)).toBeInTheDocument());
    expect(screen.getByText("Load firmware").closest("button")).toBeDisabled();
  });

  it("a page left on \"From a file\" never reads the firmware list", async () => {
    localStorage.setItem("mcs.firmware.source", JSON.stringify("file")); // as useSetting saves it
    await open();
    expect(app.commands().some((c) => c.cmd === "firmware_builds")).toBe(false);
  });
});

describe("Install Firmware: from a file", () => {
  it("without a vehicle: waits for a board to be plugged in, or uses the port picked", async () => {
    await open();
    await load();
    await waitFor(() => expect(flashCalls()).toEqual([{ path: "C:\\fw\\arducopter.apj", build: null, port: null, sysid: null }]));

    fireEvent.change(screen.getByLabelText(/Bootloader port/), { target: { value: "COM7" } });
    await load();
    await waitFor(() => expect(flashCalls()[1]).toEqual({ path: "C:\\fw\\arducopter.apj", build: null, port: "COM7", sysid: null }));
    expect(app.calls.some((c) => c.cmd === "plugin:dialog|save")).toBe(false);
  });

  it("with a vehicle: saves the parameters first, then restarts that vehicle into its bootloader", async () => {
    await open({ connected: true });
    await act(() => app.sendTelemetry(vehicle()));
    const ps = await import("./paramStore");
    const p = { name: "ARSPD_USE", value: 1, paramType: 9, index: 0, count: 1 } as unknown as import("../core/types").Param;
    act(() => ps.paramStore.set({ ...ps.paramStore.get(), sysid: 1, compid: 1, link: 1, component: null, params: [p], byName: new Map([["ARSPD_USE", p]]) }));
    await waitFor(() => expect(screen.getByText("Save the parameters to a file first")).toBeInTheDocument());
    await load();
    await waitFor(() => expect(flashCalls()).toEqual([{ path: "C:\\fw\\arducopter.apj", build: null, port: null, sysid: 1 }]));
    const cmds = app.commands().map((c) => c.cmd);
    expect(cmds.indexOf("params_save_file")).toBeGreaterThan(-1);
    expect(cmds.indexOf("params_save_file")).toBeLessThan(cmds.indexOf("firmware_flash"));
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
    s = { ...s, phase: "failed", message: "The board's flash does not match the file. The board's old firmware was erased and it stays in its bootloader (it cannot start a partial image): flash it again." };
    await waitFor(() => expect(screen.getByText(/stays in its bootloader/)).toHaveClass("bad-text"));
    expect(screen.queryByText("Cancel")).toBeNull();
  });
});
