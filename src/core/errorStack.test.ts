import { describe, expect, it } from "vitest";
import { MAX_FRAMES, logThrottle, skippedNote, stackFrames } from "./errorStack";

const withStack = (stack: string) => Object.assign(new RangeError("Invalid array length"), { stack });

describe("stackFrames", () => {
  it("gives the first frames on one line, without MCS's origin or Vite's query", () => {
    const e = withStack(
      [
        "RangeError: Invalid array length",
        "    at segments (http://localhost:1420/src/panels/map3d/scene3d.ts:673:43)",
        "    at Scene3d.keep (http://localhost:1420/src/panels/map3d/scene3d.ts:281:18)",
        "    at Map._render (http://localhost:1420/node_modules/.vite/deps/maplibre-gl.js?v=6af281eb:38045:9)",
      ].join("\n"),
    );
    expect(stackFrames(e)).toBe(
      "segments (src/panels/map3d/scene3d.ts:673:43) < Scene3d.keep (src/panels/map3d/scene3d.ts:281:18) < Map._render (node_modules/.vite/deps/maplibre-gl.js:38045:9)",
    );
  });

  it("keeps the release build's frames too", () => {
    expect(stackFrames(withStack("Error: x\n    at a (http://tauri.localhost/assets/index-Bx1.js:1:2)"))).toBe("a (assets/index-Bx1.js:1:2)");
  });

  it("says how many frames were left out", () => {
    const frames = Array.from({ length: MAX_FRAMES + 3 }, (_, i) => `    at f${i} (http://localhost:1420/a.ts:${i}:1)`);
    const line = stackFrames(withStack(["Error: x", ...frames].join("\n")));
    expect(line.split(" < ")).toHaveLength(MAX_FRAMES + 1);
    expect(line.endsWith("… 3 more")).toBe(true);
  });

  it("is empty for what has no stack", () => {
    expect(stackFrames("a string")).toBe("");
    expect(stackFrames(null)).toBe("");
    expect(stackFrames(withStack("Error: no frames"))).toBe("");
  });
});

describe("logThrottle", () => {
  it("lets the first through, then one per period with the count skipped", () => {
    let now = 0;
    const allow = logThrottle(10_000, () => now);
    expect(allow("a")).toBe(0);
    now = 100;
    expect(allow("a")).toBeNull();
    expect(allow("a")).toBeNull();
    expect(allow("b")).toBe(0); // another error isn't held back
    now = 10_200;
    expect(allow("a")).toBe(2);
    expect(skippedNote(2)).toBe(" (and 2 more like it)");
    expect(skippedNote(0)).toBe("");
  });
});
