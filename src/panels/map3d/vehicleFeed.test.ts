import { describe, expect, it } from "vitest";
import type { VehicleState } from "../../core/types";
import { VehicleFeed } from "./vehicleFeed";

const snap = (sysid = 1) => ({ sysid }) as VehicleState;

describe("VehicleFeed", () => {
  it("feeds one vehicle's snapshots without starting over", () => {
    const f = new VehicleFeed();
    let resets = 0;
    const a = snap(), b = snap();
    expect(f.next(a, 1, () => resets++)).toBe(a);
    expect(f.next(b, 1, () => resets++)).toBe(b);
    expect(resets).toBe(0);
  });

  it("a new link before its telemetry: starts over, and the old snapshot isn't fed to it", () => {
    const f = new VehicleFeed();
    let resets = 0;
    const old = snap(1);
    f.next(old, 1, () => resets++);
    // The link's status changes first; the vehicle store still holds the old link's snapshot.
    expect(f.next(old, 2, () => resets++)).toBeNull();
    expect(resets).toBe(1);
    expect(f.next(old, 2, () => resets++)).toBeNull(); // still the old one
    // The new link's first telemetry, same system id: fed, no second reset.
    const fresh = snap(1);
    expect(f.next(fresh, 2, () => resets++)).toBe(fresh);
    expect(resets).toBe(1);
  });

  it("another vehicle, or none, starts over", () => {
    const f = new VehicleFeed();
    let resets = 0;
    f.next(snap(1), 1, () => resets++);
    const other = snap(2);
    expect(f.next(other, 1, () => resets++)).toBe(other);
    expect(f.next(null, 1, () => resets++)).toBeNull();
    expect(resets).toBe(2);
    // Nothing followed: a vehicle appearing is no reset.
    const back = snap(2);
    expect(f.next(back, 1, () => resets++)).toBe(back);
    expect(resets).toBe(2);
  });
});
