// "Download via MAVLink…": the same button and window on FLIGHT > Log Playback and the top bar's LOG menu; logs listed
// when it opens, ticked ones downloaded oldest first, opened on REVIEW; a download started on one
// page shows on the other; nothing while armed, playing a log or not connected.
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { useState } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { startApp, vehicle, type App } from "../test/harness";

vi.mock("../panels/map/MapView", () => ({ MapPanel: () => null }));

const LOGS = [
  { id: 3, size: 0, timeUtc: null },
  { id: 2, size: 25_249_792, timeUtc: 1_796_738_602 },
  { id: 1, size: 2_084_864, timeUtc: null },
];
const FOLDER = "C:\\logs\\FIXED_WING\\1";

let app: App;
/** Ends the download running: its path, or why it failed. */
let finish: (end: { path?: string; error?: string }) => void;
/** Set: the next listing waits for `endList`. */
let holdList = false;
let endList: () => void;

async function start(page: "tlog" | "review", opts: { armed?: boolean; connected?: boolean; playback?: boolean } = {}) {
  app = await startApp({
    connected: opts.connected ?? true,
    playback: opts.playback,
    reply: (cmd) => {
      if (cmd === "vehicle_logs") return holdList ? new Promise((ok) => (endList = () => ok(LOGS))) : LOGS;
      if (cmd === "vehicle_log_download") return new Promise((ok, fail) => (finish = (e) => (e.path ? ok(e.path) : fail(e.error))));
      if (cmd === "tlog_state") return { recording: null, playback: null };
      return undefined;
    },
  });
  if (opts.connected !== false) await act(() => app.sendTelemetry(vehicle({ armed: opts.armed ?? false })));
  await show(page);
}

async function show(page: "tlog" | "review") {
  if (page === "tlog") {
    const { TlogPanel } = await import("../panels/tlog/TlogPanel");
    render(<TlogPanel />);
  } else {
    // The top bar's LOG menu (as LogChip shows it: the window outlives the menu).
    const { LogMenu } = await import("../logReview/LogReview");
    const { VehicleLogsWindow } = await import("./VehicleLogsButton");
    function Menu() {
      const [doc, setDoc] = useState<Document | null>(null);
      return (
        <>
          <LogMenu done={() => {}} onDownload={setDoc} />
          {doc && <VehicleLogsWindow doc={doc} onClose={() => setDoc(null)} />}
        </>
      );
    }
    render(<Menu />);
  }
}

const button = () => screen.getByRole("button", { name: "Download via MAVLink…" }) as HTMLButtonElement;
const dialog = () => within(screen.getByRole("dialog", { name: "Download logs from the vehicle" }));
const sent = (cmd: string) => app.commands().filter((c) => c.cmd === cmd);

afterEach(() => {
  cleanup();
  holdList = false;
});

describe.each(["tlog", "review"] as const)("the vehicle's logs, from %s", (page) => {
  it("lists them, downloads the ticked ones and opens one on REVIEW", async () => {
    await start(page);
    fireEvent.click(button());
    const two = (await dialog().findByRole("checkbox", { name: "Log 2" })) as HTMLInputElement;
    expect((dialog().getByRole("checkbox", { name: "Log 3" }) as HTMLInputElement).disabled).toBe(true); // empty
    fireEvent.click(two);
    fireEvent.click(dialog().getByRole("checkbox", { name: "Log 1" }));
    expect(dialog().getByText(/2 selected/)).toBeInTheDocument();
    fireEvent.click(dialog().getByRole("button", { name: "Download" }));

    await waitFor(() => expect(sent("vehicle_log_download")).toHaveLength(1));
    expect(sent("vehicle_log_download")[0].args).toMatchObject({ sysid: 1, link: 1, log: LOGS[2] });
    await act(() => app.emit("vehicle-log-progress", { id: 1, done: 1_042_432, total: 2_084_864 }));
    expect(dialog().getByText(/Log 1 \(1 of 2\): 50%/)).toBeInTheDocument();
    await act(async () => finish({ path: `${FOLDER}\\log 1.bin` }));
    await waitFor(() => expect(sent("vehicle_log_download")).toHaveLength(2));
    await act(async () => finish({ path: `${FOLDER}\\log 2.bin` }));

    const open = await dialog().findAllByRole("button", { name: "Review" });
    expect(open).toHaveLength(2);
    fireEvent.click(open[0]);
    await waitFor(() => expect(sent("review_open").map((c) => c.args.path)).toEqual([`${FOLDER}\\log 2.bin`]));
    const { screenStore } = await import("../shell/navigation");
    expect(screenStore.get()).toBe("logReview");
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("opens a PX4 vehicle's .ulg on REVIEW", async () => {
    await start(page);
    fireEvent.click(button());
    fireEvent.click(await dialog().findByRole("checkbox", { name: "Log 2" }));
    fireEvent.click(dialog().getByRole("button", { name: "Download" }));
    await waitFor(() => expect(sent("vehicle_log_download")).toHaveLength(1));
    await act(async () => finish({ path: `${FOLDER}\\log 2.ulg` }));
    fireEvent.click(await dialog().findByRole("button", { name: "Review" }));
    await waitFor(() => expect(sent("review_open").map((c) => c.args.path)).toEqual([`${FOLDER}\\log 2.ulg`]));
  });

  it("is off with no vehicle, while a log plays and while armed", async () => {
    await start(page, { connected: false });
    expect(button().disabled).toBe(true);
    cleanup();
    await start(page, { playback: true });
    expect(button().disabled).toBe(true);
    cleanup();
    await start(page, { armed: true });
    expect(button().disabled).toBe(true);
    expect(button().title).toMatch(/Disarm/);
  });
});

it("a download goes on with the window closed, shows on the other page, and Cancel ends the batch", async () => {
  await start("tlog");
  fireEvent.click(button());
  fireEvent.click(await dialog().findByRole("checkbox", { name: "Log 1" }));
  fireEvent.click(dialog().getByRole("checkbox", { name: "Log 2" }));
  fireEvent.click(dialog().getByRole("button", { name: "Download" }));
  await waitFor(() => expect(sent("vehicle_log_download")).toHaveLength(1));
  fireEvent.click(dialog().getByRole("button", { name: "Close" }));
  expect(sent("vehicle_logs_cancel")).toHaveLength(0);
  cleanup();

  await show("review");
  expect(button().title).toMatch(/Downloading log 1/);
  fireEvent.click(button());
  expect(sent("vehicle_logs")).toHaveLength(1); // not listed again
  fireEvent.click(dialog().getByRole("button", { name: "Cancel" }));
  expect(sent("vehicle_logs_cancel")).toHaveLength(1);
  await act(async () => finish({ error: "cancelled" }));
  await waitFor(() => expect((dialog().getByRole("button", { name: "Cancel" }) as HTMLButtonElement).disabled).toBe(true));
  expect(sent("vehicle_log_download")).toHaveLength(1);
});

it("lists again when another vehicle is chosen with the window open, and Tab stays in it", async () => {
  await start("tlog");
  fireEvent.click(button());
  const one = (await dialog().findByRole("checkbox", { name: "Log 1" })) as HTMLInputElement;
  fireEvent.click(one);
  // A second vehicle on the link, then chosen.
  await act(() => app.sendTelemetry([vehicle({ armed: false }), vehicle({ sysid: 2, armed: false })]));
  await act(() => app.telemetry.selectedSysidStore.set(2));
  await waitFor(() => expect(sent("vehicle_logs").map((c) => c.args.sysid)).toEqual([1, 2]));
  expect(((await dialog().findByRole("checkbox", { name: "Log 1" })) as HTMLInputElement).checked).toBe(false);

  const close = dialog().getByRole("button", { name: "Close" });
  close.focus();
  fireEvent.keyDown(close, { key: "Tab" });
  expect(screen.getByRole("dialog").contains(document.activeElement)).toBe(true);
  fireEvent.keyDown(document.activeElement!, { key: "Tab", shiftKey: true });
  expect(document.activeElement).toBe(close);
});

/** A second vehicle on the link, then chosen. */
async function chooseSecond() {
  await act(() => app.sendTelemetry([vehicle({ armed: false }), vehicle({ sysid: 2, armed: false })]));
  await act(() => app.telemetry.selectedSysidStore.set(2));
}

it("lists the vehicle chosen while it was listing another, once that listing ends", async () => {
  holdList = true;
  await start("tlog");
  fireEvent.click(button());
  await waitFor(() => expect(sent("vehicle_logs")).toHaveLength(1));
  holdList = false;
  await chooseSecond();
  await act(async () => endList());
  await waitFor(() => expect(sent("vehicle_logs").map((c) => c.args.sysid)).toEqual([1, 2]));
});

it("lists the vehicle chosen during a download once it ends, ticks cleared", async () => {
  await start("tlog");
  fireEvent.click(button());
  fireEvent.click(await dialog().findByRole("checkbox", { name: "Log 1" }));
  fireEvent.click(dialog().getByRole("checkbox", { name: "Log 2" }));
  fireEvent.click(dialog().getByRole("button", { name: "Download" }));
  await waitFor(() => expect(sent("vehicle_log_download")).toHaveLength(1));
  await chooseSecond();
  expect(sent("vehicle_logs")).toHaveLength(1); // not while downloading
  await act(async () => finish({ error: "the link changed" }));
  await waitFor(() => expect(sent("vehicle_logs").map((c) => c.args.sysid)).toEqual([1, 2]));
  await waitFor(() => expect((dialog().getByRole("checkbox", { name: "Log 2" }) as HTMLInputElement).checked).toBe(false));
  expect(sent("vehicle_log_download")).toHaveLength(1);
});
