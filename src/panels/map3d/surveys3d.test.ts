// The plan's survey areas on a map in 3D: a polygon from 3 corners, a line from 2, the selected marked.
import { describe, expect, it } from "vitest";
import { surveyFeatures } from "./surveys3d";
import type { Survey } from "../../mission/survey";

const area = (id: number, corners: [number, number][]) => ({ id, area: corners }) as unknown as Survey;

describe("surveyFeatures", () => {
  it("closes an area of 3+ corners, draws 2 as a line, leaves 1 out", () => {
    const f = surveyFeatures(
      [
        area(1, [
          [10, 20],
          [11, 20],
          [11, 21],
        ]),
        area(2, [
          [0, 0],
          [0, 1],
        ]),
        area(3, [[5, 5]]),
      ],
      2,
    );
    expect(f.features.map((x) => x.geometry.type)).toEqual(["Polygon", "LineString"]);
    // GeoJSON is lon, lat; the ring is closed.
    expect(f.features[0].geometry.coordinates).toEqual([
      [
        [20, 10],
        [20, 11],
        [21, 11],
        [20, 10],
      ],
    ]);
    expect(f.features.map((x) => x.properties.selected)).toEqual([false, true]);
  });

  it("keeps an area across the 180th meridian small", () => {
    const f = surveyFeatures(
      [
        area(1, [
          [10, 179.9],
          [10, -179.9],
          [10.1, -179.9],
        ]),
      ],
      null,
    );
    const ring = (f.features[0].geometry.coordinates as number[][][])[0];
    expect(ring.map(([lon]) => lon)).toEqual([179.9, 180.1, 180.1, 179.9].map((x) => expect.closeTo(x, 9)));
  });
});
