// The startup timeline's report (scripts/startup-bench): sent after the first frame, or after the
// marks the first screen waits for (a map), at most AWAIT_MAX_MS later; what runs after startup.
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const startupReport = vi.fn((_marks: { name: string }[]) => Promise.resolve());
vi.mock("./api", () => ({ api: { startupReport: (m: { name: string }[]) => startupReport(m) } }));

/** A fresh copy of the module (its state is once per page). */
const load = async () => {
  vi.resetModules();
  return import("./startup");
};
const reported = () => startupReport.mock.calls.map(([m]) => m.map((x) => x.name));

beforeEach(() => {
  // Not `performance`: the marks are real.
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout", "requestAnimationFrame", "cancelAnimationFrame"] });
  performance.clearMarks();
  startupReport.mockClear();
});
afterEach(() => vi.useRealTimers());

describe("startup report", () => {
  it("is sent after the first frame, then runs what waits for startup", async () => {
    const s = await load();
    const after = vi.fn();
    s.afterStartup(after);
    s.reportFirstFrame();
    expect(startupReport).not.toHaveBeenCalled();
    vi.advanceTimersToNextFrame();
    vi.advanceTimersToNextFrame();
    expect(reported()).toHaveLength(1);
    expect(reported()[0]).toContain("ui:first-frame");
    expect(after).toHaveBeenCalledOnce();
    const late = vi.fn();
    s.afterStartup(late); // startup is over: runs now
    expect(late).toHaveBeenCalledOnce();
  });

  it("waits for an awaited mark (the first map) and includes it", async () => {
    const s = await load();
    s.startupAwait("ui:map-ready");
    s.reportFirstFrame();
    vi.advanceTimersToNextFrame();
    vi.advanceTimersToNextFrame();
    expect(startupReport).not.toHaveBeenCalled();
    s.startupMark("ui:map-ready");
    expect(reported()).toHaveLength(1);
    expect(reported()[0]).toEqual(expect.arrayContaining(["ui:first-frame", "ui:map-ready"]));
  });

  it("doesn't wait for an awaited mark forever", async () => {
    const s = await load();
    const after = vi.fn();
    s.afterStartup(after);
    s.startupAwait("ui:map-ready");
    s.reportFirstFrame();
    vi.advanceTimersToNextFrame();
    vi.advanceTimersToNextFrame();
    vi.advanceTimersByTime(3000);
    expect(reported()).toHaveLength(1);
    expect(reported()[0]).not.toContain("ui:map-ready");
    expect(after).toHaveBeenCalledOnce();
    s.startupMark("ui:map-ready"); // too late: not sent again
    expect(startupReport).toHaveBeenCalledOnce();
  });

  it("ignores a mark awaited after the first frame was reported", async () => {
    const s = await load();
    s.reportFirstFrame();
    s.startupAwait("ui:map-ready");
    vi.advanceTimersToNextFrame();
    vi.advanceTimersToNextFrame();
    expect(startupReport).toHaveBeenCalledOnce();
  });
});
