// LAYOUT > Actions tab: the button bank beside the grid. "Hide used" leaves out what is already on
// the grid, a removed tile comes back to the bank, a heading is never used up, and a bank button
// dropped on the grid goes on free cells only (dropSpot). Presets: each vehicle type on one
// preset, Main for the rest, and the tab shows the connected vehicle's.
import { act, fireEvent, render, screen, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { control, startApp, vehicle } from "../test/harness";

/** Rust answers the mode lists with a list (the mock's default is null). */
const noModes = (cmd: string) => (cmd === "get_modes" || cmd === "modes_for" ? [] : undefined);

const bankItems = () => {
  const bank = screen.getByText("Button bank").closest(".act-bank") as HTMLElement;
  return within(bank).queryAllByRole("button").map((b) => b.querySelector(".act-bank-label")!.textContent);
};

describe("LAYOUT > Actions tab: button bank", () => {
  it("hides used buttons and gets them back when removed from the grid", async () => {
    await startApp();
    const { ActionsLayoutEditor } = await import("./ActionsLayoutEditor");
    const { bankItems: allItems } = await import("./actionsBank");
    const { getGrid, setGrid } = await import("../panels/actions/actionsGrid");
    render(<ActionsLayoutEditor />);

    // Every button is in the bank, used or not.
    expect(bankItems()).toEqual(allItems([]).map((b) => b.label));

    // The default grid has every button but the current mode readout (and headings, never used up).
    fireEvent.click(screen.getByLabelText("Hide used"));
    expect(bankItems()).toEqual(["Heading", "Current mode"]);
    expect(JSON.parse(localStorage.getItem("mcs.actions.bank.hideUsed")!)).toBe(true);

    // Removing a tile returns it to the bank.
    const g = getGrid();
    act(() => setGrid({ ...g, tiles: g.tiles.filter((t) => t.type !== "arm" && t.mode !== "quick:2") }));
    expect(bankItems()).toEqual(["Heading", "Arm / Disarm", "Quick mode 3", "Current mode"]);

    // Double-click adds it in the first free place (Arm's old cell) and it leaves the bank again.
    fireEvent.doubleClick(screen.getByText("Arm / Disarm"));
    expect(getGrid().tiles.find((t) => t.type === "arm")).toMatchObject({ x: 0, y: 1, w: 1, h: 1 });
    expect(bankItems()).toEqual(["Heading", "Quick mode 3", "Current mode"]);

    // A heading can be added again and again.
    fireEvent.doubleClick(screen.getByText("Heading"));
    expect(bankItems()).toContain("Heading");
  });

  it("lists each of the user's buttons and switches; one placed on the grid is pressed on the Actions tab", async () => {
    const app = await startApp({ reply: noModes, logic: { controls: [control("cam", "Camera", "button", { confirm: "none" }), control("lights", "Lights", "switch")] } });
    const { ActionsLayoutEditor } = await import("./ActionsLayoutEditor");
    const g = await import("../panels/actions/actionsGrid");
    const { ActionsPanel } = await import("../panels/actions/ActionsPanel");
    const { unmount } = render(<ActionsLayoutEditor />);
    const bank = screen.getByText("Button bank").closest(".act-bank") as HTMLElement;
    expect(within(bank).getByText("Your buttons & switches")).toBeInTheDocument();
    expect(bankItems()).toEqual(expect.arrayContaining(["Camera", "Lights"]));

    // Make room, then add Camera: a tile for that control.
    act(() => g.setGrid({ ...g.getGrid(), tiles: g.getGrid().tiles.filter((t) => t.type !== "arm") }));
    fireEvent.doubleClick(within(bank).getByText("Camera"));
    expect(g.getGrid().tiles.filter((t) => t.type === "control")).toMatchObject([{ control: "cam", x: 0, y: 1 }]);
    fireEvent.click(screen.getByLabelText("Hide used"));
    expect(bankItems()).not.toContain("Camera");
    expect(bankItems()).toContain("Lights");
    expect(g.presetsWithControl("cam")).toEqual([g.presetName(g.MAIN)]);
    unmount();

    // On the Actions tab it is the real button.
    await app.sendTelemetry(vehicle({}));
    render(<ActionsPanel />);
    fireEvent.click(await screen.findByRole("button", { name: /Camera/ }));
    await act(async () => {});
    expect(app.commands()).toContainEqual({ cmd: "logic_press", args: { id: "cam" } });

    // Deleting the control takes its tiles off every preset.
    act(() => g.removeControlTiles("cam"));
    expect(g.getGrid().tiles.some((t) => t.type === "control")).toBe(false);
  });

  it("presets: each vehicle type on one preset, Main for the rest, the tab follows the vehicle", async () => {
    const app = await startApp({ reply: noModes });
    const g = await import("../panels/actions/actionsGrid");
    const { ActionsPanel } = await import("../panels/actions/ActionsPanel");

    // A Rover preset (a copy of Main, then its own grid), ticked for rovers and boats.
    const rover = g.addPreset(g.getGrid())!;
    const roverGrid = { cols: 2, rows: 1, locked: false, tiles: [{ key: "h", type: "heading" as const, x: 0, y: 0, w: 2, h: 1, text: "Rover grid" }] };
    g.setPresetGrid(rover, roverGrid);
    g.setPresetVehicle(rover, "rover", true);
    g.setPresetVehicle(rover, "boat", true);
    expect(g.presetFor("rover")).toBe(rover);
    expect(g.presetFor("plane")).toBe(g.MAIN);
    expect(g.presetFor("other")).toBe(g.MAIN);
    expect(g.vehiclesOf(g.MAIN)).toEqual(["plane", "vtol", "copter", "heli", "sub"]);

    // Ticking a type on another preset moves it there.
    const boat = g.addPreset(g.getGrid())!;
    g.setPresetVehicle(boat, "boat", true);
    expect(g.vehiclesOf(rover)).toEqual(["rover"]);
    expect(g.vehiclesOf(boat)).toEqual(["boat"]);

    // One lock for all: locking from a preset locks Main.
    g.setPresetGrid(rover, { ...roverGrid, locked: true });
    expect(g.getGrid().locked).toBe(true);
    expect(g.getPresetGrid(boat).locked).toBe(true);
    g.setPresetGrid(rover, roverGrid);

    // The tab shows the connected vehicle's preset.
    await app.sendTelemetry(vehicle({ firmware: "ArduRover", vehicleClass: "rover", mavType: 10 }));
    render(<ActionsPanel />);
    expect(await screen.findByText("Rover grid")).toBeInTheDocument();
    await app.sendTelemetry(vehicle({ firmware: "ArduPlane", vehicleClass: "plane", mavType: 1 }));
    expect(await screen.findByText("Arm")).toBeInTheDocument();
    expect(screen.queryByText("Rover grid")).toBeNull();

    // Deleting a preset gives its types back to Main.
    g.deletePreset(rover);
    expect(g.presetFor("rover")).toBe(g.MAIN);
  });

  it("presets in the editor: new, rename, tick a type", async () => {
    await startApp();
    const { ActionsLayoutEditor } = await import("./ActionsLayoutEditor");
    const g = await import("../panels/actions/actionsGrid");
    render(<ActionsLayoutEditor />);

    fireEvent.click(screen.getByText("＋ New preset"));
    const p = g.getPresets().presets;
    expect(p).toHaveLength(1);
    expect(p[0].grid.tiles).toEqual(g.getGrid().tiles); // a copy of Main
    fireEvent.change(screen.getByLabelText("Preset name"), { target: { value: "Rover" } });
    fireEvent.click(screen.getByLabelText("Rover", { selector: "input[type=checkbox]" }));
    expect(g.getPresets().presets[0]).toMatchObject({ name: "Rover", vehicles: ["rover"] });
    expect(g.presetFor("rover")).toBe(p[0].id);

    // Changes go into the preset shown, not Main.
    fireEvent.doubleClick(screen.getByText("Current mode"));
    expect(g.getPresets().presets[0].grid.tiles.some((t) => t.type === "currentMode")).toBe(true);
    expect(g.getGrid().tiles.some((t) => t.type === "currentMode")).toBe(false);
  });

  it("drops a button on free cells only", async () => {
    const { dropSpot } = await import("../panels/actions/actionsGrid");
    const grid = { cols: 4, rows: 3, locked: false, tiles: [{ key: "a", type: "arm" as const, x: 0, y: 0, w: 1, h: 1 }] };
    // Usual size, moved left to stay inside.
    expect(dropSpot(grid, 4, 1, 2, 1)).toEqual({ x: 0, y: 1, w: 4, h: 1, ok: true });
    // No room for the usual size there: 1 × 1 on the cell.
    expect(dropSpot(grid, 4, 1, 2, 0)).toEqual({ x: 2, y: 0, w: 1, h: 1, ok: true });
    // On a taken cell with no room: refused.
    expect(dropSpot(grid, 2, 1, 0, 0).ok).toBe(false);
  });
});
