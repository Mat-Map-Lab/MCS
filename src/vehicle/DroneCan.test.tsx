// Component test: VEHICLE > DroneCAN connects with the chosen interface, lists the nodes, reads a
// node's parameters and writes the edits (ENABLE last, then saves to flash), takes values from a
// .param file, restarts a node only after confirming, and shows the inspector's fields. Plus the
// helpers (dronecanUtil.ts).
import { act as reactAct, fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import type { CanNode, CanParam, DroneCanState, DroneCanView } from "../core/types";
import { startApp, vehicle } from "../test/harness";
import { fromFile, numberAs, outOfRange, toFile, uptimeText, valueText, writeOrder } from "./dronecanUtil";

const settle = () => reactAct(() => new Promise((r) => setTimeout(r, 0)));

const int = (name: string, value: number, def = value, min: number | null = 0, max: number | null = 255): CanParam =>
  ({ index: 0, name, value: { type: "integer", value }, default: { type: "integer", value: def }, min, max });
const real = (name: string, value: number): CanParam =>
  ({ index: 0, name, value: { type: "real", value }, default: { type: "real", value }, min: null, max: null });
const text = (name: string, value: string): CanParam =>
  ({ index: 0, name, value: { type: "string", value }, default: { type: "empty" }, min: null, max: null });

describe("DroneCAN helpers", () => {
  it("writes ENABLE parameters last", () => {
    expect(writeOrder(["GPS_ENABLE", "B", "A", "LED_ENABLE"])).toEqual(["A", "B", "GPS_ENABLE", "LED_ENABLE"]);
  });
  it("takes a .param file's numbers in each parameter's own type", () => {
    const params = [int("A", 1), real("B", 0.5), { ...int("C", 0), value: { type: "boolean" as const, value: false } }, text("S", "x")];
    const r = fromFile(params, [["A", 1], ["B", 0.25], ["C", 1], ["S", 3], ["NOPE", 1], ["A2", 2]]);
    expect([...r.edits]).toEqual([["B", { type: "real", value: 0.25 }], ["C", { type: "boolean", value: true }]]);
    expect(r.unknown).toEqual(["S", "NOPE", "A2"]);
    expect(r.same).toBe(1);
    expect(numberAs(int("A", 1), 2.6)).toEqual({ type: "integer", value: 3 });
  });
  it("saves numbers only, with the pending edits", () => {
    const pending = new Map([["A", { type: "integer" as const, value: 9 }]]);
    expect(toFile([int("A", 1), text("S", "x"), real("B", 2)], pending)).toEqual([["A", 9], ["B", 2]]);
  });
  it("tells values, ranges and uptimes", () => {
    expect(valueText({ type: "boolean", value: true })).toBe("1 (true)");
    expect(valueText({ type: "real", value: 0.1 + 0.2 })).toBe("0.3");
    expect(outOfRange(int("A", 1), { type: "integer", value: 300 })).toBe(true);
    expect(outOfRange(int("A", 1), { type: "integer", value: 30 })).toBe(false);
    expect(uptimeText(9)).toBe("9s");
    expect(uptimeText(249)).toBe("4m 09s");
    expect(uptimeText(7500)).toBe("2h 05m");
    expect(uptimeText(3 * 86400 + 4 * 3600)).toBe("3d 4h");
  });
});

const node = (id: number, name: string): CanNode => ({
  id, name, health: "ok", mode: "operational", subMode: 0, uptimeSec: 65, vendorCode: 0, online: true,
  hwVersion: "1.0", uniqueId: "00112233", swVersion: "1.7.abc", swCrc: null, updateAvailable: null,
});

function state(nodes: CanNode[]): DroneCanState {
  return {
    connected: true, description: "MAVLink CAN1 (vehicle 1)", error: null, localNode: 127, rxFrames: 10, txFrames: 4, rxErrors: 0,
    nodes, log: [{ node: 10, level: "warning", source: "gps", text: "no fix", at: 1.5 }], paramRead: null, update: null, logFile: null, dna: false,
  };
}

async function open() {
  let connected = false;
  const params: CanParam[] = [int("GPS_ENABLE", 0), int("GPS_TYPE", 1), real("MAG_SCALE", 1.5), text("SERIAL_NAME", "abc")];
  const app = await startApp({
    reply: (cmd, a) => {
      const view = (): DroneCanView => ({ session: connected ? state([node(10, "org.ardupilot.ap_periph")]) : null, kind: connected ? "mavCan1" : null, passthrough: null, filter: null, reconnecting: false, checkUpdates: false });
      if (cmd === "dronecan_state") return view();
      if (cmd === "dronecan_connect") {
        connected = true;
        return view();
      }
      if (cmd === "dronecan_params_read") return params.map((p) => ({ ...p }));
      if (cmd === "dronecan_param_set") {
        const p = params.find((x) => x.name === a.name)!;
        p.value = a.value as CanParam["value"];
        return { ...p };
      }
      if (cmd === "dronecan_param_opcode" || cmd === "dronecan_restart") return null;
      if (cmd === "dronecan_inspector") return connected ? [{ node: 10, typeName: "uavcan.equipment.gnss.Fix2", kind: "message", typeId: 1063, peer: null, count: 5, hz: 5, ageMs: 10 }] : [];
      if (cmd === "dronecan_inspect") return { fields: [{ name: "sats_used", value: "12", number: 12, children: [] }], recent: ["sats_used: 12"] };
      if (cmd === "list_ports") return [];
      if (cmd === "plugin:dialog|open") return "C:/in/node.param";
      if (cmd === "params_load_file") return [["GPS_TYPE", 17], ["NOT_HERE", 1]];
      return undefined;
    },
  });
  await app.sendTelemetry(vehicle({ armed: false }));
  const { DroneCan } = await import("./DroneCan");
  render(<DroneCan />);
  await settle();
  return { app, params };
}

const calls = (app: Awaited<ReturnType<typeof startApp>>, cmd: string) => app.commands().filter((c) => c.cmd === cmd).map((c) => c.args);
const tick = () => reactAct(() => new Promise((r) => setTimeout(r, 300)));

describe("VEHICLE > DroneCAN", () => {
  it("connects over MAVLink CAN1 and lists the nodes", async () => {
    const { app } = await open();
    expect(screen.getByText(/Not connected/)).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Connect" }));
    await settle();
    expect(calls(app, "dronecan_connect")[0]).toMatchObject({ options: { kind: "mavCan1", sysid: 1, localNode: 127, dna: false, log: false } });
    await tick();
    expect(screen.getByText("org.ardupilot.ap_periph")).toBeTruthy();
    expect(screen.getByText("1m 05s")).toBeTruthy();
  });

  it("reads a node's parameters, writes the edits with ENABLE last and saves them", async () => {
    const { app } = await open();
    fireEvent.click(screen.getByRole("button", { name: "Connect" }));
    await settle();
    await tick();
    fireEvent.doubleClick(screen.getByText("org.ardupilot.ap_periph"));
    await settle();
    expect(calls(app, "dronecan_params_read")).toEqual([{ node: 10 }]);
    expect(screen.getByText("GPS_TYPE")).toBeTruthy();
    // Edit two values, ENABLE first.
    const input = (name: string) => screen.getByText(name).closest("tr")!.querySelector("input") as HTMLInputElement;
    for (const [name, v] of [["GPS_ENABLE", "1"], ["GPS_TYPE", "5"]]) {
      fireEvent.focus(input(name));
      fireEvent.change(input(name), { target: { value: v } });
      fireEvent.blur(input(name));
    }
    await settle();
    fireEvent.click(screen.getByRole("button", { name: /Write \(2\)/ }));
    await settle();
    await settle();
    expect(calls(app, "dronecan_param_set").map((c) => c.name)).toEqual(["GPS_TYPE", "GPS_ENABLE"]);
    expect(calls(app, "dronecan_param_opcode")).toEqual([{ node: 10, opcode: "save" }]);
    // The ENABLE change reads them again (new parameters can appear).
    expect(calls(app, "dronecan_params_read").length).toBe(2);
  });

  it("takes values from a .param file as edits", async () => {
    const { app } = await open();
    fireEvent.click(screen.getByRole("button", { name: "Connect" }));
    await settle();
    await tick();
    fireEvent.doubleClick(screen.getByText("org.ardupilot.ap_periph"));
    await settle();
    fireEvent.click(screen.getByRole("button", { name: "Load from file" }));
    await settle();
    await settle();
    expect(screen.getByText("GPS_TYPE").closest("tr")!.className).toContain("pending");
    expect(screen.getByRole("button", { name: /Write \(1\)/ })).toBeTruthy();
    expect(calls(app, "dronecan_param_set")).toEqual([]);
  });

  it("restarts a node only after confirming", async () => {
    const { app } = await open();
    fireEvent.click(screen.getByRole("button", { name: "Connect" }));
    await settle();
    await tick();
    fireEvent.mouseDown(screen.getByText("org.ardupilot.ap_periph"));
    await settle();
    fireEvent.click(screen.getByRole("button", { name: /^Restart/ }));
    await settle();
    expect(calls(app, "dronecan_restart")).toEqual([]);
    fireEvent.click(screen.getByRole("button", { name: /Restart it\?/ }));
    await settle();
    expect(calls(app, "dronecan_restart")).toEqual([{ node: 10 }]);
  });

  it("shows a message's decoded fields in the inspector", async () => {
    await open();
    fireEvent.click(screen.getByRole("button", { name: "Connect" }));
    await settle();
    fireEvent.click(screen.getByRole("tab", { name: "Inspector" }));
    await settle();
    fireEvent.click(screen.getByText("uavcan.equipment.gnss.Fix2"));
    await settle();
    expect(screen.getByText("sats_used")).toBeTruthy();
    expect(screen.getByText("12")).toBeTruthy();
    expect(screen.getByRole("tab", { name: "Filter" })).toBeTruthy();
  });
});
