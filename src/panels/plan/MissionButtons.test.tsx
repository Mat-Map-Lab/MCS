// Component test: the Mission panel's file buttons (PLAN and the DATA Mission tab share them).
// Load takes a .mission file (the whole plan, undoable) or a .waypoints file; Save writes the
// whole plan to the plan's file, asking for one only the first time; Save as always asks; Export
// writes Mission Planner's files (one list, or the set of three).
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import type { MissionItem, PlanFile } from "../../core/types";
import { type App, startApp, vehicle } from "../../test/harness";
import { DEFAULT_GCS } from "../../mission/gcs";

let app: App;
let ps: typeof import("../../mission/planStore");
let pf: typeof import("../../mission/planFile");
let ov: typeof import("../../mission/overlays");
/** What the open / save dialogs answer next (a path, or null: cancelled). */
let picked: string | null = null;
/** What plan_load_file answers. */
let loaded: unknown = null;
/** Files that exist (plan_files_existing), and the answer to a Yes / No question. */
let existing: string[] = [];
let answer = "No";
/** plan_save_file waits for this when set. */
let saveGate: Promise<null> | null = null;

const wp = (command: number, x: number, z = 100): MissionItem => ({
  command,
  frame: 3,
  param1: command === 5001 ? 3 : 0,
  param2: 0,
  param3: 0,
  param4: 0,
  x,
  y: -87,
  z,
  autocontinue: true,
});
const FILE: PlanFile = {
  name: "Field",
  notes: "",
  home: { ...wp(16, 40, 200), frame: 0 },
  mission: [{ ...wp(16, 40.1), locks: ["alt"] }],
  fence: [0, 1, 2].map((i) => ({ ...wp(5001, 40 + i / 100, 0), frame: 0 })),
  rally: [wp(5100, 40.2, 80)],
  surveys: [],
  overlays: [{ id: 1, name: "Edge", file: "edge.kml", color: "#fff", visible: true, shapes: [] }],
  gcs: DEFAULT_GCS,
};

beforeEach(async () => {
  localStorage.clear();
  picked = null;
  loaded = null;
  existing = [];
  answer = "No";
  saveGate = null;
  app = await startApp({
    connected: false,
    reply: (cmd) => {
      if (cmd === "plugin:dialog|open" || cmd === "plugin:dialog|save") return picked;
      if (cmd === "plan_load_file") return loaded;
      if (cmd === "plan_export") return [];
      if (cmd === "plan_files_existing") return existing;
      if (cmd === "plugin:dialog|message") return answer;
      if (cmd === "plan_save_file" && saveGate) return saveGate;
      return undefined;
    },
  });
  ps = await import("../../mission/planStore");
  pf = await import("../../mission/planFile");
  ov = await import("../../mission/overlays");
  const { catalogStore } = await import("../../mission/catalog");
  const cmd = (id: number, kind: "mission" | "fence" | "rally") => ({
    id,
    name: `C${id}`,
    description: "",
    kind,
    vehicles: 0xffff,
    hasLocation: true,
    hasAlt: true,
    params: [],
  });
  catalogStore.set({ fields: [], commands: [cmd(16, "mission"), cmd(5001, "fence"), cmd(5100, "rally")] });
  const { MissionButtons } = await import("./MissionButtons");
  render(<MissionButtons compact show="file" />);
});
afterEach(cleanup);

const sent = (cmd: string) =>
  app
    .commands()
    .filter((c) => c.cmd === cmd)
    .map((c) => c.args);
const dialogs = () => app.calls.filter((c) => c.cmd.startsWith("plugin:dialog|")).map((c) => c.cmd);
const click = async (name: string | RegExp) => {
  fireEvent.click(screen.getByRole("button", { name }));
  await new Promise((r) => setTimeout(r, 0));
};

describe("Write and Write Fast", () => {
  it("send the same list, one item at a time or several ahead", async () => {
    cleanup();
    app = await startApp({ reply: () => undefined });
    await app.sendTelemetry(vehicle());
    ps = await import("../../mission/planStore");
    ps.addItem(wp(16, 1), true, "mission");
    const { MissionButtons } = await import("./MissionButtons");
    render(<MissionButtons compact show="vehicle" />);
    await waitFor(() => expect(screen.getByRole("button", { name: /Write$/ })).toHaveProperty("disabled", false));
    await click(/Write$/);
    await waitFor(() => expect(sent("mission_upload")).toHaveLength(1));
    await waitFor(() => expect(screen.getByRole("button", { name: /Write Fast/ })).toHaveProperty("disabled", false));
    await click(/Write Fast/);
    await waitFor(() => expect(sent("mission_upload")).toHaveLength(2));
    const [plain, fast] = sent("mission_upload");
    expect([plain.fast, fast.fast]).toEqual([false, true]);
    expect(fast.mission).toEqual(plain.mission);
    expect((fast.mission as { items: unknown[] }).items).toHaveLength(1);
  });
});

describe("Load", () => {
  it("a .mission file replaces the whole plan and becomes the plan's file; undo takes a list back", async () => {
    ps.addItem(wp(16, 1), true, "mission");
    picked = "C:\\plans\\field.mission";
    loaded = { kind: "plan", plan: FILE };
    await click("Load");
    await waitFor(() => expect(ps.planStore.get().items.map((i) => i.x)).toEqual([40.1]));
    expect(ps.planStore.get().items[0].locks).toEqual(["alt"]);
    expect(ps.fenceStore.get().items).toHaveLength(3);
    expect(ps.rallyStore.get().items).toHaveLength(1);
    expect(ov.overlayStore.get().map((o) => o.name)).toEqual(["Edge"]);
    expect(pf.planFileStore.get()).toBe("C:\\plans\\field.mission");
    expect(ps.planStore.get().dirty).toBe(false);
    ps.undo("mission");
    expect(ps.planStore.get().items.map((i) => i.x)).toEqual([1]);
  });

  it("a .waypoints file loads its lists and leaves the plan's file alone", async () => {
    pf.planFileStore.set("C:\\plans\\field.mission");
    picked = "C:\\plans\\fence.waypoints";
    loaded = { kind: "waypoints", mission: { home: null, items: FILE.fence } };
    await click("Load");
    await waitFor(() => expect(ps.fenceStore.get().items).toHaveLength(3));
    expect(pf.planFileStore.get()).toBe("C:\\plans\\field.mission");
  });
});

describe("QGroundControl", () => {
  it("a .plan file replaces the plan, says what didn't come over, and Save asks for a .mission file", async () => {
    pf.planFileStore.set("C:\\plans\\old.mission");
    picked = "C:\\plans\\qgc.plan";
    loaded = { kind: "qgc", plan: FILE, warnings: ["The survey (item 2) came in as the 12 waypoints and commands QGroundControl made for it."] };
    await click("Load");
    await waitFor(() => expect(ps.rallyStore.get().items).toHaveLength(1));
    expect(pf.planFileStore.get()).toBeNull();
    expect(document.querySelector(".toast")?.textContent).toContain("survey (item 2)");
  });

  it("exports a .plan file for the planning family, and shows what it couldn't hold", async () => {
    ps.addItem(wp(16, 1), true, "mission");
    picked = "C:\\plans\\out.plan";
    await click("Export ▾");
    await click(/QGroundControl plan/);
    await waitFor(() => expect(sent("plan_export")).toHaveLength(1));
    expect(sent("plan_export")[0]).toMatchObject({ path: "C:\\plans\\out.plan", format: "qgc", vehicle: { family: "plane", px4: false } });
  });

  it("exports a .kml file", async () => {
    picked = "C:\\plans\\out.kml";
    await click("Export ▾");
    await click(/Google Earth/);
    await waitFor(() => expect(sent("plan_export")).toHaveLength(1));
    expect(sent("plan_export")[0].format).toBe("kml");
  });
});

describe("flight logs", () => {
  it("load the lists in them, and say what to know", async () => {
    picked = "C:\\logs\\00000012.BIN";
    loaded = {
      kind: "log",
      mission: { home: FILE.home, items: FILE.mission },
      warnings: ["This log's CMD messages have no frame or parameters (older firmware)."],
    };
    await click("Load");
    await waitFor(() => expect(ps.planStore.get().items).toHaveLength(1));
    expect(document.querySelector(".toast")?.textContent).toContain("older firmware");
    expect(pf.planFileStore.get()).toBeNull();
  });
});

describe("Save", () => {
  it("asks for a file the first time, then writes there without asking; every list is saved", async () => {
    ps.addItem(wp(16, 1), true, "mission");
    ps.addItem(wp(5100, 2), true, "rally");
    picked = "C:\\plans\\new.mission";
    await click("Save");
    await waitFor(() => expect(sent("plan_save_file")).toHaveLength(1));
    expect(dialogs()).toEqual(["plugin:dialog|save"]);
    expect(sent("plan_save_file")[0].path).toBe("C:\\plans\\new.mission");
    expect((sent("plan_save_file")[0].plan as PlanFile).rally.map((r) => r.x)).toEqual([2]);
    expect([ps.planStore.get().dirty, ps.rallyStore.get().dirty]).toEqual([false, false]);
    ps.addItem(wp(16, 3), true, "mission");
    await click("Save");
    await waitFor(() => expect(sent("plan_save_file")).toHaveLength(2));
    expect(dialogs()).toHaveLength(1);
    expect(sent("plan_save_file")[1].path).toBe("C:\\plans\\new.mission");
  });

  it("Save as always asks, and the new file is the plan's file; cancelling writes nothing", async () => {
    pf.planFileStore.set("C:\\plans\\a.mission");
    await click("Save as");
    await waitFor(() => expect(dialogs()).toHaveLength(1));
    expect(sent("plan_save_file")).toEqual([]);
    picked = "C:\\plans\\b.mission";
    await click("Save as");
    await waitFor(() => expect(sent("plan_save_file")).toHaveLength(1));
    expect(pf.planFileStore.get()).toBe("C:\\plans\\b.mission");
  });
});

describe("Save while another plan opens", () => {
  it("leaves the newly opened plan linked to its own file", async () => {
    let finish!: () => void;
    saveGate = new Promise<null>((done) => (finish = () => done(null)));
    ps.addItem(wp(5100, 1), true, "rally");
    const saving = pf.savePlan("C:\\plans\\a.mission");
    pf.openPlan(FILE, "C:\\plans\\b.mission");
    ps.addItem(wp(5100, 2), true, "rally");
    finish();
    await saving;
    expect(pf.planFileStore.get()).toBe("C:\\plans\\b.mission");
    expect(ps.rallyStore.get().dirty).toBe(true);
  });

  it("leaves a list edited while it is written unsaved, and marks the others saved", async () => {
    let finish!: () => void;
    saveGate = new Promise<null>((done) => (finish = () => done(null)));
    ps.addItem(wp(16, 1), true, "mission");
    ps.addItem(wp(5100, 1), true, "rally");
    const saving = pf.savePlan("C:\\plans\\a.mission");
    ps.select(ps.planStore.get().items[0].uid, "mission"); // a selection isn't an edit
    ps.addItem(wp(5100, 2), true, "rally");
    finish();
    await saving;
    expect([ps.planStore.get().dirty, ps.rallyStore.get().dirty]).toEqual([false, true]);
  });

  it("writes one save at a time, in order, each with the plan as it was when asked", async () => {
    let finish!: () => void;
    saveGate = new Promise<null>((done) => (finish = () => done(null)));
    ps.addItem(wp(5100, 1), true, "rally");
    const first = pf.savePlan("C:\\plans\\a.mission");
    ps.addItem(wp(5100, 2), true, "rally");
    const second = pf.savePlan("C:\\plans\\a.mission");
    pf.openPlan(FILE, "C:\\plans\\b.mission"); // while the second waits: not written to a.mission
    await new Promise((r) => setTimeout(r, 0));
    expect(sent("plan_save_file")).toHaveLength(1); // the second waits for the first
    saveGate = null;
    finish();
    await Promise.all([first, second]);
    expect(sent("plan_save_file").map((a) => (a.plan as PlanFile).rally.length)).toEqual([1, 2]);
  });
});

describe("opening a plan file", () => {
  it("is one undo step for the lists, the overlays and the name", async () => {
    ov.overlayStore.set([]);
    ps.addItem(wp(16, 1), true, "mission");
    pf.openPlan(FILE, "C:\\plans\\b.mission");
    expect(ov.overlayStore.get()).toEqual(FILE.overlays);
    expect(pf.toPlanFile().name).toBe("Field");
    ps.undo("mission");
    expect(ps.planStore.get().items.map((i) => i.x)).toEqual([1]);
    expect(ov.overlayStore.get()).toEqual([]);
    expect(pf.toPlanFile().name).toBe("");
    ps.redo("mission");
    expect(ov.overlayStore.get()).toEqual(FILE.overlays);
    expect(pf.toPlanFile().name).toBe("Field");
  });
});

describe("Export", () => {
  it("writes the Mission Planner set: three files with one name", async () => {
    ps.addItem(wp(16, 1), true, "mission");
    picked = "C:\\plans\\field.waypoints";
    await click("Export ▾");
    await click(/Mission Planner set/);
    await waitFor(() => expect(sent("mission_save_file")).toHaveLength(3));
    expect(sent("mission_save_file").map((a) => a.path)).toEqual(["C:\\plans\\field.waypoints", "C:\\plans\\field.fence", "C:\\plans\\field.rally"]);
    expect(screen.queryByText(/Mission Planner set/)).toBeNull(); // the menu closed
  });

  it("asks before replacing the set's other files, and stops on No", async () => {
    picked = "C:\\plans\\field.waypoints";
    existing = ["C:\\plans\\field.fence"];
    await click("Export ▾");
    await click(/Mission Planner set/);
    await waitFor(() => expect(dialogs()).toContain("plugin:dialog|message"));
    expect(sent("plan_files_existing")[0].paths).toEqual(["C:\\plans\\field.fence", "C:\\plans\\field.rally"]);
    await new Promise((r) => setTimeout(r, 10));
    expect(sent("mission_save_file")).toEqual([]);
    answer = "Yes";
    await click("Export ▾");
    await click(/Mission Planner set/);
    await waitFor(() => expect(sent("mission_save_file")).toHaveLength(3));
  });

  it("writes one list as a .waypoints file", async () => {
    ps.addItem(wp(16, 1), true, "mission");
    picked = "C:\\plans\\only.waypoints";
    await click("Export ▾");
    await click(/This list/);
    await waitFor(() => expect(sent("mission_save_file")).toHaveLength(1));
    expect(sent("mission_save_file")[0].path).toBe("C:\\plans\\only.waypoints");
    expect(ps.planStore.get().dirty).toBe(false);
  });
});

describe("set names", () => {
  it("come from any plan or waypoint file name", () => {
    expect(pf.setPaths("C:\\p\\a.mission")).toEqual({ mission: "C:\\p\\a.waypoints", fence: "C:\\p\\a.fence", rally: "C:\\p\\a.rally" });
    expect(pf.setPaths("a.TXT").fence).toBe("a.fence");
    expect(pf.setPaths("a.b").mission).toBe("a.b.waypoints");
  });
});

describe("Read", () => {
  let vehicleHome: MissionItem;
  /** A mission with a survey and a home, a Plane connected, and what it answers a read with. */
  async function planned() {
    cleanup();
    let onVehicle: MissionItem[] = [];
    vehicleHome = { ...wp(16, 41, 200), frame: 0 };
    app = await startApp({ reply: (cmd) => (cmd === "mission_download" ? { home: vehicleHome, items: onVehicle } : undefined) });
    ps = await import("../../mission/planStore");
    const ss = await import("../../mission/surveyStore");
    const { catalogStore } = await import("../../mission/catalog");
    catalogStore.set({
      fields: [],
      commands: [{ id: 16, name: "WAYPOINT", description: "", kind: "mission", vehicles: 0xffff, hasLocation: true, hasAlt: true, params: [] }],
    });
    const { MissionButtons } = await import("./MissionButtons");
    render(<MissionButtons compact show="vehicle" />);
    await app.sendTelemetry(vehicle());
    ps.setHome(41, -87, 200);
    ps.addItem(wp(16, 40), true, "mission");
    const id = ss.newSurvey([
      [40, -87],
      [40, -86.998],
      [40.002, -86.998],
      [40.002, -87],
    ]);
    ss.updateSurvey(id, { settings: { spacing: 50, alt: 60 } });
    onVehicle = ps.toMission("mission").items;
    expect(onVehicle.length).toBeGreaterThan(3);
    await waitFor(() => expect((screen.getByRole("button", { name: /Read/ }) as HTMLButtonElement).disabled).toBe(false));
    return (items: MissionItem[]) => (onVehicle = items);
  }

  it("keeps the plan, its surveys and undo, when the vehicle holds the same mission, and says so", async () => {
    const setVehicle = await planned();
    // As ArduPilot sends items back: not every value is the one it was sent.
    setVehicle(ps.toMission("mission").items.map((it) => ({ ...it, autocontinue: false })));
    const before = ps.planStore.get();
    await click(/Read/);
    await waitFor(() => expect(document.querySelector(".toast.info")?.textContent).toBe("The mission on the vehicle is identical: no changes. Home matches."));
    expect(ps.planStore.get().items).toBe(before.items);
    expect(ps.planStore.get().surveys).toBe(before.surveys);
    expect(ps.planStore.get().dirty).toBe(false);
    // The maps compare the two lists too (listLayers.ts): they must not say the plan differs.
    const { vehicleMissionStore } = await import("../../mission/vehicleMission");
    const { listDraw } = await import("../map/listLayers");
    const both = { vehicle: true, plan: true };
    expect(listDraw("plan", both, vehicleMissionStore.get()!.mission.items, ps.planStore.get().items, "ArduPlane").same).toBe(true);
  });

  it("tells the vehicle's home apart from an identical mission, and leaves the plan's", async () => {
    await planned();
    const { messagesStore } = await import("../../core/telemetry");
    const before = ps.planStore.get();
    const says = async (home: Partial<MissionItem>, severity: string, text: string) => {
      vehicleHome = { ...wp(16, 41, 200), frame: 0, ...home };
      document.querySelectorAll(".toast").forEach((el) => el.remove());
      await click(/Read/);
      await waitFor(() => expect(document.querySelector(`.toast.${severity}`)?.textContent).toBe(text));
      expect(ps.planStore.get().home).toBe(before.home);
      expect(ps.planStore.get().items).toBe(before.items);
    };
    const same = "The mission on the vehicle is identical";
    await says({ x: 41.00005, z: 204 }, "info", `${same}: no changes. Home matches.`); // 6 m, 4 m: GPS drift
    await says({ x: 41.002, z: 215 }, "warn", `${same}, but the vehicle's home is 222 m from the plan's and 15 m higher.`);
    await says({ z: 192 }, "warn", `${same}, but the vehicle's home is 0 m from the plan's and 8 m lower.`);
    await says({ x: 0, y: 0, z: 0 }, "warn", `${same}. The vehicle has no home yet.`); // no GPS fix yet
    // The Messages tab is not for this.
    expect(messagesStore.get().some((m) => m.text.includes("identical"))).toBe(false);
  });

  it("keeps the plan's home when a different mission comes from a vehicle with none", async () => {
    const setVehicle = await planned();
    const home = ps.planStore.get().home;
    setVehicle([wp(16, 42)]);
    vehicleHome = { ...wp(16, 0, 0), y: 0, frame: 0 };
    await click(/Read/);
    await waitFor(() => expect(ps.planStore.get().items.map((i) => i.x)).toEqual([42]));
    expect(ps.planStore.get().home).toMatchObject({ x: home!.x, y: home!.y, z: home!.z });
    expect(document.querySelector(".toast.warn")?.textContent).toBe("The vehicle has no home yet: the plan keeps its own.");
    vehicleHome = { ...wp(16, 41.5, 90), frame: 0 }; // it has one now
    setVehicle([wp(16, 43)]);
    await click(/Read/);
    await waitFor(() => expect(ps.planStore.get().home?.x).toBe(41.5));
  });

  it("replaces the plan when anything differs; undo brings the survey back", async () => {
    const setVehicle = await planned();
    const items = ps.toMission("mission").items;
    setVehicle(items.map((it, i) => (i === 2 ? { ...it, z: it.z + 1 } : it)));
    await click(/Read/);
    await waitFor(() => expect(ps.planStore.get().surveys).toBeUndefined());
    expect(document.querySelector(".toast")).toBeNull();
    expect(ps.planStore.get().items[2].z).toBe(items[2].z + 1);
    ps.undo("mission");
    expect(ps.planStore.get().surveys).toHaveLength(1);
  });
});
