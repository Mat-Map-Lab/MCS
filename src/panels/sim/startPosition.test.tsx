// The Simulator panel's start position, entered as positions are in the mission table.
import { act, fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { startApp } from "../../test/harness";

async function open(format: "dd" | "utm" = "dd") {
  await startApp({ reply: (cmd) => (cmd === "sitl_frames" ? [] : cmd === "terrain_elevations" ? [null] : undefined) });
  const settings = await import("../../core/settings");
  settings.setSetting("coords.format.v1", format);
  const { SimSetupPanel } = await import("./SimSetupPanel");
  const { getSimOptions, setSimOptions } = await import("./simOptions");
  const { sitlStore } = await import("../../sim/sitlStore");
  setSimOptions({ homeLat: 41.5, homeLon: -87.5, homeAlt: 181 });
  render(<SimSetupPanel />);
  await screen.findByText(/Start position/);
  return { getSimOptions, sitlStore };
}
const field = (name: string) => screen.getByRole<HTMLInputElement>("textbox", { name });
function type(name: string, text: string, key = "Enter") {
  const input = field(name);
  act(() => input.focus());
  fireEvent.change(input, { target: { value: text } });
  fireEvent.keyDown(input, { key });
}

describe("The simulator's start position", () => {
  it("in degrees is a latitude and a longitude, each set alone; a new place takes its altitude from terrain", async () => {
    const { getSimOptions } = await open();
    type("Start latitude", "42.25");
    expect(getSimOptions()).toMatchObject({ homeLat: 42.25, homeLon: -87.5, homeAlt: null });
    type("Start longitude", "-88,125"); // a decimal comma, as in the table
    expect(getSimOptions()).toMatchObject({ homeLat: 42.25, homeLon: -88.125 });
  });

  it("refuses what isn't one, drops the text on Escape, and keeps the altitude when only visited", async () => {
    const { getSimOptions } = await open();
    type("Start latitude", "91");
    expect(field("Start latitude")).toHaveClass("bad");
    type("Start latitude", "10", "Escape");
    act(() => field("Start longitude").focus());
    act(() => field("Start longitude").blur());
    expect(getSimOptions()).toMatchObject({ homeLat: 41.5, homeLon: -87.5, homeAlt: 181 });
    expect(field("Start latitude")).toHaveValue("41.5");
  });

  it("steps with the mouse wheel while focused", async () => {
    const { getSimOptions } = await open();
    const lat = field("Start latitude");
    fireEvent.wheel(lat, { deltaY: -100 });
    expect(getSimOptions().homeLat).toBe(41.5);
    act(() => lat.focus());
    fireEvent.wheel(lat, { deltaY: -100 });
    expect(getSimOptions().homeLat).toBeCloseTo(41.50001, 7);
  });

  it("in UTM is one field; visiting it or Escape doesn't move the start to the meter shown", async () => {
    const { getSimOptions } = await open("utm");
    expect(screen.queryByRole("textbox", { name: "Start latitude" })).toBeNull();
    act(() => field("Start position").focus());
    act(() => field("Start position").blur());
    type("Start position", "16T 449494 4634344", "Escape");
    expect(getSimOptions()).toMatchObject({ homeLat: 41.5, homeLon: -87.5, homeAlt: 181 });
    type("Start position", "16T 449494 4634344");
    expect(getSimOptions().homeLat).toBeCloseTo(41.859, 2);
    expect(getSimOptions().homeLon).toBeCloseTo(-87.608, 2);
  });

  it("is entered in another format from its right-click menu, then shown in the usual one again", async () => {
    const { getSimOptions } = await open();
    fireEvent.contextMenu(field("Start latitude"));
    expect(screen.getByRole("menuitem", { name: "Copy as MGRS" })).toBeEnabled();
    fireEvent.click(screen.getByRole("menuitem", { name: "Enter as DMS…" }));
    type("Start position", `42°30'00"N 88°15'00"W`);
    expect(getSimOptions()).toMatchObject({ homeLat: 42.5, homeLon: -88.25, homeAlt: null });
    expect(field("Start latitude")).toHaveValue("42.5");
  });

  it("can't be changed while the simulator starts", async () => {
    const { sitlStore } = await open();
    act(() => sitlStore.update((s) => ({ ...s, starting: true })));
    expect(field("Start latitude")).toBeDisabled();
    expect(field("Start longitude")).toBeDisabled();
  });
});
