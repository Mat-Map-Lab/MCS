// Component test: CONFIG > Buttons & Switches. A new button gets a ready-made MAVLink command from
// the picker (number and P1-P7 filled in), its ask-first style, and is saved to Rust; deleting it
// drops it from the Actions tab and from the functions watching it.
import { act as reactAct, fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { cond, control, rule, startApp } from "../test/harness";

const settle = () => reactAct(() => new Promise((r) => setTimeout(r, 0)));

describe("CONFIG > Buttons & Switches", () => {
  it("makes a reboot button from the common commands and saves it to Rust", async () => {
    localStorage.clear();
    const app = await startApp();
    const { ButtonsSwitches } = await import("./ButtonsSwitches");
    const { controlsStore } = await import("../logic/engine");
    const { COMMON_COMMANDS } = await import("../logic/commonCommands");
    render(<ButtonsSwitches />);

    fireEvent.click(screen.getByRole("button", { name: "＋ Button" }));
    fireEvent.change(screen.getByDisplayValue("Button 1"), { target: { value: "Reboot FC" } });
    fireEvent.change(screen.getByDisplayValue("＋ Add an action…"), { target: { value: "command" } });
    const picker = document.querySelector("select.logic-common-cmd") as HTMLSelectElement;
    fireEvent.change(picker, { target: { value: String(COMMON_COMMANDS.findIndex((c) => c.label === "Reboot autopilot")) } });
    fireEvent.change(screen.getByDisplayValue(/Click twice/), { target: { value: "hold" } });
    fireEvent.change(screen.getByLabelText("Hold time"), { target: { value: "1.5" } });
    await settle();

    const [c] = controlsStore.get();
    expect(c).toMatchObject({ name: "Reboot FC", type: "button", confirm: "hold", holdMs: 1500, offActions: [] });
    expect(c.actions).toHaveLength(1);
    expect(c.actions[0]).toMatchObject({ kind: "command", params: { command: 246, p1: 1, p2: 0, p7: 0 } });
    const saved = app.commands().filter((x) => x.cmd === "logic_set_controls").slice(-1)[0].args.controls as typeof c[];
    expect(saved[0]).toEqual(c);
    // It is not on the Actions tab yet.
    expect(screen.getByText(/Not on the Actions tab/)).toBeInTheDocument();
  });

  it("a switch can go back when the vehicle refuses (the user's choice); a button has no such option", async () => {
    localStorage.clear();
    await startApp({ logic: { controls: [control("sw", "Lights", "switch"), control("b", "Drop", "button")] } });
    const { ButtonsSwitches } = await import("./ButtonsSwitches");
    const { controlsStore } = await import("../logic/engine");
    render(<ButtonsSwitches />);
    const box = screen.getByRole("checkbox", { name: /Go back if the vehicle refuses/ });
    expect(box).not.toBeChecked();
    expect(screen.getByText(/reverts to off if the flight controller refuses/)).toBeInTheDocument();
    fireEvent.click(box);
    await settle();
    expect(controlsStore.get()[0].revertOnRefusal).toBe(true);
    fireEvent.click(screen.getByText("Drop"));
    expect(screen.queryByRole("checkbox", { name: /Go back/ })).toBeNull();
  });

  it("deleting a control takes it off the Actions tab and out of the functions watching it", async () => {
    localStorage.clear();
    const r = rule({ name: "Watcher", conditions: [cond("ctrl:sw", "is", [true]), cond("armed", "is", [true])], actions: [] });
    await startApp({ logic: { controls: [control("sw", "Lights", "switch")], rules: [r] } });
    const g = await import("../panels/actions/actionsGrid");
    g.setGrid({ ...g.getGrid(), tiles: [{ key: "c", type: "control", control: "sw", x: 0, y: 0, w: 1, h: 1 }] });
    const { ButtonsSwitches } = await import("./ButtonsSwitches");
    const { controlsStore, rulesStore } = await import("../logic/engine");
    render(<ButtonsSwitches />);
    expect(screen.getByText(/Watched by "Watcher"/)).toBeInTheDocument();
    expect(screen.getByText(/The Actions tab: /)).toBeInTheDocument();

    const del = screen.getByRole("button", { name: "Delete" });
    fireEvent.click(del);
    fireEvent.click(del); // "Delete it?"
    await settle();
    expect(controlsStore.get()).toEqual([]);
    expect(rulesStore.get()[0].conditions.map((x) => x.input)).toEqual(["armed"]);
    expect(g.getGrid().tiles.some((t) => t.type === "control")).toBe(false);
  });
});
