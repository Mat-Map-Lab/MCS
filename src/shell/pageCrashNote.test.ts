import { describe, expect, it } from "vitest";
import { pageCrashText } from "./pageCrashNote";

describe("pageCrashText", () => {
  it("says why the window stopped and that it was reloaded", () => {
    const text = pageCrashText({ reason: "outOfMemory", inARow: 1 });
    expect(text).toContain("(out of memory) and was reloaded.");
    expect(text).toContain("The vehicle link kept running.");
    expect(text).not.toContain("in a row");
  });

  it("says when it keeps happening", () => {
    expect(pageCrashText({ reason: "crashed", inARow: 3 })).toContain("3 times in a row");
  });

  it("works without a reason (an older WebView2)", () => {
    expect(pageCrashText({ reason: null, inARow: 1 })).toContain("The MCS window stopped working and was reloaded.");
  });
});
