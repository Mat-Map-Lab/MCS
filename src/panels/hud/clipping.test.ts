// The Vibration panel's "+N in 10 s": how much each IMU's clipping count (counted since the vehicle
// started) rose recently, so clipping happening now stands out from an old total.
import { describe, expect, it } from "vitest";
import { type ClipHistory, RECENT_CLIP_MS, emptyClipHistory, recentClips, recordClips } from "./clipping";

const feed = (samples: [number, number[]][], sysid = 1): ClipHistory =>
  samples.reduce((h, [t, counts]) => recordClips(h, sysid, t, counts), emptyClipHistory());

describe("recent clipping", () => {
  it("an old total that isn't rising shows no recent clipping", () => {
    const h = feed([
      [0, [40, 0, 0]],
      [5_000, [40, 0, 0]],
      [20_000, [40, 0, 0]],
    ]);
    expect(recentClips(h, 20_000)).toEqual({ rise: [0, 0, 0], spanMs: RECENT_CLIP_MS });
  });

  it("counts the rise within the window, per IMU", () => {
    const h = feed([
      [0, [5, 0, 0]],
      [12_000, [8, 0, 0]],
      [15_000, [10, 2, 0]],
    ]);
    expect(recentClips(h, 18_000)?.rise).toEqual([5, 2, 0]);
  });

  it("drops clipping older than the window", () => {
    const h = feed([
      [0, [0, 0, 0]],
      [1_000, [7, 0, 0]],
      [3_000, [9, 0, 0]],
    ]);
    expect(recentClips(h, 3_000 + RECENT_CLIP_MS)?.rise).toEqual([0, 0, 0]);
    expect(recentClips(h, 1_000 + RECENT_CLIP_MS)?.rise).toEqual([2, 0, 0]);
  });

  it("just after opening, the span is how long the counts were watched", () => {
    const h = feed([
      [0, [3, 0, 0]],
      [2_000, [6, 0, 0]],
    ]);
    expect(recentClips(h, 4_000)).toEqual({ rise: [3, 0, 0], spanMs: 4_000 });
  });

  it("starts over when the vehicle reboots or another vehicle is shown", () => {
    const rebooted = feed([
      [0, [50, 0, 0]],
      [1_000, [2, 0, 0]],
    ]);
    expect(recentClips(rebooted, 2_000)?.rise).toEqual([0, 0, 0]);
    const other = recordClips(feed([[0, [0, 0, 0]]]), 2, 1_000, [30, 0, 0]);
    expect(recentClips(other, 2_000)?.rise).toEqual([0, 0, 0]);
  });

  it("seeing the same counts again (every render) changes nothing", () => {
    const h = feed([[0, [1, 0, 0]]]);
    expect(recordClips(h, 1, 500, [1, 0, 0])).toBe(h);
  });

  it("keeps only what the window needs", () => {
    const h = feed(Array.from({ length: 100 }, (_, k) => [k * 1_000, [k, 0, 0]] as [number, number[]]));
    expect(h.changes.length).toBeLessThanOrEqual(RECENT_CLIP_MS / 1_000 + 2);
    expect(recentClips(h, 99_000)?.rise).toEqual([10, 0, 0]);
  });
});
