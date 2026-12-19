import { describe, expect, it } from "vitest";
import type { PlaybackStatus } from "../../core/generated";
import { hudClockTime } from "./clockTime";

const playing = (startTime: number, position: number) => ({ startTime, position }) as PlaybackStatus;

describe("hudClockTime", () => {
  it("is now while no log plays", () => {
    const now = new Date(2026, 11, 18, 9, 30, 0);
    expect(hudClockTime(now, null)).toBe(now);
  });

  it("is the moment of the log shown while one plays", () => {
    const start = new Date(2025, 5, 1, 14, 0, 0).getTime();
    const t = hudClockTime(new Date(), playing(start, 125.4));
    expect([t.getHours(), t.getMinutes(), t.getSeconds()]).toEqual([14, 2, 5]);
  });
});
