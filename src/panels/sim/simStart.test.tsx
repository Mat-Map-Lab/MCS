// The simulator's start on the maps: setting it from a menu shows its flag there.
import { fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { getSetting, removeSettings } from "../../core/settings";
import { MAP_KEYS } from "../map/mapModes";
import { SIM_OPTIONS_KEY } from "./simOptions";
import { SimStartMenuItem } from "./simStart";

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
});
