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
      { id: 206, name: "DO_SET_CAM_TRIGG_DIST", description: "", kind: "mission", vehicles: ALL, hasLocation: false, hasAlt: false,
        params: [{ field: "distance", slot: 1, vehicles: ALL, choices: [] }] },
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
    await screen.findByRole("button", { name: "Add to mission" });
  });

  it("adds the survey to the mission, and its settings replace its waypoints there", async () => {
    const { container } = await renderPanel();
    act(() => void ss.newSurvey(SQUARE));
    type(field(container, "Spacing"), "50");
    await waitFor(() => expect(container.querySelector(".survey-summary")!.textContent).toMatch(/10 waypoints.*5 lines/));
    fireEvent.click(screen.getByRole("button", { name: "Add to mission" }));
    expect(ps.planStore.get().items).toHaveLength(10);
    await waitFor(() => expect(container.querySelector(".survey-summary")!.textContent).toMatch(/rows 1–10/));
    // In the mission: a change replaces them; the camera adds its two commands.
    type(field(container, "Spacing"), "100");
    type(field(container, "Camera every"), "15");
    expect(ps.planStore.get().items.map((i) => i.command)).toEqual([16, 206, 16, 16, 16, 16, 16, 206]);
    // Detached: no longer changed.
    fireEvent.click(screen.getByRole("button", { name: "Detach waypoints" }));
    type(field(container, "Spacing"), "50");
    expect(ps.planStore.get().items).toHaveLength(8);
    await screen.findByRole("button", { name: "Add to mission" });
  });

  it("offers the lines' settings or the rings' by pattern", async () => {
    const { container } = await renderPanel();
    act(() => void ss.newSurvey(SQUARE));
    await waitFor(() => expect(field(container, "Angle")).toBeTruthy());
    expect(field(container, "Start").querySelectorAll("option")).toHaveLength(5); // nearest + 4 corners
    fireEvent.click(screen.getByRole("radio", { name: "Concentric" }));
    const labels = () => [...container.querySelectorAll(".survey-form > label")].map((l) => l.textContent);
    await waitFor(() => expect(labels()).toContain("Rings"));
    expect(labels().some((l) => l?.startsWith("Angle") || l?.startsWith("Overshoot"))).toBe(false);
    fireEvent.change(field(container, "Rings"), { target: { value: "outward" } });
    expect(ss.getSurveys()[0].settings.rings).toBe("outward");
  });

  it("deletes a survey with its waypoints (asking first); undo brings both back", async () => {
    await renderPanel();
    act(() => {
      const id = ss.newSurvey(SQUARE);
      ss.addSurveyToMission(id);
    });
    const n = ps.planStore.get().items.length;
    const del = await screen.findByRole("button", { name: /Delete survey/ });
    fireEvent.click(del);
    expect(ss.getSurveys()).toHaveLength(1); // the first click asks
    fireEvent.click(screen.getByRole("button", { name: /Delete it\?/ }));
    expect(ss.getSurveys()).toHaveLength(0);
    expect(ps.planStore.get().items).toHaveLength(0);
    fireEvent.click(screen.getByRole("button", { name: /Undo/ }));
    expect(ss.getSurveys()).toHaveLength(1);
    expect(ps.planStore.get().items).toHaveLength(n);
  });
});
