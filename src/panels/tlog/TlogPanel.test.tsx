// DATA > Log Playback: playing a .tlog is connecting to it (a `tlog` link), the controls drive
// the Rust player, a seek is sent once when the slider is let go, a live vehicle link is never
// replaced by a log, and what the panels show follows the log (the track goes back with a seek back,
// the mission is read again when the log passes a mission transfer).
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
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
      if (cmd === "set_tlog_recording")
        return { dir: "C:\\Users\\pilot\\Documents\\MCS\\logs", defaultDir: "C:\\Users\\pilot\\Documents\\MCS\\logs", recording: true };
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

const sent = (cmd: string) =>
  app
    .commands()
    .filter((c) => c.cmd === cmd)
    .map((c) => c.args);

afterEach(() => {
  vi.useRealTimers();
});

describe("Log Playback tab", () => {
  it("plays the log picked: a tlog link", async () => {
    await start({ pick: "C:\\logs\\flight.tlog" });
    fireEvent.click(screen.getByRole("button", { name: /Open log/ }));
    await waitFor(() => expect(sent("connect")).toEqual([{ config: { kind: "tlog", path: "C:\\logs\\flight.tlog" } }]));
    // Opened on REVIEW as well.
    await waitFor(() => expect(sent("review_open").map((a) => (a as { path: string }).path)).toEqual(["C:\\logs\\flight.tlog"]));
    expect(sent("tlog_set_playing")).toEqual([]); // played, not paused
    // The file dialog opened in the logs folder (no log picked yet), for .bin, .ulg and .tlog files.
    const asked = app.calls.find((c) => c.cmd === "plugin:dialog|open")?.args as { options: { defaultPath: string; filters: { extensions: string[] }[] } };
    expect(asked.options.defaultPath).toBe("C:\\Users\\pilot\\Documents\\MCS\\logs");
    expect(asked.options.filters[0].extensions).toEqual(["bin", "ulg", "tlog"]);
  });

  it("opens Open log where the last log was picked, here or on REVIEW", async () => {
    await start({ pick: "D:\\flights\\strato\\flight.tlog" });
    fireEvent.click(screen.getByRole("button", { name: /Open log/ }));
    await waitFor(() => expect(sent("connect")).toHaveLength(1));
    const { getSetting } = await import("../../core/settings");
    expect(getSetting("logReview.lastDir", "")).toBe("D:\\flights\\strato");
    // REVIEW's Open asks in that folder too (and the other way round: one setting).
    const { pickAndOpenLog } = await import("../../logReview/LogReview");
    await act(() => pickAndOpenLog());
    const asked = app.calls.filter((c) => c.cmd === "plugin:dialog|open").map((c) => (c.args as { options: { defaultPath: string } }).options.defaultPath);
    expect(asked).toEqual(["C:\\Users\\pilot\\Documents\\MCS\\logs", "D:\\flights\\strato"]);
  });

  it("never replaces a live vehicle link with a log: connected, a log only opens on REVIEW", async () => {
    await start({ connected: true, pick: "C:\\logs\\flight.tlog" });
    expect(screen.getByText(/plays back once you disconnect/)).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: /Open log/ }));
    await waitFor(() => expect(sent("review_open").map((a) => (a as { path: string }).path)).toEqual(["C:\\logs\\flight.tlog"]));
    expect(sent("connect")).toEqual([]);
  });

  it("with no log playing shows the same start screen as Log Graph", async () => {
    await start();
    const buttons = () => screen.getAllByRole("button").map((b) => b.textContent);
    const here = buttons();
    for (const name of ["Open log…", "Download via MAVLink…", "Logs folder"]) expect(screen.getByRole("button", { name })).toBeInTheDocument();
    expect(screen.getByText(/Open a flight log/)).toBeInTheDocument();
    cleanup();
    const { PlaybackGraph } = await import("../../logReview/PlaybackGraph");
    render(<PlaybackGraph />);
    expect(buttons()).toEqual(here);
  });

  it("shows the log playing and drives the player", async () => {
    await start({ connected: true, playback: true, state: playing() });
    await screen.findByText("2026-12-08 14-03-22.tlog");
    expect(screen.getByText("1:05 / 10:00")).toBeInTheDocument();
    // A log playing may be replaced by another one.
    expect(screen.getByRole("button", { name: /Open log/ })).not.toBeDisabled();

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

  it("a log MCS was started with is loaded paused, ready to play", async () => {
    const tlog = await start();
    expect(await tlog.loadLogPaused("C:\\logs\\00000004.BIN")).toBe(true);
    // One step: loaded paused at its start (Rust refuses it if a vehicle connected meanwhile).
    expect(sent("tlog_play")).toEqual([{ path: "C:\\logs\\00000004.BIN", position: 0, playing: false }]);
    expect(sent("connect")).toEqual([]);
  });

  it("a log MCS was started with never replaces a live vehicle link", async () => {
    const tlog = await start({ connected: true });
    expect(await tlog.loadLogPaused("C:\\logs\\00000004.BIN")).toBe(false);
    expect(sent("tlog_play")).toEqual([]);
  });

  it("says what is being recorded", async () => {
    await start({ connected: true, state: { recording: "C:\\logs\\2026-12-08 15-00-00.tlog", playback: null } });
    await screen.findByText(/Recording 2026-12-08 15-00-00\.tlog/);
  });
});

describe("while a log plays", () => {
  it("the flight track goes back with a seek back, breaks at a seek forward, starts over with another log", async () => {
    await start({ connected: true, playback: true, state: playing({ position: 60 }) });
    const { trackStore } = await import("../map/track");
    const at = (s: number, lat: number) => app.sendTelemetry(vehicle({ lat, lon: -87.61 }), [], s * 1000);
    // Flown from 60 s to 75 s, a point every 5 s.
    await at(60, 41.87);
    await at(65, 41.871);
    await at(70, 41.872);
    await at(75, 41.873);
    await act(() => app.emit("tlog", playing({ position: 75 }))); // playing on: kept
    expect(trackStore.points(1)).toEqual([
      [
        [-87.61, 41.87],
        [-87.61, 41.871],
        [-87.61, 41.872],
        [-87.61, 41.873],
      ],
    ]);
    // Back 10 s, to 65 s: only what came after goes; the track goes on from there, joined.
    await act(() => app.emit("tlog", playing({ position: 65, epoch: 1 })));
    expect(trackStore.points(1)).toEqual([
      [
        [-87.61, 41.87],
        [-87.61, 41.871],
      ],
    ]);
    // The 3D Flight Map draws the same track, at its altitudes.
    expect(trackStore.points3d(1).map((s) => s.map(([lon, lat]) => [lon, lat]))).toEqual(trackStore.points(1));
    await at(66, 41.8715);
    expect(trackStore.lines()).toEqual([
      [
        [-87.61, 41.87],
        [-87.61, 41.871],
        [-87.61, 41.8715],
      ],
    ]);
    // Forward to 300 s: the track so far stays, the new stretch isn't joined to it.
    await act(() => app.emit("tlog", playing({ position: 300, epoch: 2 })));
    await at(300, 41.9);
    await at(301, 41.901);
    expect(trackStore.lines()).toEqual([
      [
        [-87.61, 41.87],
        [-87.61, 41.871],
        [-87.61, 41.8715],
      ],
      [
        [-87.61, 41.9],
        [-87.61, 41.901],
      ],
    ]);
    // Back into the first stretch: the second goes, the first is cut there.
    await act(() => app.emit("tlog", playing({ position: 62, epoch: 3 })));
    expect(trackStore.points(1)).toEqual([[[-87.61, 41.87]]]);
    // Another log: it starts over; and when none plays.
    await act(() => app.emit("tlog", playing({ path: "C:\\logs\\other.tlog", position: 0 })));
    expect(trackStore.points(1)).toEqual([]);
    await at(1, 41.95);
    await act(() => app.emit("tlog", { recording: null, playback: null }));
    expect(trackStore.points(1)).toEqual([]);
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
