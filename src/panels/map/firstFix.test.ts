// The Flight Map's one-time centering on the selected vehicle's first position (firstFix.ts).
import { describe, expect, it } from "vitest";
import { firstFixTracker } from "./firstFix";

describe("first-position centering", () => {
  it("centers once on the first position when the user hasn't jumped", () => {
    const f = firstFixTracker();
    f.snapshot(0);
    f.snapshot(0);
    f.snapshot(1);
    expect(f.take()).toBe(true);
    expect(f.take()).toBe(false);
  });

  it("a jump before a vehicle connects survives the empty snapshots", () => {
    const f = firstFixTracker();
    f.snapshot(0);
    f.cancel(); // Jump to…
    f.snapshot(0); // the pump repeats empty snapshots
    f.snapshot(0);
    f.snapshot(1);
    expect(f.take()).toBe(false);
  });

  it("arms again once every vehicle has gone", () => {
    const f = firstFixTracker();
    f.snapshot(1);
    f.take();
    f.cancel();
    f.snapshot(0); // the vehicle left
    f.snapshot(0);
    f.snapshot(1);
    expect(f.take()).toBe(true);
  });
});
