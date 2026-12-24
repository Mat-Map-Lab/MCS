// REVIEW: a .bin or .tlog picked is opened in Rust; a click plots a field on the left axis
// and a right-click on the right (again: off); the graph asks for the fields it shows over the
// stretch shown; a selection is fitted; the log panels (modules like any other, each with the log
// bar) show the parameters, what changed, and the messages by level, their severities linked from
// a .tlog. The view math too.
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { ReviewSummary } from "../core/types";
import { startApp, type App } from "../test/harness";

let app: App;

// The Log Map (a Map panel) is open by default: jsdom has no WebGL for MapLibre.
vi.mock("../panels/map/MapView", () => ({ MapPanel: () => <div className="map-panel" /> }));

const SUMMARY: ReviewSummary = {
  path: "C:\\logs\\00000004.BIN",
  format: "bin",
  bytes: 89_468_928,
  duration: 1321.1,
  startUtcMs: null,
  banner: "ArduPlane V4.7.3 (7881f752)",
  firmware: "ArduPlane",
  skippedBytes: 0,
  messages: [
    {
      name: "ATT",
      kind: "ATT",
      instance: null,
      count: 33027,
      fields: [
        { name: "Roll", unit: "deg" },
        { name: "Pitch", unit: "deg" },
      ],
    },
    { name: "RCOU", kind: "RCOU", instance: null, count: 33026, fields: [{ name: "C1", unit: "us" }] },
    { name: "GPS[0]", kind: "GPS", instance: 0, count: 6606, fields: [{ name: "Alt", unit: "m" }] },
  ],
  params: [
    { name: "RLL_RATE_P", value: 0.12, default: 0.08, first: 0.1 },
    { name: "RLL_RATE_I", value: 0.05, default: 0.05, first: null },
  ],
  texts: [
    { time: 3.5, text: "EKF3 IMU0 is using GPS", severity: null },
    { time: 30, text: "PreArm: Bad compass", severity: null },
  ],
  modes: [{ time: 0, number: 10, name: "Auto" }],
  paths: [],
  mission: [
    { seq: 0, home: true, command: 16, name: "WAYPOINT", lat: 38.55, lon: -77.2, alt: 0 },
    { seq: 1, home: false, command: 22, name: "TAKEOFF", lat: null, lon: null, alt: 50 },
    { seq: 2, home: false, command: 16, name: "WAYPOINT", lat: 38.56, lon: -77.21, alt: 100 },
  ],
  missionEvents: [
    { time: 2, seq: 1, command: 22, name: "TAKEOFF", lat: 38.55, lon: -77.2, reached: false },
    { time: 60, seq: 2, command: 16, name: "WAYPOINT", lat: 38.551, lon: -77.201, reached: false },
  ],
  missionPlan: null,
};

/** Layout in jsdom is all zeros: give the graph a width so it asks for values. */
beforeEach(() => {
  Object.defineProperty(HTMLElement.prototype, "clientWidth", { configurable: true, get: () => 900 });
});
afterEach(() => {
  delete (HTMLElement.prototype as { clientWidth?: number }).clientWidth;
});

/** The .tlog of the same flight: the compass message an error. */
const LINKED = { texts: [SUMMARY.texts[0], { ...SUMMARY.texts[1], severity: 3 }].map((t, i) => (i ? t : { ...t, severity: 6 })), matched: 2, total: 2 };
/** A .tlog recorded during the .bin's flight. */
const FOUND = { path: "C:\\Users\\me\\Documents\\MCS\\logs\\2026-12-09 22-51-44.tlog", startUtcMs: 1.7e12, overlap: 1300 };

async function start(picks: (string | null)[] = [SUMMARY.path], summary: ReviewSummary = SUMMARY, found: (typeof FOUND)[] = []) {
  app = await startApp({
    connected: false,
    reply: (cmd, args) => {
      if (cmd === "plugin:dialog|open") return picks.shift() ?? null;
      if (cmd === "review_open") return summary;
      if (cmd === "review_find_tlogs") return found;
      if (cmd === "review_link_tlog") return LINKED;
      if (cmd === "review_param_docs") return { firmware: "ArduPlane", version: null, fileDate: "", params: {} };
      if (cmd === "review_series") return (args.ids as string[]).map((id) => ({ id, time: [0, 10], value: [1, 2], samples: 2 }));
      if (cmd === "review_fit")
        return (args.ids as string[]).map((id) => ({ id, count: 50, min: 1, max: 2, mean: 1.5, slope: 0.25, intercept: 1, r2: 0.9876 }));
      return undefined;
    },
  });
  const { REVIEW_WORKSPACE } = await import("../shell/ReviewView");
  const { Workspace } = await import("../shell/Workspace");
  const { LogChip } = await import("../shell/LogChip");
  render(
    <>
      <LogChip />
      <Workspace def={REVIEW_WORKSPACE} />
    </>,
  );
  return import("./reviewStore");
}

const sent = (cmd: string) =>
  app
    .commands()
    .filter((c) => c.cmd === cmd)
    .map((c) => c.args);
/** Click the Log Graph's "Open log…". Log Playback has one too, which plays the log instead of
 *  loading it paused, and the panels' code loads in any order: every panel is waited for first
 *  (longer than the usual 1 s: the first test loads the code, slow on a busy CI runner). */
const clickOpenLog = async () => {
  const button = await waitFor(
    () => {
      expect(document.querySelector('[aria-busy="true"]')).toBeNull();
      const graph = document.querySelector<HTMLElement>(".playback-graph");
      return within(graph!).getByRole("button", { name: "Open log…" });
    },
    { timeout: 4000 },
  );
  fireEvent.click(button);
};
/** The log open: its name on the top bar's LOG. */
const opened = (name: string) => screen.findByText(name, { selector: ".log-chip-name" });
/** The LOG menu, opened. */
const logMenu = async () => {
  fireEvent.click(screen.getByRole("button", { name: "Flight log" }));
  return within((await screen.findByText("Close log")).closest(".log-menu") as HTMLElement);
};

describe("REVIEW", () => {
  it("opens the .bin picked and lists its messages, in the log panels", async () => {
    await start();
    await clickOpenLog();
    await opened("00000004.BIN");
    expect(sent("review_open")).toEqual([{ path: SUMMARY.path, seq: expect.any(Number) }]);
    // Loaded on DATA > Log Playback as well, paused at its start.
    await waitFor(() => expect(sent("tlog_play")).toEqual([{ path: SUMMARY.path, position: 0, playing: false }]));
    const asked = app.calls.find((c) => c.cmd === "plugin:dialog|open")?.args as { options: { filters: { extensions: string[] }[] } };
    expect(asked.options.filters[0].extensions).toEqual(["bin", "ulg", "tlog"]);
    const menu = await logMenu();
    expect(menu.getByText("ArduPlane V4.7.3 (7881f752)")).toBeInTheDocument();
    expect(menu.getByText("DataFlash log")).toBeInTheDocument();
    fireEvent.mouseDown(document.body); // the menu closed again
    expect(screen.getByRole("button", { name: /GPS\[0\]/ })).toBeInTheDocument();
    // The log panels, each in its own group; parameters not open.
    expect(
      screen
        .getAllByRole("tab")
        .map((t) => t.textContent)
        .sort(),
    ).toEqual(["Log Graph", "Log Map", "Log Messages", "Log Playback"]);
    expect(screen.queryByText("RLL_RATE_P")).not.toBeInTheDocument();
  });

  it("is a workspace screen like the others: its log panels are modules any screen offers", async () => {
    await start();
    const { REVIEW_WORKSPACE } = await import("../shell/ReviewView");
    const { screenById } = await import("../shell/screens");
    expect(screenById("logReview")).toMatchObject({ kind: "workspace", builtIn: true, template: "review" });
    const { MODULES, MODULE_ID_ALIASES } = await import("../panels/registry");
    const { mapVariants } = await import("../panels/map/mapModes");
    expect(MODULES.filter((m) => m.home === "log").map((m) => m.title)).toEqual(["Log Playback", "Log Graph", "Log Parameters", "Log Messages"]);
    expect(mapVariants.list().filter((v) => v.home === "log")).toEqual([{ value: "review", title: "Log Map", home: "log" }]);
    expect(REVIEW_WORKSPACE.panels).toBe(MODULES);
    // FLIGHT's own Log Graph was the same graph: it is this one now.
    expect(MODULE_ID_ALIASES.playbackGraph).toBe("logGraph");
  });

  it("one log for every log panel, on the top bar: a panel with none says so; LOG names it and closes it", async () => {
    await start();
    const { LogParamsPanel } = await import("./LogReview");
    const panel = render(<LogParamsPanel />);
    expect(within(panel.container).getByText("No log open.")).toBeInTheDocument();
    fireEvent.click(within(panel.container).getByRole("button", { name: "Open log…" }));
    await opened("00000004.BIN");
    expect(within(panel.container).queryByText("No log open.")).not.toBeInTheDocument();
    fireEvent.click((await logMenu()).getByText("Close log"));
    await waitFor(() => expect(within(panel.container).getByText("No log open.")).toBeInTheDocument());
    expect(screen.queryByText("00000004.BIN", { selector: ".log-chip-name" })).not.toBeInTheDocument();
  });

  it("plots on the left axis by click, the right by right-click, and asks for what it shows", async () => {
    const store = await start();
    await clickOpenLog();
    await opened("00000004.BIN");
    fireEvent.click(screen.getByRole("button", { name: /^▸ATT/ }));
    fireEvent.click(screen.getByRole("button", { name: /^Roll/ }));
    fireEvent.click(screen.getByRole("button", { name: /^▸RCOU/ }));
    fireEvent.contextMenu(screen.getByRole("button", { name: /C1/ }));
    expect(store.plotStore.get().map((p) => [p.id, p.axis])).toEqual([
      ["ATT.Roll", "left"],
      ["RCOU.C1", "right"],
    ]);
    await waitFor(() => expect(sent("review_series").at(-1)).toEqual({ ids: ["ATT.Roll", "RCOU.C1"], from: 0, to: 1321.1, columns: 900 - 116 }));
    // The legend: each field's axis, which moves it to the other.
    fireEvent.click(screen.getByRole("button", { name: "R" }));
    expect(store.plotStore.get().map((p) => p.axis)).toEqual(["left", "left"]);
    // Clicked again on its axis: off.
    fireEvent.click(screen.getByRole("button", { name: /^Roll/ }));
    expect(store.plotStore.get().map((p) => p.id)).toEqual(["RCOU.C1"]);
  });

  it("reads out every plotted field at the moment pointed at on the graph, as the Mission Graph does", async () => {
    const store = await start();
    await clickOpenLog();
    await opened("00000004.BIN");
    act(() => {
      store.togglePlot("ATT.Roll", "left");
      store.togglePlot("RCOU.C1", "right");
    });
    await waitFor(() => expect(sent("review_series").length).toBeGreaterThan(0));
    const graph = screen.getByRole("img", { name: "Log graph" });
    // jsdom has no layout: the pointer is at the graph's left edge, the log's start.
    fireEvent.pointerMove(graph, { clientX: 0 });
    const tip = await waitFor(() => document.querySelector(".graph-tip") as HTMLElement);
    expect(tip).toHaveTextContent("0:00.00 · Auto");
    expect(tip).toHaveTextContent("ATT.Roll: 1 deg");
    expect(tip).toHaveTextContent("RCOU.C1: 1 us");
    // Off the graph: no readout, and the mark goes back to the moment kept (none).
    fireEvent.pointerLeave(graph);
    expect(document.querySelector(".graph-tip")).toBeNull();
    expect(store.cursorStore.get()).toBe(null);
    // Inside a selection: each field's min, max and mean over it (all its samples, from Rust).
    act(() => store.setSelection({ from: 0, to: 100 }));
    fireEvent.pointerMove(graph, { clientX: 0 });
    await waitFor(() => expect(document.querySelector(".graph-tip")).toHaveTextContent("Selection (1:40.00)"));
    await waitFor(() => expect(document.querySelector(".graph-tip")).toHaveTextContent("min 1 · max 2 · mean 1.5"));
    expect(sent("review_fit").at(-1)).toEqual({ ids: ["ATT.Roll", "RCOU.C1"], from: 0, to: 100 });
    fireEvent.pointerLeave(graph);
    act(() => store.setSelection(null));
    // A message clicked is kept: off the graph, the mark goes back to it.
    act(() => store.showMoment(30));
    fireEvent.pointerMove(graph, { clientX: 0 });
    fireEvent.pointerLeave(graph);
    expect(store.cursorStore.get()).toBe(30);
  });

  it("lights the latest message at the moment pointed at anywhere", async () => {
    const store = await start();
    await clickOpenLog();
    await opened("00000004.BIN");
    const row = (text: string) => screen.getByText(text).closest(".log-message")!;
    act(() => store.cursorStore.set(10));
    expect(row("EKF3 IMU0 is using GPS")).toHaveClass("current");
    act(() => store.cursorStore.set(31));
    expect(row("PreArm: Bad compass")).toHaveClass("current");
    expect(row("EKF3 IMU0 is using GPS")).not.toHaveClass("current");
    // Before the first message: none.
    act(() => store.cursorStore.set(1));
    expect(document.querySelector(".log-message.current")).toBeNull();
  });

  it("changes the selection by dragging either edge; a press on an edge doesn't clear it", async () => {
    const store = await start();
    await clickOpenLog();
    await opened("00000004.BIN");
    const graph = screen.getByRole("img", { name: "Log graph" });
    // A plot 900 px wide (the graph pads 58 px each side) showing 0–900 s: 1 px a second.
    Object.assign(graph, {
      getBoundingClientRect: () => ({ left: 0, top: 0, width: 1016, height: 300, right: 1016, bottom: 300, x: 0, y: 0 }),
      setPointerCapture: () => {},
    });
    act(() => {
      store.showSpan({ from: 0, to: 900 });
      store.setSelection({ from: 100, to: 200 });
    });
    // Its right edge (x 258) dragged to 300 s.
    fireEvent.pointerMove(graph, { clientX: 259 });
    expect(graph.style.cursor).toBe("ew-resize");
    fireEvent.pointerDown(graph, { clientX: 259, button: 0 });
    fireEvent.pointerMove(graph, { clientX: 358 });
    fireEvent.pointerUp(graph, { clientX: 358 });
    expect(store.selectionStore.get()).toEqual({ from: 100, to: 300 });
    // Its left edge dragged past the right one: the stretch between them.
    fireEvent.pointerDown(graph, { clientX: 157, button: 0 });
    fireEvent.pointerMove(graph, { clientX: 458 });
    fireEvent.pointerUp(graph, { clientX: 458 });
    expect(store.selectionStore.get()).toEqual({ from: 300, to: 400 });
    // Pressed on an edge without moving: kept (a click elsewhere clears it).
    fireEvent.pointerDown(graph, { clientX: 358, button: 0 });
    fireEvent.pointerUp(graph, { clientX: 358 });
    expect(store.selectionStore.get()).toEqual({ from: 300, to: 400 });
    fireEvent.pointerMove(graph, { clientX: 700 });
    expect(graph.style.cursor).toBe("");
    fireEvent.pointerDown(graph, { clientX: 700, button: 0 });
    fireEvent.pointerUp(graph, { clientX: 700 });
    expect(store.selectionStore.get()).toBe(null);
  });

  it("fits a line to each plotted field over the selection", async () => {
    const store = await start();
    await clickOpenLog();
    await opened("00000004.BIN");
    act(() => {
      store.togglePlot("ATT.Roll", "left");
      store.setSelection({ from: 100, to: 200 });
    });
    // Floating over the graph (it keeps its size), not a strip under it.
    expect(screen.getByRole("button", { name: "Fit line" }).closest(".log-graph")).not.toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Fit line" }));
    await screen.findByText("0.9876");
    expect(sent("review_fit")).toEqual([{ ids: ["ATT.Roll"], from: 100, to: 200 }]);
    fireEvent.click(screen.getByRole("button", { name: "Zoom to selection" }));
    expect(store.viewStore.get()).toEqual({ from: 100, to: 200 });
  });

  it("names the waypoint started under the pointer, and the mission can be hidden", async () => {
    const store = await start();
    await clickOpenLog();
    await opened("00000004.BIN");
    act(() => store.cursorStore.set(60.5));
    expect(screen.getByText(/WP 2 WAYPOINT started/)).toBeInTheDocument();
    act(() => store.cursorStore.set(200));
    expect(screen.queryByText(/WP 2 WAYPOINT started/)).not.toBeInTheDocument();
    const box = screen.getByLabelText(/Waypoints \(2\)/);
    fireEvent.click(box);
    act(() => store.cursorStore.set(60.5));
    expect(screen.queryByText(/WP 2 WAYPOINT started/)).not.toBeInTheDocument();
    expect(store.missionEventNear(SUMMARY, 2.5, 1)?.seq).toBe(1);
  });

  it("shows the parameters, what changed during the log and what isn't default", async () => {
    await start();
    await clickOpenLog();
    await opened("00000004.BIN");
    const { addPanelHere } = await import("../shell/Workspace");
    act(() => addPanelHere("logReview", "logParams"));
    const row = (await screen.findByText("RLL_RATE_P")).closest("tr")!;
    expect(row).toHaveClass("not-default");
    expect(within(row).getByText(/was 0.1/)).toBeInTheDocument();
    fireEvent.click(screen.getByLabelText(/Not default or changed/));
    expect(screen.queryByText("RLL_RATE_I")).not.toBeInTheDocument();
  });

  it("filters messages by level once a .tlog gives their severities", async () => {
    const store = await start([SUMMARY.path, "C:\\logs\\flight.tlog"]);
    await clickOpenLog();
    await opened("00000004.BIN");
    // A .bin's: unknown, so info; no .tlog of this flight found.
    expect(screen.getByText(/not its text messages/)).toBeInTheDocument();
    expect(screen.getByLabelText("Info (2)")).toBeInTheDocument();
    // In the Log Messages panel (what the severities are for).
    expect(await screen.findAllByText("No .tlog of this flight found")).toHaveLength(1);
    fireEvent.click(screen.getByRole("button", { name: "Link a .tlog…" }));
    expect(await screen.findAllByText(/\(2 of 2 messages\)/)).toHaveLength(1);
    expect(sent("review_link_tlog")).toEqual([{ path: "C:\\logs\\flight.tlog" }]);
    const asked = app.calls.filter((c) => c.cmd === "plugin:dialog|open").at(-1)?.args as { options: { title: string; filters: { extensions: string[] }[] } };
    expect(asked.options.title).toMatch(/same flight/);
    expect(asked.options.filters[0].extensions).toEqual(["tlog"]);
    expect(screen.getByText("ERROR")).toHaveClass("error");
    fireEvent.click(screen.getByLabelText("Info (1)"));
    expect(screen.queryByText("EKF3 IMU0 is using GPS")).not.toBeInTheDocument();
    expect(screen.getByText("PreArm: Bad compass")).toBeInTheDocument();
    // The pointer near one shown: its text; near one filtered out: nothing.
    act(() => store.cursorStore.set(30.1));
    expect(screen.getByText(/· PreArm: Bad compass/)).toBeInTheDocument();
    act(() => store.cursorStore.set(3.5));
    expect(screen.queryByText(/· EKF3/)).not.toBeInTheDocument();
    // Pointed at: its moment marked; off the list: unmarked.
    act(() => store.cursorStore.set(null));
    fireEvent.pointerEnter(screen.getByText("PreArm: Bad compass"));
    expect(store.cursorStore.get()).toBe(30);
    // Off the row but still in the list (the space below the rows): unmarked too.
    fireEvent.pointerLeave(screen.getByText("PreArm: Bad compass").closest(".log-message")!);
    expect(store.cursorStore.get()).toBe(null);
    fireEvent.pointerEnter(screen.getByText("PreArm: Bad compass"));
    fireEvent.pointerLeave(screen.getByText("PreArm: Bad compass").closest(".log-messages-list")!);
    expect(store.cursorStore.get()).toBe(null);
    // Clicked: its moment, kept after the pointer leaves.
    fireEvent.click(screen.getByText("PreArm: Bad compass"));
    expect(store.cursorStore.get()).toBe(30);
    fireEvent.pointerLeave(screen.getByText("PreArm: Bad compass").closest(".log-messages-list")!);
    expect(store.cursorStore.get()).toBe(30);
    // Unlinked: the .bin's own again.
    fireEvent.click(screen.getAllByRole("button", { name: "Unlink" })[0]);
    expect(screen.getByLabelText("Info (2)")).toBeInTheDocument();
    expect(screen.queryByText("ERROR")).not.toBeInTheDocument();
  });

  it("offers the .tlog recorded during the .bin's flight, one click to link", async () => {
    await start([SUMMARY.path], SUMMARY, [FOUND]);
    await clickOpenLog();
    await opened("00000004.BIN");
    // In the Log Messages panel.
    const offers = await screen.findAllByRole("button", { name: "Link 2026-12-09 22-51-44.tlog" });
    expect(offers).toHaveLength(1);
    expect(screen.getAllByRole("button", { name: "Other .tlog…" })).toHaveLength(1);
    fireEvent.click(offers[0]);
    expect(await screen.findAllByText(/\(2 of 2 messages\)/)).toHaveLength(1);
    expect(sent("review_link_tlog")).toEqual([{ path: FOUND.path }]);
    expect(app.calls.filter((c) => c.cmd === "plugin:dialog|open")).toHaveLength(1);
  });

  it("keeps the log shown, its link and its values, until another log is open", async () => {
    let linked: (v: unknown) => void = () => {};
    let refused: (e: unknown) => void = () => {};
    app = await startApp({
      connected: false,
      reply: (cmd, args) => {
        if (cmd === "review_open" && args.path === SUMMARY.path) return SUMMARY;
        if (cmd === "review_open") return new Promise((_, no) => (refused = no));
        if (cmd === "review_link_tlog") return new Promise((ok) => (linked = ok));
        if (cmd === "review_find_tlogs") return [];
        if (cmd === "review_series") return (args.ids as string[]).map((id) => ({ id, time: [0, 10], value: [1, 2], samples: 2 }));
        return undefined;
      },
    });
    const store = await import("./reviewStore");
    await store.openLog(SUMMARY.path);
    store.seriesStore.set(new Map([["ATT.Roll", { id: "ATT.Roll", time: [0], value: [1], samples: 1 }]]));
    const link = store.linkTlog("C:\logs\flight.tlog");
    // Another log asked for while linking; it fails to open.
    const other = store.openLog("C:\logs\gone.BIN");
    refused("not found");
    await other;
    expect(store.docStore.get().summary?.path).toBe(SUMMARY.path);
    expect(store.seriesStore.get().size).toBe(1);
    // The link still finishes (it isn't left "Linking…").
    linked(LINKED);
    await link;
    expect(store.linkStore.get()).toMatchObject({ busy: false, path: "C:\logs\flight.tlog", matched: LINKED.matched });
    // The log opened again: the values worked out before are gone; closed: Rust told after the opens.
    await store.openLog(SUMMARY.path);
    expect(store.seriesStore.get().size).toBe(0);
    store.closeLog();
    const seqs = app
      .commands()
      .filter((c) => c.cmd === "review_open" || c.cmd === "review_close")
      .map((c) => c.args.seq as number);
    expect(seqs).toEqual([...seqs].sort((x, y) => x - y));
    expect(new Set(seqs).size).toBe(4);
  });

  it("lists the logs opened last to open again", async () => {
    const store = await start();
    await clickOpenLog();
    await opened("00000004.BIN");
    act(() => store.closeLog());
    // On every log page's start screen (Log Graph, Log Playback: LogStart.tsx).
    const again = (await screen.findAllByRole("button", { name: /^\.bin\s*00000004\.BIN/ }))[0];
    // On the top bar's LOG menu too.
    expect((await logMenu()).getByTitle(SUMMARY.path)).toBeInTheDocument();
    fireEvent.mouseDown(document.body);
    fireEvent.click(again);
    await opened("00000004.BIN");
    const opens = sent("review_open") as { path: string; seq: number }[];
    expect(opens.map((o) => o.path)).toEqual([SUMMARY.path, SUMMARY.path]);
    expect(opens[1].seq).toBeGreaterThan(opens[0].seq); // Rust goes by the number: asks may arrive out of order
    act(() => store.closeLog());
    fireEvent.click((await screen.findAllByRole("button", { name: "Forget 00000004.BIN" }))[0]);
    expect(screen.queryAllByRole("button", { name: /^\.bin\s*00000004\.BIN/ })).toEqual([]);
  });

  it("opens a PX4 .ulg: named so, listed so, no linking", async () => {
    const ulg: ReviewSummary = {
      ...SUMMARY,
      path: "C:\\logs\\09_12_44.ulg",
      format: "ulg",
      firmware: "Px4",
      banner: "PX4 V1.15.0 (1a2b3c4d)",
      texts: [{ time: 3, text: "Takeoff detected", severity: 6 }],
      mission: [],
    };
    const store = await start([ulg.path], ulg);
    await clickOpenLog();
    await opened("09_12_44.ulg");
    expect((await logMenu()).getByText("PX4 log")).toBeInTheDocument();
    fireEvent.mouseDown(document.body);
    expect(sent("review_find_tlogs")).toEqual([]);
    expect(screen.queryByRole("button", { name: /Link a \.tlog/ })).toBeNull();
    act(() => store.closeLog());
    expect((await screen.findAllByRole("button", { name: /^\.ulg\s*09_12_44\.ulg/ })).length).toBeGreaterThan(0);
  });

  it("opens a .tlog: its waypoints reached, no linking", async () => {
    const tlog: ReviewSummary = {
      ...SUMMARY,
      path: "C:\\logs\\flight.tlog",
      format: "tlog",
      texts: LINKED.texts,
      missionEvents: SUMMARY.missionEvents.map((e) => ({ ...e, reached: true })),
    };
    const store = await start([tlog.path], tlog);
    await clickOpenLog();
    await opened("flight.tlog");
    expect((await logMenu()).getByText("Telemetry log")).toBeInTheDocument();
    fireEvent.mouseDown(document.body); // the menu closed again
    act(() => store.cursorStore.set(60.5));
    expect(screen.getByText(/WP 2 WAYPOINT reached/)).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Link a .tlog…" })).not.toBeInTheDocument();
    expect(screen.getByLabelText("Error (1)")).toBeInTheDocument();
    expect(sent("review_find_tlogs")).toEqual([]);
  });

  it("keeps the view inside the log and zooms about the pointer", async () => {
    const store = await start();
    await clickOpenLog();
    await opened("00000004.BIN");
    act(() => store.showSpan({ from: -50, to: 50 }));
    expect(store.viewStore.get()).toEqual({ from: 0, to: 100 });
    act(() => store.zoomAt(50, 0.5));
    expect(store.viewStore.get()).toEqual({ from: 25, to: 75 });
    act(() => store.panBy(5000));
    expect(store.viewStore.get().to).toBe(1321.1);
    act(() => store.showSpan({ from: 10, to: 10 }));
    expect(store.viewStore.get().to - store.viewStore.get().from).toBeCloseTo(store.MIN_SPAN);
    expect(store.fmtTime(3725.25, 1)).toBe("1:02:05.3");
    expect(store.fmtTime(65.3)).toBe("1:05.3");
    expect(store.fmtTime(59.96)).toBe("1:00.0");
    expect(store.fmtTime(3599.96)).toBe("1:00:00.0");
    expect(store.fmtTime(-0.01)).toBe("0:00.0");
  });
});
