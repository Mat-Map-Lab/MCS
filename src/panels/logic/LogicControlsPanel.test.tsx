// Component test (React Testing Library): the Logic Controls tab drives the real engine, which
// sends through the mocked Tauri backend.
import { act as reactAct, fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { act, cond, rule, startApp, vehicle, type App } from "../../test/harness";

let app: App;
let Panel: typeof import("./LogicControlsPanel").LogicControlsPanel;

beforeEach(async () => {
  vi.useFakeTimers();
  app = await startApp();
  // Import after startApp so the panel uses the same (fresh) engine instance.
  Panel = (await import("./LogicControlsPanel")).LogicControlsPanel;
});

const settle = (ms = 300) => reactAct(() => vi.advanceTimersByTimeAsync(ms));

describe("Logic Controls panel", () => {
  it("shows a hint when there are no buttons or switches", () => {
    render(<Panel />);
    expect(screen.getByText("No buttons or switches yet.")).toBeInTheDocument();
  });

  it("pressing a button runs its function: the command goes to the vehicle and the light comes on", async () => {
    app.engine.saveControls([{ id: "drop", name: "Drop payload", type: "button" }]);
    app.engine.saveRules([
      rule({ name: "Release", conditions: [cond("ctrl:drop", "is", [true])], actions: [act("setServo", { servo: 9, pwm: 1900 })] }),
    ]);
    await app.sendTelemetry(vehicle());
    render(<Panel />);
    fireEvent.click(screen.getByRole("button", { name: /Drop payload/ }));
    await settle(50);
    expect(screen.getByTitle("Active now")).toHaveTextContent("Release");
    await settle();
    expect(app.commands().filter((c) => c.cmd === "send_command")).toEqual([
      { cmd: "send_command", args: { sysid: 1, command: 183, params: [9, 1900, 0, 0, 0, 0, 0] } },
    ]);
    await settle(500); // the button lets go after 400 ms
    expect(screen.getByTitle("Not active")).toHaveTextContent("Release");
  });

  it("a switch toggles ON / OFF and its function follows it", async () => {
    app.engine.saveControls([{ id: "lights", name: "Lights", type: "switch" }]);
    app.engine.saveRules([rule({ name: "Nav lights", conditions: [cond("ctrl:lights", "is", [true])], actions: [] })]);
    await app.sendTelemetry(vehicle());
    render(<Panel />);
    const sw = screen.getByRole("button", { name: /Lights/ });
    expect(sw).toHaveTextContent("OFF");
    fireEvent.click(sw);
    await settle();
    expect(sw).toHaveTextContent("ON");
    expect(screen.getByTitle("Active now")).toHaveTextContent("Nav lights");
    fireEvent.click(sw);
    await settle();
    expect(sw).toHaveTextContent("OFF");
    expect(screen.getByTitle("Not active")).toBeInTheDocument();
  });

  it("disabled functions get no light", async () => {
    app.engine.saveRules([rule({ name: "Off one", enabled: false, conditions: [cond("armed", "is", [true])], actions: [] })]);
    render(<Panel />);
    expect(screen.queryByText("Off one")).toBeNull();
  });
});
