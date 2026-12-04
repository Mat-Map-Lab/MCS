// Unit test: the map's measure tool: distance text (km from 1 km, 2 significant figures) and its
// great-circle line and labels across the antimeridian.
import { describe, expect, it } from "vitest";
import { METRIC } from "../../core/units";
import { greatCircleMidpoint, greatCirclePath, splitAntimeridian } from "../../mission/greatCircle";
import { formatDistance } from "./measure";

describe("formatDistance", () => {
  it("shows metres below 1 km, then km to 2 significant figures without rounding whole km", () => {
    expect(formatDistance(523.4, METRIC)).toBe("523 m");
    expect(formatDistance(999.4, METRIC)).toBe("999 m");
    expect(formatDistance(999.6, METRIC)).toBe("1 km");
    expect(formatDistance(1234, METRIC)).toBe("1.2 km");
    expect(formatDistance(9_960, METRIC)).toBe("10 km");
    expect(formatDistance(15_400, METRIC)).toBe("15 km");
    expect(formatDistance(287_400, METRIC)).toBe("287 km");
    expect(formatDistance(1_234_000, METRIC)).toBe("1234 km");
  });

  it("leaves other units alone", () => {
    expect(formatDistance(1609.344, { ...METRIC, dist: "mi" })).toBe("1.00 mi");
    expect(formatDistance(3048, { ...METRIC, dist: "ft" })).toBe("10000 ft");
  });
});

describe("measure line across the antimeridian", () => {
  const fiji: [number, number] = [178, -18];
  const samoa: [number, number] = [-172, -14];

  it("takes the short way and splits at ±180", () => {
    const lines = splitAntimeridian(greatCirclePath([fiji, samoa]));
    expect(lines).toHaveLength(2);
    expect(lines[0][lines[0].length - 1][0]).toBe(180);
    expect(lines[1][0][0]).toBe(-180);
    for (const l of lines) for (const [lon] of l) expect(Math.abs(lon)).toBeGreaterThanOrEqual(170);
  });

  it("puts the leg label halfway along the great circle, not at the longitudes' average", () => {
    const [lon, lat] = greatCircleMidpoint(fiji, samoa);
    expect(Math.abs(lon)).toBeGreaterThan(175); // the average of 178 and -172 would be 3
    expect(lat).toBeGreaterThan(-17);
    expect(lat).toBeLessThan(-15);
    const [lon2] = greatCircleMidpoint([10, 0], [10.001, 0]);
    expect(lon2).toBeCloseTo(10.0005, 6);
  });
});
