// Component test: the MAVLink Inspector polls Rust (mocked) for the message list, asks for the
// fields of the messages the user opens, and hides ground station traffic unless asked.
import { act as reactAct, fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { startApp, type App } from "../../test/harness";
import type { InspectorKey, InspectorMessage, InspectorSnapshot } from "../../core/types";

let app: App;
let Panel: typeof import("./MavlinkInspectorPanel").MavlinkInspectorPanel;

const msg = (sysid: number, compid: number, id: number, name: string, over: Partial<InspectorMessage> = {}): InspectorMessage => ({
  key: { sysid, compid, id },
  name,
  rateHz: 4,
  bytesPerSec: 160,
  count: 10,
  ageMs: 100,
  fields: null,
  ...over,
});

/** What Rust answers: fields only for the keys asked for, as inspector.rs does. */
function snapshot(open: InspectorKey[]): InspectorSnapshot {
  const isOpen = (k: InspectorKey) => open.some((o) => o.sysid === k.sysid && o.compid === k.compid && o.id === k.id);
  const messages = [
    msg(1, 1, 30, "ATTITUDE"),
    msg(1, 1, 148, "AUTOPILOT_VERSION", { rateHz: 0, bytesPerSec: 0, ageMs: 42_000 }),
    msg(255, 190, 0, "HEARTBEAT", { rateHz: 1, bytesPerSec: 21 }),
  ].map((m) => (isOpen(m.key) && m.name === "ATTITUDE" ? { ...m, fields: [{ name: "pitch", value: "0.04436675" }, { name: "roll", value: "0.0323" }] } : m));
  return {
    components: [
      { sysid: 1, compid: 1, component: "AUTOPILOT1", mavType: "FIXED_WING", gcs: false, ours: false },
      { sysid: 255, compid: 190, component: "MISSIONPLANNER", mavType: "GCS", gcs: true, ours: true },
    ],
    messages,
  };
}

beforeEach(async () => {
  vi.useFakeTimers();
  localStorage.clear();
  app = await startApp({ reply: (cmd, args) => (cmd === "mavlink_inspector" ? snapshot(args.open as InspectorKey[]) : undefined) });
  Panel = (await import("./MavlinkInspectorPanel")).MavlinkInspectorPanel;
});

const settle = (ms = 0) => reactAct(() => vi.advanceTimersByTimeAsync(ms));

describe("MAVLink Inspector panel", () => {
  it("lists message types with rates; stale ones show their age", async () => {
    render(<Panel />);
    await settle();
    expect(screen.getByText("System 1 · AUTOPILOT1 (comp 1) · FIXED_WING")).toBeInTheDocument();
    expect(screen.getByText("ATTITUDE").closest(".inspector-msg")).toHaveTextContent("#304.0160 B/s");
    expect(screen.getByText("AUTOPILOT_VERSION").closest(".inspector-msg")).toHaveTextContent("42 s ago");
    expect(screen.getByText("AUTOPILOT_VERSION").closest(".inspector-msg")).toHaveClass("stale");
  });

  it("asks Rust for the fields of an opened message and shows them", async () => {
    render(<Panel />);
    await settle();
    expect(screen.queryByText("pitch")).toBeNull();
    fireEvent.click(screen.getByText("ATTITUDE"));
    await settle(300);
    const asks = app.calls.filter((c) => c.cmd === "mavlink_inspector");
    const asked = asks[asks.length - 1];
    expect(asked.args.open).toEqual([{ sysid: 1, compid: 1, id: 30 }]);
    expect(screen.getByText("pitch").closest(".inspector-field")).toHaveTextContent("0.04436675");
    fireEvent.click(screen.getByText("ATTITUDE"));
    expect(screen.queryByText("pitch")).toBeNull();
  });

  it("hides ground station traffic until asked; filters by name", async () => {
    render(<Panel />);
    await settle();
    expect(screen.queryByText("MCS (sent)")).toBeNull();
    fireEvent.click(screen.getByLabelText(/GCS traffic/));
    expect(screen.getByText("MCS (sent)")).toBeInTheDocument();
    fireEvent.change(screen.getByPlaceholderText(/Filter/), { target: { value: "att" } });
    expect(screen.getByText("ATTITUDE")).toBeInTheDocument();
    expect(screen.queryByText("AUTOPILOT_VERSION")).toBeNull();
    expect(screen.queryByText("MCS (sent)")).toBeNull();
  });

  it("says what to do with no link", async () => {
    app = await startApp({ reply: (cmd) => (cmd === "mavlink_inspector" ? { components: [], messages: [] } : undefined) });
    Panel = (await import("./MavlinkInspectorPanel")).MavlinkInspectorPanel;
    render(<Panel />);
    await settle();
    expect(screen.getByText(/No MAVLink messages yet/)).toBeInTheDocument();
  });
});
