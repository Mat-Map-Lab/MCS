// Component tests: the Actions tab's Arm + Force, Reboot Vehicle and Do Action tiles, and the
// colors the user gives buttons (a tile's on the tile, a user's button's on the button).
import { act as reactAct, fireEvent, render, screen, within } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { control, startApp, vehicle, type App } from "../../test/harness";

let app: App;
let refuse: string | null;

beforeEach(async () => {
  localStorage.clear();
  vi.useFakeTimers();
  refuse = null;
  app = await startApp({
    logic: { controls: [control("cam", "Camera", "button", { confirm: "none" })] },
    reply: (cmd) => {
      if (cmd === "get_modes" || cmd === "modes_for") return [];
      if (refuse && cmd === "arm") throw refuse;
      return undefined;
    },
  });
});

const settle = (ms = 0) => reactAct(() => vi.advanceTimersByTimeAsync(ms));
const sent = (cmd: string) =>
  app
    .commands()
    .filter((c) => c.cmd === cmd)
    .map((c) => c.args);
const twice = async (name: string) => {
  const b = screen.getByRole("button", { name });
  fireEvent.click(b);
  fireEvent.click(b);
  await settle();
};

async function showTab(over: Parameters<typeof vehicle>[0] = {}) {
  await app.sendTelemetry(vehicle(over));
  const { ActionsPanel } = await import("./ActionsPanel");
  render(<ActionsPanel />);
  await settle(300);
}

describe("Force", () => {
  it("is for one arm command: unticked once sent, accepted or not", async () => {
    await showTab({ armed: false });
    const force = screen.getByRole("checkbox", { name: "Force" });
    fireEvent.click(force);
    fireEvent.click(screen.getByRole("button", { name: "Arm" })); // only asks: still ticked
    expect(force).toBeChecked();
    await settle(3500); // not confirmed
    expect(force).toBeChecked();

    await twice("Arm");
    expect(force).not.toBeChecked();
    await twice("Arm");

    refuse = "denied";
    fireEvent.click(force);
    await twice("Arm");
    expect(force).not.toBeChecked();
    expect(sent("arm")).toEqual([
      { sysid: 1, arm: true, force: true },
      { sysid: 1, arm: true, force: false },
      { sysid: 1, arm: true, force: true },
    ]);
  });

  it("is used up by Disarm too", async () => {
    await showTab({ armed: true });
    fireEvent.click(screen.getByRole("checkbox", { name: "Force" }));
    await twice("Disarm");
    expect(screen.getByRole("checkbox", { name: "Force" })).not.toBeChecked();
    expect(sent("arm")).toEqual([{ sysid: 1, arm: false, force: true }]);
  });
});

describe("Reboot Vehicle", () => {
  it("is right above Force on the default grid, asks, then reboots the autopilot", async () => {
    const { DEFAULT_GRID, fits } = await import("./actionsGrid");
    const at = (type: string) => DEFAULT_GRID.tiles.find((t) => t.type === type)!;
    expect(at("reboot")).toMatchObject({ x: at("force").x, y: at("force").y - 1 });
    expect(DEFAULT_GRID.tiles.every((t) => fits(DEFAULT_GRID, t))).toBe(true);

    await showTab();
    fireEvent.click(screen.getByRole("button", { name: "Reboot Vehicle" }));
    const ask = within(screen.getByRole("alertdialog")); // a confirm window by default
    expect(ask.getByText("Reboot now?")).toBeInTheDocument();
    await settle(500); // Confirm is off for a moment, against double clicks
    expect(sent("setup_command")).toEqual([]);
    fireEvent.click(ask.getByRole("button", { name: "Confirm" }));
    await settle();
    expect(screen.queryByRole("alertdialog")).toBeNull();
    expect(sent("setup_command")).toEqual([{ sysid: 1, command: { kind: "reboot" } }]);
  });
});

describe("Do Action", () => {
  // Options are picked by their text (their value is their place in the list).
  const pick = (label: string) =>
    fireEvent.change(screen.getByRole("combobox", { name: "Action" }), {
      target: { value: screen.getByRole<HTMLOptionElement>("option", { name: label }).value },
    });

  it("sends the picked command after asking; nothing is picked at first", async () => {
    await showTab();
    expect(screen.getByRole("button", { name: "Do Action" })).toBeDisabled();
    pick("Calibrate barometer (ground pressure)");
    await twice("Do Action");
    expect(sent("send_command")).toEqual([{ sysid: 1, command: 241, params: [0, 0, 1, 0, 0, 0, 0] }]);
  });

  it("picking another action while it asks starts over", async () => {
    await showTab();
    pick("Start mission");
    fireEvent.click(screen.getByRole("button", { name: "Do Action" }));
    pick("Flight termination");
    fireEvent.click(screen.getByRole("button", { name: "Do Action" })); // only asks, for this one
    await settle();
    expect(sent("send_command")).toEqual([]);
  });
});

describe("button colors", () => {
  it("picks readable text and refuses what isn't a color", async () => {
    const { BUTTON_COLORS, textOn, validColor } = await import("../../shell/buttonColor");
    expect(textOn("#ffe14d")).toBe("#000");
    expect(textOn("#6a2020")).toBe("#fff");
    expect(validColor("#FFE14D")).toBe("#ffe14d");
    for (const bad of ["red", "#fff", "url(x)", 5, null, undefined]) expect(validColor(bad)).toBeNull();
    expect(BUTTON_COLORS.every((c) => validColor(c.color) === c.color)).toBe(true);
  });

  it("a tile's color is picked on LAYOUT, shown on the tab, and Default removes it", async () => {
    const { ActionsLayoutEditor } = await import("../../layout/ActionsLayoutEditor");
    const { getGrid } = await import("./actionsGrid");
    const color = (type: string) => getGrid().tiles.find((t) => t.type === type)?.color;
    const select = (bankLabel: string) => fireEvent.click(document.querySelector(".act-bank")!.querySelector(`.act-bank-item[title*="${bankLabel}"]`)!);
    const { unmount } = render(<ActionsLayoutEditor />);
    select("Restart the autopilot");
    const field = within(screen.getByRole("group", { name: "Button color" }));
    expect(field.getByRole("button", { name: /^Purple/ })).toHaveClass("selected"); // Reboot Vehicle's default
    fireEvent.click(field.getByRole("button", { name: /^Yellow/ }));
    expect(color("reboot")).toBe("#ffe14d");
    select("Arm, or Disarm when armed"); // its color is the vehicle's state
    expect(screen.queryByRole("group", { name: "Button color" })).toBeNull();
    unmount();

    await showTab();
    const tile = screen.getByRole("button", { name: "Reboot Vehicle" }).closest(".act-tile") as HTMLElement;
    expect(tile).toHaveClass("btn-color");
    expect(tile.style.getPropertyValue("--btn-color")).toBe("#ffe14d");

    render(<ActionsLayoutEditor />);
    select("Restart the autopilot");
    fireEvent.click(within(screen.getByRole("group", { name: "Button color" })).getByRole("button", { name: "Default" }));
    expect(color("reboot")).toBeUndefined();
    await settle(300);
    expect(tile.style.getPropertyValue("--btn-color")).toBe("#c084fc");
  });

  it("a user's button has one color, edited on LAYOUT and on Buttons & Switches, and keeps it when imported", async () => {
    const g = await import("./actionsGrid");
    const { cleanLogic, controlsStore } = await import("../../logic/engine");
    g.setGrid({ ...g.getGrid(), tiles: [{ key: "c", type: "control", control: "cam", x: 0, y: 0, w: 1, h: 1 }] });
    const { ActionsLayoutEditor } = await import("../../layout/ActionsLayoutEditor");
    const layout = render(<ActionsLayoutEditor />);
    fireEvent.click(document.querySelector('.act-bank-item[title^="Your button"]')!);
    fireEvent.click(within(screen.getByRole("group", { name: "Button color" })).getByRole("button", { name: /^Purple/ }));
    expect(controlsStore.get()[0].color).toBe("#c084fc");
    layout.unmount();

    const { ButtonsSwitches } = await import("../../system/ButtonsSwitches");
    render(<ButtonsSwitches />);
    const field = within(screen.getByRole("group", { name: "Button color" }));
    expect(field.getByRole("button", { name: /^Purple/ })).toHaveClass("selected");
    expect(document.querySelector(".ctl-try-button")).toHaveClass("btn-color");
    const back = cleanLogic({ controls: controlsStore.get(), rules: [] } as never, false);
    expect(back.controls[0].color).toBe("#c084fc");
    fireEvent.click(field.getByRole("button", { name: "Default" }));
    expect(controlsStore.get()[0].color).toBeNull();
  });
});
