// The 3D Flight Map's Antenna LOS: the plan's ground stations and radio, the path colored by
// line of sight from one or several of them, and its Layers section. PLAN > GCS, where they are
// edited: panels/plan/GcsPanel.test.tsx.
import { describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen } from "@testing-library/react";
import type { LosResult, LosSample, MissionItem } from "../../core/types";
import { DEFAULT_GCS, HOME_GCS_COLOR } from "../../mission/gcs";
import { stationsOf } from "../../mission/gcsEdit";
import {
  LOS_RGBA,
  antennaOf,
  halfway,
  overlaps,
  overlapUnknownShare,
  unknownShare,
  homePosition,
  losLines,
  overlapRgba,
  obstructedTime,
  obstructions,
  radioOf,
  bestOf,
  severalChecked,
  statusesAt,
  vehicleCruise,
} from "./antennaLos";
import { AntennaLosSection } from "./AntennaLosSection";

const home = (x: number, y: number) => ({ x, y, z: 200 }) as MissionItem;

describe("Antenna LOS ground stations and radio", () => {
  it("home stands at the vehicle's home, else the mission's, else nowhere", () => {
    expect(homePosition({ lat: 41.8, lon: -87.6 }, home(40, -88))).toEqual({ lat: 41.8, lon: -87.6 });
    expect(homePosition(null, home(40, -88))).toEqual({ lat: 40, lon: -88 });
    // A 0, 0 home is none.
    expect(homePosition({ lat: 0, lon: 0 }, home(0, 0))).toBeNull();
  });

  it("home is a station while on and known; then each point that is on, with its own height", () => {
    const h = { lat: 41.8, lon: -87.6 };
    const [first, ...rest] = stationsOf(DEFAULT_GCS, h);
    expect(rest).toEqual([]);
    expect(first).toMatchObject({ key: "home", name: "Home", color: HOME_GCS_COLOR });
    expect(antennaOf(first)).toEqual({ ...h, height: 1.524 });
    expect(stationsOf(DEFAULT_GCS, null)).toEqual([]);
    const pt = (id: number, enabled: boolean) => ({ id, name: `GCS ${id + 1}`, lat: 42, lon: -88, height: 10, color: "#a44fd8", enabled });
    const g = { ...DEFAULT_GCS, home: false, points: [pt(1, true), pt(2, false), pt(3, true)] };
    expect(stationsOf(g, h).map((s) => s.key)).toEqual([1, 3]);
    expect(antennaOf(stationsOf(g, h)[0])).toEqual({ lat: 42, lon: -88, height: 10 });
  });

  it("criteria: the plugin's presets, a custom zone, curvature with k", () => {
    expect(radioOf(DEFAULT_GCS)).toEqual({ fresnel: null, kFactor: 4 / 3 });
    expect(radioOf({ ...DEFAULT_GCS, criterion: "f2400", curvature: false })).toEqual({
      fresnel: { frequency: 2400e6, clearance: 0.6 },
      kFactor: null,
    });
    expect(radioOf({ ...DEFAULT_GCS, criterion: "f900" }).fresnel).toEqual({ frequency: 900e6, clearance: 0.3 });
    expect(radioOf({ ...DEFAULT_GCS, criterion: "custom", customMhz: 5800, customPct: 80 }).fresnel).toEqual({ frequency: 5800e6, clearance: 0.8 });
  });
});

describe("the path colored by line of sight", () => {
  const s = (i: number, status: LosSample["status"]): LosSample => ({ lat: i, lon: 0, alt: 100, status, clearance: null });
  const result = (statuses: LosSample["status"][]): LosResult => ({ antennaGround: 0, pending: false, paths: [statuses.map((st, i) => s(i, st))] });

  it("a piece takes the worse of its ends; runs of one status are one line", () => {
    const groups = losLines([result(["clear", "clear", "clear", "blocked", "clear"])]);
    expect(groups.map((g) => g.color)).toEqual([LOS_RGBA.clear, LOS_RGBA.blocked]);
    // Clear 0→2; blocked 2→3→4.
    expect(groups[0].lines).toEqual([
      [
        [0, 0, 100],
        [0, 1, 100],
        [0, 2, 100],
      ],
    ]);
    expect(groups[1].lines[0].map((p) => p[1])).toEqual([2, 3, 4]);
  });

  it("pieces with an unknown end are unknown, gray (not the mission line's yellow)", () => {
    const groups = losLines([result(["clear", "unknown", "fresnel", "fresnel"])]);
    expect(groups.map((g) => g.color)).toEqual([LOS_RGBA.unknown, LOS_RGBA.fresnel]);
    expect(groups[0].lines[0].map((p) => p[1])).toEqual([0, 1, 2]);
    expect(groups[1].lines[0].map((p) => p[1])).toEqual([2, 3]);
  });
});

describe("obstructed stretches", () => {
  // Samples 0.001° of latitude apart (~111 m), level.
  const s = (i: number, status: LosSample["status"]): LosSample => ({ lat: i * 0.001, lon: 0, alt: 100, status, clearance: null });
  const result = (statuses: LosSample["status"][]): LosResult => ({ antennaGround: 0, pending: false, paths: [statuses.map((st, i) => s(i, st))] });

  it("a run of obstructed pieces is one stretch: its worst status, its length, its middle", () => {
    const [o, ...rest] = obstructions([result(["clear", "fresnel", "blocked", "fresnel", "clear", "clear"])]);
    expect(rest).toEqual([]);
    expect(o.status).toBe("blocked");
    // Pieces 0→1 … 3→4 (each the worse of its ends): 4 × ~111 m, halfway at sample 2.
    expect(o.length).toBeCloseTo(444.8, 0);
    expect(o.mid[1]).toBeCloseTo(0.002, 6);
  });

  it("a clear or unknown piece ends a stretch; climbs count in the length", () => {
    expect(obstructions([result(["fresnel", "fresnel", "clear", "clear", "fresnel", "fresnel"])]).map((o) => o.status)).toEqual(["fresnel", "fresnel"]);
    expect(obstructions([result(["blocked", "unknown", "blocked"])])).toEqual([]);
    const climb: LosResult = { antennaGround: 0, pending: false, paths: [[s(0, "blocked"), { ...s(0, "blocked"), alt: 400 }]] };
    expect(obstructions([climb])[0].length).toBeCloseTo(300, 6);
    expect(obstructions([result(["clear", "clear"])])).toEqual([]);
  });

  it("stretches with a clear gap shorter than joinGap are one stretch, the gap counted in it", () => {
    const two = result(["fresnel", "fresnel", "clear", "clear", "fresnel", "fresnel"]);
    // One clear piece (~111 m) between them.
    expect(obstructions([two], 100)).toHaveLength(2);
    const [o, ...rest] = obstructions([two], 200);
    expect(rest).toEqual([]);
    expect(o.length).toBeCloseTo(5 * 111.2, 0);
    // A gap at the end of the path, or an unknown piece, never joins.
    expect(obstructions([result(["fresnel", "fresnel", "clear"])], 1000)).toHaveLength(1);
    expect(obstructions([result(["blocked", "blocked", "unknown", "blocked", "blocked"])], 1000)).toHaveLength(2);
  });

  it("with a second GCS: the best line either has; stretches where neither sees it; where both do", () => {
    const one = result(["clear", "clear", "clear", "blocked", "blocked", "blocked", "blocked"]);
    const two = result(["clear", "clear", "blocked", "blocked", "clear", "clear", "fresnel"]);
    // Pieces (each GCS: the worse of its ends; the best of the two): clear ×2, blocked ×2 (both),
    // clear (GCS 2), Fresnel (GCS 2's).
    // Where both see it (the first piece) is purple, the overlap color.
    const groups = losLines([one, two]);
    expect(groups.map((g) => g.color)).toEqual([LOS_RGBA.clear, overlapRgba(), LOS_RGBA.fresnel, LOS_RGBA.blocked]);
    expect(groups[0].lines.map((l) => l.map((p) => Math.round(p[1] * 1000)))).toEqual([
      [1, 2],
      [4, 5],
    ]);
    expect(groups[1].lines.map((l) => l.map((p) => Math.round(p[1] * 1000)))).toEqual([[0, 1]]);
    // Too short to hand over in: plain clear.
    expect(losLines([one, two], 200).map((g) => g.color)).toEqual([LOS_RGBA.clear, LOS_RGBA.fresnel, LOS_RGBA.blocked]);
    // Where neither sees it: two stretches, GCS 2 alone covering between them.
    expect(obstructions([one, two]).map((o) => o.status)).toEqual(["blocked", "fresnel"]);
    expect(obstructions([one]).map((o) => o.status)).toEqual(["blocked"]);
    // Where both see it: the first piece only (~111 m, halfway along it); none with one GCS.
    const [o, ...rest] = overlaps([one, two]);
    expect(rest).toEqual([]);
    expect(o.length).toBeCloseTo(111.2, 0);
    expect(o.mid[1]).toBeCloseTo(0.0005, 6);
    expect(overlaps([one])).toEqual([]);
    // Shorter than min: left out.
    expect(overlaps([one, two], 100)).toHaveLength(1);
    expect(overlaps([one, two], 200)).toEqual([]);
    // A second check of another path (other samples) is left out.
    expect(losLines([one, result(["clear", "clear"])]).map((g) => g.color)).toEqual(losLines([one]).map((g) => g.color));
    expect(severalChecked([one, result(["clear", "clear"])])).toBe(false);
    expect(severalChecked([one, two])).toBe(true);
    // Hovered: each one's status at a sample.
    expect(statusesAt([one, two], 0, 2)).toEqual(["clear", "blocked"]);
    expect(statusesAt([one, result(["clear", "clear"])], 0, 2)).toEqual(["clear", null]);
  });

  it("three ground stations: purple where two or more see it, green where one does, else the best line; handovers where two or more do", () => {
    const a = result(["clear", "clear", "blocked", "blocked", "blocked", "blocked"]);
    const b = result(["clear", "clear", "clear", "blocked", "fresnel", "fresnel"]);
    const c = result(["blocked", "blocked", "clear", "clear", "blocked", "blocked"]);
    // Pieces: A+B, B, C (clear), then blocked for all, then Fresnel (B's).
    const groups = losLines([a, b, c]);
    expect(groups.map((g) => g.color)).toEqual([LOS_RGBA.clear, overlapRgba(), LOS_RGBA.fresnel, LOS_RGBA.blocked]);
    expect(groups[0].lines[0].map((p) => Math.round(p[1] * 1000))).toEqual([1, 2, 3]);
    expect(groups[1].lines[0].map((p) => Math.round(p[1] * 1000))).toEqual([0, 1]);
    expect(overlaps([a, b, c])).toHaveLength(1);
    expect(obstructions([a, b, c]).map((o) => o.status)).toEqual(["blocked"]);
    // One clear is enough, whatever the others' terrain; none clear and one unknown: unknown.
    expect(bestOf(["clear", "unknown", null])).toBe("clear");
    expect(bestOf(["blocked", "unknown"])).toBe("unknown");
    expect(bestOf(["blocked", "fresnel"])).toBe("fresnel");
    expect(bestOf([null])).toBe("unknown");
  });

  it("knows how much of the path's terrain isn't known, and finds a middle across the antimeridian", () => {
    expect(unknownShare([result(["clear", "clear", "blocked"])])).toBe(0);
    // Pieces: clear, unknown ×2 (either end unknown), clear: half.
    expect(unknownShare([result(["clear", "clear", "unknown", "clear", "clear"])])).toBeCloseTo(0.5, 6);
    // With a second GCS: unknown only where none sees it clearly and one's terrain isn't known.
    expect(unknownShare([result(["clear", "clear", "clear"]), result(["clear", "clear", "unknown"])])).toBe(0);
    expect(unknownShare([result(["blocked", "blocked", "blocked"]), result(["clear", "clear", "unknown"])])).toBeCloseTo(0.5, 6);
    expect(unknownShare([{ antennaGround: 0, pending: false, paths: [] }])).toBe(0);
    // The overlaps: one clear and one not known yet could still be a handover window (the best
    // line is known there, the second link isn't).
    expect(overlapUnknownShare([result(["clear", "clear", "clear"]), result(["clear", "clear", "unknown"])])).toBeCloseTo(0.5, 6);
    expect(overlapUnknownShare([result(["clear", "clear", "clear"]), result(["blocked", "blocked", "blocked"])])).toBe(0);
    expect(overlapUnknownShare([result(["blocked", "blocked", "blocked"]), result(["clear", "clear", "unknown"])])).toBe(0);
    // 179.9°E to 179.9°W: halfway is on the antimeridian, not at 0°.
    const [lon, lat] = halfway(
      [
        [179.9, 10, 0],
        [-179.9, 10, 0],
      ],
      [0, 22_000],
    );
    expect(Math.abs(lon)).toBeCloseTo(180, 6);
    expect(lat).toBe(10);
    expect(
      halfway(
        [
          [1, 2, 0],
          [3, 4, 100],
        ],
        [0, 10],
      ),
    ).toEqual([2, 3, 50]);
  });

  it("a stretch from the takeoff shorter than takeoff is left out; a longer one or a later one stays", () => {
    // ~111 m from the first point, then a later one.
    const r = result(["blocked", "clear", "clear", "clear", "blocked", "blocked"]);
    expect(obstructions([r], 0, 200).map((o) => Math.round(o.length))).toEqual([222]);
    expect(obstructions([r], 0, 100)).toHaveLength(2);
    // Only the first path starts at the takeoff.
    const two: LosResult = { ...r, paths: [r.paths[0].slice(3), r.paths[0].slice(0, 3)] };
    expect(obstructions([two], 0, 200).map((o) => Math.round(o.length))).toEqual([222, 111]);
  });

  it("times: under a second, seconds, then minutes and seconds, then hours", () => {
    expect([0.55, 6.3, 59.4, 60, 239.3, 3725].map(obstructedTime)).toEqual(["<1s", "6s", "59s", "1m00s", "3m59s", "1h02m05s"]);
  });

  it("the vehicle's cruise: AIRSPEED_CRUISE, TRIM_ARSPD_CM before it, else none", () => {
    const p = (o: Record<string, number>) => (n: string) => o[n];
    expect(vehicleCruise(p({ AIRSPEED_CRUISE: 22, TRIM_ARSPD_CM: 1500 }))).toBe(22);
    expect(vehicleCruise(p({ TRIM_ARSPD_CM: 1500 }))).toBe(15);
    expect(vehicleCruise(p({}))).toBeNull();
  });
});

describe("the Layers section", () => {
  const props = { shown: true, setShown: () => {}, noStation: false, error: null };

  it("off, or on and checking: only the switch (the settings are the plan's)", () => {
    const { rerender } = render(<AntennaLosSection {...props} shown={false} />);
    expect(screen.getByRole("checkbox", { name: "Antenna LOS" })).toBeTruthy();
    rerender(<AntennaLosSection {...props} />);
    expect(screen.queryByRole("group", { name: "Antenna LOS" })).toBeNull();
    expect(screen.queryByRole("button")).toBeNull();
  });

  it("on: why the check failed, or that there is no ground station", () => {
    const setShown = vi.fn();
    const { rerender } = render(<AntennaLosSection {...props} setShown={setShown} error="terrain folder unreadable" />);
    expect(screen.getByText("terrain folder unreadable")).toBeTruthy();
    rerender(<AntennaLosSection {...props} setShown={setShown} noStation />);
    expect(screen.getByText(/No ground station yet/)).toBeTruthy();
    fireEvent.click(screen.getByRole("checkbox", { name: "Antenna LOS" }));
    expect(setShown).toHaveBeenCalledWith(false);
  });
});
