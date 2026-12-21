// Selecting several rows and the edits that work on them: move (drag), reverse, swap, delete.
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { MissionItem } from "../core/types";
import { startApp } from "../test/harness";

type Store = typeof import("./planStore");
let ps: Store;

const wp = (n: number): MissionItem => ({
  command: 16,
  frame: 3,
  param1: 0,
  param2: 0,
  param3: 0,
  param4: 0,
  x: 40 + n / 100,
  y: -87,
  z: n,
  autocontinue: true,
});
/** DO_JUMP to mission sequence `target` (ArduPilot: the row number), `repeat` times. */
const jump = (target: number, repeat = 1): MissionItem => ({ ...wp(0), command: 177, param1: target, param2: repeat, x: 0, y: 0, z: 0 });

/** Load waypoints whose altitudes are 1..n, so the order reads back as altitudes. */
function load(items: MissionItem[]) {
  ps.loadMission({ home: null, items }, false, "mission");
  return ps.planStore.get().items.map((i) => i.uid);
}
const alts = () => ps.planStore.get().items.map((i) => i.z);
/** The newest toast's text (planStore says what a command did, or why it refused, in a toast). */
const lastToast = () => [...document.querySelectorAll(".toast")].at(-1)?.textContent ?? "";
const selected = () => ps.selectedUids(ps.planStore.get());

beforeEach(async () => {
  await startApp({ connected: false });
  ps = await import("./planStore");
});

describe("home on the ground", () => {
  /** The app with the ground 181 m high everywhere (Meigs Field), after `downloading` answers. */
  async function withGround(downloading = 0) {
    let asked = 0;
    await startApp({
      connected: false,
      reply: (cmd) => {
        if (cmd !== "terrain_at") return undefined;
        return asked++ < downloading ? { elevation: null, status: "downloading" } : { elevation: 181, status: "ok" };
      },
    });
    ps = await import("./planStore");
    return () => asked;
  }
  const home = () => ps.planStore.get().home!;

  it("Set home here puts home's altitude on the ground there, in the same undo step", async () => {
    await withGround();
    ps.placeHome(41.8586, -87.6081);
    await vi.waitFor(() => expect(home().z).toBe(181));
    expect([home().x, home().y]).toEqual([41.8586, -87.6081]);
    ps.undo("mission");
    expect(ps.planStore.get().home).toBeNull();
  });

  it("dragging or typing home's position does too; a typed altitude stands until it moves", async () => {
    await withGround();
    ps.setHome(41.85, -87.6, 0);
    ps.beginPointDrag();
    ps.dragPoint("home", 41.86, -87.61);
    ps.endPointDrag();
    await vi.waitFor(() => expect(home().z).toBe(181));
    ps.setHome(home().x, home().y, 200); // typed in the table
    await new Promise((r) => setTimeout(r, 20));
    expect(home().z).toBe(200);
    ps.editPoint("home", { lat: 41.87 });
    await vi.waitFor(() => expect(home().z).toBe(181));
  });

  it("waits for a square that is downloading", async () => {
    vi.useFakeTimers();
    try {
      const asked = await withGround(2);
      ps.placeHome(41.8586, -87.6081);
      await vi.advanceTimersByTimeAsync(5000);
      expect(asked()).toBe(3);
      expect(home().z).toBe(181);
    } finally {
      vi.useRealTimers();
    }
  });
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

  it("Ctrl+Shift+click in a list with nothing to range from adds that one, other lists kept", () => {
    const [a] = load([1, 2].map(wp));
    ps.loadMission({ home: null, items: [wp(3), wp(4)] }, false, "rally");
    const r = ps.rallyStore.get().items.map((i) => i.uid);
    ps.select(a, "mission");
    ps.selectRange(r[1], true, "rally");
    expect(ps.selectedCounts()).toEqual({ mission: 1, fence: 0, rally: 1 });
    ps.selectRange(r[0], false, "rally"); // Shift alone: from r[1], the other lists cleared
    expect(ps.selectedCounts()).toEqual({ mission: 0, fence: 0, rally: 2 });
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
    ps.selectMany(
      ps.planStore.get().items.map((i) => i.uid),
      false,
      "mission",
    ); // Ctrl+A
    ps.reverseItems("mission");
    expect(alts()).toEqual([1, 4, 3, 2, 5]);
  });

  it("reorders a run of 3+ selected waypoints into the shortest path between its neighbors", () => {
    // Along a line west to east; rows 2-5 are out of order (lon steps 0, 3, 1, 4, 2, 5).
    const at = (k: number, z: number) => ({ ...wp(z), x: 40, y: -87 + k * 0.001 });
    const [, b, c, d, e] = load([at(0, 1), at(3, 2), at(1, 3), at(4, 4), at(2, 5), at(5, 6)]);
    ps.selectMany([b, c], false, "mission");
    expect(ps.routeRun(ps.planStore.get())).toBeNull(); // only two
    ps.selectMany([b, d], false, "mission");
    ps.toggleSelect(e, "mission");
    expect(ps.routeRun(ps.planStore.get())).toBeNull(); // not in a row
    ps.selectMany([b, c, d, e], false, "mission");
    ps.shortestRoute("mission");
    expect(alts()).toEqual([1, 3, 5, 2, 4, 6]); // first and last rows stay
    expect(lastToast()).toMatch(/shorter/);
    ps.shortestRoute("mission"); // already shortest: nothing to undo
    ps.undo("mission");
    expect(alts()).toEqual([1, 2, 3, 4, 5, 6]);
  });

  it("no shortest order across a row without a position", () => {
    const [a, b, c] = load([wp(1), { ...wp(2), command: 178, x: 0, y: 0 }, wp(3), wp(4)]);
    ps.selectMany([a, b, c], false, "mission");
    expect(ps.routeRun(ps.planStore.get())).toBeNull();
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
    // What Rust's catalog says about these two commands (DO_JUMP's target is P1).
    const { catalogStore } = await import("./catalog");
    const ALL = 0xffff;
    catalogStore.set({
      fields: [],
      commands: [
        { id: 16, name: "WAYPOINT", description: "", kind: "mission", vehicles: ALL, hasLocation: true, hasAlt: true, params: [] },
        {
          id: 177,
          name: "DO_JUMP",
          description: "",
          kind: "mission",
          vehicles: ALL,
          hasLocation: false,
          hasAlt: false,
          params: [
            { field: "jumpTo", slot: 1, vehicles: ALL, choices: [] },
            { field: "repeat", slot: 2, vehicles: ALL, choices: [] },
          ],
        },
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

describe("constraints (locks)", () => {
  const pos = () => ps.planStore.get().items.map((i) => ({ lat: i.x, lon: i.y, alt: i.z }));
  const legM = (a: { lat: number; lon: number }, b: { lat: number; lon: number }) => {
    const r = Math.PI / 180;
    const h = Math.sin(((b.lat - a.lat) * r) / 2) ** 2 + Math.cos(a.lat * r) * Math.cos(b.lat * r) * Math.sin(((b.lon - a.lon) * r) / 2) ** 2;
    return 2 * 6371000 * Math.asin(Math.sqrt(h));
  };
  /** Waypoints east along 40°N, ~850 m apart. */
  const east = (n: number) => load(Array.from({ length: n }, (_, i) => ({ ...wp(i), x: 40, y: -87 + i * 0.01, z: 100 })));

  it("pressing on a locked waypoint and dragging moves nothing and leaves no undo step", () => {
    const [, b] = east(3);
    ps.setLock([b], "pos", true);
    const before = pos();
    ps.undo("mission"); // take the lock's own step off, so any new step would show
    ps.setLock([b], "pos", true);
    const canUndo = ps.historyStore.get().canUndo;
    ps.beginPointDrag();
    ps.dragPoint(b, 40.01, -86.99);
    ps.endPointDrag();
    expect(pos()).toEqual(before);
    ps.undo("mission"); // the lock's step, not a drag's
    expect(ps.locksOf(ps.planStore.get().items[1])).toEqual([]);
    expect(canUndo).toBe(true);
  });

  it("a burst of edits (mouse-wheel ticks) is one undo step", () => {
    const [, b] = east(3);
    const start = pos();
    ps.editLeg(b, "bearing", 91);
    ps.editLeg(b, "bearing", 92, false);
    ps.editLeg(b, "bearing", 93, false);
    expect(pos()[1]).not.toEqual(start[1]);
    ps.undo("mission");
    expect(pos()).toEqual(start);
  });

  it("a burst of position ticks on an unset home is one undo step", () => {
    ps.loadMission({ home: null, items: [] } as never, false, "mission");
    const before = ps.planStore.get().home;
    ps.editPoint("home", { lat: 0.00001 });
    ps.editPoint("home", { lat: 0 }, false); // back through the unset 0, 0
    ps.editPoint("home", { lat: -0.00001 }, false);
    expect(ps.planStore.get().home?.x).toBeCloseTo(-0.00001, 9);
    ps.undo("mission");
    expect(ps.planStore.get().home).toEqual(before);
  });

  it("a climb-angle lock is removed, with a note, when its leg gets a Terrain end", () => {
    const [, b, c] = east(3);
    ps.setLock([b, c], "aoc", true);
    ps.updateItem(b, (it) => ({ ...it, frame: 10 }), true, "mission"); // legs a → b and b → c
    const items = ps.planStore.get().items;
    expect(ps.locksOf(items[1])).toEqual([]);
    expect(ps.locksOf(items[2])).toEqual([]);
    expect(lastToast()).toContain("rows 2, 3");
    expect(ps.editLeg(c, "aoc", 3)).toBe(false);
    expect(lastToast()).toContain("follows the ground");
    ps.undo("mission"); // back to Rel, locks and all
    expect(ps.locksOf(ps.planStore.get().items[1])).toEqual(["aoc"]);
  });

  it("are never sent to the vehicle or written to a file", () => {
    const [a] = east(2);
    ps.setHome(39.99, -87);
    ps.setLock([a, "home"], "bearing", true);
    const m = ps.toMission("mission");
    expect(JSON.stringify(m)).not.toContain("locks");
  });

  it("a drag pulls a waypoint joined by a locked distance, and is one undo step", () => {
    const [, b, c] = east(4);
    ps.setLock([c], "dist", true); // leg b → c
    const d0 = legM(pos()[1], pos()[2]);
    ps.beginPointDrag();
    for (let k = 1; k <= 10; k++) ps.dragPoint(c, 40 + k * 0.0004, -86.98 + k * 0.0005);
    const p = pos();
    expect(legM(p[1], p[2])).toBeCloseTo(d0, 1);
    expect(p[1].lat).not.toBe(40); // b was pulled
    expect(p[0]).toEqual({ lat: 40, lon: -87, alt: 100 }); // a has no locked leg to b
    expect(p[3]).toEqual({ lat: 40, lon: -86.97, alt: 100 });
    ps.undo("mission");
    expect(pos()[1]).toEqual({ lat: 40, lon: -86.99, alt: 100 });
    expect(ps.locksOf(ps.planStore.get().items.find((i) => i.uid === b))).toEqual([]);
    expect(ps.locksOf(ps.planStore.get().items.find((i) => i.uid === c))).toEqual(["dist"]);
  });

  it("a typed distance moves the waypoint; one the locks can't allow is refused with a note", () => {
    const [a, b, c] = east(3);
    expect(ps.editLeg(b, "dist", 500)).toBe(true);
    expect(legM(pos()[0], pos()[1])).toBeCloseTo(500, 1);
    ps.setLock([a, c], "pos", true);
    ps.setLock([b], "dist", true); // a → b
    ps.setLock([c], "dist", true); // b → c: b is now held between two pinned points
    const before = pos();
    expect(ps.editLeg(c, "dist", 100)).toBe(false);
    expect(pos()).toEqual(before);
    expect(lastToast()).toMatch(/locked values/);
  });

  it("locks stay on their waypoint when rows are reordered, and undo brings them back", () => {
    const [a, b, c] = east(3);
    ps.setLock([b], "alt", true);
    ps.moveItems([b], 3, "mission");
    expect(ps.planStore.get().items.map((i) => ps.locksOf(i))).toEqual([[], [], ["alt"]]);
    ps.clearLocks([a, b, c]);
    expect(ps.locksOf(ps.planStore.get().items[2])).toEqual([]);
    ps.undo("mission");
    expect(ps.locksOf(ps.planStore.get().items[2])).toEqual(["alt"]);
  });
});

describe("selecting across lists (the map's Box / Lasso, Ctrl+click)", () => {
  /** Two waypoints, two rally points and a fence circle; their uids. */
  function three() {
    const m = load([wp(1), wp(2)]);
    ps.loadMission({ home: null, items: [wp(3), wp(4)] }, false, "rally");
    ps.loadMission({ home: null, items: [{ ...wp(5), command: 5003, param1: 50 }] }, false, "fence");
    return { m, r: ps.rallyStore.get().items.map((i) => i.uid), f: ps.fenceStore.get().items.map((i) => i.uid) };
  }

  it("Box / Lasso selects in every list at once; Ctrl adds to what was selected", () => {
    const { m, r, f } = three();
    ps.selectAcross({ mission: [m[0]], rally: r });
    expect(ps.selectedCounts()).toEqual({ mission: 1, fence: 0, rally: 2 });
    ps.selectAcross({ fence: f }, true);
    expect(ps.selectedCounts()).toEqual({ mission: 1, fence: 1, rally: 2 });
    ps.selectAcross({ fence: f });
    expect(ps.selectedCounts()).toEqual({ mission: 0, fence: 1, rally: 0 });
  });

  it("a plain selection in one list clears the others'; Ctrl+click keeps them", () => {
    const { m, r } = three();
    ps.selectAcross({ mission: m, rally: r });
    ps.toggleSelect(r[0], "rally");
    expect(ps.selectedCounts()).toEqual({ mission: 2, fence: 0, rally: 1 });
    ps.select(m[1], "mission");
    expect(ps.selectedCounts()).toEqual({ mission: 1, fence: 0, rally: 0 });
    ps.selectAcross({ mission: m, rally: r });
    ps.selectMany([r[1]], false, "rally");
    expect(ps.selectedCounts()).toEqual({ mission: 0, fence: 0, rally: 1 });
    // Nothing selected in a list (select(null)) leaves the others alone: a chip's ✕.
    ps.selectAcross({ mission: m, rally: r });
    ps.select(null, "rally");
    expect(ps.selectedCounts()).toEqual({ mission: 2, fence: 0, rally: 0 });
  });

  it("Delete removes the selected items of every list, and only those", () => {
    const { m, r, f } = three();
    ps.selectAcross({ mission: [m[0]], rally: [r[1]], fence: f });
    ps.removeAllSelected();
    expect(alts()).toEqual([2]);
    expect(ps.rallyStore.get().items.map((i) => i.z)).toEqual([3]);
    expect(ps.fenceStore.get().items).toEqual([]);
  });
});
