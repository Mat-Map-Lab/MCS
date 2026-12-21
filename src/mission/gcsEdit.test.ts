// The plan's ground stations (Antenna LOS): adding, editing and removing points, Pick on map, and
// the 3D Flight Map's per-PC setting of an older MCS read into them.
import { beforeEach, describe, expect, it } from "vitest";
import { DEFAULT_GCS, gcsStore, replaceGcs } from "./gcs";
import { addGcsPoint, freeId, gcsFromOldSetting, gcsPickStore, placePicked, removeGcsPoint, updateGcsPoint } from "./gcsEdit";

beforeEach(() => {
  gcsStore.set(DEFAULT_GCS);
  gcsPickStore.set(null);
});

describe("ground stations", () => {
  it("a new one is on, named after home's place in the list, at home's height, a color of its own", () => {
    setHomeHeight(4);
    const a = addGcsPoint(41, -87);
    const b = addGcsPoint(42, 182); // a repeated world's longitude: wrapped
    expect([a.name, b.name]).toEqual(["GCS 2", "GCS 3"]);
    expect([a.id, b.id]).toEqual([1, 2]);
    expect(a).toMatchObject({ height: 4, enabled: true });
    expect(b.lon).toBeCloseTo(-178, 9);
    expect(a.color).not.toBe(b.color);
    // A name already taken isn't given again.
    updateGcsPoint(a.id, { name: "GCS 4" });
    removeGcsPoint(b.id);
    expect(addGcsPoint(0, 0)).toMatchObject({ id: 2, name: "GCS 3" });
    expect(gcsStore.get().points.map((p) => p.name)).toEqual(["GCS 4", "GCS 3"]);
  });

  it("Pick on map places the point picked, or adds one; removing it stops the pick", () => {
    const a = addGcsPoint(41, -87);
    gcsPickStore.set(a.id);
    placePicked(40.5, -86.5);
    expect(gcsStore.get().points[0]).toMatchObject({ lat: 40.5, lon: -86.5 });
    expect(gcsPickStore.get()).toBeNull();
    gcsPickStore.set("new");
    placePicked(39, -85);
    expect(gcsStore.get().points).toHaveLength(2);
    // Nothing picking: a click places nothing.
    placePicked(1, 1);
    expect(gcsStore.get().points).toHaveLength(2);
    gcsPickStore.set(a.id);
    removeGcsPoint(a.id);
    expect(gcsPickStore.get()).toBeNull();
  });

  it("a pick ends when another plan's ground stations replace these (one of the same id there isn't it)", () => {
    const a = addGcsPoint(41, -87);
    gcsPickStore.set(a.id);
    replaceGcs({ ...DEFAULT_GCS, points: [{ ...a, name: "Other plan's", lat: 10, lon: 10 }] });
    expect(gcsPickStore.get()).toBeNull();
    placePicked(40.5, -86.5);
    expect(gcsStore.get().points[0]).toMatchObject({ lat: 10, lon: 10 });
  });

  it("ids stay a file's u32: past the highest, else the lowest free one", () => {
    expect(freeId([])).toBe(1);
    expect(freeId([3, 7])).toBe(8);
    expect(freeId([0xffff_fffe])).toBe(0xffff_ffff);
    expect(freeId([1, 2, 0xffff_ffff])).toBe(3);
  });
});

describe("the Antenna LOS setting of an older MCS", () => {
  it("at home: home is the station; a position typed meanwhile is kept, off", () => {
    expect(gcsFromOldSetting({ source: "home", height: 2.5 })).toEqual({ ...DEFAULT_GCS, homeHeight: 2.5 });
    const g = gcsFromOldSetting({ source: "home", lat: 41, lon: -87, height: 2 })!;
    expect(g.home).toBe(true);
    expect(g.points).toEqual([expect.objectContaining({ name: "GCS", lat: 41, lon: -87, height: 2, enabled: false })]);
  });

  it("typed in: home off, the position on; the second as it was, with its own height", () => {
    const g = gcsFromOldSetting({
      source: "coords",
      lat: 41,
      lon: -87,
      height: 3,
      second: false,
      lat2: 42,
      lon2: -88,
      height2: 6,
      criterion: "custom",
      customMhz: 433,
      customPct: 50,
    })!;
    expect(g).toMatchObject({ home: false, criterion: "custom", customMhz: 433, customPct: 50 });
    expect(g.points.map((p) => [p.name, p.height, p.enabled])).toEqual([
      ["GCS", 3, true],
      ["GCS 2", 6, false],
    ]);
    expect(new Set(g.points.map((p) => p.id)).size).toBe(2);
  });

  it("keeps only what it can use", () => {
    expect(gcsFromOldSetting(null)).toBeNull();
    expect(gcsFromOldSetting("x")).toBeNull();
    const g = gcsFromOldSetting({ source: "coords", lat: 95, lon: -87, criterion: "f5800", kFactor: "big", cruise: -3, second: true, lat2: 1, lon2: null })!;
    expect(g.points).toEqual([]);
    expect(g).toMatchObject({ criterion: "geometric", kFactor: DEFAULT_GCS.kFactor, cruise: null });
  });
});

function setHomeHeight(h: number) {
  gcsStore.set({ ...gcsStore.get(), homeHeight: h });
}
