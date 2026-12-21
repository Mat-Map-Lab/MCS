// DATA > Log Graph and REVIEW's graph: the playback's timeline. The moment playing and the
// bookmarks are on the log's own time axis (the player counts as the graph does), a click on
// the graph plays from there, the graph pages along while it plays; the playback controls are
// the same set as Log Playback's; bookmarks belong to the log (made without playing it, kept
// while it is open on REVIEW); Play from here plays the log open; with no log the add-panel
// menu greys it out.
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { PlaybackStatus, ReviewSummary, TlogState } from "../core/types";
import { startApp, type App } from "../test/harness";

vi.mock("./LogMap", () => ({ LogMap: () => <div className="log-map" /> }));

let app: App;
const PATH = "C:\\logs\\00000006.BIN";

const SUMMARY: ReviewSummary = {
  path: PATH,
  format: "bin",
  bytes: 1000,
  duration: 600,
  startUtcMs: null,
  banner: null,
  firmware: "ArduPlane",
  skippedBytes: 0,
  messages: [{ name: "ATT", kind: "ATT", instance: null, count: 10, fields: [{ name: "Roll", unit: "deg" }] }],
  params: [],
  texts: [],
  modes: [],
  paths: [],
  mission: [],
  missionEvents: [],
};

function playing(over: Partial<PlaybackStatus> = {}): TlogState {
  return {
    recording: null,
    playback: {
      path: PATH,
      startTime: 0,
      position: 100,
      duration: 590,
      playing: false,
      speed: 1,
      ended: false,
      epoch: 0,
      generation: 0,
      messages: 50,
      ...over,
    },
  };
}

beforeEach(() => {
  Object.defineProperty(HTMLElement.prototype, "clientWidth", { configurable: true, get: () => 900 });
  // jsdom has no pointer capture.
  HTMLElement.prototype.setPointerCapture ??= () => {};
});

async function start(state: TlogState | null = playing(), vehicleConnected = false) {
  app = await startApp({
    connected: !!state || vehicleConnected,
    playback: !!state,
    reply: (cmd, args) => {
      if (cmd === "tlog_state") return state ?? { recording: null, playback: null };
      if (cmd === "review_open") return SUMMARY;
      if (cmd === "review_find_tlogs") return [];
      if (cmd === "review_series") return (args.ids as string[]).map((id) => ({ id, time: [0, 10], value: [1, 2], samples: 2 }));
      return undefined;
    },
  });
  const tlog = await import("../core/tlog");
  await tlog.startTlog();
  const store = await import("./reviewStore");
  // The graphs load these (the timeline follows the view from then on).
  const marks = await import("../core/openLog");
  const timeline = await import("./timeline");
  return { tlog: marks, store: { ...store, ...timeline } };
}

const sent = (cmd: string) =>
  app
    .commands()
    .filter((c) => c.cmd === cmd)
    .map((c) => c.args);

describe("Log Graph", () => {
  it("is greyed out in the add-panel menu until a log is loaded", async () => {
    const { store } = await start(null);
    const { moduleDef } = await import("../panels/registry");
    const def = moduleDef("playbackGraph")!;
    expect(def.title).toBe("Log Graph");
    expect(def.unavailable?.()).toMatch(/Load a log/);
    await store.openLog(PATH);
    expect(def.unavailable?.()).toBeNull();
  });

  it("says so where a layout has it and no log is loaded", async () => {
    await start(null);
    const { PlaybackGraph } = await import("./PlaybackGraph");
    render(<PlaybackGraph />);
    expect(screen.getByText(/No log loaded/)).toBeInTheDocument();
  });

  it("puts the moment playing and the bookmarks on the log's own time axis", async () => {
    const { tlog, store } = await start();
    await store.openLog(PATH);
    expect(store.playheadAt()).toBe(100); // the player's position is the graph's time
    tlog.addPlaybackBookmark();
    expect(store.bookmarksHere()).toEqual([{ n: 1, time: 100 }]);
    expect(store.seekHere(50)).toBe(true);
    await waitFor(() => expect(sent("tlog_seek")).toEqual([{ position: 50 }]));
    // Another log playing: not this one's timeline; its bookmarks stay while REVIEW has it open.
    await act(() => app.emit("tlog", { recording: null, playback: { ...playing().playback!, path: "C:\\logs\\other.tlog" } }));
    expect(store.playheadAt()).toBeNull();
    expect(store.seekHere(50)).toBe(false);
    expect(store.bookmarksHere()).toEqual([{ n: 1, time: 100 }]);
    // Each log keeps its own: a bookmark of the one playing leaves REVIEW's alone.
    tlog.addPlaybackBookmark();
    expect(tlog.bookmarksOf("C:\\logs\\other.tlog")).toEqual([{ n: 1, time: 100 }]);
    expect(store.bookmarksHere()).toEqual([{ n: 1, time: 100 }]);
    tlog.removeBookmark(PATH, 1);
    expect(store.bookmarksHere()).toEqual([]);
    expect(tlog.bookmarksOf("C:\\logs\\other.tlog")).toHaveLength(1);
    tlog.addBookmark(PATH, 100);
    // Closed on REVIEW and not playing: gone; the one playing keeps its own.
    store.closeLog();
    expect(tlog.bookmarksOf(PATH)).toEqual([]);
    expect(tlog.bookmarksOf("C:\\logs\\other.tlog")).toHaveLength(1);
  });

  it("tells logs apart by path as the platform does: any case on Windows, case-sensitive elsewhere", async () => {
    const { tlog } = await start(null);
    const ua = vi.spyOn(navigator, "userAgent", "get");
    ua.mockReturnValue("Mozilla/5.0 (X11; Linux x86_64)");
    tlog.addBookmark("/logs/Flight.tlog", 10);
    expect(tlog.bookmarksOf("/logs/flight.tlog")).toEqual([]);
    expect(tlog.bookmarksOf("/logs/Flight.tlog")).toEqual([{ n: 1, time: 10 }]);
    ua.mockReturnValue("Mozilla/5.0 (Windows NT 10.0; Win64; x64)");
    tlog.addBookmark("C:\\logs\\Flight.tlog", 20);
    expect(tlog.bookmarksOf("c:\\LOGS\\flight.TLOG")).toEqual([{ n: 1, time: 20 }]);
    ua.mockRestore();
  });

  it("pages along while it plays, not when the user moved away or after a jump back", async () => {
    const { store } = await start(playing({ playing: true, position: 50 }));
    await store.openLog(PATH);
    store.showSpan({ from: 0, to: 60 });
    await act(() => app.emit("tlog", playing({ playing: true, position: 58 })));
    await act(() => app.emit("tlog", playing({ playing: true, position: 61 })));
    expect(store.viewStore.get()).toEqual({ from: 58, to: 118 });
    // Moved away by the user: left there.
    store.showSpan({ from: 300, to: 360 });
    await act(() => app.emit("tlog", playing({ playing: true, position: 62 })));
    await act(() => app.emit("tlog", playing({ playing: true, position: 63 })));
    expect(store.viewStore.get()).toEqual({ from: 300, to: 360 });
  });

  it("a click on the graph plays from there; the selection stays", async () => {
    const { store } = await start();
    await store.openLog(PATH);
    store.setSelection({ from: 10, to: 20 });
    const { LogGraph } = await import("./LogGraph");
    render(<LogGraph />);
    const canvas = screen.getByRole("img", { name: "Log graph" });
    fireEvent.pointerDown(canvas, { button: 0, clientX: 100, pointerId: 1 });
    fireEvent.pointerUp(canvas, { button: 0, clientX: 100, pointerId: 1 });
    await waitFor(() => expect(sent("tlog_seek")).toHaveLength(1));
    expect(store.selectionStore.get()).toEqual({ from: 10, to: 20 });
  });

  it("offers the same playback controls as Log Playback, and the bookmarks", async () => {
    const { store } = await start();
    await store.openLog(PATH);
    const { PlaybackGraph } = await import("./PlaybackGraph");
    const { TlogPanel } = await import("../panels/tlog/TlogPanel");
    const graph = render(<PlaybackGraph />);
    const panel = render(<TlogPanel />);
    const controls = (root: HTMLElement) =>
      [...(root.querySelector(".tlog-row:has(.tlog-play)") as HTMLElement).querySelectorAll("button, select, input")].map(
        (el) => el.getAttribute("aria-label") ?? el.getAttribute("title") ?? el.textContent,
      );
    await waitFor(() => expect(panel.container.querySelector(".tlog-play")).not.toBeNull());
    expect(controls(graph.container)).toEqual(controls(panel.container));
    // A bookmark added on one shows on both; a click on it plays from there.
    fireEvent.click(within(graph.container).getByRole("button", { name: /\+ Bookmark/ }));
    await waitFor(() => expect(within(panel.container).getByRole("button", { name: /Play from bookmark 1/ })).toBeInTheDocument());
    expect(within(graph.container).getByRole("button", { name: /Play from bookmark 1/ })).toBeInTheDocument();
    expect(within(panel.container).getByRole("button", { name: "Bookmark 1" })).toBeInTheDocument(); // on the slider
    fireEvent.click(within(panel.container).getByRole("button", { name: /Play from bookmark 1/ }));
    await waitFor(() => expect(sent("tlog_seek")).toEqual([{ position: 100 }]));
    fireEvent.click(within(graph.container).getByRole("button", { name: "Remove bookmark 1" }));
    await waitFor(() => expect(within(panel.container).queryByRole("button", { name: /Play from bookmark 1/ })).toBeNull());
  });

  it("plays the log from its start when it isn't playing and no moment was clicked", async () => {
    const { store } = await start(null);
    await store.openLog(PATH);
    const { PlaybackGraph } = await import("./PlaybackGraph");
    render(<PlaybackGraph />);
    fireEvent.click(screen.getByRole("button", { name: "▶ Play from here" }));
    await waitFor(() => expect(sent("tlog_play")).toEqual([{ path: PATH, position: 0, playing: true }]));
  });

  it("on REVIEW, bookmarks a moment clicked without playing, and plays from it", async () => {
    const { store, tlog } = await start(null);
    await store.openLog(PATH);
    const { LogGraph } = await import("./LogGraph");
    const { TimelineControls } = await import("../panels/tlog/PlaybackControls");
    render(<TimelineControls path={PATH} moment={store.keptMoment} onShow={store.showMoment} />);
    render(<LogGraph />);
    // A click on the graph keeps the moment (not playing: nothing to seek).
    const canvas = screen.getByRole("img", { name: "Log graph" });
    fireEvent.pointerDown(canvas, { button: 0, clientX: 300, pointerId: 1 });
    fireEvent.pointerUp(canvas, { button: 0, clientX: 300, pointerId: 1 });
    const t = store.keptMoment();
    expect(t).not.toBeNull();
    expect(sent("tlog_seek")).toEqual([]);
    fireEvent.click(screen.getByRole("button", { name: "+ Bookmark" }));
    expect(tlog.bookmarksOf(PATH)).toEqual([{ n: 1, time: t }]);
    expect(store.bookmarksHere()).toEqual([{ n: 1, time: t }]);
    // Its button plays the log from there.
    fireEvent.click(await screen.findByRole("button", { name: /Play from bookmark 1/ }));
    await waitFor(() => expect(sent("tlog_play")).toEqual([{ path: PATH, position: t, playing: true }]));
  });

  it("never replaces a vehicle link: Play from here says why, bookmarks still work", async () => {
    const { store, tlog } = await start(null, true);
    await store.openLog(PATH);
    const { TimelineControls } = await import("../panels/tlog/PlaybackControls");
    render(<TimelineControls path={PATH} moment={() => 42} />);
    fireEvent.click(screen.getByRole("button", { name: "▶ Play from here" }));
    await waitFor(() => expect(screen.getByText(/A vehicle is connected/)).toBeInTheDocument());
    expect(sent("tlog_play")).toEqual([]);
    fireEvent.click(screen.getByRole("button", { name: "+ Bookmark" }));
    expect(tlog.bookmarksOf(PATH)).toEqual([{ n: 1, time: 42 }]);
  });
});
