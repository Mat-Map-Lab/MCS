// Component test: the mission table makes a row again only when something it shows changed
// (TableRow). Random edits, selections, hovers and drags must leave it exactly as it is with every
// row made again, and a click or an edit in a long mission must make only the rows it changes.
import { act, fireEvent, render } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { CommandDef, MissionItem, MissionKind } from "../../core/types";
import { startApp } from "../../test/harness";

/** `renders`: rows made. `nonce`: a new value makes every row again at the table's next render. */
const rows = vi.hoisted(() => ({ renders: 0, nonce: 0, drop: -1 }));
vi.mock("./TableRow", async (original) => {
  const { TableRow: Real } = await original<typeof import("./TableRow")>();
  return {
    TableRow: (p: Parameters<typeof Real>[0]) => (
      <Real
        {...p}
        deps={[...p.deps.filter((_, k) => k !== rows.drop), rows.nonce]}
        render={() => {
          rows.renders++;
          return p.render();
        }}
      />
    ),
  };
});

const ALL = 0xffff;
const cmd = (id: number, name: string, kind: MissionKind, place: boolean, fields: [string, 1 | 2 | 3 | 4][]): CommandDef => ({
  id,
  name,
  description: name,
  kind,
  vehicles: ALL,
  hasLocation: place,
  hasAlt: place && kind === "mission",
  params: fields.map(([field, slot]) => ({ field, slot, vehicles: ALL, choices: [] })),
});
const COMMANDS = [
  cmd(16, "WAYPOINT", "mission", true, [["acceptRadius", 2]]),
  cmd(18, "LOITER_TURNS", "mission", true, [
    ["turns", 1],
    ["radius", 3],
  ]),
  cmd(19, "LOITER_TIME", "mission", true, [
    ["seconds", 1],
    ["radius", 3],
  ]),
  cmd(20, "RETURN_TO_LAUNCH", "mission", false, []),
  cmd(21, "LAND", "mission", true, [["abortAlt", 1]]),
  cmd(22, "TAKEOFF", "mission", true, [["takeoffPitch", 1]]),
  cmd(82, "SPLINE_WAYPOINT", "mission", true, []),
  cmd(177, "DO_JUMP", "mission", false, [
    ["jumpTo", 1],
    ["repeat", 2],
  ]),
  cmd(5001, "Inclusion", "fence", true, [["vertices", 1]]),
  cmd(5002, "Exclusion", "fence", true, [["vertices", 1]]),
  cmd(5003, "Incl. circle", "fence", true, [["radius", 1]]),
];
const FIELDS = [...new Set(COMMANDS.flatMap((c) => c.params.map((p) => p.field)))].map((id) => ({ id, label: id, hint: id, defaultVisible: true }));

const wp = (n: number, command = 16): MissionItem => ({
  command,
  frame: 3,
  param1: 0,
  param2: 0,
  param3: 0,
  param4: 0,
  x: 40 + n / 100,
  y: -87 + (n % 3) / 100,
  z: 100 + n,
  autocontinue: true,
});

let ps: typeof import("../../mission/planStore");
let settings: typeof import("../../core/settings");
let cat: typeof import("../../mission/catalog");
let off: typeof import("../../mission/terrainOff");

beforeEach(async () => {
  Object.assign(rows, { renders: 0, nonce: 0, drop: -1 });
  vi.useFakeTimers();
  await startApp({
    connected: false,
    // Rolling ground, high enough in places to mark the legs over it.
    reply: (c, a) => (c === "terrain_elevations" ? (a.points as [number, number][]).map(([lat]) => 150 + 80 * Math.sin(lat * 300)) : undefined),
  });
  ps = await import("../../mission/planStore");
  settings = await import("../../core/settings");
  cat = await import("../../mission/catalog");
  off = await import("../../mission/terrainOff");
  cat.catalogStore.set({ fields: FIELDS, commands: COMMANDS });
  // Not in jsdom. Every text is as wide: a column fitted to a new width makes every row again, which
  // would hide a row left stale.
  Element.prototype.scrollIntoView = () => {};
  Element.prototype.setPointerCapture = () => {};
  Range.prototype.getBoundingClientRect = () => new DOMRect(0, 0, 40, 10);
  vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue({ measureText: () => ({ width: 40 }) } as unknown as GPUCanvasContext);
});
afterEach(() => {
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

/** Throttled stores, ground lookups and column widths all done. */
const settle = () => act(() => vi.advanceTimersByTimeAsync(400));

async function table(home: MissionItem | null, items: MissionItem[], kind: MissionKind = "mission") {
  const { WaypointTablePanel } = await import("./WaypointTablePanel");
  act(() => {
    ps.setPlanMode(kind);
    ps.loadMission({ home, items }, false, kind);
  });
  const r = render(<WaypointTablePanel />);
  await settle();
  const body = () => r.container.querySelector<HTMLElement>(".wp-table tbody")!;
  return {
    body,
    unmount: r.unmount,
    row: (i: number) => body().querySelectorAll<HTMLElement>("tr:not(.home-row)")[i],
    uids: () =>
      ps
        .docStore(kind)
        .get()
        .items.map((x) => x.uid),
    /** The rows as shown, then with every row made again: the same, unless one was left stale. */
    async shownAndFresh() {
      const read = () => [body().outerHTML, ...[...body().querySelectorAll("select, input")].map((e) => (e as HTMLInputElement).value)].join("\n");
      const shown = read();
      rows.nonce++;
      await act(async () => r.rerender(<WaypointTablePanel />));
      return [shown, read()];
    },
  };
}
type Table = Awaited<ReturnType<typeof table>>;

/** Repeatable "random" numbers. */
function random(seed: number) {
  let s = seed;
  const next = () => (s = (s * 48271) % 2147483647) / 2147483647;
  const int = (n: number) => Math.floor(next() * n);
  return { int, pick: <T,>(a: readonly T[]) => a[int(a.length)] };
}

const HOME = { ...wp(0), frame: 0, x: 39.99, z: 190 };
const MISSION = [
  wp(1, 22),
  wp(2),
  wp(3, 18),
  wp(4),
  { ...wp(5, 177), param1: 2, param2: 3 },
  wp(6, 19),
  { ...wp(7), frame: 10 },
  wp(8),
  wp(9, 82),
  wp(10),
  wp(11, 21),
  wp(12, 20),
];

/** One random thing a user can do to the mission or its table. */
function missionStep(t: Table, { int, pick }: ReturnType<typeof random>): [string, () => void] {
  const uids = t.uids();
  const uid = pick(uids);
  const at = int(uids.length);
  const over = (sel: string, fire: (e: Element) => void) => () => {
    const e = t.row(at)?.querySelector(sel);
    if (e) fire(e);
  };
  return pick<[string, () => void]>([
    ["select", () => ps.select(uid)],
    ["toggle", () => ps.toggleSelect(uid)],
    ["range", () => ps.selectRange(uid)],
    ["altitude", () => ps.editPoint(uid, { alt: 100 + int(300) })],
    ["position", () => ps.editPoint(uid, { lat: 40 + int(100) / 500 })],
    ["parameter", () => ps.updateItem(uid, (x) => ({ ...x, [pick(["param1", "param2", "param3", "param4"])]: pick([0, 0, 3, 80]) }))],
    ["command", () => ps.updateItem(uid, (x) => cat.changeCommand(x, pick([16, 18, 19, 20, 21, 22, 82, 177])))],
    ["frame", () => ps.updateItem(uid, (x) => ({ ...x, frame: pick([0, 3, 10]) }))],
    ["insert", () => ps.insertItem(wp(int(20), pick([16, 16, 18, 22])), at, "mission")],
    ["remove", () => uids.length > 6 && ps.removeItem(uid)],
    ["move", () => ps.moveItem(uid, pick([-1, 1]))],
    ["reverse", () => ps.reverseItems()],
    ["home", () => ps.setHome(39.9 + int(10) / 100, -87, int(300))],
    ["lock", () => ps.setLock([uid], pick(["pos", "alt", "dist", "bearing", "aoc"]), pick([true, false]))],
    ["leg", () => ps.editLeg(uid, "dist", 500 + int(2000))],
    ["undo", () => ps.undo()],
    ["redo", () => ps.redo()],
    ["raw", () => settings.setSetting("plan.rawParams", int(4) === 0)],
    ["units", () => settings.setSetting("units.v2", pick([{}, { alt: "ft" }, { dist: "nmi" }]))],
    ["coordinates", () => settings.setSetting("coords.format.v1", pick(["dd", "dd", "utm"]))],
    ["vehicle", () => settings.setSetting("plan.family", pick([cat.PLANE, cat.PLANE, cat.COPTER]))],
    ["column width", () => settings.setSetting("plan.colWidths", { alt: 60 + int(60) })],
    ["terrain off", () => off.terrainOffStore.set(pick([null, { plane: true, text: "TERRAIN_ENABLE is 0" }]) as never)],
    ["hover a row", over("td", (e) => fireEvent.mouseOver(e))],
    ["leave a row", () => t.row(at) && fireEvent.mouseLeave(t.row(at))],
    ["hover a leg", over(".leg-val", (e) => fireEvent.mouseEnter(e))],
    ["leave a leg", over(".leg-val", (e) => fireEvent.mouseLeave(e))],
    ["focus a leg", over(".leg-val input", (e) => fireEvent.focus(e))],
    ["blur a leg", over(".leg-val input", (e) => fireEvent.blur(e))],
    ["click a leg", over(".leg-val", (e) => fireEvent.mouseDown(e, { button: 0 }))],
    ["position menu", over('td[data-col="lat"]', (e) => fireEvent.contextMenu(e))],
    ["enter as UTM", () => [...document.querySelectorAll("button")].find((b) => b.textContent === "Enter as UTM…")?.click()],
    [
      "drag",
      over(".drag-handle", (e) => {
        fireEvent.pointerDown(e, { button: 0, clientY: 10 });
        fireEvent.pointerMove(e, { clientY: pick([-60, 60]) });
      }),
    ],
    ["drop", over(".drag-handle", (e) => fireEvent.pointerCancel(e))],
  ]);
}

/** Random steps, each followed by the comparison: the first step that left a row stale, or null. */
async function firstStale(t: Table, seed: number, steps: number, step: typeof missionStep) {
  const rnd = random(seed);
  const done: string[] = [];
  for (let n = 0; n < steps; n++) {
    const [name, run] = step(t, rnd);
    done.push(name);
    act(run);
    await settle();
    const [shown, fresh] = await t.shownAndFresh();
    if (shown !== fresh) return { n, steps: done.slice(-4), shown, fresh };
  }
  return null;
}

describe("the mission table's rows", () => {
  it("never show anything stale, whatever is edited, selected, hovered or dragged", async () => {
    const t = await table(HOME, MISSION);
    expect(t.row(0)).toBeTruthy();
    expect(await firstStale(t, 7, 250, missionStep)).toBeNull();
  }, 60_000);

  it("never show anything stale in a fence", async () => {
    const poly = [wp(1, 5001), wp(2, 5001), wp(3, 5001)].map((v) => ({ ...v, param1: 3 }));
    const t = await table(null, [...poly, { ...wp(5, 5003), param1: 50 }, ...poly.map((v) => ({ ...v, command: 5002 }))], "fence");
    const step: typeof missionStep = (t, { int, pick }) => {
      const uid = pick(t.uids());
      return pick<[string, () => void]>([
        ["select", () => ps.select(uid)],
        ["remove", () => t.uids().length > 3 && ps.removeItem(uid)],
        ["move", () => ps.moveItem(uid, pick([-1, 1]))],
        ["type", () => ps.setFenceType(uid, pick([5001, 5002]), cat.changeCommand)],
        ["corner", () => ps.addVertex(40 + int(9) / 100, -87, ps.fenceStore.get().items.find((i) => i.poly !== undefined)?.poly ?? ps.newPolygonId(), true)],
        ["circle", () => ps.addCircle(40, -87, 50 + int(50), true)],
        ["undo", () => ps.undo()],
      ]);
    };
    expect(await firstStale(t, 3, 60, step)).toBeNull();
  }, 60_000);

  it("are made again only where a click or an edit changes them", async () => {
    const t = await table(
      HOME,
      Array.from({ length: 60 }, (_, i) => wp(i + 1)),
    );
    const made = async (f: () => void) => {
      rows.renders = 0;
      act(f);
      await settle();
      return rows.renders;
    };
    const uids = t.uids();
    // The row and the ones its lit legs run to.
    expect(await made(() => ps.select(uids[10]))).toBeLessThanOrEqual(4);
    expect(t.row(10).classList.contains("selected")).toBe(true);
    expect(await made(() => ps.select(uids[40]))).toBeLessThanOrEqual(8);
    expect(await made(() => ps.editPoint(uids[20], { alt: 125 }))).toBeLessThanOrEqual(4);
  });

  it("follow a drag on the map a few times a second where in view, and all show where it ended at once", async () => {
    /** The table's first four rows are in view (jsdom has no layout). */
    const VIEW = 4;
    const t = await table(
      HOME,
      Array.from({ length: 12 }, (_, i) => wp(i + 1)),
    );
    vi.stubGlobal(
      "IntersectionObserver",
      class {
        constructor(private tell: (es: { target: Element; isIntersecting: boolean }[]) => void) {}
        observe(target: Element) {
          this.tell([{ target, isIntersecting: [...t.body().querySelectorAll("tr:not(.home-row)")].indexOf(target) < VIEW }]);
        }
        disconnect() {}
      },
    );
    const uids = t.uids();
    // Every leg after the first keeps its length and bearing: one waypoint dragged moves them all.
    act(() => (["dist", "bearing"] as const).forEach((a) => ps.setLock(uids.slice(1), a, true)));
    await settle();
    const lat = (i: number) => ps.planStore.get().items[i].x;
    const shown = (i: number) => Number(t.row(i).querySelector<HTMLInputElement>('td[data-col="lat"] input')!.value);
    const was = shown(11);
    const seen = new Set<number>();
    rows.renders = 0;
    act(() => ps.beginPointDrag());
    for (let k = 1; k <= 20; k++) {
      const before = lat(0);
      act(() => ps.dragPoint(uids[6], 40.07 + k / 5000, -86.99));
      expect(lat(0)).not.toBe(before); // the plan (and so the map) at every move
      await act(() => vi.advanceTimersByTimeAsync(50));
      seen.add(shown(0));
    }
    expect(seen.size).toBeGreaterThanOrEqual(4); // in a second
    expect(shown(11)).toBe(was); // out of view: once it ends
    expect(rows.renders).toBeLessThanOrEqual(6 * VIEW);
    act(() => {
      ps.dragPoint(uids[6], 40.09, -86.98);
      ps.endPointDrag();
    });
    uids.forEach((_, i) => expect(shown(i)).toBeCloseTo(lat(i), 6));
  });

  /** An IntersectionObserver told by the test which rows are in view: the first `view` rows of
   *  the table when it starts watching one, and any row at `scrollTo`. */
  const viewStub = (t: Awaited<ReturnType<typeof table>>, view: number) => {
    const io = { watched: new Set<Element>(), tell: (_: { target: Element; isIntersecting: boolean }[]) => {} };
    vi.stubGlobal(
      "IntersectionObserver",
      class {
        constructor(tell: typeof io.tell) {
          io.tell = tell;
        }
        observe(target: Element) {
          io.watched.add(target);
          io.tell([{ target, isIntersecting: [...t.body().querySelectorAll("tr:not(.home-row)")].indexOf(target) < view }]);
        }
        disconnect() {
          io.watched.clear();
        }
      },
    );
    return { watched: io.watched, scrollTo: (target: Element) => io.tell([{ target, isIntersecting: true }]) };
  };

  it("show a row's values once it scrolls into view during a drag, though the drag pauses", async () => {
    const t = await table(
      HOME,
      Array.from({ length: 12 }, (_, i) => wp(i + 1)),
    );
    const io = viewStub(t, 4);
    const uids = t.uids();
    act(() => (["dist", "bearing"] as const).forEach((a) => ps.setLock(uids.slice(1), a, true)));
    await settle();
    const shown = (i: number) => Number(t.row(i).querySelector<HTMLInputElement>('td[data-col="lat"] input')!.value);
    act(() => ps.beginPointDrag());
    act(() => ps.dragPoint(uids[6], 40.08, -86.99));
    await settle();
    const lat11 = ps.planStore.get().items[11].x;
    expect(shown(11)).not.toBeCloseTo(lat11, 6); // held: out of view
    act(() => io.scrollTo(t.row(11)));
    await settle(); // no move: the drag paused
    expect(shown(11)).toBeCloseTo(lat11, 6);
    act(() => ps.endPointDrag());
  });

  it("watch a row made during a drag (an undo), so it follows the drag where in view", async () => {
    const t = await table(
      HOME,
      Array.from({ length: 12 }, (_, i) => wp(i + 1)),
    );
    const io = viewStub(t, 4);
    const uids = t.uids();
    act(() => (["dist", "bearing"] as const).forEach((a) => ps.setLock(uids.slice(1), a, true)));
    await settle();
    const shown = (i: number) => Number(t.row(i).querySelector<HTMLInputElement>('td[data-col="lat"] input')!.value);
    act(() => ps.beginPointDrag());
    act(() => ps.removeItem(uids[1]));
    await settle();
    act(() => ps.undo());
    await settle();
    expect(io.watched.has(t.row(1))).toBe(true);
    act(() => ps.dragPoint(uids[6], 40.08, -86.99));
    await settle();
    expect(shown(1)).toBeCloseTo(ps.planStore.get().items[1].x, 6);
    act(() => ps.endPointDrag());
  });

  it("lock every selected row from a row made before the selection grew", async () => {
    const t = await table(
      HOME,
      Array.from({ length: 12 }, (_, i) => wp(i + 1)),
    );
    const uids = t.uids();
    act(() => ps.selectMany([uids[1], uids[4]]));
    await settle();
    act(() => ps.toggleSelect(uids[9]));
    await settle();
    fireEvent.click(t.row(1).querySelector('td[data-col="alt"] .lock-btn')!);
    expect(ps.planStore.get().items.flatMap((x, i) => (ps.locksOf(x).includes("alt") ? [i] : []))).toEqual([1, 4, 9]);
  });
});

describe("the Runway column", () => {
  it("shows once the plan has a runway, and holds the selected rows on its approach or lets them go", async () => {
    const t = await table(null, [wp(1), wp(2), wp(3, 20)]);
    const cells = () => [...t.body().querySelectorAll<HTMLSelectElement>('td[data-col="runway"] select')];
    expect(cells()).toHaveLength(0);
    act(() => void ps.putRunway({ id: 1, name: "RWY 1", lat: 40, lon: -87, endLat: 40.01, endLon: -87 }));
    await settle();
    expect(cells()).toHaveLength(2); // RETURN_TO_LAUNCH has no position to hold
    const held = () => ps.planStore.get().items.map((i) => i.runway);
    act(() => ps.selectMany(t.uids().slice(0, 2), false, "mission"));
    await settle();
    fireEvent.change(cells()[0], { target: { value: "1" } });
    await settle();
    expect(held()).toEqual([1, 1, undefined]);
    // The runway now sets the bearing between them: shown locked, not typed over.
    const bearing = () => t.body().querySelectorAll<HTMLInputElement>('td[data-col="bearing"] input')[0];
    expect(bearing().disabled).toBe(true);
    expect(bearing().closest("[title]")?.getAttribute("title")).toContain("Set by RWY 1");
    // Its padlock doesn't open: a click says why.
    fireEvent.click(bearing().parentElement!.querySelector(".lock-btn")!);
    expect(document.querySelector(".toast")?.textContent).toContain("Set by RWY 1");
    expect(ps.planStore.get().items[1].locks ?? []).toEqual([]);
    // With an approach angle, the runway sets the climb angle too.
    const angle = () => t.body().querySelectorAll<HTMLInputElement>('td[data-col="aoc"] input')[0];
    expect(angle().disabled).toBe(false);
    act(() => {
      const [r] = ps.planStore.get().runways!;
      ps.updateItem(t.uids()[0], (it) => ({ ...it, x: 39.97, y: -87, frame: 0 }), true, "mission");
      ps.updateItem(t.uids()[1], (it) => ({ ...it, x: 39.98, y: -87, frame: 0 }), true, "mission");
      ps.putRunway({ ...r, angle: 3, height: 100, heightFrame: 0 });
    });
    await settle();
    expect(angle().disabled).toBe(true);
    expect(angle().value).toBe("-3.0");
    expect(cells().map((c) => c.value)).toEqual(["1", "1"]);
    fireEvent.change(cells()[1], { target: { value: "" } });
    expect(held()).toEqual([undefined, undefined, undefined]);
    await settle();
    expect(bearing().disabled).toBe(false);
  });
});
