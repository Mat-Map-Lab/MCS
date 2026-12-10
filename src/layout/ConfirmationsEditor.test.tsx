// Component test: LAYOUT > Confirmations lists the user's own buttons / switches after MCS's, and
// changing one there (style, hold time, Default) changes the button itself, saved to Rust. The
// Actions tab page lists only the ones on the Actions tab.
import { act as reactAct, fireEvent, render, screen, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { control, startApp, vehicle } from "../test/harness";

const settle = () => reactAct(() => new Promise((r) => setTimeout(r, 0)));
/** The row names in a group (the "Try it" sample shows the name too). */
const names = (group: HTMLElement) => [...group.querySelectorAll(".confirm-row-label")].map((l) => l.firstChild?.textContent);
const relay = { id: "a", kind: "setRelay" as const, when: "start" as const, params: { relay: 0, state: "on" } };

describe("LAYOUT > Confirmations: your buttons and switches", () => {
  it("are listed at the end; style and hold time go to the button", async () => {
    localStorage.clear();
    const app = await startApp({ logic: { controls: [control("rb", "Reboot", "button", { actions: [relay] }), control("note", "Note", "switch")] } });
    const { ConfirmationsEditor } = await import("./ConfirmationsEditor");
    const { controlsStore } = await import("../logic/engine");
    render(<ConfirmationsEditor />);

    const group = screen.getByText("Your buttons & switches").closest(".confirm-group") as HTMLElement;
    expect(names(group)).toEqual(["Reboot", "Note (switch)"]);
    const row = group.querySelectorAll(".confirm-row")[0] as HTMLElement;
    expect(within(group).getByText("Sends nothing to the vehicle yet, so it doesn't ask")).toBeInTheDocument();

    fireEvent.change(within(row).getByLabelText("Confirmation"), { target: { value: "hold" } });
    fireEvent.change(within(row).getByLabelText("Hold time"), { target: { value: "5" } });
    await settle();
    expect(controlsStore.get()[0]).toMatchObject({ confirm: "hold", holdMs: 5000 });
    const saved = app.commands().filter((c) => c.cmd === "logic_set_controls").slice(-1)[0].args.controls as { confirm: string; holdMs: number }[];
    expect([saved[0].confirm, saved[0].holdMs]).toEqual(["hold", 5000]);

    fireEvent.click(within(row).getByRole("button", { name: "Default" }));
    await settle();
    expect(controlsStore.get()[0]).toMatchObject({ confirm: "double", holdMs: 3000 });

    // "All to defaults" is for MCS's own buttons: yours keep their style.
    fireEvent.change(within(row).getByLabelText("Confirmation"), { target: { value: "none" } });
    fireEvent.click(screen.getByRole("button", { name: "All to defaults" }));
    await settle();
    expect(controlsStore.get()[0].confirm).toBe("none");
  });

  it("Allow while armed: unchecked, the button works only while disarmed; saved with yours", async () => {
    localStorage.clear();
    const app = await startApp({ logic: { controls: [control("rb", "Reboot", "button", { actions: [relay] })] } });
    const { ConfirmationsEditor } = await import("./ConfirmationsEditor");
    const { ConfirmButton } = await import("../shell/ConfirmButton");
    const { controlsStore } = await import("../logic/engine");
    let ran = 0;
    render(
      <>
        <ConfirmationsEditor />
        <ConfirmButton label="RTL now" confirmId="rtl" onConfirm={() => ran++} />
      </>,
    );
    const rowOf = (label: string) => screen.getAllByText(label, { selector: ".confirm-row-label" })[0].closest(".confirm-row") as HTMLElement;
    // Not offered for Arm and Disarm.
    expect(within(rowOf("Arm")).queryByLabelText("Allow while armed")).toBeNull();
    expect(within(rowOf("Disarm")).queryByLabelText("Allow while armed")).toBeNull();

    // Checked by default: works while armed.
    expect(within(rowOf("RTL mode button")).getByLabelText("Allow while armed")).toBeChecked();
    fireEvent.click(within(rowOf("RTL mode button")).getByLabelText("Allow while armed"));
    const rtl = screen.getByRole("button", { name: "RTL now" });
    await reactAct(() => app.sendTelemetry(vehicle({ armed: true })));
    expect(rtl).toBeDisabled();
    await reactAct(() => app.sendTelemetry(vehicle({ armed: false })));
    expect(rtl).toBeEnabled();
    fireEvent.click(rtl);
    // Armed between the first and the second click: it doesn't run.
    await reactAct(() => app.sendTelemetry(vehicle({ armed: true })));
    fireEvent.click(rtl);
    expect(ran).toBe(0);
    await reactAct(() => app.sendTelemetry(vehicle({ armed: false })));
    fireEvent.click(rtl);
    fireEvent.click(rtl);
    expect(ran).toBe(1);

    // "Default" clears it.
    fireEvent.click(within(rowOf("RTL mode button")).getByRole("button", { name: "Default" }));
    expect(within(rowOf("RTL mode button")).getByLabelText("Allow while armed")).toBeChecked();

    // Your own button: saved with it.
    const group = screen.getByText("Your buttons & switches").closest(".confirm-group") as HTMLElement;
    fireEvent.click(within(group).getByLabelText("Allow while armed"));
    await settle();
    expect(controlsStore.get()[0].allowArmed).toBe(false);
  });

  it("DISCONNECT asks while armed; Ask only while armed unchecked, always; never for a played log", async () => {
    for (const playback of [false, true]) {
      localStorage.clear();
      const app = await startApp({ playback, reply: (cmd) => (cmd === "list_ports" ? [] : undefined) });
      const { ConfirmationsEditor } = await import("./ConfirmationsEditor");
      const { ConnectionControls } = await import("../shell/ConnectionControls");
      const { unmount, container } = render(<><ConnectionControls /><ConfirmationsEditor /></>);
      const button = () => container.querySelector(".conn-button") as HTMLElement;
      const sent = () => app.commands().filter((c) => c.cmd === "disconnect").length;
      const click = async () => {
        fireEvent.click(button());
        await settle();
      };
      await settle();

      await reactAct(() => app.sendTelemetry(vehicle({ armed: true })));
      await click();
      if (playback) {
        expect(sent()).toBe(1);
        unmount();
        continue;
      }
      expect(sent()).toBe(0);
      expect(button()).toHaveClass("confirm");
      await click();
      expect(sent()).toBe(1);

      // Disarmed: the first click.
      await reactAct(() => app.sendTelemetry(vehicle({ armed: false })));
      await click();
      expect(sent()).toBe(2);

      // Disarms while asking: it stops asking.
      await reactAct(() => app.sendTelemetry(vehicle({ armed: true })));
      await click();
      await reactAct(() => app.sendTelemetry(vehicle({ armed: false })));
      expect(button()).not.toHaveClass("confirm");
      expect(sent()).toBe(2);

      const row = screen.getByText("DISCONNECT (top bar)").closest(".confirm-row") as HTMLElement;
      expect(within(row).queryByLabelText("Allow while armed")).toBeNull();
      expect(within(row).getByLabelText("Ask only while armed")).toBeChecked();
      expect(screen.getAllByLabelText("Ask only while armed")).toHaveLength(1);
      fireEvent.click(within(row).getByLabelText("Ask only while armed"));
      await click();
      expect(sent()).toBe(2);
      await click();
      expect(sent()).toBe(3);
      fireEvent.click(within(row).getByRole("button", { name: "Default" }));
      expect(within(row).getByLabelText("Ask only while armed")).toBeChecked();
      unmount();
    }
  });

  it("the Actions tab page lists only the ones on the Actions tab", async () => {
    localStorage.clear();
    await startApp({ logic: { controls: [control("on", "On the tab", "button"), control("off", "Elsewhere", "button")] } });
    const g = await import("../panels/actions/actionsGrid");
    const { ConfirmTable } = await import("./ConfirmationsEditor");
    render(<ConfirmTable where="Actions tab" />);
    expect(screen.queryByText("Your buttons & switches")).toBeNull();
    reactAct(() => g.setGrid({ cols: 1, rows: 1, locked: false, tiles: [{ key: "c", type: "control", control: "on", x: 0, y: 0, w: 1, h: 1 }] }));
    const group = screen.getByText("Your buttons & switches").closest(".confirm-group") as HTMLElement;
    expect(names(group)).toEqual(["On the tab"]);
  });
});
