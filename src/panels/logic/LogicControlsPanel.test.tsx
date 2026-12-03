// Component test (React Testing Library): the Logic Controls tab sends presses and switches to
// the Rust engine (mocked Tauri backend) and shows what it reports back.
import { act as reactAct, fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { cond, logicState, rule, startApp, type App } from "../../test/harness";

let app: App;
let Panel: typeof import("./LogicControlsPanel").LogicControlsPanel;

beforeEach(async () => {
  vi.useFakeTimers();
  app = await startApp();
  // Import after startApp so the panel uses the same (fresh) engine instance.
  Panel = (await import("./LogicControlsPanel")).LogicControlsPanel;
});

const settle = (ms = 0) => reactAct(() => vi.advanceTimersByTimeAsync(ms));
const tell = (state: Parameters<typeof logicState>[0]) => reactAct(() => app.sendLogic({ type: "state", ...logicState(state) }));

describe("Logic Controls panel", () => {
  it("shows a hint when there are no buttons or switches", () => {
    render(<Panel />);
    expect(screen.getByText("No buttons or switches yet.")).toBeInTheDocument();
  });

  it("a button press goes to Rust; the light follows what Rust reports", async () => {
    const r = rule({ name: "Release", conditions: [cond("ctrl:drop", "is", [true])], actions: [] });
    app = await startApp({ logic: { controls: [{ id: "drop", name: "Drop payload", type: "button" }], rules: [r] } });
    Panel = (await import("./LogicControlsPanel")).LogicControlsPanel;
    render(<Panel />);
    fireEvent.click(screen.getByRole("button", { name: /Drop payload/ }));
    await settle();
    expect(app.commands()).toEqual([{ cmd: "logic_press", args: { id: "drop" } }]);
    expect(screen.getByTitle("Not active")).toHaveTextContent("Release");
    await tell({ active: { [r.id]: true }, pressed: ["drop"] });
    expect(screen.getByTitle("Active now")).toHaveTextContent("Release");
    await tell({ active: { [r.id]: false } });
    expect(screen.getByTitle("Not active")).toHaveTextContent("Release");
  });

  it("a switch shows ON at once and goes to Rust", async () => {
    app = await startApp({ logic: { controls: [{ id: "lights", name: "Lights", type: "switch" }] } });
    Panel = (await import("./LogicControlsPanel")).LogicControlsPanel;
    render(<Panel />);
    const sw = screen.getByRole("button", { name: /Lights/ });
    expect(sw).toHaveTextContent("OFF");
    fireEvent.click(sw);
    await settle();
    expect(sw).toHaveTextContent("ON");
    expect(app.commands()).toEqual([{ cmd: "logic_set_switch", args: { id: "lights", state: "toggle" } }]);
    await tell({ switches: { lights: false } }); // e.g. a function turned it off
    expect(sw).toHaveTextContent("OFF");
  });

  it("disabled functions get no light", async () => {
    app = await startApp({ logic: { rules: [rule({ name: "Off one", enabled: false, conditions: [cond("armed", "is", [true])], actions: [] })] } });
    Panel = (await import("./LogicControlsPanel")).LogicControlsPanel;
    render(<Panel />);
    expect(screen.queryByText("Off one")).toBeNull();
  });
});
