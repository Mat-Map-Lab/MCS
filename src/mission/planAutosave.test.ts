// The plan kept across restarts: restored at startup (lists already filled left alone), kept a
// moment after a change (once, not for a selection), surveys, overlays and the Antenna LOS antenna
// moved out of the settings of an older MCS, problems shown and never lost.
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { MissionItem, PlanFile, PlanRestore, PlanRow } from "../core/types";
import { type App, startApp } from "../test/harness";

type PS = typeof import("./planStore");
type PA = typeof import("./planAutosave");
type OV = typeof import("./overlays");
let ps: PS;
let pa: PA;
let ov: OV;
let app: App;

const item = (command: number, x: number, y: number, z = 100, p1 = 0): MissionItem => ({
  command,
  frame: command >= 5000 && command < 5100 ? 0 : 3,
  param1: p1,
  param2: 0,
  param3: 0,
  param4: 0,
  x,
  y,
  z,
  autocontinue: true,
});
const row = (it: MissionItem, extra: Partial<PlanRow> = {}): PlanRow => ({ ...it, ...extra });
const SURVEY = {
  id: 3,
  name: "Field",
  area: [
    [40, -87],
    [40, -86.99],
    [40.01, -86.99],
  ] as [number, number][],
  settings: {
    pattern: "lines",
    spacing: 30,
    angle: 0,
    overshoot: 0,
    margin: 0,
    start: "auto",
    skip: 0,
    sectors: 3,
    rings: "inward",
    turn: "cw",
    speed: 0,
    driftSpeed: 0,
    driftDir: 0,
    alt: 60,
    frame: 3,
    camDist: 0,
    laps: 1,
    tangentEntry: false,
    loiterTurns: false,
    turnRadius: 0,
  },
} as const;
const KEPT: PlanFile = {
  name: "Field 3",
  notes: "windy",
  home: row(item(16, 40, -87, 200), { locks: ["bearing"] }),
  mission: [row(item(16, 40.001, -87, 100), { locks: ["alt"] }), row(item(16, 40.002, -87, 60), { survey: 3 })],
  fence: [0, 1, 2].map((i) => row(item(5001, 40 + i / 1000, -87, 0, 3))),
  rally: [row(item(5100, 40.005, -87.005, 80))],
  surveys: [{ ...SURVEY, settings: { ...SURVEY.settings } }],
  overlays: [
    {
      id: 1,
      name: "Edge",
      file: "edge.kml",
      color: "#ffffff",
      visible: true,
      shapes: [
        {
          type: "line",
          name: "e",
          points: [
            [40, -87],
            [41, -87],
          ],
        },
      ],
    },
  ],
  gcs: {
    home: true,
    homeHeight: 2,
    points: [{ id: 1, name: "Ridge", lat: 40.01, lon: -87.01, height: 5, color: "#a44fd8", enabled: true }],
    criterion: "f900",
    customMhz: 2400,
    customPct: 60,
    curvature: true,
    kFactor: 4 / 3,
    cruise: null,
  },
};
/** Ground stations as a plan without any has them (mission/gcs.ts DEFAULT_GCS). */
const NO_GCS: PlanFile["gcs"] = {
  home: true,
  homeHeight: 1.524,
  points: [],
  criterion: "geometric",
  customMhz: 2400,
  customPct: 60,
  curvature: true,
  kFactor: 4 / 3,
  cruise: null,
};
/** The 3D Flight Map's Antenna LOS setting of an older MCS: an antenna typed in, a second one on. */
const OLD_LOS = {
  source: "coords",
  lat: 41.1,
  lon: -87.2,
  height: 3,
  criterion: "f2400",
  customMhz: 2400,
  customPct: 60,
  curvature: false,
  kFactor: 1.2,
  cruise: 20,
  second: true,
  lat2: 41.2,
  lon2: -87.3,
  height2: 4,
};

/** Answers for other commands, by name (reset for each test). */
let replies: Record<string, () => unknown> = {};

/** Start the UI with `plan_restore` answering `restore`; `saves` collects what is autosaved. */
async function boot(
  restore: PlanRestore | (() => PlanRestore | Promise<PlanRestore>),
  saveFails: boolean | (() => unknown) = false,
  startedWith: { path: string; file: unknown } | null = null,
) {
  app = await startApp({
    connected: false,
    reply: (cmd) => {
      if (replies[cmd]) return replies[cmd]();
      if (cmd === "plan_restore") return typeof restore === "function" ? restore() : restore;
      if (cmd === "plan_startup_file") return startedWith?.path ?? null;
      if (cmd === "plan_load_file") return startedWith?.file;
      if (cmd === "plan_autosave" && typeof saveFails === "function") return saveFails();
      if (cmd === "plan_autosave" && saveFails) throw "disk full";
      return undefined;
    },
  });
  ps = await import("./planStore");
  pa = await import("./planAutosave");
  ov = await import("./overlays");
}
const saves = () =>
  app
    .commands()
    .filter((c) => c.cmd === "plan_autosave")
    .map((c) => c.args.plan as PlanFile);
const toasts = () => [...document.querySelectorAll(".toast")].map((t) => t.textContent);

beforeEach(() => {
  replies = {};
  vi.useFakeTimers();
  localStorage.clear();
  document.body.innerHTML = "";
});
afterEach(() => vi.useRealTimers());

describe("restore", () => {
  it("puts back every list, the surveys and the overlays, as kept: not an edit", async () => {
    await boot({ plan: KEPT, problem: null });
    await pa.startPlanAutosave();
    const m = ps.planStore.get();
    expect(m.home).toMatchObject({ x: 40, locks: ["bearing"] });
    expect(m.items.map((i) => [i.locks, i.survey])).toEqual([
      [["alt"], undefined],
      [undefined, 3],
    ]);
    expect(m.surveys).toEqual(KEPT.surveys);
    expect(m.dirty).toBe(false);
    expect(ps.historyStore.get().canUndo).toBe(false);
    const fence = ps.fenceStore.get().items;
    expect(fence).toHaveLength(3);
    expect(new Set(fence.map((f) => f.poly)).size).toBe(1); // one polygon, from its vertex counts
    expect(ps.rallyStore.get().items[0]).toMatchObject({ command: 5100, z: 80 });
    expect(ov.overlayStore.get()).toEqual(KEPT.overlays);
    expect((await import("./gcs")).gcsStore.get()).toEqual(KEPT.gcs);
    // Nothing changed: nothing written.
    await vi.advanceTimersByTimeAsync(5000);
    expect(saves()).toEqual([]);
    // As it came: the file written back is the file read.
    expect((await import("./planFile")).toPlanFile()).toEqual(KEPT);
  });

  it("leaves a list that already has the vehicle's in it", async () => {
    await boot({ plan: KEPT, problem: null });
    ps.loadMission({ home: null, items: [item(16, 1, 2)] }, false, "rally");
    await pa.startPlanAutosave();
    expect(ps.rallyStore.get().items.map((i) => i.x)).toEqual([1]);
    expect(ps.planStore.get().items).toHaveLength(2);
  });

  it("says why a kept plan couldn't be opened, and leaves the old settings alone", async () => {
    localStorage.setItem("mcs.plan.surveys.v1", JSON.stringify([SURVEY]));
    await boot({ plan: null, problem: "The plan from the last run couldn't be opened: version 9; it was moved to plan.unreadable.mission" });
    await pa.startPlanAutosave();
    expect(toasts().join()).toContain("moved to plan.unreadable.mission");
    expect(ps.planStore.get().surveys).toBeUndefined();
    expect(localStorage.getItem("mcs.plan.surveys.v1")).not.toBeNull();
  });
});

describe("autosave", () => {
  it("keeps the plan a moment after a change, once for many changes", async () => {
    await boot({ plan: null, problem: null });
    await pa.startPlanAutosave();
    ps.addItem(item(16, 40, -87), true, "mission");
    ps.addItem(item(16, 40.1, -87), true, "mission");
    await vi.advanceTimersByTimeAsync(pa.SAVE_DELAY_MS - 1);
    expect(saves()).toEqual([]);
    await vi.advanceTimersByTimeAsync(1);
    expect(saves()).toHaveLength(1);
    const kept = saves()[0];
    expect(kept.mission.map((r) => r.x)).toEqual([40, 40.1]);
    expect(Object.keys(kept.mission[0])).not.toContain("uid");
    // Still "unsaved": the kept plan isn't the user's file.
    expect(ps.planStore.get().dirty).toBe(true);
  });

  it("isn't written again for a selection, and is for an overlay", async () => {
    await boot({ plan: KEPT, problem: null });
    await pa.startPlanAutosave();
    ps.select(ps.planStore.get().items[0].uid, "mission");
    await vi.advanceTimersByTimeAsync(5000);
    expect(saves()).toEqual([]);
    ov.updateOverlay(1, { visible: false });
    await vi.advanceTimersByTimeAsync(5000);
    expect(saves().map((p) => p.overlays[0].visible)).toEqual([false]);
  });

  it("says once that it couldn't keep the plan, and tries again on the next change", async () => {
    await boot({ plan: null, problem: null }, true);
    await pa.startPlanAutosave();
    for (const x of [1, 2, 3]) {
      ps.addItem(item(16, x, 0), true, "rally");
      await vi.advanceTimersByTimeAsync(pa.SAVE_DELAY_MS); // the toast stays longer than all three
    }
    expect(saves()).toHaveLength(3);
    expect(toasts().filter((t) => t?.includes("couldn't be kept"))).toHaveLength(1);
  });

  it("saves one at a time: a change made during a save is saved after it", async () => {
    const pending: (() => void)[] = [];
    await boot({ plan: null, problem: null }, () => new Promise<null>((done) => pending.push(() => done(null))));
    await pa.startPlanAutosave();
    ps.addItem(item(16, 1, 0), true, "mission");
    await vi.advanceTimersByTimeAsync(pa.SAVE_DELAY_MS);
    ps.addItem(item(16, 2, 0), true, "mission");
    await vi.advanceTimersByTimeAsync(pa.SAVE_DELAY_MS * 3);
    expect(saves()).toHaveLength(1); // the first is still being written
    pending.shift()!();
    await vi.advanceTimersByTimeAsync(0);
    expect(saves().map((p) => p.mission.length)).toEqual([1, 2]);
  });

  it("keeps an edit made while the kept plan was being read", async () => {
    let answer!: (r: PlanRestore) => void;
    await boot(() => new Promise<PlanRestore>((done) => (answer = done)));
    const started = pa.startPlanAutosave();
    await vi.advanceTimersByTimeAsync(0);
    ps.addItem(item(16, 5, 0), true, "rally");
    answer({ plan: null, problem: null });
    await started;
    expect(saves().map((p) => p.rally.length)).toEqual([1]);
  });

  it("keeps an edit made while it asks for a startup file that there isn't", async () => {
    let answer!: (path: string | null) => void;
    replies.plan_startup_file = () => new Promise<string | null>((done) => (answer = done));
    await boot({ plan: KEPT, problem: null });
    const started = pa.startPlanAutosave();
    await vi.advanceTimersByTimeAsync(0);
    ps.addItem(item(5100, 5, 0), true, "rally");
    answer(null);
    await started;
    expect(saves().map((p) => p.rally.length)).toEqual([2]);
  });
});

describe("settings of an older MCS", () => {
  it("moves the Antenna LOS antenna into the plan's ground stations, keeps it at once, and removes the setting", async () => {
    localStorage.setItem("mcs.antennaLos.v1", JSON.stringify(OLD_LOS));
    await boot({ plan: null, problem: null });
    await pa.startPlanAutosave();
    const g = (await import("./gcs")).gcsStore.get();
    // Typed in: not at home; the second one as it was.
    expect(g).toMatchObject({ home: false, criterion: "f2400", curvature: false, kFactor: 1.2, cruise: 20 });
    expect(g.points.map((p) => [p.name, p.lat, p.lon, p.height, p.enabled])).toEqual([
      ["GCS", 41.1, -87.2, 3, true],
      ["GCS 2", 41.2, -87.3, 4, true],
    ]);
    expect(saves()).toHaveLength(1);
    expect(saves()[0].gcs).toEqual(g);
    await vi.advanceTimersByTimeAsync(0);
    expect(localStorage.getItem("mcs.antennaLos.v1")).toBeNull();
  });

  it("puts the Antenna LOS antenna into a kept plan that has no ground stations, without a file of its own", async () => {
    localStorage.setItem("mcs.antennaLos.v1", JSON.stringify({ ...OLD_LOS, source: "home", second: false }));
    await boot({ plan: { ...KEPT, gcs: NO_GCS }, problem: null });
    await pa.startPlanAutosave();
    const g = (await import("./gcs")).gcsStore.get();
    // At home: home stays the station, its height the antenna's; the positions typed are kept, off.
    expect(g).toMatchObject({ home: true, homeHeight: 3 });
    expect(g.points.map((p) => p.enabled)).toEqual([false, false]);
    expect(ps.planStore.get().items).toHaveLength(2); // the kept plan's
    expect(app.commands().some((c) => c.cmd === "plan_keep_aside")).toBe(false);
    expect(saves()).toHaveLength(1);
    await vi.advanceTimersByTimeAsync(0);
    expect(localStorage.getItem("mcs.antennaLos.v1")).toBeNull();
  });

  it("are removed at once when the kept plan holds them already, so they can't come back over a later choice", async () => {
    localStorage.setItem("mcs.antennaLos.v1", JSON.stringify(OLD_LOS));
    const moved = (await import("./gcsEdit")).gcsFromOldSetting(OLD_LOS)!;
    await boot({ plan: { ...KEPT, gcs: moved }, problem: null });
    await pa.startPlanAutosave();
    expect(localStorage.getItem("mcs.antennaLos.v1")).toBeNull();
    expect(app.commands().some((c) => c.cmd === "plan_keep_aside")).toBe(false);
    expect(saves()).toHaveLength(0);
  });

  it("puts the Antenna LOS antenna in a file of its own when the kept plan has ground stations", async () => {
    localStorage.setItem("mcs.antennaLos.v1", JSON.stringify(OLD_LOS));
    replies.plan_keep_aside = () => "C:\\MCS\\plan.older.mission";
    await boot({ plan: KEPT, problem: null });
    await pa.startPlanAutosave();
    expect((await import("./gcs")).gcsStore.get()).toEqual(KEPT.gcs);
    const aside = app
      .commands()
      .filter((c) => c.cmd === "plan_keep_aside")
      .map((c) => (c.args.plan as PlanFile).gcs.points.length);
    expect(aside).toEqual([2]);
    expect(localStorage.getItem("mcs.antennaLos.v1")).toBeNull();
  });

  it("moves the surveys and overlays into the plan, keeps it at once, and removes the settings", async () => {
    localStorage.setItem("mcs.plan.surveys.v1", JSON.stringify([SURVEY, { id: "bad" }, SURVEY]));
    localStorage.setItem("mcs.map.overlays", JSON.stringify(KEPT.overlays));
    await boot({ plan: null, problem: null });
    await pa.startPlanAutosave();
    expect(ps.planStore.get().surveys).toEqual([SURVEY]);
    expect(ov.overlayStore.get()).toEqual(KEPT.overlays);
    expect(saves()).toHaveLength(1);
    expect(saves()[0]).toMatchObject({ surveys: [SURVEY], overlays: KEPT.overlays });
    await vi.advanceTimersByTimeAsync(0);
    expect(localStorage.getItem("mcs.plan.surveys.v1")).toBeNull();
    expect(localStorage.getItem("mcs.map.overlays")).toBeNull();
  });

  it("stay until the plan holding them is kept", async () => {
    localStorage.setItem("mcs.map.overlays", JSON.stringify(KEPT.overlays));
    await boot({ plan: null, problem: null }, true);
    await pa.startPlanAutosave();
    await vi.advanceTimersByTimeAsync(0);
    expect(saves()).toHaveLength(1);
    expect(localStorage.getItem("mcs.map.overlays")).not.toBeNull();
  });

  it("go to a file of their own when a kept plan is there", async () => {
    const older = [{ ...KEPT.overlays[0], id: 7, name: "old" }];
    localStorage.setItem("mcs.map.overlays", JSON.stringify(older));
    replies.plan_keep_aside = () => "C:\\MCS\\plan.older.mission";
    await boot({ plan: KEPT, problem: null });
    await pa.startPlanAutosave();
    expect(ov.overlayStore.get()[0].name).toBe("Edge");
    const aside = app
      .commands()
      .filter((c) => c.cmd === "plan_keep_aside")
      .map((c) => (c.args.plan as PlanFile).overlays);
    expect(aside).toEqual([older]);
    expect(localStorage.getItem("mcs.map.overlays")).toBeNull();
    expect(toasts().join()).toContain("plan.older.mission");
    expect(saves()).toEqual([]); // the kept plan didn't change
  });

  it("go to a file of their own when the kept plan has others of the same id", async () => {
    // The same survey id and area, other settings; the same overlay id and lines, another color.
    const survey = { ...SURVEY, settings: { ...SURVEY.settings, spacing: 45 } };
    const overlay = { ...KEPT.overlays[0], color: "#ff0000" };
    localStorage.setItem("mcs.plan.surveys.v1", JSON.stringify([survey]));
    localStorage.setItem("mcs.map.overlays", JSON.stringify([overlay]));
    replies.plan_keep_aside = () => "C:\\\\MCS\\\\plan.older.mission";
    await boot({ plan: KEPT, problem: null });
    await pa.startPlanAutosave();
    const aside = app
      .commands()
      .filter((c) => c.cmd === "plan_keep_aside")
      .map((c) => c.args.plan as PlanFile);
    expect(aside.map((p) => [p.surveys, p.overlays])).toEqual([[[survey], [overlay]]]);
    expect(localStorage.getItem("mcs.plan.surveys.v1")).toBeNull();
  });

  it("go to a file of their own when MCS starts with a .mission file, and stay if it can't be written", async () => {
    const OPENED: PlanFile = { ...KEPT, name: "Opened", surveys: [], overlays: [], mission: [row(item(16, 41, -88, 50))] };
    const started = { path: "C:\\plans\\field.mission", file: { kind: "plan", plan: OPENED } };
    for (const fails of [false, true]) {
      localStorage.setItem("mcs.plan.surveys.v1", JSON.stringify([SURVEY]));
      replies.plan_keep_aside = () => {
        if (fails) throw "disk full";
        return "C:\\MCS\\plan.older.mission";
      };
      document.body.innerHTML = "";
      await boot({ plan: null, problem: null }, false, started);
      await pa.startPlanAutosave();
      await vi.advanceTimersByTimeAsync(0);
      const aside = app
        .commands()
        .filter((c) => c.cmd === "plan_keep_aside")
        .map((c) => (c.args.plan as PlanFile).surveys);
      expect(aside, `fails ${fails}`).toEqual([[SURVEY]]);
      // The opened file is kept for the next run, either way.
      expect(saves().map((p) => p.name)).toEqual(["Opened"]);
      expect(localStorage.getItem("mcs.plan.surveys.v1") === null, `fails ${fails}`).toBe(!fails);
      expect(toasts().join()).toContain(fails ? "stay in the settings" : "plan.older.mission");
    }
  });

  it("stay when an edit takes them out of the plan before it is kept", async () => {
    let fail = true;
    localStorage.setItem("mcs.map.overlays", JSON.stringify(KEPT.overlays));
    await boot({ plan: null, problem: null }, () => {
      if (fail) throw "disk full";
      return null;
    });
    await pa.startPlanAutosave();
    await vi.advanceTimersByTimeAsync(0);
    // The save holding them failed; the overlay is removed, and that plan is kept.
    fail = false;
    ov.overlayStore.set([]);
    await vi.advanceTimersByTimeAsync(pa.SAVE_DELAY_MS);
    expect(saves().map((p) => p.overlays.length)).toEqual([1, 0]);
    expect(localStorage.getItem("mcs.map.overlays")).not.toBeNull();
  });
});

describe("started with a .mission file", () => {
  const OPENED: PlanFile = { ...KEPT, name: "Opened", fence: [], rally: [], surveys: [], overlays: [], mission: [row(item(16, 41, -88, 50))] };

  it("opens it over the kept plan, on PLAN, and keeps it for the next run", async () => {
    await boot({ plan: KEPT, problem: null }, false, { path: "C:\\plans\\field.mission", file: { kind: "plan", plan: OPENED } });
    await pa.startPlanAutosave();
    expect(ps.planStore.get().items.map((i) => i.x)).toEqual([41]);
    expect(ps.fenceStore.get().items).toEqual([]);
    expect((await import("./planFile")).planFileStore.get()).toBe("C:\\plans\\field.mission");
    expect((await import("../shell/navigation")).screenStore.get()).toBe("plan");
    expect(ps.historyStore.get().canUndo).toBe(true); // the kept plan is one undo away
    expect(saves().map((p) => p.name)).toEqual(["Opened"]);
  });

  it("says so when it can't be opened, and keeps the plan as it was", async () => {
    await boot({ plan: KEPT, problem: null }, false, { path: "C:\\x.mission", file: { kind: "waypoints", mission: { home: null, items: [] } } });
    await pa.startPlanAutosave();
    expect(ps.planStore.get().items).toHaveLength(2);
    expect(toasts().join()).toContain("x.mission couldn't be opened");
  });
});
