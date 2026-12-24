// Component test: the Mission panel's Survey mode. The editor's settings change the survey's
// waypoints in the mission in place; the pattern decides which settings show. (The panel reads the
// mission throttled: what it shows is awaited.)
import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it } from "vitest";
import { startApp } from "../../test/harness";

const LAT0 = 41.8586;
const LON0 = -87.6075;
const M = 111319.49;
const pt = (e: number, n: number): [number, number] => [LAT0 + n / M, LON0 + e / (M * Math.cos((LAT0 * Math.PI) / 180))];
const SQUARE = [pt(0, 0), pt(200, 0), pt(200, 200), pt(0, 200)];

let ps: typeof import("../../mission/planStore");
let ss: typeof import("../../mission/surveyStore");

beforeEach(async () => {
  await startApp({ connected: false });
  ps = await import("../../mission/planStore");
  ss = await import("../../mission/surveyStore");
  const { catalogStore } = await import("../../mission/catalog");
  const ALL = 0xffff;
  catalogStore.set({
    fields: [],
    commands: [
      { id: 16, name: "WAYPOINT", description: "", kind: "mission", vehicles: ALL, hasLocation: true, hasAlt: true, params: [] },
      {
        id: 206,
        name: "DO_SET_CAM_TRIGG_DIST",
        description: "",
        kind: "mission",
        vehicles: ALL,
        hasLocation: false,
        hasAlt: false,
        params: [{ field: "distance", slot: 1, vehicles: ALL, choices: [] }],
      },
    ],
  });
});

async function renderPanel() {
  const { WaypointTablePanel } = await import("./WaypointTablePanel");
  const r = render(<WaypointTablePanel />);
  act(() => ps.setPlanMode("survey"));
  return r;
}

/** The editor's field next to the label starting with `label`. */
const field = (container: HTMLElement, label: string) => {
  const l = [...container.querySelectorAll(".survey-form > label")].find((x) => x.textContent?.startsWith(label))!;
  const el = l.nextElementSibling!;
  return (el.matches("input, select") ? el : el.querySelector("input, select")) as HTMLInputElement;
};
const type = (input: HTMLInputElement, value: string) => {
  fireEvent.focus(input);
  fireEvent.change(input, { target: { value } });
  fireEvent.blur(input);
};

describe("Survey mode of the Mission panel", () => {
  it("shows how to start with no surveys, and the switch says how many there are", async () => {
    await renderPanel();
    expect(screen.getByText(/No surveys/)).toBeTruthy();
    act(() => void ss.newSurvey(SQUARE));
    expect(screen.getByRole("tab", { name: /Survey/ }).textContent).toBe("Survey1");
    // In the mission already: no Add to mission or Delete survey button, an ✕ on the list.
    await screen.findByRole("option", { name: /Survey 1/ });
    expect(screen.queryByRole("button", { name: /Add to mission|Delete survey/ })).toBeNull();
  });

  it("is in the mission once it has a path, and its settings replace its waypoints there", async () => {
    Element.prototype.scrollIntoView = () => {}; // not in jsdom: the table scrolls the selected row into view
    const { container } = await renderPanel();
    act(() => void ss.newSurvey(SQUARE));
    type(field(container, "Spacing"), "50");
    await waitFor(() => expect(container.querySelector(".survey-summary")!.textContent).toMatch(/10 waypoints.*5 lines/));
    expect(ps.planStore.get().items).toHaveLength(10);
    await waitFor(() => expect(container.querySelector(".survey-summary")!.textContent).toMatch(/items 1–10/));
    // In the mission: a change replaces them; the camera adds its two commands.
    type(field(container, "Spacing"), "100");
    type(field(container, "Camera every"), "15");
    expect(ps.planStore.get().items.map((i) => i.command)).toEqual([16, 206, 16, 16, 16, 16, 16, 206]);
    // Decompose is only on the Mission table's row, not here.
    expect(screen.queryByRole("button", { name: /Convert|Decompose/ })).toBeNull();
    // Decomposed: plain rows, the survey gone.
    act(() => ps.setPlanMode("mission"));
    fireEvent.click(await screen.findByRole("button", { name: "Decompose" }));
    expect(ss.getSurveys()).toHaveLength(0);
    expect(ps.planStore.get().items).toHaveLength(8);
    expect(ps.planStore.get().items.some((i) => i.survey !== undefined)).toBe(false);
  });

  it("offers the lines' settings or the rings' by pattern", async () => {
    const { container } = await renderPanel();
    act(() => void ss.newSurvey(SQUARE));
    await waitFor(() => expect(field(container, "Angle")).toBeTruthy());
    expect(field(container, "Start").querySelectorAll("option")).toHaveLength(5); // nearest + 4 corners
    fireEvent.click(screen.getByRole("radio", { name: "Zigzag" }));
    expect(ss.getSurveys()[0].settings.pattern).toBe("zigzag");
    await waitFor(() => expect(screen.getByRole("radio", { name: "Zigzag" }).getAttribute("aria-checked")).toBe("true"));
    expect(field(container, "Angle")).toBeTruthy();
    expect(field(container, "Start").querySelectorAll("option")).toHaveLength(5);
    fireEvent.click(screen.getByRole("radio", { name: "Concentric" }));
    const labels = () => [...container.querySelectorAll(".survey-form > label")].map((l) => l.textContent);
    await waitFor(() => expect(labels()).toContain("Rings"));
    expect(labels().some((l) => l?.startsWith("Angle") || l?.startsWith("Overshoot"))).toBe(false);
    fireEvent.change(field(container, "Rings"), { target: { value: "outward" } });
    expect(ss.getSurveys()[0].settings.rings).toBe("outward");
    fireEvent.click(screen.getByRole("radio", { name: "Spiral" }));
    await waitFor(() => expect(screen.getByRole("radio", { name: "Spiral" }).getAttribute("aria-checked")).toBe("true"));
    expect(labels()).toContain("Rings");
    fireEvent.click(screen.getByRole("radio", { name: "Sector" }));
    await waitFor(() => expect(labels()).toContain("Passes"));
    expect(labels()).toContain("Turns");
    expect(labels().some((l) => /^(Rings|Spacing|Overshoot|Start|Skip)/.test(l ?? ""))).toBe(false);
    fireEvent.change(field(container, "Passes"), { target: { value: "5" } });
    expect(ss.getSurveys()[0].settings.sectors).toBe(5);
    fireEvent.click(screen.getByRole("radio", { name: "Lines" }));
    await waitFor(() => expect(labels()).toContain("Skip lines"));
    type(field(container, "Skip lines"), "2");
    expect(ss.getSurveys()[0].settings.skip).toBe(2);
  });

  it("edits a sector search round a point by its center and radius", async () => {
    const { container } = await renderPanel();
    const button = screen.getByRole("button", { name: /Survey circle/ });
    fireEvent.click(button);
    expect(ss.surveyPickStore.get()).toBe("new");
    act(() => ss.placeSurveyCenter(LAT0, LON0));
    await waitFor(() => expect(field(container, "Radius")).toBeTruthy());
    expect(screen.getByRole("radio", { name: "Sector" }).getAttribute("aria-checked")).toBe("true");
    expect(screen.queryByRole("button", { name: /Add corners/ })).toBeNull();
    type(field(container, "Radius"), "500");
    expect(ss.getSurveys()[0].circle!.radius).toBe(500);
    type(field(container, "Radius"), "0");
    expect(ss.getSurveys()[0].circle!.radius).toBe(500);
    type(field(container, "Center"), "41.9, -87.5");
    expect(ss.getSurveys()[0].circle).toEqual({ lat: 41.9, lon: -87.5, radius: 500 });
    fireEvent.click(screen.getByRole("button", { name: "Pick" }));
    expect(ss.surveyPickStore.get()).toBe(ss.getSurveys()[0].id);
  });

  it("edits a survey along a line: its own patterns, its width, and a search's speed and drift", async () => {
    const { container } = await renderPanel();
    fireEvent.click(screen.getByRole("button", { name: /Survey line/ }));
    const id = ss.surveyDrawingStore.get()!;
    act(() => {
      ss.addCorner(id, LAT0, LON0);
      ss.addCorner(id, LAT0, LON0 + 0.01);
    });
    await waitFor(() => expect(field(container, "Width")).toBeTruthy());
    for (const name of ["Crosshatch", "Concentric", "Spiral"]) expect(screen.queryByRole("radio", { name })).toBeNull();
    type(field(container, "Width"), "300");
    expect(ss.getSurvey(id)!.line!.width).toBe(300);
    fireEvent.click(screen.getByRole("radio", { name: "Sector" }));
    await waitFor(() => expect(field(container, "Search speed")).toBeTruthy());
    type(field(container, "Drift"), "2");
    await waitFor(() => expect(container.querySelector(".survey-summary .warn-text")?.textContent).toMatch(/search speed/));
    type(field(container, "Search speed"), "10");
    await waitFor(() => expect(container.querySelector(".survey-summary")?.textContent).toMatch(/Drifts/));
    expect(ss.getSurvey(id)!.settings).toMatchObject({ speed: 10, driftSpeed: 2 });
  });

  it("deletes a survey with its waypoints from its ✕ in the list; undo brings both back", async () => {
    await renderPanel();
    act(() => void ss.newSurvey(SQUARE));
    const n = ps.planStore.get().items.length;
    expect(n).toBeGreaterThan(0);
    fireEvent.click(await screen.findByRole("button", { name: "Delete Survey 1" }));
    expect(ss.getSurveys()).toHaveLength(0);
    expect(ps.planStore.get().items).toHaveLength(0);
    fireEvent.click(screen.getByRole("button", { name: /Undo/ }));
    expect(ss.getSurveys()).toHaveLength(1);
    expect(ps.planStore.get().items).toHaveLength(n);
  });

  it("a plane's loiter turns are off until turned on, and can have their own radius; not offered for others", async () => {
    const { COPTER, PLANE } = await import("../../mission/catalog");
    ps.setManualFamily(COPTER);
    const { container } = await renderPanel();
    act(() => void ss.newSurvey(SQUARE));
    await waitFor(() => expect(container.querySelector(".survey-form")).not.toBeNull());
    const box = () => container.querySelector<HTMLInputElement>('input[aria-label="Loiter turns"]');
    expect(box()).toBeNull();
    act(() => ps.setManualFamily(PLANE));
    await waitFor(() => expect(box()?.checked).toBe(false));
    const loiters = () => ps.planStore.get().items.filter((i) => i.command === 18);
    expect(loiters()).toHaveLength(0);
    act(() => box()!.click());
    expect(loiters().length).toBeGreaterThan(0);
    await waitFor(() => expect(container.querySelector(".survey-form")!.textContent).toMatch(/Min turn radius.*WP_LOITER_RAD \(60 m\)/));
    type(field(container, "Min turn radius"), "80");
    expect(ss.getSurvey(ps.planStore.get().surveys![0].id)!.settings.turnRadius).toBe(80);
    act(() => box()!.click());
    expect(loiters()).toHaveLength(0);
    await waitFor(() => expect(container.querySelector(".survey-form")!.textContent).not.toMatch(/Min turn radius/));
  });

  it("shows a survey in the Mission table as one row: Edit opens it, Decompose makes it plain rows", async () => {
    Element.prototype.scrollIntoView = () => {}; // not in jsdom: the table scrolls the selected row into view
    const { container } = await renderPanel();
    act(() => {
      ps.loadMission(
        { home: null, items: [{ command: 16, frame: 3, param1: 0, param2: 0, param3: 0, param4: 0, x: LAT0 - 0.01, y: LON0, z: 5, autocontinue: true }] },
        false,
        "mission",
      );
      const id = ss.newSurvey(SQUARE);
      ss.updateSurvey(id, { settings: { spacing: 50, camDist: 10 } });
      ps.setPlanMode("mission");
    });
    await waitFor(() => expect(container.querySelector("tr.survey-row")).toBeTruthy());
    // Home, the waypoint, the survey: 3 rows for 13 items.
    expect(ps.planStore.get().items).toHaveLength(13);
    expect(container.querySelectorAll(".wp-table tbody tr")).toHaveLength(3);
    const row = container.querySelector("tr.survey-row")!;
    expect(row.querySelector(".idx")!.textContent).toBe("2–13");
    expect(row.textContent).toMatch(/Survey 1.*10 waypoints \+ 2 camera commands/);
    // Its Alt and Frame cells change the survey: every one of its waypoints.
    type(row.querySelector('td[data-col="alt"] input') as HTMLInputElement, "75");
    fireEvent.change(row.querySelector('td[data-col="frame"] select')!, { target: { value: "10" } });
    expect(ss.getSurveys()[0].settings).toMatchObject({ alt: 75, frame: 10 });
    const wps = ps.planStore.get().items.filter((i) => i.survey !== undefined && i.command === 16);
    expect(wps.every((i) => i.z === 75 && i.frame === 10)).toBe(true);
    fireEvent.click(screen.getByRole("button", { name: "Edit" }));
    expect(ps.planModeStore.get()).toBe("survey");
    await screen.findByRole("option", { name: /Survey 1/ });
    act(() => ps.setPlanMode("mission"));
    fireEvent.click(await screen.findByRole("button", { name: "Decompose" }));
    await waitFor(() => expect(container.querySelectorAll(".wp-table tbody tr")).toHaveLength(14));
    expect(container.querySelector("tr.survey-row")).toBeNull();
  });
});
