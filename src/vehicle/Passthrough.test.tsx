// Component test: VEHICLE > Passthrough lists the autopilot's ports, starts with the port, rate and
// timeout chosen, names the COM port to open, finishes, and offers to put back (or keep) what an
// earlier passthrough left. The passthrough itself: mcs-vehicle/tests/passthrough_loopback.rs.
import { act as reactAct, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import type { Param, PassthroughPorts, PassthroughRecord, PassthroughView, VehicleState } from "../core/types";
import { startApp, vehicle } from "../test/harness";

const settle = () => reactAct(() => new Promise((r) => setTimeout(r, 0)));

const IDLE: PassthroughView = { phase: "idle", record: null, readyS: null, waitS: null, timedOut: false, error: null, reboot: null };
const RECORD: PassthroughRecord = {
  version: 1,
  sysid: 1,
  port: 2,
  com: "COM7",
  timeoutS: 60,
  secondUsb: false,
  link: null,
  changes: [{ name: "SERIAL2_BAUD", was: 921, set: 57, ptype: 6 }],
};
const PARAMS = { SERIAL0_PROTOCOL: 2, SERIAL1_PROTOCOL: 5, SERIAL1_BAUD: 230, SERIAL2_PROTOCOL: 2, SERIAL2_BAUD: 921, SERIAL7_PROTOCOL: 22, SERIAL7_BAUD: 115 };

async function open(o: { view?: Partial<PassthroughView>; ports?: Partial<PassthroughPorts>; vehicle?: Partial<VehicleState> } = {}) {
  const now = { view: { ...IDLE, ...o.view } };
  const list: Param[] = Object.entries(PARAMS).map(([name, value]) => ({ name, value, ptype: 4, default: null }));
  const app = await startApp({
    reply: (cmd) => {
      if (cmd === "passthrough_state") return now.view;
      if (cmd === "passthrough_ports") return { main: "COM7", why: null, second: null, ...o.ports };
      if (cmd === "passthrough_start") return (now.view = { ...IDLE, phase: "ready", record: RECORD, readyS: 0 });
      if (cmd === "passthrough_finish") return (now.view = { ...IDLE, phase: "waiting", record: RECORD, waitS: 62 });
      if (cmd === "passthrough_forget") return (now.view = IDLE);
      if (cmd === "params_download") return { params: list, hasDefaults: false, via: "ftp" };
      if (cmd === "param_meta") return { source: "test", params: {} };
      return undefined;
    },
  });
  const v = vehicle({ armed: false, ...o.vehicle });
  await app.sendTelemetry(v);
  const ps = await import("./paramStore");
  await ps.refreshParams({ sysid: v.sysid, compid: v.compid });
  const { Passthrough } = await import("./Passthrough");
  render(<Passthrough />);
  await settle();
  const asked = (cmd: string) => app.commands().filter((c) => c.cmd === cmd);
  return { asked, now };
}

const pick = (label: string, value: string) => fireEvent.change(screen.getByLabelText(label), { target: { value } });

describe("Passthrough page", () => {
  it("ArduPilot before 4.7.4 on the USB port MCS uses: says it will need a restart afterwards", async () => {
    const old = { major: 4, minor: 4, patch: 4, release: "official" as const, git: null };
    await open({ vehicle: { firmwareVersion: old } });
    expect(screen.getByText(/ArduPilot 4\.4\.4 \(before 4\.7\.4\) stops reading its USB port/)).toBeInTheDocument();
    const { deafAfterPassthrough } = await import("./Passthrough");
    expect([
      deafAfterPassthrough({ ...old, minor: 6, patch: 3 }),
      deafAfterPassthrough({ ...old, minor: 7, patch: 3 }),
      deafAfterPassthrough({ ...old, minor: 7, patch: 4, release: "beta" }),
      deafAfterPassthrough({ ...old, minor: 8, patch: 0 }),
      deafAfterPassthrough(null),
    ]).toEqual([true, true, false, false, false]);
  });

  it("starts on the port chosen and says which COM port to open, then finishes", async () => {
    const { asked, now } = await open();
    const ports = [...(screen.getByLabelText("Autopilot port") as HTMLSelectElement).options].map((x) => x.value);
    expect(ports).toEqual(["", "1", "2", "7"]); // not SERIAL0, the USB port itself
    const start = screen.getByRole("button", { name: /Start passthrough/ });
    expect(start).toBeDisabled();
    pick("Autopilot port", "2");
    expect(screen.getByLabelText("Baud rate")).toHaveValue("921"); // the port's own
    pick("Baud rate", "57");
    pick("Timeout", "30");
    fireEvent.click(start);
    expect(asked("passthrough_start")).toHaveLength(0); // asks first
    fireEvent.click(start);
    await settle();
    expect(asked("passthrough_start")[0].args.options).toEqual({ sysid: 1, port: 2, baud: 57, timeoutS: 30, secondUsb: null });
    expect(screen.getByRole("status")).toHaveTextContent("Ready: open COM7 in your program");
    expect(screen.getByText("SERIAL2_BAUD: 921 → 57")).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "Finish" }));
    await settle();
    expect(asked("passthrough_finish")).toHaveLength(1);
    expect(screen.getByRole("status")).toHaveTextContent("62 s");
    expect(screen.getByRole("button", { name: "Finish" })).toBeDisabled();

    // Done: the restart the port's baud rate needs is offered.
    now.view = { ...IDLE, reboot: 1 };
    await waitFor(() => expect(screen.getByText(/Reboot needed/)).toBeInTheDocument(), { timeout: 2000 });
  });

  it("offers the board's second USB port when there is one", async () => {
    const { asked } = await open({ ports: { second: "COM8" } });
    fireEvent.click(screen.getByLabelText(/second USB port \(COM8\)/));
    expect(screen.queryByRole("option", { name: /SERIAL7/ })).not.toBeInTheDocument();
    pick("Autopilot port", "1");
    const start = screen.getByRole("button", { name: /Start passthrough/ });
    fireEvent.click(start);
    fireEvent.click(start);
    await settle();
    expect(asked("passthrough_start")[0].args.options).toMatchObject({ port: 1, baud: 230, secondUsb: 7 });
  });

  it("says why it can't start", async () => {
    await open({ ports: { main: null, why: "Connect MCS to the autopilot with its USB cable" } });
    pick("Autopilot port", "2");
    expect(screen.getByText("Connect MCS to the autopilot with its USB cable")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: /Start passthrough/ })).toBeDisabled();
  });

  it("isn't offered while armed", async () => {
    await open({ vehicle: { armed: true } });
    expect(screen.getByText("Disarm first")).toBeInTheDocument();
  });

  it("puts back what an earlier passthrough left, or keeps it", async () => {
    const { asked } = await open({ view: { phase: "leftover", record: RECORD, error: "COM7: Access is denied." } });
    expect(screen.getByText("COM7: Access is denied.")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Put the settings back" })).toBeEnabled();
    const keep = screen.getByRole("button", { name: /Leave them as they are/ });
    fireEvent.click(keep);
    fireEvent.click(keep);
    await settle();
    expect(asked("passthrough_forget")).toHaveLength(1);
    expect(asked("passthrough_finish")).toHaveLength(0);
    expect(screen.getByRole("button", { name: /Start passthrough/ })).toBeInTheDocument();
  });
});
