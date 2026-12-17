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
    const configs = () =>
      app
        .commands()
        .filter((c) => c.cmd === "relay_configure")
        .map((c) => c.args.config as RelayConfig);
    const { GcsRelay } = await import("./GcsRelay");
    render(<GcsRelay />);

    fireEvent.click(screen.getByRole("checkbox", { name: /Share the vehicle link with other ground stations/ }));
    fireEvent.click(screen.getByRole("button", { name: "+ UDP server" }));
    await settle();
    const last = configs().at(-1)!;
    expect(last.enabled).toBe(true);
    expect(last.endpoints).toHaveLength(1);
    const ep = last.endpoints[0];
    expect(ep).toMatchObject({
      enabled: true,
      access: "monitor",
      answerReads: true,
      allowedIps: [],
      transport: { kind: "udpServer", port: 14552, localOnly: false },
    });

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

  it("sends changes to Rust one at a time, in order, and goes back to what runs when one is refused", async () => {
    localStorage.clear();
    const pending: Array<{ config: RelayConfig; done: (ok: boolean) => void }> = [];
    const app = await startApp({
      reply: (cmd, args) =>
        cmd === "relay_configure"
          ? new Promise((resolve, reject) =>
              pending.push({ config: args.config as RelayConfig, done: (ok) => (ok ? resolve({ endpoints: [] }) : reject("port 14552 is in use")) }),
            )
          : undefined,
    });
    const { setRelay, RELAY_KEY } = await import("../core/relay");
    const { getSetting } = await import("../core/settings");
    const a: RelayConfig = { enabled: true, endpoints: [] };
    const b: RelayConfig = { enabled: false, endpoints: [] };
    const c: RelayConfig = {
      enabled: true,
      endpoints: [
        { id: "x", enabled: true, access: "monitor", answerReads: true, allowedIps: [], transport: { kind: "udpServer", port: 14552, localOnly: false } },
      ],
    };
    const first = setRelay(a);
    const second = setRelay(b);
    await settle();
    // The second waits for the first.
    expect(pending.map((p) => p.config)).toEqual([a]);
    pending[0].done(true);
    await first;
    await settle();
    expect(pending.map((p) => p.config)).toEqual([a, b]);
    pending[1].done(true);
    await second;

    // Refused: the saved setting is the last one Rust took.
    const third = setRelay(c);
    expect(getSetting(RELAY_KEY, a)).toEqual(c);
    await settle();
    pending[2].done(false);
    await expect(third).rejects.toBe("port 14552 is in use");
    expect(getSetting(RELAY_KEY, a)).toEqual(b);
    expect(app.commands().filter((x) => x.cmd === "relay_configure")).toHaveLength(3);
  });

  it("keeps an allowed address that isn't one out of the settings, and can still be turned off", async () => {
    localStorage.clear();
    const app = await startApp({
      reply: (cmd) => (cmd === "relay_status" ? { endpoints: [] } : cmd === "list_ports" ? [] : cmd === "relay_configure" ? { endpoints: [] } : undefined),
    });
    const configs = () =>
      app
        .commands()
        .filter((c) => c.cmd === "relay_configure")
        .map((c) => c.args.config as RelayConfig);
    const { GcsRelay } = await import("./GcsRelay");
    render(<GcsRelay />);
    fireEvent.click(screen.getByRole("checkbox", { name: /Share the vehicle link with other ground stations/ }));
    fireEvent.click(screen.getByRole("button", { name: "+ TCP server" }));
    await settle();
    const sent = configs().length;

    const ips = screen.getByRole("textbox", { name: "Allowed addresses" });
    fireEvent.change(ips, { target: { value: "192.168.1.20, 192.168.1" } });
    fireEvent.keyDown(ips, { key: "Enter" });
    await settle();
    expect(configs()).toHaveLength(sent);
    expect(screen.getByText("192.168.1 is not an IP address")).toBeInTheDocument();
    expect(ips).toHaveValue("");

    fireEvent.change(ips, { target: { value: "192.168.1.20 fe80::1" } });
    fireEvent.keyDown(ips, { key: "Enter" });
    await settle();
    expect(configs().at(-1)!.endpoints[0].allowedIps).toEqual(["192.168.1.20", "fe80::1"]);
    expect(screen.queryByText(/is not an IP address/)).toBeNull();

    fireEvent.click(screen.getByRole("checkbox", { name: /Share the vehicle link with other ground stations/ }));
    await settle();
    expect(configs().at(-1)!.enabled).toBe(false);
  });

  it("tells how to reach a server open to this PC only", async () => {
    const { howToConnect } = await import("../core/relay");
    expect(howToConnect({ kind: "tcpServer", port: 14560, localOnly: true })).toMatch(/On this PC, connect by TCP to 127\.0\.0\.1, port 14560/);
    expect(howToConnect({ kind: "udpServer", port: 14552, localOnly: false })).toMatch(/On the other PC/);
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
      endpoints: [
        { id: "e1", enabled: true, access: "control", answerReads: true, allowedIps: [], transport: { kind: "tcpServer", port: 14552, localOnly: false } },
      ],
    };
    const status: RelayStatus = {
      endpoints: [
        {
          id: "e1",
          running: true,
          error: null,
          localPort: 14552,
          pairingCode: null,
          clients: [
            { id: 7, address: "192.168.1.20:50000", sysid: 255, compid: 190, sameSysidAsMcs: true, heardMsAgo: 300, toVehicle: 12, blocked: 0, answered: 3 },
          ],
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
    expect(
      app
        .commands()
        .filter((c) => c.cmd === "relay_kick")
        .map((c) => c.args),
    ).toEqual([{ endpoint: "e1", client: 7 }]);
  });

  it("adds a web browser endpoint: the same access, addresses and disconnect, with its pairing code", async () => {
    localStorage.clear();
    let status: RelayStatus = { endpoints: [] };
    const app = await startApp({ reply: (cmd) => (cmd === "relay_status" ? status : cmd === "list_ports" ? [] : undefined) });
    const configs = () =>
      app
        .commands()
        .filter((c) => c.cmd === "relay_configure")
        .map((c) => c.args.config as RelayConfig);
    const { GcsRelay } = await import("./GcsRelay");
    render(<GcsRelay />);
    fireEvent.click(screen.getByRole("checkbox", { name: /Share the vehicle link/ }));
    fireEvent.click(screen.getByRole("button", { name: "+ TCP server" }));
    fireEvent.click(screen.getByRole("button", { name: "+ Web browser" }));
    await settle();
    const web = configs().at(-1)!.endpoints[1];
    // Its own first port (web and TCP servers share TCP's ports), monitor first, nothing to answer,
    // this PC only (plain HTTP).
    expect(web).toMatchObject({
      enabled: true,
      access: "monitor",
      answerReads: false,
      allowedIps: [],
      transport: { kind: "web", port: 14600, localOnly: true },
    });

    let card = screen.getByRole("region", { name: /Web browser, port 14600/ });
    expect(within(card).queryByRole("checkbox", { name: /Answer their parameter and mission reads/ })).toBeNull();
    expect(within(card).getByRole("textbox", { name: "Allowed addresses" })).toBeInTheDocument();
    expect(within(card).getByText(/In a browser on this PC, open http:\/\/127\.0\.0\.1:14600\//)).toBeInTheDocument();
    // Opened to the network: said to be unencrypted.
    fireEvent.click(within(card).getByRole("checkbox", { name: /This PC only/ }));
    await settle();
    card = screen.getByRole("region", { name: /Web browser, port 14600/ });
    expect(within(card).getByText(/open http:\/\/<this PC's address>:14600\/ and enter the pairing code.*Not encrypted/)).toBeInTheDocument();
    fireEvent.click(within(card).getByRole("button", { name: /Full control/ }));
    fireEvent.click(within(card).getByRole("button", { name: /Allow control\?/ }));
    await settle();
    expect(configs().at(-1)!.endpoints[1].access).toBe("control");

    status = {
      endpoints: [
        {
          id: web.id,
          running: true,
          error: null,
          localPort: 14600,
          pairingCode: "123456",
          clients: [
            { id: 9, address: "192.168.1.30:51000", sysid: null, compid: null, sameSysidAsMcs: false, heardMsAgo: 100, toVehicle: 4, blocked: 1, answered: 0 },
          ],
        },
      ],
    };
    expect(await within(card).findByText("123 456", {}, { timeout: 3000 })).toBeInTheDocument();
    const row = within(card).getByText("192.168.1.30:51000").closest("tr")!;
    expect(within(card).getByRole("columnheader", { name: "Browser" })).toBeInTheDocument();
    fireEvent.click(within(row).getByRole("button", { name: "Disconnect" }));
    await settle();
    expect(
      app
        .commands()
        .filter((c) => c.cmd === "relay_kick")
        .map((c) => c.args),
    ).toEqual([{ endpoint: web.id, client: 9 }]);
  });
});
