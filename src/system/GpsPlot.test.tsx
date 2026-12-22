// The RTK page's Vehicle GPS plots: the spread of the positions in meters, the rings, the fix
// classes, and the plots drawn from a history (a 3D fix that becomes RTK Fixed).
import { act, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { vehicleStore } from "../core/telemetry";
import { DEMO_VEHICLE } from "../panels/hud/hudDemo";
import { GpsPlot, setGpsHistory } from "./GpsPlot";
import { currentRun, fixClass, rings, spread, type GpsSample } from "./gpsTrack";

const LAT = 41.8586;
const LON = -87.6083;
/** Degrees per meter north / east at LAT. */
const N = 1 / 111_195;
const E = N / Math.cos((LAT * Math.PI) / 180);

const at = (t: number, eM: number, nM: number, fix: number, sats = 18): GpsSample => ({ t, lat: LAT + nM * N, lon: LON + eM * E, fix, sats, hdop: 0.7 });

afterEach(() => {
  vehicleStore.set(null);
  setGpsHistory([], null);
});

describe("gpsTrack", () => {
  it("measures the positions in meters from their average", () => {
    const s = spread([at(0, 1, 0, 3), at(1, -1, 0, 3), at(2, 0, 2, 3), at(3, 0, -2, 3)])!;
    expect(s.points[0].e).toBeCloseTo(1, 2);
    expect(s.points[2].n).toBeCloseTo(2, 2);
    expect(s.max).toBeCloseTo(2, 2);
    expect(s.cep50).toBeCloseTo(2, 2);
    expect(spread([])).toBeNull();
  });

  it("rings at round distances just past the farthest point", () => {
    expect(rings(0.018)).toEqual({ extent: 0.05, rings: [0.01, 0.02, 0.05] });
    expect(rings(3.2)).toEqual({ extent: 5, rings: [0.5, 2, 5] });
    expect(rings(0.15)).toEqual({ extent: 0.2, rings: [0.02, 0.1, 0.2] });
    expect(rings(0.004).extent).toBe(0.01);
  });

  it("puts positions either side of 180 degrees next to each other", () => {
    const s = spread([
      { t: 0, lat: 10, lon: 179.99999, fix: 3, sats: 12, hdop: 1 },
      { t: 1, lat: 10, lon: -179.99999, fix: 3, sats: 12, hdop: 1 },
    ])!;
    expect(s.max).toBeLessThan(2);
  });

  it("rings past the table for a long track", () => {
    const r = rings(6000);
    expect(r.extent).toBeGreaterThanOrEqual(6000 * 1.15);
    expect(r.extent).toBe(10_000);
  });

  it("this fix: the samples since the fix class last changed", () => {
    const s = [at(0, 0, 0, 3), at(1, 0, 0, 6), at(2, 0, 0, 3), at(3, 0, 0, 2), at(4, 0, 0, 3)];
    expect(currentRun(s).map((x) => x.t)).toEqual([2, 3, 4]); // 2D and 3D share a class
    expect(currentRun([])).toEqual([]);
  });

  it("puts each fix type in its class", () => {
    expect([0, 1, 2, 3, 4, 5, 6, 7, 8].map((f) => fixClass(f).label)).toEqual([
      "No GPS",
      "No fix",
      "2D",
      "3D",
      "DGPS",
      "RTK Float",
      "RTK Fixed",
      "Static",
      "PPP",
    ]);
    expect(fixClass(6).cls).toBe("fix-rtk");
    expect(fixClass(5).cls).toBe("fix-float");
  });
});

describe("Vehicle GPS plots", () => {
  it("says so with no vehicle", () => {
    render(<GpsPlot />);
    expect(screen.getByText("No vehicle connected.")).toBeTruthy();
  });

  it("draws the scatter and the fix band from the history", () => {
    vehicleStore.set({ ...DEMO_VEHICLE, connected: true, hasPosition: true, gpsFix: 6, gpsSats: 21, gpsHdop: 0.6 });
    const t0 = Date.now() - 60_000;
    // A wandering 3D fix (meters), then RTK Fixed (a centimeter).
    const samples = [
      ...Array.from({ length: 20 }, (_, i) => at(t0 + i * 500, Math.sin(i) * 1.5, Math.cos(i) * 1.5, 3, 12)),
      ...Array.from({ length: 20 }, (_, i) => at(t0 + 10_000 + i * 500, Math.sin(i) * 0.01, Math.cos(i) * 0.01, 6)),
    ];
    setGpsHistory(samples, DEMO_VEHICLE.sysid);
    const { container } = render(<GpsPlot />);

    expect(container.querySelector(".gps-fix-chip")!.textContent).toBe("RTK Fixed");
    expect(screen.getByText("21")).toBeTruthy();
    // This fix: RTK Fixed alone, at centimeters.
    expect(container.querySelectorAll(".gps-dot.fix-3d").length).toBe(0);
    expect(container.querySelectorAll(".gps-dot.fix-rtk").length).toBe(20);
    expect(container.querySelector(".gps-newest")!.classList.contains("fix-rtk")).toBe(true);
    expect(screen.getByText("20 positions")).toBeTruthy();
    expect(container.querySelector(".gps-scatter svg")!.textContent).toContain("0.02 m");
    // One band per run of a fix type.
    expect([...container.querySelectorAll(".gps-band")].map((b) => b.classList[1])).toEqual(["fix-3d", "fix-rtk"]);
    expect(container.querySelector(".gps-sats")!.getAttribute("d")).toMatch(/^M/);

    act(() => screen.getByText("All").click());
    expect(container.querySelectorAll(".gps-dot.fix-3d").length).toBe(20);
    expect(screen.getByText("40 positions")).toBeTruthy();

    act(() => screen.getByText("Clear").click());
    expect(screen.getByText("Waiting for a position…")).toBeTruthy();
  });
});
