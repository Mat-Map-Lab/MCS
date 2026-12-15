import { describe, expect, it } from "vitest";
import type { VehicleState } from "../../core/types";
import { VehicleFeed } from "./vehicleFeed";

const snap = (sysid = 1) => ({ sysid }) as VehicleState;
/** A telemetry snapshot holding the given vehicles. */
const batch = (...vehicles: VehicleState[]) => ({ vehicles });

describe("VehicleFeed", () => {
  it("feeds one vehicle's snapshots without starting over", () => {
    const f = new VehicleFeed();
    let resets = 0;
    const a = snap(), b = snap();
    expect(f.next(a, 1, batch(a), () => resets++)).toBe(a);
    expect(f.next(b, 1, batch(b), () => resets++)).toBe(b);
    expect(resets).toBe(0);
  });

  it("a new link before its telemetry: starts over, and the old snapshot isn't fed to it", () => {
    const f = new VehicleFeed();
    let resets = 0;
    const old = snap(1);
    const oldBatch = batch(old);
    f.next(old, 1, oldBatch, () => resets++);
    // The link's status changes first; the vehicle store still holds the old link's snapshot.
    expect(f.next(old, 2, oldBatch, () => resets++)).toBeNull();
    expect(resets).toBe(1);
    expect(f.next(old, 2, oldBatch, () => resets++)).toBeNull(); // still the old one
    // The new link's first telemetry, same system id: fed, no second reset.
    const fresh = snap(1);
    expect(f.next(fresh, 2, batch(fresh), () => resets++)).toBe(fresh);
    expect(resets).toBe(1);
  });

  it("a new link, then another vehicle of the old snapshot selected: not fed either", () => {
    const f = new VehicleFeed();
    let resets = 0;
    const a = snap(1), b = snap(2);
    const oldBatch = batch(a, b);
    f.next(a, 1, oldBatch, () => resets++);
    expect(f.next(a, 2, oldBatch, () => resets++)).toBeNull();
    // Vehicle 2 selected before the new link's telemetry: its state is the old link's too.
    expect(f.next(b, 2, oldBatch, () => resets++)).toBeNull();
    expect(resets).toBe(2);
    const fresh = snap(2);
    expect(f.next(fresh, 2, batch(fresh), () => resets++)).toBe(fresh);
    expect(resets).toBe(2);
  });

  it("a new link with nothing followed: the old snapshot isn't fed to it", () => {
    const f = new VehicleFeed();
    const old = snap(1);
    const oldBatch = batch(old);
    f.next(null, 1, oldBatch, () => {}); // no vehicle selected yet
    expect(f.next(old, 3, oldBatch, () => {})).toBeNull();
    const fresh = snap(1);
    expect(f.next(fresh, 3, batch(fresh), () => {})).toBe(fresh);
  });

  it("another vehicle, or none, starts over", () => {
    const f = new VehicleFeed();
    let resets = 0;
    const one = snap(1), other = snap(2);
    const both = batch(one, other);
    f.next(one, 1, both, () => resets++);
    expect(f.next(other, 1, both, () => resets++)).toBe(other);
    expect(f.next(null, 1, batch(), () => resets++)).toBeNull();
    expect(resets).toBe(2);
    // Nothing followed: a vehicle appearing is no reset.
    const back = snap(2);
    expect(f.next(back, 1, batch(back), () => resets++)).toBe(back);
    expect(resets).toBe(2);
  });
});
