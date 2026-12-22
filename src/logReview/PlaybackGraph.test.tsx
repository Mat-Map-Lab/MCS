// Log Graph: REVIEW's graph (any screen), the playback's timeline. The moment playing and the
// bookmarks are on the log's own time axis (the player counts as the graph does), a click on the
// graph plays from there, the graph pages along while it plays; the playback controls are Log
// Playback's panel, not on the graph; bookmarks belong to the log (made without playing it, kept
// while it is open); right-click plays from a moment or bookmarks it; with no log, how to open one.
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { PlaybackStatus, ReviewSummary, TlogState } from "../core/types";
import { startApp, type App } from "../test/harness";

vi.mock("../panels/map/MapView", () => ({ MapPanel: () => <div className="map-panel" /> }));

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
  missionPlan: null,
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
  it("is REVIEW's graph on any screen (FLIGHT's old Log Graph opens as it), always offered", async () => {
    await start(null);
    const { moduleDef, MODULE_ID_ALIASES } = await import("../panels/registry");
    const def = moduleDef("logGraph")!;
    expect(def.title).toBe("Log Graph");
    expect(def.home).toBe("log");
    expect(def.unavailable).toBeUndefined();
    expect(MODULE_ID_ALIASES.playbackGraph).toBe("logGraph");
  });

  it("with no log open: how to open one", async () => {
    await start(null);
    const { PlaybackGraph } = await import("./PlaybackGraph");
    render(<PlaybackGraph />);
    expect(screen.getByText(/Open a flight log/)).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Open log…" })).toBeInTheDocument();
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

  it("right-click: Add bookmark here, at the moment clicked, playing or not", async () => {
    const { tlog, store } = await start();
    await store.openLog(PATH);
    const { LogGraph } = await import("./LogGraph");
    render(<LogGraph />);
    fireEvent.contextMenu(screen.getByRole("img", { name: "Log graph" }), { clientX: 0 });
    fireEvent.click(screen.getByRole("menuitem", { name: "Add bookmark here" }));
    // The view starts at the log's start.
    expect(tlog.bookmarksOf(PATH)).toEqual([{ n: 1, time: 0 }]);
    expect(screen.queryByRole("menu")).toBeNull();
    // Another log playing: still this log's bookmark.
    await act(() => app.emit("tlog", { recording: null, playback: { ...playing().playback!, path: "C:\\logs\\other.tlog" } }));
    store.showSpan({ from: 100, to: 200 });
    fireEvent.contextMenu(screen.getByRole("img", { name: "Log graph" }), { clientX: 0 });
    fireEvent.click(screen.getByRole("menuitem", { name: "Add bookmark here" }));
    expect(tlog.bookmarksOf(PATH)).toEqual([
      { n: 1, time: 0 },
      { n: 2, time: 100 },
    ]);
    expect(tlog.bookmarksOf("C:\\logs\\other.tlog")).toEqual([]);
  });

  it("right-click: Play from here plays the log open from the moment clicked", async () => {
    const { store } = await start(null);
    await store.openLog(PATH);
    store.showSpan({ from: 42, to: 142 });
    const { LogGraph } = await import("./LogGraph");
    render(<LogGraph />);
    fireEvent.contextMenu(screen.getByRole("img", { name: "Log graph" }), { clientX: 0 });
    fireEvent.click(screen.getByRole("menuitem", { name: "Play from here" }));
    await waitFor(() => expect(sent("tlog_play")).toEqual([{ path: PATH, position: 42, playing: true }]));
    expect(store.keptMoment()).toBe(42);
  });

  it("never replaces a vehicle link: Play from here says why, bookmarks still work", async () => {
    const { store, tlog } = await start(null, true);
    await store.openLog(PATH);
    store.showSpan({ from: 42, to: 142 });
    const { LogGraph } = await import("./LogGraph");
    render(<LogGraph />);
    fireEvent.contextMenu(screen.getByRole("img", { name: "Log graph" }), { clientX: 0 });
    fireEvent.click(screen.getByRole("menuitem", { name: "Play from here" }));
    await waitFor(() => expect(screen.getByText(/A vehicle is connected/)).toBeInTheDocument());
    expect(sent("tlog_play")).toEqual([]);
    fireEvent.contextMenu(screen.getByRole("img", { name: "Log graph" }), { clientX: 0 });
    fireEvent.click(screen.getByRole("menuitem", { name: "Add bookmark here" }));
    expect(tlog.bookmarksOf(PATH)).toEqual([{ n: 1, time: 42 }]);
  });

  it("right-click on a bookmark's line: Play from here and Remove bookmark", async () => {
    const { tlog, store } = await start(null);
    await store.openLog(PATH);
    store.showSpan({ from: 0, to: 100 });
    tlog.addBookmark(PATH, 0.2);
    const { LogGraph } = await import("./LogGraph");
    render(<LogGraph />);
    fireEvent.contextMenu(screen.getByRole("img", { name: "Log graph" }), { clientX: 0 });
    expect(screen.getByText(/Bookmark 1,/)).toBeInTheDocument();
    expect(screen.queryByRole("menuitem", { name: "Add bookmark here" })).toBeNull();
    fireEvent.click(screen.getByRole("menuitem", { name: "Remove bookmark 1" }));
    expect(tlog.bookmarksOf(PATH)).toEqual([]);
    // Away from it: the moment's menu.
    tlog.addBookmark(PATH, 50);
    fireEvent.contextMenu(screen.getByRole("img", { name: "Log graph" }), { clientX: 0 });
    expect(screen.getByRole("menuitem", { name: "Add bookmark here" })).toBeInTheDocument();
    expect(screen.queryByRole("menuitem", { name: /Remove bookmark/ })).toBeNull();
  });

  it("has no playback controls of its own: Log Playback's panel has them", async () => {
    const { store } = await start();
    await store.openLog(PATH);
    const { PlaybackGraph } = await import("./PlaybackGraph");
    const graph = render(<PlaybackGraph />);
    expect(graph.container.querySelector(".tlog-play")).toBeNull();
    expect(within(graph.container).queryByRole("button", { name: /Bookmark|Play from here/ })).toBeNull();
    expect(within(graph.container).getByRole("button", { name: "Fields" })).toBeInTheDocument();
  });
});
