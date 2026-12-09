// Component test: SYSTEM > Settings > Mission planning, the terrain caution distance. 30 m by default;
// typed in the user's units, kept in meters, clamped to 0-1000 m; what the mission table and the
// Mission Graph read (useClearance) changes with it, and the graph's clearance line moves.
import { fireEvent, render, renderHook, screen } from "@testing-library/react";
import { act } from "react";
import { describe, expect, it } from "vitest";
import { startApp } from "../test/harness";

describe("terrain caution distance", () => {
  it("is set on the System page, in the chosen units, and read by the table and the graph", async () => {
    localStorage.clear();
    await startApp({ connected: false });
    const { MissionPlanningSetting } = await import("./MissionPlanningSetting");
    const { useClearance } = await import("../mission/terrainLegs");
    const { buildGraph } = await import("../panels/graph/graphs");
    const { setUnit } = await import("../core/units");
    render(<MissionPlanningSetting />);
    const read = renderHook(() => useClearance());
    expect(read.result.current).toBe(30);
    const input = () => screen.getByRole("textbox");
    const reset = () => screen.getByRole("button", { name: /Default/ });
    expect(reset()).toBeDisabled();

    // Typed in meters: kept.
    fireEvent.focus(input());
    fireEvent.change(input(), { target: { value: "75" } });
    fireEvent.blur(input());
    expect(read.result.current).toBe(75);
    expect(reset()).toBeEnabled();

    // Feet: shown and typed in feet, kept in meters.
    act(() => setUnit("alt", "ft"));
    expect((input() as HTMLInputElement).value).toBe("246");
    fireEvent.focus(input());
    fireEvent.change(input(), { target: { value: "500" } });
    fireEvent.blur(input());
    expect(read.result.current).toBeCloseTo(152.4, 6);

    // Out of range: clamped; Default: back to 30 m.
    fireEvent.focus(input());
    fireEvent.change(input(), { target: { value: "-20" } });
    fireEvent.blur(input());
    expect(read.result.current).toBe(0);
    fireEvent.click(reset());
    expect(read.result.current).toBe(30);

    // The Mission Graph's clearance line is where the caution distance is (none at 0: the ground's).
    const empty = { legs: [], points: [], waypoints: [], length: 0, homeAlt: null, status: "ok" as const };
    expect(buildGraph("agl", empty, null, { m: 120, text: "120 m" }).refs.map((r) => [r.label, r.y])).toEqual([["Clearance", 120], ["Ground", 0]]);
    expect(buildGraph("agl", empty, null, { m: 0, text: "0 m" }).refs.map((r) => r.label)).toEqual(["Ground"]);
  });

  it("a bad saved value (a profile, an old build) falls back to the default", async () => {
    const { clearanceOf } = await import("../mission/terrainLegs");
    expect(clearanceOf("x")).toBe(30);
    expect(clearanceOf(-1)).toBe(30);
    expect(clearanceOf(5000)).toBe(1000);
    expect(clearanceOf(45)).toBe(45);
  });
});
