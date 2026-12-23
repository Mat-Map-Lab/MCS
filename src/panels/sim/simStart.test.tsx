// The simulator's start on the maps: setting it from a menu shows its flag there, and the Flight
// Map's tool is put down by Escape.
import { act, fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { getSetting, removeSettings } from "../../core/settings";
import { MAP_KEYS } from "../map/mapModes";
import { SIM_OPTIONS_KEY } from "./simOptions";
import { SimStartMenuItem, SimStartTool, useSimStartKeys } from "./simStart";

beforeEach(() => removeSettings(() => true));

describe("the simulator's start", () => {
  it("set from a map's menu, is saved, and its flag shows on that map", () => {
    const done = vi.fn();
    render(<SimStartMenuItem lat={41} lon={-87} layer={MAP_KEYS.flightHidden} done={done} />);
    fireEvent.click(screen.getByText("Set simulator start here"));
    expect(getSetting(SIM_OPTIONS_KEY, {})).toMatchObject({ homeLat: 41, homeLon: -87, homeAlt: null });
    expect(getSetting(MAP_KEYS.flightHidden, [])).toEqual(["+simstart"]);
    expect(getSetting(MAP_KEYS.planHidden, null)).toBeNull();
    expect(done).toHaveBeenCalled();
  });

  it("the tool turns on and off, and Escape puts it down", () => {
    const setPlacing = vi.fn();
    const el = document.createElement("div");
    const map = { getCanvasContainer: () => el } as never;
    function Host({ placing }: { placing: boolean }) {
      useSimStartKeys(map, { placing, setPlacing });
      return <SimStartTool placing={placing} setPlacing={setPlacing} />;
    }
    const { rerender } = render(<Host placing={false} />);
    fireEvent.click(screen.getByRole("button", { name: /Sim start/ }));
    expect(setPlacing).toHaveBeenLastCalledWith(true);
    setPlacing.mockClear();
    act(() => void fireEvent.keyDown(window, { key: "Escape" }));
    expect(setPlacing).not.toHaveBeenCalled(); // not down: Escape isn't its
    rerender(<Host placing />);
    expect(el.style.cursor).toBe("crosshair");
    act(() => void fireEvent.keyDown(window, { key: "Escape" }));
    expect(setPlacing).toHaveBeenLastCalledWith(false);
    rerender(<Host placing={false} />);
    expect(el.style.cursor).toBe("");
  });
});
