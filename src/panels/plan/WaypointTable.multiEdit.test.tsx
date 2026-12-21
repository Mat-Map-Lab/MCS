// Component test: cells of one column edited together in the mission table. Shift / Ctrl+click on
// an editable cell selects rows as before and marks that column in them; a value typed (or picked)
// in a marked cell goes to every one, as one undo step; the wheel steps each by the same amount.
// (The table reads the mission throttled: what it shows is awaited.)
import { act, fireEvent, render, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { startApp } from "../../test/harness";

let ps: typeof import("../../mission/planStore");
const WAYPOINT = 16;
const DO_CHANGE_SPEED = 178;
const ALL = 0xffff;

beforeEach(async () => {
  Element.prototype.scrollIntoView ??= () => {}; // not in jsdom (the table scrolls the selected row into view)
  // Not in jsdom either: the table fits its columns to their text a moment after it changes.
  vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue({ measureText: () => ({ width: 40 }) } as unknown as GPUCanvasContext);
  await startApp({ connected: false });
  ps = await import("../../mission/planStore");
  const { catalogStore } = await import("../../mission/catalog");
  catalogStore.set({
    fields: [],
    commands: [
      { id: WAYPOINT, name: "WAYPOINT", description: "", kind: "mission", vehicles: ALL, hasLocation: true, hasAlt: true, params: [] },
      { id: DO_CHANGE_SPEED, name: "DO_CHANGE_SPEED", description: "", kind: "mission", vehicles: ALL, hasLocation: false, hasAlt: false, params: [] },
    ],
  });
  const wp = (i: number, z: number, command = WAYPOINT) => ({
    command,
    frame: 3,
    param1: 0,
    param2: 0,
    param3: 0,
    param4: 0,
    x: 41.86 + i * 0.001,
    y: -87.6,
    z,
    autocontinue: true,
  });
  act(() => {
    ps.setPlanMode("mission");
    ps.loadMission({ home: null, items: [wp(0, 100), wp(1, 110), wp(2, 0, DO_CHANGE_SPEED), wp(3, 130), wp(4, 140)] }, false, "mission");
  });
});

async function renderTable() {
  const { WaypointTablePanel } = await import("./WaypointTablePanel");
  const r = render(<WaypointTablePanel />);
  await waitFor(() => expect(r.container.querySelectorAll("tbody tr:not(.home-row)")).toHaveLength(5));
  const cellOf = (row: number, col: string) =>
    r.container.querySelectorAll("tbody tr:not(.home-row)")[row].querySelector<HTMLElement>(`td[data-col="${col}"]`)!;
  const inputOf = (row: number, col: string) => cellOf(row, col).querySelector("input")!;
  const marked = () => [...r.container.querySelectorAll("tbody tr:not(.home-row)")].map((tr) => !!tr.querySelector("td.multi-edit"));
  return { ...r, cellOf, inputOf, marked };
}

const alts = () => ps.planStore.get().items.map((i) => i.z);

describe("cells of one column edited together", () => {
  it("Shift+click selects the rows as before and marks the column's cells (rows without one left out)", async () => {
    const t = await renderTable();
    fireEvent.mouseDown(t.inputOf(0, "alt"));
    fireEvent.mouseDown(t.inputOf(3, "alt"), { shiftKey: true });
    expect(ps.selectedUids(ps.planStore.get())).toHaveLength(4);
    await waitFor(() => expect(t.marked()).toEqual([true, true, false, true, false]));
  });

  it("a value typed in one goes to all of them, as one undo step", async () => {
    const t = await renderTable();
    fireEvent.mouseDown(t.inputOf(0, "alt"));
    fireEvent.mouseDown(t.inputOf(3, "alt"), { shiftKey: true });
    await waitFor(() => expect(t.marked()[0]).toBe(true));
    // A plain click into a marked cell keeps them; the value typed is that cell's own already.
    const input = t.inputOf(1, "alt");
    fireEvent.mouseDown(input);
    fireEvent.focus(input);
    for (const v of ["1", "11", "110"]) fireEvent.change(input, { target: { value: v } });
    fireEvent.blur(input);
    expect(alts()).toEqual([110, 110, 0, 110, 140]);
    act(() => ps.undo());
    expect(alts()).toEqual([100, 110, 0, 130, 140]);
  });

  it("what is typed in one shows in all of them as it is typed; Escape puts their values back", async () => {
    const t = await renderTable();
    fireEvent.mouseDown(t.inputOf(0, "alt"));
    fireEvent.mouseDown(t.inputOf(3, "alt"), { shiftKey: true });
    await waitFor(() => expect(t.marked()[0]).toBe(true));
    const input = t.inputOf(0, "alt");
    fireEvent.focus(input);
    fireEvent.change(input, { target: { value: "12" } });
    const shown = () => [0, 1, 3, 4].map((r) => t.inputOf(r, "alt").value);
    expect(shown()).toEqual(["12", "12", "12", "140"]);
    fireEvent.keyDown(input, { key: "Escape" });
    expect(shown()).toEqual(["100", "110", "130", "140"]);
    expect(alts()).toEqual([100, 110, 0, 130, 140]);
  });

  it("the wheel steps each by the same amount", async () => {
    const t = await renderTable();
    fireEvent.mouseDown(t.inputOf(0, "alt"));
    fireEvent.mouseDown(t.inputOf(1, "alt"), { shiftKey: true });
    await waitFor(() => expect(t.marked()[1]).toBe(true));
    const input = t.inputOf(0, "alt");
    act(() => input.focus());
    fireEvent.wheel(input, { deltaY: -100 });
    const [a, b] = alts();
    expect(a - 100).toBeGreaterThan(0);
    expect(b - 110).toBeCloseTo(a - 100, 6);
  });

  it("a plain click elsewhere, or Shift+click on a row's number, ends it; the row selection is as before", async () => {
    const t = await renderTable();
    fireEvent.mouseDown(t.inputOf(0, "alt"));
    fireEvent.mouseDown(t.inputOf(1, "alt"), { shiftKey: true });
    await waitFor(() => expect(t.marked()[0]).toBe(true));
    fireEvent.mouseDown(t.inputOf(4, "alt"));
    await waitFor(() => expect(t.marked().some(Boolean)).toBe(false));
    expect(ps.selectedUids(ps.planStore.get())).toHaveLength(1);
    fireEvent.mouseDown(t.cellOf(3, "idx"), { shiftKey: true });
    await waitFor(() => expect(ps.selectedUids(ps.planStore.get())).toHaveLength(2));
    expect(t.marked().some(Boolean)).toBe(false);
    // Not marked: typing in a selected row's cell changes that row only.
    const input = t.inputOf(3, "alt");
    fireEvent.focus(input);
    fireEvent.change(input, { target: { value: "200" } });
    fireEvent.blur(input);
    expect(alts()).toEqual([100, 110, 0, 200, 140]);
  });
});
