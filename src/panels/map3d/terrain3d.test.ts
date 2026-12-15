import { describe, expect, it } from "vitest";
import { reliefRamp, retryDelay } from "./terrain3d";

/** [elevation, color] stops of an interpolate ramp. */
const stops = (r: unknown[]) => {
  const out: [number, string][] = [];
  for (let i = 3; i + 1 < r.length; i += 2) out.push([r[i] as number, r[i + 1] as string]);
  return out;
};

describe("reliefRamp", () => {
  it("rises from the lowest to the highest ground", () => {
    const s = stops(reliefRamp(700, 2800)).map(([e]) => e);
    expect(s.every((e, i) => i === 0 || e > s[i - 1])).toBe(true);
    expect(s.at(-1)).toBe(2800);
  });
});

describe("retryDelay", () => {
  it("waits longer each time, up to a minute, and never gives up", () => {
    expect([0, 1, 2].map(retryDelay)).toEqual([3000, 6000, 12_000]);
    expect(retryDelay(100)).toBe(60_000);
  });
});
