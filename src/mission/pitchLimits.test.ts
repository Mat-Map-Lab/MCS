// Unit test: a plane's climb and descent limits from its parameters, and legs steeper than them.
import { describe, expect, it } from "vitest";
import { COPTER, PLANE } from "./catalog";
import { climbLimits, steepLeg } from "./pitchLimits";

const params = (p: Record<string, number>) => (n: string) => p[n];

describe("climbLimits", () => {
  it("takes the pitch limits of a plane", () => {
    const l = climbLimits(PLANE, params({ PTCH_LIM_MAX_DEG: 20, PTCH_LIM_MIN_DEG: -25 }));
    expect(l?.climb).toEqual({ deg: 20, source: "PTCH_LIM_MAX_DEG" });
    expect(l?.descend).toEqual({ deg: 25, source: "PTCH_LIM_MIN_DEG" });
  });

  it("reads the older centidegree names", () => {
    const l = climbLimits(PLANE, params({ LIM_PITCH_MAX: 2000, LIM_PITCH_MIN: -2500 }));
    expect(l?.climb?.deg).toBe(20);
    expect(l?.descend?.deg).toBe(25);
  });

  it("uses the tightest of the pitch and TECS rate limits", () => {
    // 5 m/s at 22 m/s cruise: asin(5/22) = 13.1°, under the 20° pitch limit.
    const l = climbLimits(PLANE, params({ PTCH_LIM_MAX_DEG: 20, TECS_CLMB_MAX: 5, AIRSPEED_CRUISE: 22 }));
    expect(l?.climb?.deg).toBeCloseTo(13.14, 1);
    expect(l?.climb?.source).toBe("TECS_CLMB_MAX at AIRSPEED_CRUISE");
  });

  it("is null for other vehicles and without parameters", () => {
    expect(climbLimits(COPTER, params({ PTCH_LIM_MAX_DEG: 20 }))).toBeNull();
    expect(climbLimits(PLANE, params({}))).toBeNull();
  });
});

describe("steepLeg", () => {
  const limits = climbLimits(PLANE, params({ PTCH_LIM_MAX_DEG: 20, PTCH_LIM_MIN_DEG: -25 }));

  it("marks legs past the limit, each way", () => {
    expect(steepLeg(28, limits)).toMatch(/28\.0° climb, limit 20\.0° \(PTCH_LIM_MAX_DEG\)/);
    expect(steepLeg(-30, limits)).toMatch(/30\.0° descent, limit 25\.0°/);
  });

  it("leaves legs within the limit, and unknown angles", () => {
    expect(steepLeg(20, limits)).toBeNull();
    expect(steepLeg(-24, limits)).toBeNull();
    expect(steepLeg(null, limits)).toBeNull();
    expect(steepLeg(45, null)).toBeNull();
  });
});
