// DATA > Telemetry Logs: playing a .tlog is connecting to it (a `tlog` link), the controls drive
// the Rust player, a seek is sent once when the slider is let go, a live vehicle link is never
// replaced by a log, and what the panels show follows the log (the track starts over at a seek,
// the mission is read again when the log passes a mission transfer).
import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { PlaybackStatus, TlogState } from "../../core/types";
import { startApp, vehicle, type App } from "../../test/harness";

let app: App;

function playing(over: Partial<PlaybackStatus> = {}): TlogState {
  return {
    recording: null,
    playback: {
      path: "C:\\Users\\pilot\\Documents\\MCS\\logs\\QUADROTOR\\1\\2026-12-08 14-03-22.tlog",
      startTime: Date.UTC(2026, 11, 8, 14, 3, 22),
      position: 65,
      duration: 600,
      playing: true,
      speed: 1,
      ended: false,
      epoch: 0,
      generation: 0,
      messages: 12345,
      ...over,
    },
  };
}

async function start(opts: { connected?: boolean; playback?: boolean; state?: TlogState; pick?: string | null } = {}) {
  app = await startApp({
    connected: opts.connected ?? false,
    playback: opts.playback,
    reply: (cmd) => {
      if (cmd === "tlog_state") return opts.state ?? { recording: null, playback: null };
      if (cmd === "set_tlog_recording") return { dir: "C:\\Users\\pilot\\Documents\\MCS\\logs", defaultDir: "C:\\Users\\pilot\\Documents\\MCS\\logs", recording: true };
      if (cmd === "plugin:dialog|open") return opts.pick ?? null;
      if (cmd === "mission_download") return { home: null, items: [] };
      return undefined;
    },
  });
  const tlog = await import("../../core/tlog");
  await tlog.startTlog();
  await tlog.applyTlogRecording();
  const { TlogPanel } = await import("./TlogPanel");
  render(<TlogPanel />);
  return tlog;
}

const sent = (cmd: string) => app.commands().filter((c) => c.cmd === cmd).map((c) => c.args);

afterEach(() => {
  vi.useRealTimers();
});

describe("Telemetry Logs tab", () => {
  it("plays the log picked: a tlog link", async () => {
    await start({ pick: "C:\\logs\\flight.tlog" });
    fireEvent.click(screen.getByRole("button", { name: /Load Log/ }));
    await waitFor(() => expect(sent("connect")).toEqual([{ config: { kind: "tlog", path: "C:\\logs\\flight.tlog" } }]));
    // The file dialog opened in the logs folder, for .tlog and DataFlash .bin files.
    const asked = app.calls.find((c) => c.cmd === "plugin:dialog|open")?.args as { options: { defaultPath: string; filters: { extensions: string[] }[] } };
    expect(asked.options.defaultPath).toBe("C:\\Users\\pilot\\Documents\\MCS\\logs");
    expect(asked.options.filters[0].extensions).toEqual(["tlog", "bin"]);
  });

  it("never replaces a live vehicle link with a log", async () => {
    await start({ connected: true });
    expect(screen.getByRole("button", { name: /Load Log/ })).toBeDisabled();
    expect(screen.getByText(/Disconnect to play back a log/)).toBeInTheDocument();
  });

  it("shows the log playing and drives the player", async () => {
    await start({ connected: true, playback: true, state: playing() });
    await screen.findByText("2026-12-08 14-03-22.tlog");
    expect(screen.getByText("1:05 / 10:00")).toBeInTheDocument();
    // A log playing may be replaced by another one.
    expect(screen.getByRole("button", { name: /Load Log/ })).not.toBeDisabled();

    fireEvent.click(screen.getByRole("button", { name: /Pause/ }));
    fireEvent.change(screen.getByRole("combobox"), { target: { value: "10" } });
    await waitFor(() => expect(sent("tlog_set_speed")).toEqual([{ speed: 10 }]));
    expect(sent("tlog_set_playing")).toEqual([{ playing: false }]);

    // Dragging moves only the time shown; the seek goes when the slider is let go.
    const slider = screen.getByRole("slider", { name: "Position in the log" });
    fireEvent.change(slider, { target: { value: "300" } });
    fireEvent.change(slider, { target: { value: "320" } });
    expect(screen.getByText("5:20 / 10:00")).toBeInTheDocument();
    expect(sent("tlog_seek")).toEqual([]);
    fireEvent.pointerUp(slider);
    await waitFor(() => expect(sent("tlog_seek")).toEqual([{ position: 320 }]));

    fireEvent.click(screen.getByRole("button", { name: /Stop/ }));
    await waitFor(() => expect(sent("disconnect")).toEqual([{}]));
  });

  it("goes back 10 s (not before the start) or to the start", async () => {
    await start({ connected: true, playback: true, state: playing({ position: 65 }) });
    await screen.findByText("1:05 / 10:00");
    fireEvent.click(screen.getByRole("button", { name: "Back 10 seconds" }));
    fireEvent.click(screen.getByRole("button", { name: "Back to the start" }));
    await act(() => app.emit("tlog", playing({ position: 4 })));
    fireEvent.click(screen.getByRole("button", { name: "Back 10 seconds" }));
    await waitFor(() => expect(sent("tlog_seek")).toEqual([{ position: 55 }, { position: 0 }, { position: 0 }]));
  });

  it("logic functions pause during playback unless unticked", async () => {
    await start({ connected: true, playback: true, state: playing() });
    const box = await screen.findByRole("checkbox", { name: /Pause logic functions/ });
    expect(box).toBeChecked();
    fireEvent.click(box);
    await waitFor(() => expect(sent("logic_set_hold_in_playback")).toEqual([{ hold: false }]));
    expect(box).not.toBeChecked();
    const { getSetting } = await import("../../core/settings");
    expect(getSetting("tlog.pauseLogic", true)).toBe(false);
  });

  it("says what is being recorded", async () => {
    await start({ connected: true, state: { recording: "C:\\logs\\2026-12-08 15-00-00.tlog", playback: null } });
    await screen.findByText(/Recording 2026-12-08 15-00-00\.tlog/);
  });
});

describe("while a log plays", () => {
  it("the flight track starts over at a seek, and when the log changes", async () => {
    await start({ connected: true, playback: true, state: playing() });
    const { trackStore } = await import("../map/track");
    await app.sendTelemetry(vehicle({ lat: 41.87, lon: -87.61 }));
    await app.sendTelemetry(vehicle({ lat: 41.871, lon: -87.61 }));
    expect(trackStore.all().get(1)?.length).toBe(2);
    await act(() => app.emit("tlog", playing({ position: 70 }))); // playing on: kept
    expect(trackStore.all().get(1)?.length).toBe(2);
    await act(() => app.emit("tlog", playing({ position: 300, epoch: 1 })));
    expect(trackStore.all().size).toBe(0);
    await app.sendTelemetry(vehicle({ lat: 41.9, lon: -87.61 }));
    await act(() => app.emit("tlog", { recording: null, playback: null }));
    expect(trackStore.all().size).toBe(0);
  });

  it("the vehicle's mission is read again when the log passes a mission transfer", async () => {
    vi.useFakeTimers();
    await start({ connected: true, playback: true, state: playing() });
    const vm = await import("../../mission/vehicleMission");
    await vm.startVehicleMission();
    await app.sendTelemetry(vehicle());
    await vi.advanceTimersByTimeAsync(2000);
    const reads = () => sent("mission_download").length;
    expect(reads()).toBe(3); // mission, fence, rally
    await act(() => app.emit("tlog", playing({ position: 70 })));
    await vi.advanceTimersByTimeAsync(100);
    expect(reads()).toBe(3);
    await act(() => app.emit("tlog", playing({ position: 80, generation: 1 })));
    await vi.advanceTimersByTimeAsync(100);
    expect(reads()).toBe(6);
  });
});
