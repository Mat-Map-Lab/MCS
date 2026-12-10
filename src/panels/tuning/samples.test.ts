// The live graphs' samples and what is worked out from them.
import { describe, expect, it, vi } from "vitest";
import { compare, differences } from "./imu";
import { axisRange, timeLabel } from "./LivePlot";
import { Feed, meanBefore, valueAt } from "./samples";
import { DEFAULT_LINES, MAX_LINES, addLine, cleanLines } from "./series";

const steady = (v: number, from = 0, to = 10_000, every = 100) => {
  const t = Array.from({ length: (to - from) / every + 1 }, (_, i) => from + i * every);
  return { t, v: t.map(() => v) };
};

describe("Feed", () => {
  const answer = (epoch: number, now: number, t: number[], v: number[]) => ({ epoch, now, next: now, series: [{ t, v }] });

  it("adds what is new, keeps 10 minutes, starts over on another epoch", () => {
    const feed = new Feed();
    const told = vi.fn();
    feed.subscribe(told);
    feed.take(["a"], answer(1, 200, [100, 200], [1, 2]));
    feed.take(["a"], answer(1, 300, [300], [3]));
    expect(feed.buffers.get("a")).toEqual({ t: [100, 200, 300], v: [1, 2, 3] });
    expect(told).toHaveBeenCalledTimes(2);

    feed.take(["a"], answer(1, 120_000, ...(Object.values(steady(5, 1000, 120_000, 50)) as [number[], number[]])));
    feed.take(["a"], answer(1, 700_000, [700_000], [6]));
    expect(feed.buffers.get("a")!.t[0]).toBeGreaterThan(100_000 - 50);

    feed.take(["a"], answer(2, 50, [50], [9]));
    expect(feed.buffers.get("a")).toEqual({ t: [50], v: [9] });
  });

  it("a value is the last one before a moment, and unknown after a gap", () => {
    const b = { t: [1000, 2000], v: [1, 2] };
    expect(valueAt(b, 999)).toBeNull();
    expect(valueAt(b, 1999)).toBe(1);
    expect(valueAt(b, 2500)).toBe(2);
    expect(valueAt(b, 6000)).toBeNull();
    expect(meanBefore(b, 2500, 5000)).toBe(1.5);
    expect(meanBefore(b, 2500, 1000)).toBe(2);
    expect(meanBefore(b, 9000, 1000)).toBeNull();
    expect(meanBefore(undefined, 0, 1000)).toBeNull();
  });
});

describe("comparing sensors", () => {
  it("tells which of three disagrees, by how much", () => {
    const c = compare([steady(1), steady(1.2), steady(7)], 10_000);
    expect(c.spread).toBeCloseTo(6);
    expect(c.odd).toBe(2);
    expect(c.off[0]).toBeCloseTo(-0.2);
    expect(c.off[2]).toBeCloseTo(5.8);
  });

  it("two can differ without telling which is wrong; one has nothing to compare with", () => {
    expect(compare([steady(1), steady(3), undefined], 10_000)).toEqual({ means: [1, 3, null], off: [-1, 1, null], spread: 2, odd: null });
    expect(compare([steady(1), undefined, undefined], 10_000)).toMatchObject({ off: [null, null, null], spread: null, odd: null });
  });

  it("differences over time are from the others' samples nearest in time, whatever each one's rate", () => {
    const [a, , c] = differences([steady(1), steady(1, 30, 9930, 300), steady(4)], 5000);
    expect(a.t[0]).toBe(5000);
    expect(a.v.every((v) => Math.abs(v) < 1e-9)).toBe(true);
    expect(c.v.every((v) => Math.abs(v - 3) < 1e-9)).toBe(true);
    expect(differences([steady(1), undefined], 5000)[0].t).toEqual([]);
  });
});

describe("axis", () => {
  it("holds the values and is never shorter than asked", () => {
    for (const [lo, hi, least] of [[3.2, 47.9, 1], [12.34, 12.36, 1], [-0.1, 0.1, 0.5], [5, 5, 0.4]]) {
      const a = axisRange(lo, hi, least, 4);
      expect(a.lo).toBeLessThanOrEqual(lo);
      expect(a.hi).toBeGreaterThanOrEqual(hi);
      expect(a.hi - a.lo).toBeGreaterThanOrEqual(least - 1e-9);
      expect(a.hi).toBeGreaterThan(a.lo);
      expect(a.ticks.length).toBeGreaterThan(0);
    }
  });

  it("labels times back from now", () => {
    expect([0, 30, 120, 90].map(timeLabel)).toEqual(["now", "−30 s", "−2 min", "−90 s"]);
  });
});

describe("the values graphed", () => {
  it("a new value takes the first free color; the others keep theirs", () => {
    const lines = addLine([{ id: "a", color: 0 }, { id: "c", color: 2 }], "b");
    expect(lines).toEqual([{ id: "a", color: 0 }, { id: "c", color: 2 }, { id: "b", color: 1 }]);
    expect(addLine(lines, "b")).toBe(lines);
  });

  it("what was saved is put right", () => {
    expect(cleanLines("x")).toBe(DEFAULT_LINES);
    expect(cleanLines([])).toEqual([]);
    expect(cleanLines([null, { id: "" }, { id: "a", color: 99 }, { id: "a", color: 1 }, { id: "b", color: 0 }])).toEqual([
      { id: "a", color: 0 }, { id: "b", color: 1 },
    ]);
    expect(cleanLines(Array.from({ length: 12 }, (_, i) => ({ id: `v${i}`, color: i })))).toHaveLength(MAX_LINES);
  });
});
