// Runways: drawn with two clicks, their approach a lock the constraint solver holds with the others.
import { beforeEach, describe, expect, it, vi } from "vitest";
import { startApp } from "../test/harness";
import { distanceM } from "../core/fields";
import { runwayFeatures } from "../panels/map/runwayOverlay";
import { alongRunway, approachStart, onCenterline, reversed, runwayHeading, runwayLength } from "./runwayGeo";
import { runwayDims } from "./runwayDims";
import { runwayEndLabels } from "./runwayNames";

let ps: typeof import("./planStore");
let rw: typeof import("./runways");
let pf: typeof import("./planFile");

beforeEach(async () => {
  await startApp({ connected: false });
  ps = await import("./planStore");
  rw = await import("./runways");
  pf = await import("./planFile");
});

/** A runway landed on heading 090, 1.1 km long, at 40°N. */
const draw = () => {
  rw.runwayClick(40, -87);
  rw.runwayClick(40, -86.987);
  return rw.getRunways()[0];
};
const add = (lat: number, lon: number) => {
  ps.addItem(ps.newWaypoint(lat, lon), true, "mission");
  return ps.planStore.get().items.at(-1)!.uid;
};
const item = (uid: number) => ps.planStore.get().items.find((i) => i.uid === uid)!;
/** How far (m) a waypoint is from the runway's extended centerline. */
const off = (uid: number) => {
  const r = rw.getRunways()[0];
  const { x, y } = item(uid);
  const p = onCenterline(r, alongRunway(r, x, y));
  return distanceM(p.lat, p.lon, x, y);
};
const along = (uid: number) => alongRunway(rw.getRunways()[0], item(uid).x, item(uid).y);
const move = (id: number, end: 0 | 1, lat: number, lon: number) => rw.moveRunwayEnd(id, end, lat, lon);

describe("runway geometry", () => {
  it("puts a distance back where it was measured, before and past the threshold, across the 180th meridian", () => {
    const r = { lat: -17, lon: 179.99, endLat: -17.01, endLon: -179.99 };
    for (const m of [-5000, -1, 0, 800, 5000]) {
      const p = onCenterline(r, m);
      expect(Math.abs(p.lon)).toBeLessThanOrEqual(180);
      expect(alongRunway(r, p.lat, p.lon)).toBeCloseTo(m, 3);
    }
  });
  it("draws the approach past the last waypoint held on it", () => {
    const r = { lat: 40, lon: -87, endLat: 40, endLon: -86.99 };
    const far = approachStart(r, [onCenterline(r, -8000)]);
    expect(alongRunway(r, far.lat, far.lon)).toBeCloseTo(-8800, 0);
  });
});

describe("runway dimensions", () => {
  const r = { lat: 40, lon: -87, endLat: 40, endLon: -86.987 };
  const held = [-3000, -1200, 500, runwayLength(r) + 800].map((m, i) => ({ ...onCenterline(r, m), n: i + 4, end: m < 550 ? (0 as const) : (1 as const) }));

  it("measure each held waypoint from the nearer end; one over the runway has none", () => {
    const { labels } = runwayDims(r, held);
    expect(labels.map((l) => [l.n, Math.round(l.m)])).toEqual([
      [5, 1200],
      [4, 3000],
      [7, 800],
    ]);
    // Halfway along its line, the farther ones farther out.
    expect(alongRunway(r, labels[1].at[1], labels[1].at[0])).toBeCloseTo(-1500, 0);
    const out = labels.map(({ at: [lon, lat] }) => {
      const p = onCenterline(r, alongRunway(r, lat, lon));
      return distanceM(p.lat, p.lon, lat, lon);
    });
    expect(out[1]).toBeCloseTo(2 * out[0], 0);
  });

  it("are drawn with the waypoint's number and distance, only when turned on", () => {
    const runway = { id: 1, name: "RWY 09/27", ...r };
    const texts = (on: boolean) => runwayFeatures([runway], () => held, null, on).features.flatMap((f) => f.properties.text ?? []);
    expect(texts(true)).toEqual(["WP 5 [1200 m]", "WP 4 [3000 m]", "WP 7 [800 m]"]);
    expect(texts(false)).toEqual([]);
  });
});

describe("runways", () => {
  it("two clicks draw one, in one undo step, without marking the mission changed", () => {
    rw.runwayClick(40, -87);
    expect(rw.getRunways()).toEqual([]);
    rw.runwayClick(40, -87); // on the threshold: still waiting for the far end
    expect(rw.runwayDrawingStore.get()).not.toBeNull();
    rw.runwayClick(40, -86.987);
    expect(rw.getRunways()).toMatchObject([{ id: 1, name: "RWY 09/27", lat: 40, lon: -87, endLat: 40, endLon: -86.987 }]);
    expect(rw.runwayDrawingStore.get()).toBeNull();
    expect(ps.planStore.get().dirty).toBe(false);
    ps.undo("mission");
    expect(rw.getRunways()).toEqual([]);
    ps.redo("mission");
    expect(rw.getRunways()).toHaveLength(1);
  });

  it("is named by its magnetic headings, which a turn changes, until it is given a name", () => {
    const r = draw();
    const name = () => rw.getRunway(r.id)!.name;
    rw.reverseRunway(r.id); // the same strip
    expect(name()).toBe("RWY 09/27");
    rw.reverseRunway(r.id);
    rw.setRunwayHeading(r.id, 356); // 4° west declination: 360 magnetic
    expect(name()).toBe("RWY 18/36");
    ps.undo("mission");
    expect(name()).toBe("RWY 09/27");
    draw();
    const second = () => rw.getRunways()[1];
    expect(second().name).toBe("RWY 09/27 (2)");
    rw.setRunwayLength(second().id, 500);
    expect(second().name).toBe("RWY 09/27 (2)");
    rw.renameRunway(r.id, "Grass strip");
    rw.setRunwayHeading(r.id, 200);
    expect(name()).toBe("Grass strip");
  });

  it("each end is tagged with its own direction's number, as the name has it", () => {
    const r = draw();
    expect(runwayEndLabels(r)).toEqual(["09", "27"]);
    expect(runwayEndLabels({ ...r, ...reversed(r) })).toEqual(["27", "09"]);
    expect(runwayEndLabels({ ...r, name: "Field 27R/09L" })).toEqual(["09L", "27R"]);
    expect(runwayEndLabels({ ...r, name: "Grass strip" })).toEqual(["Grass strip", ""]);
    expect(runwayEndLabels({ ...r, name: "Strip 1/2" })).toEqual(["Strip 1/2", ""]);
  });

  it("the approach to both ends is drawn, each out past the waypoints held there", () => {
    const r = draw();
    const past = onCenterline(r, runwayLength(r) + 8000);
    const lines = runwayFeatures([r], () => [{ ...past, n: 1, end: 1 }], null).features.filter((f) => f.properties.kind === "approach");
    const ends = lines.map((f) => {
      const [lon, lat] = (f.geometry.coordinates as [number, number][]).at(-1)!;
      return alongRunway(r, lat, lon);
    });
    expect(ends).toHaveLength(2);
    expect(ends[0]).toBeCloseTo(-3000, 0);
    expect(ends[1]).toBeCloseTo(runwayLength(r) + 8800, 0);
  });

  it("a waypoint held on the approach goes to its nearest point, and slides along it when dragged", () => {
    const r = draw();
    const a = add(40.002, -87.03);
    expect(ps.holdOnApproach([a], r.id)).toBe(true);
    expect(off(a)).toBeLessThan(0.02);
    // Straight across: 0.002° of latitude, and what the great circle bows from the parallel.
    expect(Math.abs(distanceM(40.002, -87.03, item(a).x, item(a).y) - 222.4)).toBeLessThan(1);
    ps.beginPointDrag();
    ps.dragPoint(a, 40.01, -87.05);
    ps.endPointDrag();
    expect(off(a)).toBeLessThan(0.02);
    expect(item(a).y).toBeCloseTo(-87.05, 3);
    // Free again: it goes where it is put.
    ps.holdOnApproach([a], null);
    ps.dragPoint(a, 40.01, -87.05);
    expect(item(a).x).toBeCloseTo(40.01, 9);
  });

  it("the waypoints go with the runway, as far from the threshold as they were, their other locks holding", () => {
    const r = draw();
    const a = add(40, -87.04);
    const b = add(40, -87.02);
    const c = add(40, -87);
    ps.holdOnApproach([a, b, c], r.id);
    ps.setLock([c], "aoc", true);
    ps.setLock([b], "dist", true);
    const was = [a, b, c].map(along);
    // Turned and moved.
    expect(move(r.id, 1, 40.009, -86.99)).toBe(true);
    expect(move(r.id, 0, 40.001, -87.002)).toBe(true);
    [a, b, c].forEach((u, i) => {
      expect(off(u)).toBeLessThan(0.02);
      expect(along(u)).toBeCloseTo(was[i], 1);
    });
    expect(ps.planStore.get().dirty).toBe(true);
    // Landed the other way: the approach is at the other end.
    const r2 = rw.getRunway(r.id)!;
    rw.reverseRunway(r.id);
    expect(rw.getRunway(r.id)).toMatchObject({ lat: r2.endLat, lon: r2.endLon, endLat: r2.lat, endLon: r2.lon });
    expect(along(a)).toBeCloseTo(was[0], 1);
    ps.undo("mission");
    expect(rw.getRunway(r.id)).toEqual(r2);
    expect(along(a)).toBeCloseTo(was[0], 1);
  });

  it("a waypoint past the far end keeps its distance from that end when the runway gets longer", () => {
    const r = draw();
    const p = onCenterline(r, runwayLength(r) + 900);
    const a = add(p.lat, p.lon);
    ps.holdOnApproach([a], r.id);
    rw.setRunwayLength(r.id, 2000);
    expect(along(a)).toBeCloseTo(2900, 1);
  });

  it("a drag of an end is one undo step, and drifts nothing", () => {
    const r = draw();
    const a = add(40, -87.05);
    ps.holdOnApproach([a], r.id);
    const before = { ...item(a) };
    const was = along(a);
    ps.beginPointDrag();
    for (let k = 1; k <= 200; k++) rw.moveRunwayEnd(r.id, 1, 40 + k * 1e-4, -86.987, true);
    ps.endPointDrag();
    expect(along(a)).toBeCloseTo(was, 1);
    ps.undo("mission");
    expect(item(a)).toEqual(before);
    expect(rw.getRunway(r.id)).toEqual(r);
  });

  it("a locked position on the approach refuses what would take it off", () => {
    const r = draw();
    const a = add(40.002, -87.03);
    ps.setLock([a], "pos", true);
    expect(ps.holdOnApproach([a], r.id)).toBe(false);
    expect(item(a).runway).toBeUndefined();
    ps.setLock([a], "pos", false);
    ps.holdOnApproach([a], r.id);
    ps.setLock([a], "pos", true);
    const plan = ps.planStore.get();
    expect(move(r.id, 1, 40.009, -86.99)).toBe(false);
    expect(ps.planStore.get()).toBe(plan);
  });

  it("heading and length typed turn and stretch it about its threshold", () => {
    const r = draw();
    rw.setRunwayHeading(r.id, 200);
    rw.setRunwayLength(r.id, 750);
    const now = rw.getRunway(r.id)!;
    expect(runwayHeading(now)).toBeCloseTo(200, 6);
    expect(runwayLength(now)).toBeCloseTo(750, 3);
    expect([now.lat, now.lon]).toEqual([r.lat, r.lon]);
    expect(rw.setRunwayLength(r.id, 0)).toBe(false);
  });

  it("Unlock frees a waypoint, deleting the runway frees them all, where they are", () => {
    const r = draw();
    const a = add(40, -87.03);
    const b = add(40, -87.02);
    ps.holdOnApproach([a, b], r.id);
    ps.clearLocks([a]);
    expect([item(a).runway, item(b).runway]).toEqual([undefined, r.id]);
    const at = item(b).x;
    ps.removeRunway(r.id);
    expect(ps.planStore.get().runways).toBeUndefined();
    expect(item(b)).toMatchObject({ x: at });
    expect(item(b).runway).toBeUndefined();
    ps.undo("mission");
    expect(item(b).runway).toBe(r.id);
  });

  describe("with an approach angle", () => {
    const tan3 = Math.tan((3 * Math.PI) / 180);
    /** How far (m) a waypoint relative to home (100 m) is above the glide path to a threshold at `elev` (AMSL). */
    const high = (uid: number, elev: number) => item(uid).z + 100 - elev - tan3 * Math.max(0, -along(uid));
    const glide = () => {
      const r = draw();
      ps.setHome(40.01, -87, 100);
      const a = add(40, -87.04);
      const b = add(40, -87.02);
      ps.holdOnApproach([a, b], r.id);
      expect(rw.setRunwayAngle(r.id, 0, 3)).toBe(true);
      expect(rw.setRunwayHeightFrame(r.id, 0, 0)).toBe(true);
      expect(rw.setRunwayHeight(r.id, 0, 120)).toBe(true);
      return { r, a, b };
    };

    it("puts the held waypoints on the glide path, and keeps them on it as they are dragged and the runway turns", () => {
      const { r, a, b } = glide();
      for (const u of [a, b]) expect(Math.abs(high(u, 120))).toBeLessThan(0.02);
      const z = item(a).z;
      ps.beginPointDrag();
      ps.dragPoint(a, 40, -87.06);
      ps.endPointDrag();
      expect(item(a).z).toBeGreaterThan(z + 50);
      expect(move(r.id, 1, 40.009, -86.99)).toBe(true);
      for (const u of [a, b]) {
        expect(Math.abs(high(u, 120))).toBeLessThan(0.02);
        expect(off(u)).toBeLessThan(0.02);
      }
    });

    it("an altitude typed slides the waypoint along to where the path is that high; past the threshold it is level", () => {
      const { r, a } = glide();
      expect(ps.editPoint(a, { alt: 80 })).toBe(true);
      expect(item(a).z).toBeCloseTo(80, 6);
      expect(-along(a)).toBeCloseTo(60 / tan3, 0);
      const c = add(40, -86.995);
      ps.holdOnApproach([c], r.id);
      expect(item(c).z).toBeCloseTo(20, 2);
    });

    it("follows home's altitude and an absolute frame; cleared, the altitudes are free", () => {
      const { r, a, b } = glide();
      const amsl = item(a).z + 100;
      ps.setHome(40.01, -87, 70);
      expect(item(a).z).toBeCloseTo(amsl - 70, 1);
      ps.updateItem(b, (it) => ({ ...it, frame: 0 }), true, "mission");
      expect(item(b).z).toBeCloseTo(120 + tan3 * -along(b), 1);
      rw.setRunwayAngle(r.id, 0, null);
      expect(ps.editPoint(a, { alt: 80 })).toBe(true);
      expect(-along(a)).toBeGreaterThan(3000);
    });

    it("a locked altitude and position refuse an angle that needs another", () => {
      const { r, a } = glide();
      ps.setLock([a], "alt", true);
      ps.setLock([a], "pos", true);
      expect(rw.setRunwayAngle(r.id, 0, 5)).toBe(false);
      expect(rw.getRunway(r.id)!.angle).toBe(3);
    });

    it("its elevation can be from sea level, home or the ground, and stays where it is when that changes", () => {
      const { r, a } = glide();
      ps.putRunway({ ...rw.getRunway(r.id)!, ground: 105 });
      const z = item(a).z;
      for (const [frame, height] of [
        [3, 20],
        [10, 15],
        [0, 120],
      ]) {
        expect(rw.setRunwayHeightFrame(r.id, 0, frame)).toBe(true);
        expect(rw.getRunway(r.id)).toMatchObject({ heightFrame: frame, height });
        expect(item(a).z).toBeCloseTo(z, 2);
      }
      // On the ground at the threshold.
      rw.setRunwayHeightFrame(r.id, 0, 10);
      rw.setRunwayHeight(r.id, 0, 0);
      expect(Math.abs(high(a, 105))).toBeLessThan(0.02);
    });

    it("each end has its own: a waypoint takes that of the end it is nearer to, and Reverse leaves them in place", () => {
      const { r, a, b } = glide();
      const L = runwayLength(r);
      const p = onCenterline(r, L + 1000);
      const c = add(p.lat, p.lon);
      ps.updateItem(c, (it) => ({ ...it, z: 77 }), true, "mission");
      ps.holdOnApproach([c], r.id);
      expect(item(c).z).toBe(77); // no angle on that side: free
      rw.setRunwayHeightFrame(r.id, 1, 3);
      rw.setRunwayHeight(r.id, 1, 10);
      const near = [a, b].map((u) => item(u).z);
      expect(rw.setRunwayAngle(r.id, 1, 6)).toBe(true);
      const tan6 = Math.tan((6 * Math.PI) / 180);
      expect(item(c).z).toBeCloseTo(10 + tan6 * 1000, 1);
      expect([a, b].map((u) => item(u).z)).toEqual(near);
      // Dragged across the runway, it is on the other end's path.
      const q = onCenterline(r, -1500);
      ps.beginPointDrag();
      ps.dragPoint(c, q.lat, q.lon);
      ps.endPointDrag();
      expect(Math.abs(high(c, 120))).toBeLessThan(0.02);
      // An altitude below this end's path is refused, not found on the other side.
      expect(ps.editPoint(c, { alt: 15 })).toBe(false);
      expect(along(c)).toBeCloseTo(-1500, 0);
      rw.reverseRunway(r.id);
      expect(rw.getRunway(r.id)).toMatchObject({ angle: 6, height: 10, heightFrame: 3, far: { angle: 3, height: 120, heightFrame: 0 } });
      expect(item(c).z).toBeCloseTo(10 + tan6 * 1500, 1);
    });

    it("leads to its aim point: that much farther down the runway, from either end", () => {
      const { r, a } = glide();
      const L = runwayLength(r);
      const c = add(onCenterline(r, L + 1000).lat, onCenterline(r, L + 1000).lon);
      ps.holdOnApproach([c], r.id);
      rw.setRunwayHeightFrame(r.id, 1, 0);
      rw.setRunwayHeight(r.id, 1, 120);
      rw.setRunwayAngle(r.id, 1, 3);
      for (const [aim, share] of [
        ["quarter", 1 / 4],
        ["third", 1 / 3],
        ["half", 1 / 2],
        ["end", 1],
        ["start", 0],
      ] as const) {
        expect(rw.setRunwayAim(r.id, 0, aim)).toBe(true);
        expect(rw.setRunwayAim(r.id, 1, aim)).toBe(true);
        expect(item(a).z + 100 - 120).toBeCloseTo(tan3 * (share * L - along(a)), 1);
        expect(item(c).z + 100 - 120).toBeCloseTo(tan3 * (1000 + share * L), 1);
      }
    });

    it("a landing goes to the aim point of the end it is flown to, and with it until it is moved by hand", () => {
      const { r, b } = glide();
      const L = runwayLength(r);
      rw.setRunwayAim(r.id, 0, "third");
      const c = add(40.004, -86.98); // drawn past the far end, but flown to from the west
      ps.updateItem(c, (it) => ({ ...it, command: 21 }), true, "mission");
      ps.holdOnApproach([c], r.id);
      const onAim = (share: number) => {
        expect(along(c)).toBeCloseTo(share * L, 1);
        expect(off(c)).toBeLessThan(0.02);
        expect(item(c).z + 100).toBeCloseTo(120, 1);
      };
      onAim(1 / 3);
      expect(rw.heldPoints(r.id, ps.planStore.get().items).map((p) => p.end)).toEqual([0, 0, 0]);
      // Past the middle it is still this end's.
      rw.setRunwayAim(r.id, 0, "end");
      onAim(1);
      rw.setRunwayAim(r.id, 0, "half");
      onAim(1 / 2);
      const p = onCenterline(r, 200);
      ps.beginPointDrag();
      ps.dragPoint(c, p.lat, p.lon);
      ps.endPointDrag();
      rw.setRunwayAim(r.id, 0, "quarter");
      expect(along(c)).toBeCloseTo(200, 1);
      // A held waypoint made a landing goes there too, in one undo step.
      const was = { ...item(b) };
      ps.updateItem(b, (it) => ({ ...it, command: 21 }), true, "mission");
      expect(along(b)).toBeCloseTo(L / 4, 1);
      ps.undo("mission");
      expect(item(b)).toEqual(was);
    });

    it("looks up the ground at each end's aim point, again when that moves", async () => {
      const { api } = await import("../core/api");
      const at = vi
        .spyOn(api, "terrainAt")
        .mockImplementation((_lat, lon) => Promise.resolve({ elevation: Math.round((lon + 87) * 1e4), status: "ok" } as never));
      const r = draw();
      rw.setRunwayAngle(r.id, 1, 3);
      await vi.waitFor(() => expect(rw.getRunway(r.id)!.far?.ground).toBe(130));
      expect(rw.getRunway(r.id)!.ground).toBeUndefined();
      rw.setRunwayAim(r.id, 1, "half");
      await vi.waitFor(() => expect(rw.getRunway(r.id)!.far?.ground).toBe(65));
      at.mockRestore();
    });

    it("needs no home when the waypoints are relative to home too", () => {
      const r = draw();
      const a = add(40, -87.04);
      ps.holdOnApproach([a], r.id);
      rw.setRunwayHeightFrame(r.id, 0, 3);
      rw.setRunwayAngle(r.id, 0, 3);
      expect(item(a).z).toBeCloseTo(tan3 * -along(a), 1);
    });

    it("looks up the ground at the threshold, again when it moves, in the undo step that needed it", async () => {
      const { api } = await import("../core/api");
      const at = vi.spyOn(api, "terrainAt").mockResolvedValue({ elevation: 150, status: "ok" } as never);
      const r = draw();
      ps.setHome(40.01, -87, 100);
      const a = add(40, -87.04);
      ps.holdOnApproach([a], r.id);
      const z = item(a).z;
      at.mockClear();
      rw.setRunwayAngle(r.id, 0, 3);
      await vi.waitFor(() => expect(rw.getRunway(r.id)!.ground).toBe(150));
      expect(Math.abs(high(a, 150))).toBeLessThan(0.02);
      at.mockResolvedValue({ elevation: 90, status: "ok" } as never);
      move(r.id, 0, 40, -87.001);
      await vi.waitFor(() => expect(rw.getRunway(r.id)!.ground).toBe(90));
      expect(Math.abs(high(a, 90))).toBeLessThan(0.02);
      ps.undo("mission");
      expect(rw.getRunway(r.id)!.ground).toBe(150);
      ps.undo("mission");
      expect(item(a).z).toBe(z);
      expect(rw.getRunway(r.id)!.angle).toBeUndefined();
    });
  });

  it("holds a loiter with a tangent entry, but not the entry waypoint the editor makes for it", () => {
    const r = draw();
    add(40.03, -87.08);
    const c = add(40.002, -87.04);
    ps.updateItem(c, (it) => ({ ...it, command: 18, param1: 2, param3: 100 }), true, "mission");
    ps.setTangentEntry([c], true);
    const entry = () => ps.planStore.get().items.find((i) => i.entryPoint)!;
    expect(ps.canHold(entry())).toBe(false);
    expect(ps.holdOnApproach([entry().uid, c], r.id)).toBe(true);
    expect(off(c)).toBeLessThan(0.02);
    expect(entry().runway).toBeUndefined();
    expect(item(c)).toMatchObject({ runway: r.id, tangentEntry: true });
    expect(ps.toMission("mission").items.some((i) => "runway" in i || "tangentEntry" in i)).toBe(false);
    const radius = () => distanceM(entry().x, entry().y, item(c).x, item(c).y);
    const was = radius();
    const at = { ...entry() };
    // Moved with the runway, the entry is still on its circle.
    expect(move(r.id, 1, 40.009, -86.99)).toBe(true);
    expect(entry().x).not.toBe(at.x);
    expect(radius()).toBeCloseTo(was, 1);
  });

  it("is kept in the plan file with what it holds, and never sent", () => {
    const r = draw();
    const a = add(40, -87.03);
    ps.holdOnApproach([a], r.id);
    ps.moveItem(a, -1);
    ps.updateItem(a, (it) => ({ ...it, param1: 2 }), true, "mission");
    const file = JSON.parse(JSON.stringify(pf.toPlanFile()));
    expect(file.runways).toEqual([r]);
    expect(ps.toMission("mission").items[0]).not.toHaveProperty("runway");
    ps.removeRunway(r.id);
    pf.applyPlanFile(file, "keep");
    expect(rw.getRunways()).toEqual([r]);
    expect(ps.planStore.get().items[0].runway).toBe(r.id);
    // A file whose runway is missing: held on none.
    pf.applyPlanFile({ ...file, runways: undefined }, "keep");
    expect(ps.planStore.get().items[0].runway).toBeUndefined();
  });
});
