// Component test: SYSTEM > Settings > "Prevent Windows from sleeping/locking while a vehicle is
// connected" is on by default, tells Rust (set_keep_awake) when changed and at start, and says
// whether it is in force now.
import { act as reactAct, fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { startApp, vehicle } from "../test/harness";

const settle = () => reactAct(() => new Promise((r) => setTimeout(r, 0)));
const box = () => screen.getByRole("checkbox", { name: /Prevent Windows from sleeping\/locking while a vehicle is connected/ });

describe("keep Windows awake", () => {
  it("is on by default and says when it is in force; unticking it tells Rust and is kept", async () => {
    localStorage.clear();
    let app = await startApp();
    const { applyKeepAwake } = await import("../core/keepAwake");
    await applyKeepAwake(); // as at start: the default goes to Rust
    expect(app.commands().filter((c) => c.cmd === "set_keep_awake").map((c) => c.args)).toEqual([{ enabled: true }]);
    const { KeepAwakeSetting } = await import("./KeepAwakeSetting");
    render(<KeepAwakeSetting />);
    expect(box()).toBeChecked();
    expect(screen.getByText("Takes effect when a vehicle connects.")).toBeInTheDocument();
    await app.sendTelemetry(vehicle());
    expect(await screen.findByText(/On now: a vehicle is connected/)).toBeInTheDocument();
    fireEvent.click(box());
    await settle();
    expect(box()).not.toBeChecked();
    expect(app.commands().filter((c) => c.cmd === "set_keep_awake").map((c) => c.args)).toEqual([{ enabled: true }, { enabled: false }]);
    expect(screen.queryByText(/On now/)).toBeNull();

    // The next start sends the saved choice (off).
    app = await startApp();
    const again = await import("../core/keepAwake");
    await again.applyKeepAwake();
    expect(app.commands().filter((c) => c.cmd === "set_keep_awake").map((c) => c.args)).toEqual([{ enabled: false }]);
  });
});
