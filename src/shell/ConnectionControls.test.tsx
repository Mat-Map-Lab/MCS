// Component test: a serial link that dropped shows RECONNECTING until its port is back; clicking it
// stops the wait. The setting is on by default and reaches Rust at start and when changed.
import { act, fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { startApp } from "../test/harness";

const settle = () => act(() => new Promise((r) => setTimeout(r, 0)));

describe("reconnecting after a serial link drops", () => {
  it("shows the wait, keeps the port fields locked, and a click stops it", async () => {
    localStorage.clear();
    const app = await startApp({ connected: true, reply: (cmd) => (cmd === "list_ports" ? [] : undefined) });
    const { ConnectionControls } = await import("./ConnectionControls");
    render(<ConnectionControls />);
    await settle();
    const status = { link: 2, connected: false, description: "COM9 @ 115200", error: "gone", playback: false, reconnecting: true };
    await act(() => app.emit("link-status", status));
    const button = screen.getByRole("button", { name: /RECONNECTING/ });
    expect(screen.queryByRole("button", { name: /^⇄/ })).toBeNull();
    expect(screen.getByTitle(/Protocol/)).toBeDisabled();
    expect(app.telemetry.messagesStore.get()[0].text).toMatch(/Link lost \(COM9 @ 115200\): gone\. Reconnecting/);
    fireEvent.click(button);
    await settle();
    expect(app.commands().map((c) => c.cmd)).toContain("stop_reconnecting");
    expect(app.commands().map((c) => c.cmd)).not.toContain("disconnect");
    await act(() => app.emit("link-status", { ...status, error: null, reconnecting: false }));
    expect(screen.getByRole("button", { name: /CONNECT/ })).toBeEnabled();
    expect(screen.queryByRole("button", { name: /RECONNECTING/ })).toBeNull();
  });

  it("is on by default; unticking it in SYSTEM > Settings tells Rust and is kept", async () => {
    localStorage.clear();
    const app = await startApp();
    const { applyAutoReconnect } = await import("../core/autoReconnect");
    const { AutoReconnectSetting } = await import("../system/AutoReconnectSetting");
    await applyAutoReconnect();
    render(<AutoReconnectSetting />);
    fireEvent.click(screen.getByRole("checkbox", { name: /Reconnect automatically/ }));
    await settle();
    expect(screen.getByRole("checkbox")).not.toBeChecked();
    await applyAutoReconnect();
    expect(app.commands().filter((c) => c.cmd === "set_auto_reconnect").map((c) => c.args.enabled)).toEqual([true, false, false]);
  });
});
