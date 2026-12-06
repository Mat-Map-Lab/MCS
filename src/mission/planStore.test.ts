// Selecting several rows and the edits that work on them: move (drag), reverse, swap, delete.
import { beforeEach, describe, expect, it } from "vitest";
import type { MissionItem } from "../core/types";
import { startApp } from "../test/harness";

type Store = typeof import("./planStore");
let ps: Store;

const wp = (n: number): MissionItem => ({
  command: 16, frame: 3, param1: 0, param2: 0, param3: 0, param4: 0, x: 40 + n / 100, y: -87, z: n, autocontinue: true,
});
/** DO_JUMP to mission sequence `target` (ArduPilot: the row number), `repeat` times. */
const jump = (target: number, repeat = 1): MissionItem => ({ ...wp(0), command: 177, param1: target, param2: repeat, x: 0, y: 0, z: 0 });

/** Load waypoints whose altitudes are 1..n, so the order reads back as altitudes. */
function load(items: MissionItem[]) {
  ps.loadMission({ home: null, items }, false, "mission");
  return ps.planStore.get().items.map((i) => i.uid);
}
const alts = () => ps.planStore.get().items.map((i) => i.z);
const selected = () => ps.selectedUids(ps.planStore.get());

beforeEach(async () => {
  await startApp({ connected: false });
  ps = await import("./planStore");
});

describe("selection", () => {
  it("click selects one row, Ctrl+click adds and removes, Shift+click selects a range", () => {
    const [a, b, c, d, e] = load([1, 2, 3, 4, 5].map(wp));
    ps.select(b, "mission");
    expect(selected()).toEqual([b]);
    ps.toggleSelect(d, "mission");
    expect(selected()).toEqual([b, d]);
    ps.toggleSelect(b, "mission");
    expect(selected()).toEqual([d]);
    expect(ps.planStore.get().selected).toBe(d);
    ps.selectRange(a, false, "mission"); // from the last clicked (d) to a
    expect(selected()).toEqual([a, b, c, d]);
    ps.select(e, "mission");
    ps.selectRange(d, true, "mission"); // Ctrl+Shift: added to what is selected
    ps.select(a, "mission");
    ps.selectMany([c, e], true, "mission");
    expect(selected()).toEqual([a, c, e]);
  });

  it("rows an undo took away drop out of the selection", () => {
    load([1, 2].map(wp));
    ps.addItem(wp(3), true, "mission");
    const added = ps.planStore.get().selected!;
    ps.undo("mission");
    expect(ps.planStore.get().selection).toContain(added);
    expect(selected()).toEqual([]);
  });
});

describe("editing the selected rows", () => {
  it("moves the selected rows together, before the row dropped on, as one undo step", () => {
    const [a, , c, , e] = load([1, 2, 3, 4, 5].map(wp));
    ps.moveItems([e, a], 2, "mission"); // dropped before the 3rd row: kept in list order
    expect(alts()).toEqual([2, 1, 5, 3, 4]);
    ps.undo("mission");
    expect(alts()).toEqual([1, 2, 3, 4, 5]);
    ps.moveItems([c], 5, "mission"); // to the end
    expect(alts()).toEqual([1, 2, 4, 5, 3]);
    ps.moveItems([c], 5, "mission"); // already there: nothing to undo
    ps.undo("mission");
    expect(alts()).toEqual([1, 2, 3, 4, 5]);
  });

  it("reverses only the selected rows, in their places; never the whole list unasked", () => {
    const [a, , c, , e] = load([1, 2, 3, 4, 5].map(wp));
    ps.selectMany([a, c, e], false, "mission");
    ps.reverseItems("mission");
    expect(alts()).toEqual([5, 2, 3, 4, 1]);
    ps.select(c, "mission"); // one row: nothing to reverse
    ps.reverseItems("mission");
    ps.select(null, "mission");
    ps.reverseItems("mission");
    expect(alts()).toEqual([5, 2, 3, 4, 1]);
    ps.selectMany(ps.planStore.get().items.map((i) => i.uid), false, "mission"); // Ctrl+A
    ps.reverseItems("mission");
    expect(alts()).toEqual([1, 4, 3, 2, 5]);
  });

  it("swaps exactly two selected rows", () => {
    const [a, b, , d] = load([1, 2, 3, 4].map(wp));
    ps.selectMany([b, d], false, "mission");
    ps.swapItems("mission");
    expect(alts()).toEqual([1, 4, 3, 2]);
    ps.selectMany([a, b, d], false, "mission");
    ps.swapItems("mission");
    expect(alts()).toEqual([1, 4, 3, 2]);
  });

  it("deletes the selected rows as one undo step", () => {
    const [a, , c] = load([1, 2, 3, 4].map(wp));
    ps.selectMany([a, c], false, "mission");
    ps.removeItems(selected(), "mission");
    expect(alts()).toEqual([2, 4]);
    expect(selected()).toEqual([]);
    ps.undo("mission");
    expect(alts()).toEqual([1, 2, 3, 4]);
  });

  it("a DO_JUMP keeps pointing at the same waypoint when rows move or are reversed", async () => {
    // What Rust's catalogue says about these two commands (DO_JUMP's target is P1).
    const { catalogueStore } = await import("./catalogue");
    const ALL = 0xffff;
    catalogueStore.set({
      fields: [],
      commands: [
        { id: 16, name: "WAYPOINT", description: "", kind: "mission", vehicles: ALL, hasLocation: true, hasAlt: true, params: [] },
        { id: 177, name: "DO_JUMP", description: "", kind: "mission", vehicles: ALL, hasLocation: false, hasAlt: false,
          params: [{ field: "jumpTo", slot: 1, vehicles: ALL, choices: [] }, { field: "repeat", slot: 2, vehicles: ALL, choices: [] }] },
      ],
    });
    // Rows 1-3 waypoints, row 4 jumps to row 2 (alt 2).
    const [a, , , j] = load([wp(1), wp(2), wp(3), jump(2)]);
    const target = () => {
      const s = ps.planStore.get();
      const jumpRow = s.items.find((i) => i.uid === j)!;
      return s.items[jumpRow.param1 - 1].z; // ArduPilot: item 1 is the first row
    };
    ps.moveItems([a], 3, "mission");
    expect(alts().slice(0, 3)).toEqual([2, 3, 1]);
    expect(target()).toBe(2);
    ps.reverseItems("mission");
    expect(target()).toBe(2);
  });

  it("keeps each fence polygon's corners together", () => {
    const corner = (poly: number, n: number) => ({ ...ps.newVertex(40 + n / 100, -87, poly, true), z: n });
    const p1 = ps.newPolygonId();
    const p2 = ps.newPolygonId();
    ps.appendItems([corner(p1, 1), corner(p1, 2), corner(p1, 3), corner(p2, 4), corner(p2, 5), corner(p2, 6)], "fence");
    const items = ps.fenceStore.get().items;
    ps.moveItems([items[0].uid], 6, "fence"); // a corner of polygon 1 dropped among polygon 2's
    const after = ps.fenceStore.get().items;
    expect(after.map((i) => i.z)).toEqual([2, 3, 1, 4, 5, 6]);
    expect(after.map((i) => i.param1)).toEqual([3, 3, 3, 3, 3, 3]);
  });
});
