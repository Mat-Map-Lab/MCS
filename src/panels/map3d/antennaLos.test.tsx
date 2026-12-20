// The 3D Flight Map's Antenna LOS: its settings (antenna at home by default, a typed or picked
// position, the plugin's criteria), the path colored by line of sight, and its Layers section.
import { describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen } from "@testing-library/react";
import type { LosResult, LosSample, MissionItem } from "../../core/types";
import {
  DEFAULT_ANTENNA_LOS,
  LOS_RGBA,
  ONLY_RGBA,
  antennaOf,
  halfway,
  overlaps,
  unknownShare,
  secondAntennaOf,
  homePosition,
  losLines,
  obstructedTime,
  obstructions,
  radioOf,
  vehicleCruise,
  withDefaults,
} from "./antennaLos";
import { AntennaLosSection } from "./AntennaLosSection";

const home = (x: number, y: number) => ({ x, y, z: 200 }) as MissionItem;

describe("Antenna LOS settings", () => {
  it("stands at the vehicle's home, else the mission's, else nowhere", () => {
    expect(homePosition({ lat: 41.8, lon: -87.6 }, home(40, -88))).toEqual({ lat: 41.8, lon: -87.6 });
    expect(homePosition(null, home(40, -88))).toEqual({ lat: 40, lon: -88 });
    // A 0, 0 home is none.
    expect(homePosition({ lat: 0, lon: 0 }, home(0, 0))).toBeNull();
  });

  it("Home by default; Coordinates uses the position typed or picked", () => {
    const h = { lat: 41.8, lon: -87.6 };
    expect(DEFAULT_ANTENNA_LOS.source).toBe("home");
    expect(antennaOf(DEFAULT_ANTENNA_LOS, h)).toEqual({ ...h, height: 1.524 });
    expect(antennaOf(DEFAULT_ANTENNA_LOS, null)).toBeNull();
    const typed = { ...DEFAULT_ANTENNA_LOS, source: "coords" as const, lat: 42, lon: -88, height: 10 };
    expect(antennaOf(typed, h)).toEqual({ lat: 42, lon: -88, height: 10 });
    expect(antennaOf({ ...typed, lat: null }, h)).toBeNull();
  });

  it("criteria: the plugin's presets, a custom zone, curvature with k", () => {
    expect(radioOf(DEFAULT_ANTENNA_LOS)).toEqual({ fresnel: null, kFactor: 4 / 3 });
    expect(radioOf({ ...DEFAULT_ANTENNA_LOS, criterion: "f2400", curvature: false })).toEqual({
      fresnel: { frequency: 2400e6, clearance: 0.6 },
      kFactor: null,
    });
    expect(radioOf({ ...DEFAULT_ANTENNA_LOS, criterion: "f900" }).fresnel).toEqual({ frequency: 900e6, clearance: 0.3 });
    expect(radioOf({ ...DEFAULT_ANTENNA_LOS, criterion: "custom", customMhz: 5800, customPct: 80 }).fresnel).toEqual({ frequency: 5800e6, clearance: 0.8 });
  });

  it("an older saved setting gets the newer fields' defaults", () => {
    expect(withDefaults({ height: 5 })).toEqual({ ...DEFAULT_ANTENNA_LOS, height: 5 });
    expect(withDefaults(null)).toEqual(DEFAULT_ANTENNA_LOS);
  });
});

describe("the path colored by line of sight", () => {
  const s = (i: number, status: LosSample["status"]): LosSample => ({ lat: i, lon: 0, alt: 100, status, clearance: null });
  const result = (statuses: LosSample["status"][]): LosResult => ({ antennaGround: 0, pending: false, paths: [statuses.map((st, i) => s(i, st))] });

  it("a piece takes the worse of its ends; runs of one status are one line", () => {
    const groups = losLines(result(["clear", "clear", "clear", "blocked", "clear"]));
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

  it("pieces with an unknown end are unknown, in the mission line's color (null)", () => {
    const groups = losLines(result(["clear", "unknown", "fresnel", "fresnel"]));
    expect(groups.map((g) => g.color)).toEqual([null, LOS_RGBA.fresnel]);
    expect(groups[0].lines[0].map((p) => p[1])).toEqual([0, 1, 2]);
    expect(groups[1].lines[0].map((p) => p[1])).toEqual([2, 3]);
  });
});

describe("obstructed stretches", () => {
  // Samples 0.001° of latitude apart (~111 m), level.
  const s = (i: number, status: LosSample["status"]): LosSample => ({ lat: i * 0.001, lon: 0, alt: 100, status, clearance: null });
  const result = (statuses: LosSample["status"][]): LosResult => ({ antennaGround: 0, pending: false, paths: [statuses.map((st, i) => s(i, st))] });

  it("a run of obstructed pieces is one stretch: its worst status, its length, its middle", () => {
    const [o, ...rest] = obstructions(result(["clear", "fresnel", "blocked", "fresnel", "clear", "clear"]));
    expect(rest).toEqual([]);
    expect(o.status).toBe("blocked");
    // Pieces 0→1 … 3→4 (each the worse of its ends): 4 × ~111 m, halfway at sample 2.
    expect(o.length).toBeCloseTo(444.8, 0);
    expect(o.mid[1]).toBeCloseTo(0.002, 6);
  });

  it("a clear or unknown piece ends a stretch; climbs count in the length", () => {
    expect(obstructions(result(["fresnel", "fresnel", "clear", "clear", "fresnel", "fresnel"])).map((o) => o.status)).toEqual(["fresnel", "fresnel"]);
    expect(obstructions(result(["blocked", "unknown", "blocked"]))).toEqual([]);
    const climb: LosResult = { antennaGround: 0, pending: false, paths: [[s(0, "blocked"), { ...s(0, "blocked"), alt: 400 }]] };
    expect(obstructions(climb)[0].length).toBeCloseTo(300, 6);
    expect(obstructions(result(["clear", "clear"]))).toEqual([]);
  });

  it("stretches with a clear gap shorter than joinGap are one stretch, the gap counted in it", () => {
    const two = result(["fresnel", "fresnel", "clear", "clear", "fresnel", "fresnel"]);
    // One clear piece (~111 m) between them.
    expect(obstructions(two, 100)).toHaveLength(2);
    const [o, ...rest] = obstructions(two, 200);
    expect(rest).toEqual([]);
    expect(o.length).toBeCloseTo(5 * 111.2, 0);
    // A gap at the end of the path, or an unknown piece, never joins.
    expect(obstructions(result(["fresnel", "fresnel", "clear"]), 1000)).toHaveLength(1);
    expect(obstructions(result(["blocked", "blocked", "unknown", "blocked", "blocked"]), 1000)).toHaveLength(2);
  });

  it("with a second GCS: where only one sees the path, and stretches where neither does", () => {
    const one = result(["clear", "clear", "clear", "blocked", "blocked", "blocked", "blocked"]);
    const two = result(["clear", "clear", "blocked", "blocked", "clear", "clear", "fresnel"]);
    // Pieces (each GCS: the worse of its ends): both, GCS 1 only, neither ×2 (blocked for both),
    // GCS 2 only, neither (the better of the two: Fresnel).
    const groups = losLines(one, two);
    expect(groups.map((g) => g.color)).toEqual([LOS_RGBA.clear, ONLY_RGBA.first, ONLY_RGBA.second, LOS_RGBA.fresnel, LOS_RGBA.blocked]);
    expect(groups[2].lines).toHaveLength(1);
    expect(groups[2].lines[0].map((p) => Math.round(p[1] * 1000))).toEqual([4, 5]);
    // Where neither sees it: two stretches, GCS 2 alone covering between them.
    expect(obstructions(one, 0, two).map((o) => o.status)).toEqual(["blocked", "fresnel"]);
    expect(obstructions(one).map((o) => o.status)).toEqual(["blocked"]);
    // Where both see it: the first piece only (~111 m, halfway along it); none with one GCS.
    const [o, ...rest] = overlaps(one, two);
    expect(rest).toEqual([]);
    expect(o.length).toBeCloseTo(111.2, 0);
    expect(o.mid[1]).toBeCloseTo(0.0005, 6);
    expect(overlaps(one, null)).toEqual([]);
    // Shorter than min: left out.
    expect(overlaps(one, two, 100)).toHaveLength(1);
    expect(overlaps(one, two, 200)).toEqual([]);
    // A second check of another path (other samples) is left out.
    expect(losLines(one, result(["clear", "clear"])).map((g) => g.color)).toEqual(losLines(one).map((g) => g.color));
  });

  it("knows how much of the path's terrain isn't known, and finds a middle across the antimeridian", () => {
    expect(unknownShare(result(["clear", "clear", "blocked"]))).toBe(0);
    // Pieces: clear, unknown ×2 (either end unknown), clear: half.
    expect(unknownShare(result(["clear", "clear", "unknown", "clear", "clear"]))).toBeCloseTo(0.5, 6);
    // With a second GCS: unknown where either is.
    expect(unknownShare(result(["clear", "clear", "clear"]), result(["clear", "clear", "unknown"]))).toBeCloseTo(0.5, 6);
    expect(unknownShare({ antennaGround: 0, pending: false, paths: [] })).toBe(0);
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
    expect(obstructions(r, 0, null, 200).map((o) => Math.round(o.length))).toEqual([222]);
    expect(obstructions(r, 0, null, 100)).toHaveLength(2);
    // Only the first path starts at the takeoff.
    const two: LosResult = { ...r, paths: [r.paths[0].slice(3), r.paths[0].slice(0, 3)] };
    expect(obstructions(two, 0, null, 200).map((o) => Math.round(o.length))).toEqual([222, 111]);
  });

  it("the second GCS: only while on and placed, with its own height", () => {
    expect(secondAntennaOf({ ...DEFAULT_ANTENNA_LOS, lat2: 1, lon2: 2 })).toBeNull();
    expect(secondAntennaOf({ ...DEFAULT_ANTENNA_LOS, second: true })).toBeNull();
    expect(secondAntennaOf({ ...DEFAULT_ANTENNA_LOS, second: true, lat2: 1, lon2: 2, height2: 10 })).toEqual({ lat: 1, lon: 2, height: 10 });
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
  const props = {
    shown: true,
    setShown: () => {},
    config: DEFAULT_ANTENNA_LOS,
    setConfig: vi.fn(),
    home: { lat: 41.858, lon: -87.6085 },
    picking: null,
    setPicking: vi.fn(),
    live: [],
    error: null,
  };

  it("off: only the switch", () => {
    render(<AntennaLosSection {...props} shown={false} />);
    expect(screen.getByRole("checkbox", { name: "Antenna LOS" })).toBeTruthy();
    expect(screen.queryByRole("group", { name: "Antenna LOS settings" })).toBeNull();
  });

  it("on: GCS at Home, showing the home position, with Pick on map", () => {
    render(<AntennaLosSection {...props} />);
    expect((screen.getByRole("combobox", { name: "GCS location" }) as HTMLSelectElement).value).toBe("home");
    expect((screen.getByRole("textbox", { name: "GCS position" }) as HTMLInputElement).value).toMatch(/41\.858/);
    fireEvent.click(screen.getByRole("button", { name: "Pick on map" }));
    expect(props.setPicking).toHaveBeenCalledWith("first");
  });

  it("a typed position switches to Coordinates; a bad one is marked, not taken", () => {
    const setConfig = vi.fn();
    render(<AntennaLosSection {...props} setConfig={setConfig} />);
    const field = screen.getByRole("textbox", { name: "GCS position" });
    fireEvent.focus(field);
    fireEvent.change(field, { target: { value: "not a place" } });
    fireEvent.keyDown(field, { key: "Enter" });
    expect(setConfig).not.toHaveBeenCalled();
    expect(field.getAttribute("aria-invalid")).toBe("true");
    fireEvent.change(field, { target: { value: "42.1, -88.2" } });
    fireEvent.keyDown(field, { key: "Enter" });
    expect(setConfig).toHaveBeenCalledWith({ ...DEFAULT_ANTENNA_LOS, source: "coords", lat: 42.1, lon: -88.2 });
  });

  it("the custom criterion asks for its frequency and clearance", () => {
    const { rerender } = render(<AntennaLosSection {...props} />);
    expect(screen.queryByRole("textbox", { name: "Frequency (MHz)" })).toBeNull();
    rerender(<AntennaLosSection {...props} config={{ ...DEFAULT_ANTENNA_LOS, criterion: "custom" }} />);
    expect(screen.getByRole("textbox", { name: "Frequency (MHz)" })).toBeTruthy();
    expect(screen.getByRole("textbox", { name: "Fresnel zone clearance (% of its radius)" })).toBeTruthy();
  });

  it("cruise: the vehicle's until one is typed; clearing it goes back to the vehicle's", () => {
    const setConfig = vi.fn();
    const { rerender } = render(<AntennaLosSection {...props} setConfig={setConfig} vehicleCruise={22} />);
    const field = screen.getByDisplayValue("22") as HTMLInputElement;
    fireEvent.focus(field);
    fireEvent.change(field, { target: { value: "25" } });
    fireEvent.blur(field);
    expect(setConfig).toHaveBeenLastCalledWith({ ...DEFAULT_ANTENNA_LOS, cruise: 25 });
    rerender(<AntennaLosSection {...props} setConfig={setConfig} vehicleCruise={22} config={{ ...DEFAULT_ANTENNA_LOS, cruise: 25 }} />);
    const typed = screen.getByDisplayValue("25");
    fireEvent.focus(typed);
    fireEvent.change(typed, { target: { value: "" } });
    fireEvent.blur(typed);
    expect(setConfig).toHaveBeenLastCalledWith({ ...DEFAULT_ANTENNA_LOS, cruise: null });
    // Neither known: empty.
    rerender(<AntennaLosSection {...props} setConfig={setConfig} />);
    expect(screen.getByPlaceholderText("Not known")).toBeTruthy();
  });

  it("says how long the path is obstructed at the cruise speed", () => {
    const obstructed = [
      { status: "blocked" as const, length: 900, mid: [0, 0, 0] as [number, number, number] },
      { status: "fresnel" as const, length: 300, mid: [0, 0, 0] as [number, number, number] },
    ];
    const { rerender } = render(<AntennaLosSection {...props} vehicleCruise={20} obstructed={obstructed} />);
    expect(screen.getByText("2 stretches, ~1m00s in all")).toBeTruthy();
    rerender(<AntennaLosSection {...props} obstructed={obstructed} />);
    expect(screen.getByText(/no cruise speed for a time/)).toBeTruthy();
    rerender(<AntennaLosSection {...props} />);
    expect(screen.getByText("Nowhere along the path")).toBeTruthy();
    // Some terrain not known yet: none found isn't "nowhere".
    rerender(<AntennaLosSection {...props} unknown={0.25} />);
    expect(screen.getByText("None found, terrain not known for 25% of the path")).toBeTruthy();
    rerender(<AntennaLosSection {...props} vehicleCruise={20} obstructed={obstructed} unknown={0.004} />);
    expect(screen.getByText("2 stretches, ~1m00s in all; terrain not known for 1% of the path")).toBeTruthy();
    // A Terrain-frame leg over unknown ground has no altitude: not in the check at all.
    rerender(<AntennaLosSection {...props} partial />);
    expect(screen.getByText("None found, altitude or terrain not known for part of the path")).toBeTruthy();
    rerender(<AntennaLosSection {...props} unknown={null} />);
    expect(screen.getByText("Not checked yet")).toBeTruthy();
  });

  it("the overlap row: how many handover windows, and the shortest", () => {
    const mid: [number, number, number] = [0, 0, 0];
    const { rerender } = render(
      <AntennaLosSection
        {...props}
        secondPlaced
        vehicleCruise={20}
        overlapped={[
          { length: 2400, mid },
          { length: 840, mid },
        ]}
      />,
    );
    expect(screen.getByText("2 stretches, shortest ~42s")).toBeTruthy();
    rerender(<AntennaLosSection {...props} secondPlaced vehicleCruise={20} overlapped={[{ length: 2400, mid }]} />);
    expect(screen.getByText("1 stretch, ~2m00s")).toBeTruthy();
    rerender(<AntennaLosSection {...props} vehicleCruise={20} overlapped={[{ length: 2400, mid }]} />);
    expect(screen.queryByText("1 stretch, ~2m00s")).toBeNull();
  });

  it("says the vehicle's line of sight now", () => {
    render(<AntennaLosSection {...props} live={[{ status: "blocked", clearance: -12 }]} />);
    expect(screen.getByText(/Terrain blocked/)).toBeTruthy();
  });

  it("a second GCS: its switch, then its position, Pick on map and height; placed, the colors and its line now", () => {
    const setConfig = vi.fn();
    const setPicking = vi.fn();
    const { rerender } = render(<AntennaLosSection {...props} setConfig={setConfig} setPicking={setPicking} />);
    expect(screen.queryByRole("textbox", { name: "Second GCS position" })).toBeNull();
    fireEvent.click(screen.getByRole("checkbox", { name: "Second GCS" }));
    expect(setConfig).toHaveBeenLastCalledWith({ ...DEFAULT_ANTENNA_LOS, second: true });
    const on = { ...DEFAULT_ANTENNA_LOS, second: true };
    rerender(<AntennaLosSection {...props} config={on} setConfig={setConfig} setPicking={setPicking} />);
    const field = screen.getByRole("textbox", { name: "Second GCS position" });
    fireEvent.focus(field);
    fireEvent.change(field, { target: { value: "42.1, -88.2" } });
    fireEvent.keyDown(field, { key: "Enter" });
    expect(setConfig).toHaveBeenLastCalledWith({ ...on, lat2: 42.1, lon2: -88.2 });
    fireEvent.click(screen.getByRole("button", { name: "Pick the second GCS on the map" }));
    expect(setPicking).toHaveBeenLastCalledWith("second");
    expect(screen.queryByLabelText("Path colors")).toBeNull();
    rerender(
      <AntennaLosSection
        {...props}
        config={{ ...on, lat2: 42.1, lon2: -88.2 }}
        secondPlaced
        live={[
          { status: "clear", clearance: 30 },
          { status: "fresnel", clearance: -2 },
        ]}
      />,
    );
    expect(screen.getByLabelText("Path colors").textContent).toBe("BothGCS 1 onlyGCS 2 onlyNeither");
    expect(screen.getByText("GCS 2 now")).toBeTruthy();
    // Obstructed and Overlap both.
    expect(screen.getAllByText("Nowhere along the path")).toHaveLength(2);
    expect(screen.getByText(/Fresnel zone obstructed/)).toBeTruthy();
  });
});
