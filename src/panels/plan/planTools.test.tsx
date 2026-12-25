// The plan tools shared by the 2D map and the 3D view (planTools.tsx, PlanMenu.tsx): what a click
// with each does, and that both maps offer the same ones.
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it } from "vitest";
import { startApp } from "../../test/harness";
import type { PlanTools } from "./planTools";

let ps: typeof import("../../mission/planStore");
let ss: typeof import("../../mission/surveyStore");
let pt: typeof import("./planTools");
let pm: typeof import("./PlanMenu");
let tools: PlanTools;

beforeEach(async () => {
  await startApp({ connected: false });
  ps = await import("../../mission/planStore");
  ss = await import("../../mission/surveyStore");
  pt = await import("./planTools");
  pm = await import("./PlanMenu");
});

function Map({ threeD = false, active = true }: { threeD?: boolean; active?: boolean }) {
  tools = pt.usePlanTools({ current: document.body }, active);
  return <pt.PlanToolbar tools={tools} threeD={threeD} />;
}
const pick = (name: string) => fireEvent.click(screen.getByRole("button", { name }));
const click = (lat: number, lon: number, atEnd = true) => act(() => void tools.click(lat, lon, () => null, atEnd));

describe("plan tools", () => {
  it("are the same on the 2D map and in the 3D view", () => {
    const names = (threeD: boolean) => {
      render(<Map threeD={threeD} />);
      const all = screen.getAllByRole("button").map((b) => b.getAttribute("aria-label"));
      cleanup();
      return all;
    };
    const flat = names(false);
    expect(flat).toEqual(expect.arrayContaining(["Home", "Waypoint", "Return", "Box", "Lasso"]));
    expect(names(true)).toEqual(flat);
  });

  it("Home: a click puts the plan's home there, again moves it, and undo takes it back", () => {
    render(<Map />);
    act(() => ps.setPlanMode("fence"));
    pick("Home");
    expect(ps.planModeStore.get()).toBe("mission"); // its list is shown
    click(41.8, -87.6);
    expect(ps.planStore.get().home).toMatchObject({ x: 41.8, y: -87.6 });
    click(41.9, -87.7);
    expect(ps.planStore.get().home).toMatchObject({ x: 41.9, y: -87.7 });
    expect(ps.planStore.get().items).toHaveLength(0);
    act(() => ps.undo());
    expect(ps.planStore.get().home).toMatchObject({ x: 41.8, y: -87.6 });
    // Put down: a click adds nothing.
    pick("Home");
    click(41, -87);
    expect(ps.planStore.get().home).toMatchObject({ x: 41.8, y: -87.6 });
  });

  it("Waypoint: at the end (2D) or after the selected one (3D)", () => {
    render(<Map />);
    act(() => tools.pickAddTool("waypoint"));
    click(1, 1);
    click(2, 2);
    act(() => ps.select(ps.planStore.get().items[0].uid, "mission"));
    click(3, 3, false);
    expect(ps.planStore.get().items.map((i) => i.x)).toEqual([1, 3, 2]);
  });

  it("RWY: the threshold, then the far end; Esc or another tool drops a half-drawn one", async () => {
    const rw = await import("../../mission/runways");
    render(<Map />);
    pick("RWY");
    expect(ps.planModeStore.get()).toBe("runway");
    click(40, -87);
    expect(screen.getByText("Click the runway's far end")).toBeTruthy();
    fireEvent.keyDown(window, { key: "Escape" });
    expect(screen.queryByText("Click the runway's far end")).toBeNull();
    click(40, -87);
    pick("Waypoint");
    expect(rw.runwayDrawingStore.get()).toBeNull();
    pick("RWY");
    click(40, -87);
    click(40, -86.99);
    expect(rw.getRunways()).toMatchObject([{ lat: 40, lon: -87, endLat: 40, endLon: -86.99 }]);
    click(40.01, -87); // the tool was put down: no second runway is started
    expect(rw.runwayDrawingStore.get()).toBeNull();
  });

  it("a waypoint's menu holds it on the approach, and lets it go", async () => {
    const rw = await import("../../mission/runways");
    rw.runwayClick(40, -87);
    rw.runwayClick(40, -86.99);
    act(() => {
      ps.setPlanMode("mission");
      ps.addItem(ps.newWaypoint(40.001, -87.02), true, "mission");
    });
    const held = () => ps.planStore.get().items[0].runway;
    const menu = () =>
      render(
        <>
          <Map />
          <pm.PlanMenu menu={{ x: 0, y: 0, lat: 40, lon: -87, index: 0, kind: "mission" }} tools={tools} container={document.body} onClose={() => {}} />
        </>,
      );
    render(<Map />);
    cleanup();
    menu();
    fireEvent.click(screen.getByRole("menuitemcheckbox", { name: /Hold on RWY 09\/27's approach/ }));
    expect(held()).toBe(1);
    cleanup();
    menu();
    fireEvent.click(screen.getByRole("menuitemcheckbox", { name: /Hold on RWY 09\/27's approach/, checked: true }));
    expect(held()).toBeUndefined();
  });

  it("a fence polygon takes the clicks until Esc; another tool picked ends it", () => {
    render(<Map />);
    pick("Inclusion");
    click(1, 1);
    click(1, 2);
    expect(screen.getByText(/2 corners \(needs 3\+\)/)).toBeTruthy();
    click(2, 2);
    expect(new Set(ps.fenceStore.get().items.map((i) => i.poly)).size).toBe(1);
    fireEvent.keyDown(window, { key: "Escape" });
    expect(tools.drawing).toBeNull();
    click(5, 5);
    expect(new Set(ps.fenceStore.get().items.map((i) => i.poly)).size).toBe(2);
    pick("Waypoint");
    expect(tools.drawing).toBeNull();
  });

  it("the count and Finish are beside the column, not among its tools; Finish ends the drawing", () => {
    render(<Map />);
    for (const [name, text] of [
      ["Inclusion", /1 corner/],
      ["Survey line", /1 point/],
    ] as const) {
      const before = document.querySelectorAll(".tool-group button").length;
      pick(name);
      click(1, 1);
      expect(screen.getByText(text).className).toBe("tool-context");
      expect(document.querySelectorAll(".tool-group button")).toHaveLength(before);
      const finish = screen.getByRole("button", { name: "Finish" });
      expect(finish.closest(".tool-group")).toBeNull();
      fireEvent.click(finish);
      expect(document.querySelector(".tool-context")).toBeNull();
    }
  });

  it("Box and Lasso replace the add tool while up, and Esc puts them down", () => {
    render(<Map />);
    act(() => tools.pickAddTool("waypoint"));
    pick("Lasso");
    expect(screen.getByRole("button", { name: "Waypoint" }).getAttribute("aria-pressed")).toBe("false");
    fireEvent.keyDown(window, { key: "Escape" });
    expect(tools.areaTool).toBeNull();
    expect(screen.getByRole("button", { name: "Waypoint" }).getAttribute("aria-pressed")).toBe("true");
  });

  it("the survey tools are a group of their own", () => {
    render(<Map />);
    const names = (g: string) => [...screen.getByRole("group", { name: g }).querySelectorAll("button")].map((b) => b.getAttribute("aria-label"));
    expect(names("Add")).toEqual(["Home", "Waypoint", "Rally point", "GCS", "RWY"]);
    expect(names("Survey")).toEqual(["Survey polygon", "Survey circle", "Survey line"]);
  });

  it("Survey circle: a click places one, a click on an area selects it", () => {
    render(<Map />);
    pick("Survey circle");
    click(1, 1);
    click(2, 2);
    const [a, b] = ss.getSurveys();
    expect([a.circle, b.circle]).toMatchObject([
      { lat: 1, lon: 1 },
      { lat: 2, lon: 2 },
    ]);
    act(() => void tools.click(1, 1, () => a.id, true));
    expect(ss.getSurveys()).toHaveLength(2);
    expect(ss.surveySelStore.get()).toBe(a.id);
  });

  it("Survey line: counts points until Esc; the polygon tool ends it", () => {
    render(<Map />);
    pick("Survey line");
    expect(ps.planModeStore.get()).toBe("survey");
    click(1, 1);
    expect(screen.getByText(/1 point \(needs 2\+\)/)).toBeTruthy();
    click(1, 1.01);
    expect(ss.getSurveys().map((v) => v.line?.points)).toEqual([
      [
        [1, 1],
        [1, 1.01],
      ],
    ]);
    fireEvent.keyDown(window, { key: "Escape" });
    expect(ss.surveyDrawingStore.get()).toBeNull();
    click(2, 2);
    expect(ss.getSurveys()).toHaveLength(2);
    pick("Survey polygon");
    expect(ss.surveyDrawingStore.get()).toBeNull();
  });

  it("a map that doesn't edit leaves a survey area being drawn elsewhere alone", () => {
    act(() => ss.surveyDrawingStore.set(ss.newSurvey([[1, 1]])));
    const drawn = ss.surveyDrawingStore.get();
    render(<Map active={false} />);
    fireEvent.keyDown(window, { key: "Escape" });
    expect(ss.surveyDrawingStore.get()).toBe(drawn);
  });
});

describe("selectLeg, planPoints", () => {
  it("selects a leg's two waypoints; not home", () => {
    act(() => {
      ps.setHome(1, 1);
      for (const x of [2, 3]) ps.addItem(ps.newWaypoint(x, x), true, "mission");
    });
    const [a, b] = ps.planStore.get().items.map((i) => i.uid);
    act(() => pt.selectLeg(1, false));
    expect(ps.selectedUids(ps.planStore.get()).sort()).toEqual([a, b].sort());
    act(() => pt.selectLeg(0, false));
    expect(ps.selectedUids(ps.planStore.get())).toEqual([a]);
  });

  it("Fit sees home, the fence and rally points", () => {
    expect(pt.planPoints()).toEqual([]);
    act(() => {
      ps.setHome(1, 2);
      ps.addItem(ps.newRallyPoint(5, 6), true, "rally");
      ps.setReturnPoint(7, 8);
    });
    expect(pt.planPoints()).toEqual(
      expect.arrayContaining([
        [2, 1],
        [6, 5],
        [8, 7],
      ]),
    );
    // In 3D the mission and rally points are drawn at their altitudes: not from here.
    expect(pt.planPoints(true)).toEqual([[8, 7]]);
  });
});

describe("the right-click menu", () => {
  it("adds where it was opened, and closes", () => {
    let open = true;
    function Menu() {
      tools = pt.usePlanTools({ current: document.body });
      return <pm.PlanMenu menu={{ x: 0, y: 0, lat: 4, lon: 5, index: null, kind: null }} tools={tools} container={null} onClose={() => (open = false)} />;
    }
    render(<Menu />);
    fireEvent.click(screen.getByText("Set home here"));
    expect(ps.planStore.get().home).toMatchObject({ x: 4, y: 5 });
    expect(open).toBe(false);
  });

  it("a survey line's point: not deleted from the last two", () => {
    act(
      () =>
        void ss.newLineSurvey([
          [1, 1],
          [1, 1.01],
          [1, 1.02],
        ]),
    );
    const v = ss.getSurveys()[0];
    function Menu() {
      tools = pt.usePlanTools({ current: document.body });
      const at = { x: 0, y: 0, lat: 1, lon: 1, index: null, kind: null, corner: { survey: v.id, i: 0 } };
      return <pm.PlanMenu menu={at} tools={tools} container={null} onClose={() => {}} />;
    }
    render(<Menu />);
    expect(screen.getByText(/point 1$/)).toBeTruthy();
    fireEvent.click(screen.getByText("Delete this point"));
    expect(ss.getSurvey(v.id)?.line?.points).toHaveLength(2);
    cleanup();
    render(<Menu />);
    expect(screen.getByText("Delete this point").closest("button")?.disabled).toBe(true);
  });
});
