import { describe, expect, it } from "vitest";
import { DIST_MAX, Orbit, PITCH_MAX, PITCH_MIN, fitView, orbitCamera, panMeters, panOffset, type Pivot } from "./orbit";

const P: Pivot = [-112.1, 36.08, 6000];
const metersBetween = (a: Pivot, b: Pivot) => {
  const n = (b[1] - a[1]) * 111_320,
    e = (b[0] - a[0]) * 111_320 * Math.cos((a[1] * Math.PI) / 180);
  return { n, e, up: b[2] - a[2] };
};

describe("orbitCamera", () => {
  it("sits the distance away from the pivot, behind the bearing and above by the pitch", () => {
    const c = orbitCamera(P, 0, 60, 1000);
    const d = metersBetween(P, c);
    expect(Math.hypot(d.n, d.e, d.up)).toBeCloseTo(1000, 0);
    expect(d.n).toBeCloseTo(-1000 * Math.sin(Math.PI / 3), 0); // looking north: camera south
    expect(d.e).toBeCloseTo(0, 3);
    expect(d.up).toBeCloseTo(500, 0);
  });
  it("looking east puts the camera west", () => {
    const d = metersBetween(P, orbitCamera(P, 90, 45, 500));
    expect(d.e).toBeLessThan(-300);
    expect(Math.abs(d.n)).toBeLessThan(1e-6);
  });
});

describe("panOffset", () => {
  it("moves forward along the bearing and right across it", () => {
    const fwd = metersBetween(P, panOffset(P, 90, 0, 100));
    expect(fwd.e).toBeCloseTo(100, 3);
    const right = metersBetween(P, panOffset(P, 0, 100, 0));
    expect(right.e).toBeCloseTo(100, 3);
    expect(right.up).toBe(0);
  });
});

describe("Orbit", () => {
  const run = (o: Orbit, ms: number, vehicle: Pivot | null = P) => {
    let r = null;
    for (let t = 0; t < ms; t += 16) r = o.step(16, t, vehicle);
    return r;
  };

  it("turns around the vehicle, which stays its pivot as it moves", () => {
    const o = new Orbit();
    o.start(30);
    const moved: Pivot = [P[0] + 0.01, P[1], P[2] + 100];
    expect(run(o, 100, moved)!.pivot).toEqual(moved);
  });

  it("eases toward a drag and keeps the pitch in range", () => {
    const o = new Orbit();
    o.start(0);
    o.rotate(100, 0, 16);
    o.stop(); // no inertia: settles where the drag left it
    run(o, 2000);
    expect(o.bearing).toBeCloseTo(30, 1);
    o.rotate(0, -10_000, 16);
    o.stop();
    run(o, 2000);
    expect(o.pitch).toBeCloseTo(PITCH_MAX, 1);
    o.rotate(0, 10_000, 16);
    o.stop();
    run(o, 2000);
    expect(o.pitch).toBeCloseTo(PITCH_MIN, 1);
  });

  it("keeps turning a little after a flick, then stops", () => {
    const o = new Orbit();
    o.start(0);
    o.rotate(20, 0, 16);
    o.release(0);
    run(o, 3000);
    const after = o.bearing;
    expect(after).toBeGreaterThan(6 + 1); // the drag alone: 6°
    run(o, 3000);
    expect(o.bearing).toBeCloseTo(after, 0);
  });

  it("turns only as far as the pointer while the drag is held", () => {
    const o = new Orbit();
    o.start(0);
    o.grab();
    o.rotate(20, 0, 16);
    run(o, 3000);
    expect(o.bearing).toBeCloseTo(6, 1); // the drag alone
    o.release(500); // held still, then let go: no flick
    run(o, 3000);
    expect(o.bearing).toBeCloseTo(6, 1);
  });

  it("keeps a picked point's height as given and shows it at the current exaggeration", () => {
    const o = new Orbit();
    o.start(0);
    const spot: Pivot = [P[0], P[1], 1000];
    o.moveTo(spot, 0);
    expect(o.step(16, 5000, P, 3)!.pivot).toEqual([P[0], P[1], 3000]);
    expect(o.step(16, 5016, P, 1)!.pivot).toEqual(spot);
  });

  it("a pan during a glide starts from where the pivot is shown, and ends the glide", () => {
    const o = new Orbit();
    o.start(0);
    run(o, 100);
    o.moveTo([P[0] + 0.02, P[1], P[2]], 0);
    const shown = o.step(16, 350, P)!.pivot;
    o.pan(0, 0, 800, 60, P); // no movement: the pivot stays where it was shown
    expect(o.fixed).toEqual(shown);
    expect(o.step(16, 400, P)!.pivot).toEqual(shown);
  });

  it("glides across the antimeridian the short way", () => {
    const o = new Orbit();
    o.start(0);
    run(o, 100, [179.99, 0, 0]);
    o.moveTo([-179.99, 0, 0], 0);
    const mid = o.step(16, 350, null)!.pivot[0];
    expect(Math.abs(mid)).toBeGreaterThan(179.98);
  });

  it("glides to a picked point, then back to the vehicle", () => {
    const o = new Orbit();
    o.start(0);
    run(o, 100);
    const spot: Pivot = [P[0] + 0.02, P[1] + 0.01, 2000];
    o.moveTo(spot, 0);
    expect(o.following).toBe(false);
    const mid = o.step(16, 350, P)!.pivot;
    expect(mid[0]).toBeGreaterThan(P[0]);
    expect(mid[0]).toBeLessThan(spot[0]);
    expect(o.step(16, 800, P)!.pivot).toEqual(spot);
    o.moveTo(null, 1000);
    expect(o.following).toBe(true);
    expect(o.step(16, 2000, P)!.pivot).toEqual(P);
  });
});

describe("panMeters", () => {
  it("moves the ground under the pointer at the pivot, not kilometers", () => {
    // Looking straight down from 1000 m with a 36.87° view 900 px tall: 900 px span ~667 m.
    const [right, forward] = panMeters(90, 0, 1000, 0, 900, 36.87);
    expect(right).toBeCloseTo(-66.7, 0);
    expect(forward).toBe(0);
  });
  it("covers more ground forward as the view tilts, within a limit", () => {
    const down = panMeters(0, 10, 1000, 0, 900, 36.87)[1];
    expect(panMeters(0, 10, 1000, 60, 900, 36.87)[1]).toBeCloseTo(down * 2, 6);
    expect(panMeters(0, 10, 1000, 88, 900, 36.87)[1]).toBeCloseTo(down * 5, 6);
  });
  it("never divides by a view with no height", () => {
    expect(Number.isFinite(panMeters(10, 10, 1000, 60, 0, 36.87)[0])).toBe(true);
  });
});

describe("fitView (Fit)", () => {
  const at = (n: number, e: number, up = 0): Pivot => [P[0] + e / (111_320 * Math.cos((P[1] * Math.PI) / 180)), P[1] + n / 111_320, P[2] + up];

  it("looks at the middle, from far enough that the sphere round the points fits the view", () => {
    const v = fitView([at(1000, 0), at(-1000, 0), at(0, 300)], 40, 2)!;
    expect(v.pivot[1]).toBeCloseTo(P[1], 6);
    // At least 1000 m seen under half of the 40° view.
    expect(v.dist * Math.sin((20 * Math.PI) / 180)).toBeGreaterThan(1000);
    expect(v.dist * Math.sin((20 * Math.PI) / 180)).toBeLessThan(1300);
  });
  it("steps back for a narrow view, and for heights drawn taller", () => {
    const pts = [at(0, 0), at(0, 0, 1000)];
    const wide = fitView(pts, 40, 2)!.dist;
    expect(fitView(pts, 40, 0.5)!.dist).toBeGreaterThan(wide * 1.5);
    expect(fitView(pts, 40, 2, 3)!.dist).toBeCloseTo(wide * 3, 0);
  });
  it("has nothing to show without points, keeps off a lone one, stays small across the antimeridian", () => {
    expect(fitView([], 40, 1)).toBeNull();
    expect(fitView([P], 40, 1)!.dist).toBeGreaterThan(200);
    const v = fitView(
      [
        [179.99, 0, 0],
        [-179.99, 0, 0],
      ],
      40,
      1,
    )!;
    expect(Math.abs(v.pivot[0])).toBeCloseTo(180, 6);
    expect(v.dist).toBeLessThan(DIST_MAX / 5);
  });
  it("frame orbits the point from that distance", () => {
    const o = new Orbit();
    o.frame(P, 5000, 0);
    let r = null;
    for (let ms = 0; ms < 3000; ms += 16) r = o.step(16, ms, null);
    expect(o.following).toBe(false);
    expect(r!.pivot[0]).toBeCloseTo(P[0], 9);
    expect(o.dist).toBeCloseTo(5000, 0);
  });
});
