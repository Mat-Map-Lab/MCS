// DATA > Log Graph: REVIEW's graph as the playback's timeline. The moment playing and the
// bookmarks are on the log's own time axis (a .bin's playback starts `logOffset` s into it), a
// click on the graph plays from there, the graph pages along while it plays; the playback
// controls are the same set as Log Playback's; with no log the add-panel menu greys it out.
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
      logOffset: 2,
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

async function start(state: TlogState | null = playing()) {
  app = await startApp({
    connected: !!state,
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
  const marks = await import("../core/logBookmarks");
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
    expect(store.playheadAt()).toBe(102); // position 100 s, 2 s into the .bin
    tlog.addBookmark();
    expect(store.bookmarksHere()).toEqual([{ n: 1, time: 102 }]);
    // A click at 50 s on the graph: the player's 48 s.
    expect(store.seekHere(50)).toBe(true);
    await waitFor(() => expect(sent("tlog_seek")).toEqual([{ position: 48 }]));
    // Another log playing: not this one's timeline, and its bookmarks are gone.
    await act(() => app.emit("tlog", { recording: null, playback: { ...playing().playback!, path: "C:\\logs\\other.tlog" } }));
    expect(store.playheadAt()).toBeNull();
    expect(store.seekHere(50)).toBe(false);
    expect(tlog.bookmarkStore.get().list).toEqual([]);
  });

  it("pages along while it plays, not when the user moved away or after a jump back", async () => {
    const { store } = await start(playing({ playing: true, position: 50, logOffset: 0 }));
    await store.openLog(PATH);
    store.showSpan({ from: 0, to: 60 });
    await act(() => app.emit("tlog", playing({ playing: true, position: 58, logOffset: 0 })));
    await act(() => app.emit("tlog", playing({ playing: true, position: 61, logOffset: 0 })));
    expect(store.viewStore.get()).toEqual({ from: 58, to: 118 });
    // Moved away by the user: left there.
    store.showSpan({ from: 300, to: 360 });
    await act(() => app.emit("tlog", playing({ playing: true, position: 62, logOffset: 0 })));
    await act(() => app.emit("tlog", playing({ playing: true, position: 63, logOffset: 0 })));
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

  it("offers to load the log for playback when it isn't the one playing", async () => {
    const { store } = await start(null);
    await store.openLog(PATH);
    const { PlaybackGraph } = await import("./PlaybackGraph");
    render(<PlaybackGraph />);
    fireEvent.click(screen.getByRole("button", { name: "Load for playback" }));
    await waitFor(() => expect(sent("connect")).toEqual([{ config: { kind: "tlog", path: PATH } }]));
  });
});
