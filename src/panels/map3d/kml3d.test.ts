import { describe, expect, it } from "vitest";
import type { KmlShape } from "../../core/types";
import type { MapOverlay } from "../../mission/overlays";
import { airLines, groundPoints, rgba, splitOverlays } from "./kml3d";

const overlay = (shapes: KmlShape[], visible = true): MapOverlay => ({ id: 1, name: "t", file: "t.kml", color: "#ff0000", visible, shapes });
const line = (mode: "clampToGround" | "relativeToGround" | "absolute"): KmlShape => ({
  type: "line", name: "l", points: [[36, -112], [36.01, -112.01]], alts: [100, 200], altitudeMode: mode,
});

describe("splitOverlays", () => {
  it("drapes clampToGround shapes and keeps the rest for 3D", () => {
    const { draped, air } = splitOverlays([overlay([line("clampToGround"), line("absolute")])]);
    expect(draped.features).toHaveLength(1);
    expect(draped.features[0].geometry).toEqual({ type: "LineString", coordinates: [[-112, 36], [-112.01, 36.01]] });
    expect(air).toHaveLength(1);
  });
  it("treats shapes saved without an altitude mode as on the ground, and skips hidden overlays", () => {
    const old = { type: "line", name: "old", points: [[36, -112], [36.01, -112]] } as unknown as KmlShape;
    expect(splitOverlays([overlay([old])]).draped.features).toHaveLength(1);
    expect(splitOverlays([overlay([old], false)]).draped.features).toHaveLength(0);
  });
});

describe("airLines", () => {
  it("absolute: the altitudes as given", () => {
    expect(airLines(line("absolute"), () => 999)).toEqual([[[-112, 36, 100], [-112.01, 36.01, 200]]]);
  });
  it("relativeToGround: above the ground under each point", () => {
    expect(airLines(line("relativeToGround"), (i) => [1000, 1500][i])).toEqual([[[-112, 36, 1100], [-112.01, 36.01, 1700]]]);
  });
  it("a point: a line from the ground up to it", () => {
    const p: KmlShape = { type: "point", name: "p", lat: 36, lon: -112, alt: 50, altitudeMode: "relativeToGround" };
    expect(airLines(p, () => 800)).toEqual([[[-112, 36, 800], [-112, 36, 850]]]);
  });
  it("a polygon: its ring closed", () => {
    const poly: KmlShape = { type: "polygon", name: "a", outer: [[36, -112], [36, -112.01], [36.01, -112]], holes: [], outerAlts: [500, 510, 520], altitudeMode: "absolute" };
    const [ring] = airLines(poly, () => 0)!;
    expect(ring).toHaveLength(4);
    expect(ring[3]).toEqual(ring[0]);
  });
  it("a hole at its own altitudes, above the ground under each of its points", () => {
    const poly: KmlShape = {
      type: "polygon", name: "a", outer: [[36, -112], [36, -112.01], [36.01, -112]], holes: [[[36.002, -112.002], [36.002, -112.004], [36.004, -112.002]]],
      outerAlts: [10, 10, 10], holeAlts: [[30, 31, 32]], altitudeMode: "relativeToGround",
    };
    expect(groundPoints(poly)).toHaveLength(6);
    const [, hole] = airLines(poly, (i) => 100 * i)!;
    expect(hole.map((p) => p[2])).toEqual([330, 431, 532, 330]);
  });
  it("not drawn while a ground height it needs is unknown", () => {
    expect(airLines(line("relativeToGround"), (i) => (i === 0 ? 1000 : null))).toBeNull();
    expect(airLines(line("absolute"), () => null)).not.toBeNull();
    expect(airLines({ type: "point", name: "p", lat: 36, lon: -112, alt: 50, altitudeMode: "absolute" }, () => null)).toBeNull();
  });
});

describe("rgba", () => {
  it("reads #rrggbb", () => expect(rgba("#ff8000", 1)).toEqual([1, 128 / 255, 0, 1]));
});
