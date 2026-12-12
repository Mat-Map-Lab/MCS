// Component test: SYSTEM > GCS Relay saves its endpoints, sends them to Rust (relay_configure) at
// start and on each change, asks before giving a ground station control, and lists who is
// connected (a secondary with MCS's system id is flagged; a server's can be disconnected).
import { act as reactAct, fireEvent, render, screen, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import type { RelayConfig, RelayStatus } from "../core/types";
import { startApp } from "../test/harness";

const settle = () => reactAct(() => new Promise((r) => setTimeout(r, 0)));

describe("GCS relay page", () => {
  it("adds an endpoint, asks before full control, and is applied again at start", async () => {
    localStorage.clear();
    let app = await startApp({ reply: (cmd) => (cmd === "relay_status" ? { endpoints: [] } : cmd === "list_ports" ? [] : undefined) });
    const configs = () => app.commands().filter((c) => c.cmd === "relay_configure").map((c) => c.args.config as RelayConfig);
    const { GcsRelay } = await import("./GcsRelay");
    render(<GcsRelay />);

    fireEvent.click(screen.getByRole("checkbox", { name: /Share the vehicle link with other ground stations/ }));
    fireEvent.click(screen.getByRole("button", { name: "+ UDP server" }));
    await settle();
    const last = configs().at(-1)!;
    expect(last.enabled).toBe(true);
    expect(last.endpoints).toHaveLength(1);
    const ep = last.endpoints[0];
    expect(ep).toMatchObject({ enabled: true, access: "monitor", answerReads: true, allowedIps: [], transport: { kind: "udpServer", port: 14552, localOnly: false } });

    // Full control takes a second click (LAYOUT > Confirmations, "relayControl").
    const card = screen.getByRole("region", { name: /UDP server, port 14552/ });
    const full = within(card).getByRole("button", { name: /Full control/ });
    fireEvent.click(full);
    await settle();
    expect(configs().at(-1)!.endpoints[0].access).toBe("monitor");
    fireEvent.click(within(card).getByRole("button", { name: /Allow control\?/ }));
    await settle();
    expect(configs().at(-1)!.endpoints[0].access).toBe("control");
    // Back to monitor: at once.
    fireEvent.click(within(card).getByRole("button", { name: "Monitor only" }));
    await settle();
    expect(configs().at(-1)!.endpoints[0].access).toBe("monitor");

    // A port typed in; a bad one is refused and put back.
    const port = within(card).getByRole("textbox", { name: "Port" });
    fireEvent.change(port, { target: { value: "99999" } });
    fireEvent.blur(port);
    expect(port).toHaveValue("14552");
    fireEvent.change(port, { target: { value: "14600" } });
    fireEvent.keyDown(port, { key: "Enter" });
    await settle();
    expect(configs().at(-1)!.endpoints[0].transport).toMatchObject({ port: 14600 });

    // The next start opens the saved endpoints.
    app = await startApp();
    const { applyRelay } = await import("../core/relay");
    await applyRelay();
    expect(configs()).toHaveLength(1);
    expect(configs()[0].endpoints[0].transport).toMatchObject({ kind: "udpServer", port: 14600 });
  });

  it("sends nothing at start while the relay is off", async () => {
    localStorage.clear();
    const app = await startApp();
    const { applyRelay } = await import("../core/relay");
    await applyRelay();
    expect(app.commands().filter((c) => c.cmd === "relay_configure")).toEqual([]);
  });

  it("lists the connected ground stations, flags MCS's system id, and disconnects one", async () => {
    localStorage.clear();
    const config: RelayConfig = {
      enabled: true,
      endpoints: [{ id: "e1", enabled: true, access: "control", answerReads: true, allowedIps: [], transport: { kind: "tcpServer", port: 14552, localOnly: false } }],
    };
    const status: RelayStatus = {
      endpoints: [
        {
          id: "e1",
          running: true,
          error: null,
          localPort: 14552,
          clients: [{ id: 7, address: "192.168.1.20:50000", sysid: 255, compid: 190, sameSysidAsMcs: true, heardMsAgo: 300, toVehicle: 12, blocked: 0, answered: 3 }],
        },
      ],
    };
    const app = await startApp({ reply: (cmd) => (cmd === "relay_status" ? status : cmd === "list_ports" ? [] : undefined) });
    const { setSetting } = await import("../core/settings");
    setSetting("relay.config.v1", config);
    const { GcsRelay } = await import("./GcsRelay");
    render(<GcsRelay />);
    expect(await screen.findByText("192.168.1.20:50000")).toBeInTheDocument();
    expect(screen.getByText(/same as MCS/)).toBeInTheDocument();
    expect(screen.getByText("Open")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Disconnect" }));
    await settle();
    expect(app.commands().filter((c) => c.cmd === "relay_kick").map((c) => c.args)).toEqual([{ endpoint: "e1", client: 7 }]);
  });
});
