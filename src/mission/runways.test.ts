// Runways: drawn with two clicks, their approach a lock the constraint solver holds with the others.
import { beforeEach, describe, expect, it, vi } from "vitest";
import { startApp } from "../test/harness";
import { distanceM } from "../core/fields";
import { alongRunway, approachStart, onCenterline, runwayHeading, runwayLength } from "./runwayGeo";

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

describe("runways", () => {
  it("two clicks draw one, in one undo step, without marking the mission changed", () => {
    rw.runwayClick(40, -87);
    expect(rw.getRunways()).toEqual([]);
    rw.runwayClick(40, -87); // on the threshold: still waiting for the far end
    expect(rw.runwayDrawingStore.get()).not.toBeNull();
    rw.runwayClick(40, -86.987);
    expect(rw.getRunways()).toMatchObject([{ id: 1, name: "RWY 1", lat: 40, lon: -87, endLat: 40, endLon: -86.987 }]);
    expect(rw.runwayDrawingStore.get()).toBeNull();
    expect(ps.planStore.get().dirty).toBe(false);
    ps.undo("mission");
    expect(rw.getRunways()).toEqual([]);
    ps.redo("mission");
    expect(rw.getRunways()).toHaveLength(1);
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
      expect(rw.setRunwayAngle(r.id, 3)).toBe(true);
      expect(rw.setRunwayHeightFrame(r.id, 0)).toBe(true);
      expect(rw.setRunwayHeight(r.id, 120)).toBe(true);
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
      rw.setRunwayAngle(r.id, null);
      expect(ps.editPoint(a, { alt: 80 })).toBe(true);
      expect(-along(a)).toBeGreaterThan(3000);
    });

    it("a locked altitude and position refuse an angle that needs another", () => {
      const { r, a } = glide();
      ps.setLock([a], "alt", true);
      ps.setLock([a], "pos", true);
      expect(rw.setRunwayAngle(r.id, 5)).toBe(false);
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
        expect(rw.setRunwayHeightFrame(r.id, frame)).toBe(true);
        expect(rw.getRunway(r.id)).toMatchObject({ heightFrame: frame, height });
        expect(item(a).z).toBeCloseTo(z, 2);
      }
      // On the ground at the threshold.
      rw.setRunwayHeightFrame(r.id, 10);
      rw.setRunwayHeight(r.id, 0);
      expect(Math.abs(high(a, 105))).toBeLessThan(0.02);
    });

    it("needs no home when the waypoints are relative to home too", () => {
      const r = draw();
      const a = add(40, -87.04);
      ps.holdOnApproach([a], r.id);
      rw.setRunwayHeightFrame(r.id, 3);
      rw.setRunwayAngle(r.id, 3);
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
      rw.setRunwayAngle(r.id, 3);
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
