import { afterEach, describe, expect, it, vi } from "vitest";
import { reliefRamp, retryDelay, retryWhile } from "./terrain3d";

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

describe("retryWhile", () => {
  afterEach(() => vi.useRealTimers());

  it("keeps trying past the old limit of 20 until nothing is unknown, then stops", async () => {
    vi.useFakeTimers();
    let calls = 0;
    // Unknown for 25 tries (terrain arriving after the first ~20 minutes), then known.
    const stop = retryWhile(async () => ++calls <= 25);
    for (let i = 0; i < 40; i++) await vi.advanceTimersByTimeAsync(60_000);
    expect(calls).toBe(26);
    stop();
  });

  it("tries again after a failure, and not once stopped", async () => {
    vi.useFakeTimers();
    let calls = 0;
    let live = () => true;
    const stop = retryWhile(async (l) => {
      live = l;
      calls++;
      throw new Error("no answer");
    });
    await vi.advanceTimersByTimeAsync(3000);
    expect(calls).toBe(2);
    stop();
    expect(live()).toBe(false);
    await vi.advanceTimersByTimeAsync(120_000);
    expect(calls).toBe(2);
  });
});
