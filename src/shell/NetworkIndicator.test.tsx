// Component test: the network status in the top bar (RFC #148) shows and changes Rust's state, the
// question asked for a group set to Ask first, outside links while offline, and the hand-over of
// the old UI settings to Rust.
import { act as reactAct, fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import type { NetStatus, NetworkState } from "../core/types";
import { startApp } from "../test/harness";

const settle = () => reactAct(() => new Promise((r) => setTimeout(r, 0)));

async function open(over: Partial<NetStatus> = {}, saveFails = false) {
  const status: NetStatus = { state: "online", locked: false, noConnection: false, metered: false, policy: [], ...over };
  const app = await startApp({
    reply: (cmd, args) => {
      if (cmd === "net_status") return { ...status };
      if (cmd === "net_pending_asks") return [];
      if (cmd === "net_set_state") {
        if (status.locked) throw "the network is set by your organization's policy";
        status.state = args.network as NetworkState;
        // In force but not saved: Rust reports the error after applying it.
        if (saveFails) throw "in force until MCS closes, but not saved (disk full)";
        return { ...status };
      }
      if (cmd === "net_overview") return { status: { ...status }, groups: [], mirrorHosts: [], proxy: null, proxySource: "none" };
      if (cmd === "net_answer") return null;
      if (cmd === "set_commercial_tiles") return { commercialDownloads: args.enabled === true, lockedOff: false };
      return undefined;
    },
  });
  const network = await import("../core/network");
  network.startNetwork();
  const { NetworkIndicator, NetworkAsk } = await import("./NetworkIndicator");
  render(
    <>
      <NetworkIndicator />
      <NetworkAsk />
    </>,
  );
  await settle();
  return { app, network, status };
}

const indicator = () => screen.getByRole("button", { name: /^(Network|Requests are failing)/ });

describe("the network status", () => {
  it("shows Rust's state and changes it from its menu", async () => {
    const { app, network } = await open();
    expect(indicator()).toHaveTextContent("Online");
    fireEvent.click(indicator());
    fireEvent.click(screen.getByRole("radio", { name: /Offline/ }));
    await settle();
    expect(app.commands().find((c) => c.cmd === "net_set_state")?.args).toEqual({ network: "off" });
    expect(indicator()).toHaveTextContent("Offline");
    expect(network.linksBlocked()).toBe(true);
  });

  it("tries to save the state in force again when it is chosen again", async () => {
    const { app } = await open({}, true);
    fireEvent.click(indicator());
    fireEvent.click(screen.getByRole("radio", { name: /Offline/ }));
    await settle();
    // Rust's status event after the unsaved change.
    await reactAct(async () => {
      app.emit("net-status", { state: "off", locked: false, noConnection: false, metered: false, policy: [] });
    });
    expect(screen.getByRole("radio", { name: /Offline/ })).toBeChecked();
    fireEvent.click(screen.getByRole("radio", { name: /Offline/ }));
    await settle();
    expect(app.commands().filter((c) => c.cmd === "net_set_state").map((c) => c.args)).toEqual([{ network: "off" }, { network: "off" }]);
  });

  it("shows the state in its menu while SYSTEM > Online services shows it too", async () => {
    await open({ state: "mirrorsOnly" });
    const { NetworkStateChoice } = await import("../system/netSettings");
    render(<NetworkStateChoice />);
    fireEvent.click(indicator());
    const checked = screen.getAllByRole("radio", { name: /Mirrors only/ });
    expect(checked).toHaveLength(2);
    for (const r of checked) expect(r).toBeChecked();
  });

  it("can't be changed when the policy locks it", async () => {
    await open({ state: "off", locked: true });
    expect(indicator()).toHaveTextContent("🔒");
    expect(indicator()).toHaveAccessibleName(/Set by your organization's policy/);
    fireEvent.click(indicator());
    for (const r of screen.getAllByRole("radio")) expect(r).toBeDisabled();
  });

  it("says No connection when requests fail while online, not while offline", async () => {
    const { app } = await open({ noConnection: true });
    expect(indicator()).toHaveTextContent("No connection");
    await reactAct(() => app.emit("net-status", { state: "off", locked: false, noConnection: true, metered: false, policy: [] }));
    expect(indicator()).toHaveTextContent("Offline");
  });

  it("tells the maps to reload when MCS comes back online", async () => {
    const { app, network } = await open({ state: "off" });
    const before = network.backOnlineStore.get();
    await reactAct(() => app.emit("net-status", { state: "online", locked: false, noConnection: false, metered: false, policy: [] }));
    expect(network.backOnlineStore.get()).toBe(before + 1);
  });
});

describe("a group set to Ask first", () => {
  it("asks, and the answer goes to Rust", async () => {
    const { app } = await open();
    await reactAct(() => app.emit("net-ask", { group: "noaa", label: "NOAA", metered: false }));
    expect(screen.getByRole("alertdialog")).toHaveTextContent("MCS wants to download from NOAA.");
    fireEvent.click(screen.getByRole("button", { name: "Just this once" }));
    await settle();
    expect(app.commands().find((c) => c.cmd === "net_answer")?.args).toEqual({ group: "noaa", metered: false, answer: "justThisOnce" });
    expect(screen.queryByRole("alertdialog")).toBeNull();
  });

  it("on a metered connection offers Download, not Allow", async () => {
    const { app } = await open({ metered: true });
    await reactAct(() => app.emit("net-ask", { group: "ardupilotDownloads", label: "ArduPilot downloads", metered: true }));
    expect(screen.getByRole("alertdialog")).toHaveTextContent("The connection is metered");
    expect(screen.queryByRole("button", { name: "Allow" })).toBeNull();
    expect(screen.getByRole("button", { name: "Download" })).toBeInTheDocument();
  });
});

describe("outside links", () => {
  const link = () => {
    const a = document.createElement("a");
    a.href = "https://ardupilot.org/";
    a.textContent = "ArduPilot";
    document.body.appendChild(a);
    return a;
  };

  it("aren't opened while offline: the address is copied", async () => {
    await open({ state: "off" });
    const { installLinkGuard } = await import("../core/externalLinks");
    installLinkGuard(window);
    const copied: string[] = [];
    Object.assign(navigator, { clipboard: { writeText: (t: string) => (copied.push(t), Promise.resolve()) } });
    const a = link();
    const ev = new MouseEvent("click", { bubbles: true, cancelable: true });
    a.dispatchEvent(ev);
    expect(ev.defaultPrevented).toBe(true);
    expect(copied).toEqual(["https://ardupilot.org/"]);
    a.remove();
  });

  it("open as usual while online", async () => {
    const { app } = await open();
    const { openExternal } = await import("../core/externalLinks");
    await openExternal("https://ardupilot.org/");
    expect(app.calls.filter((c) => c.cmd === "plugin:opener|open_url").map((c) => c.args.url)).toEqual(["https://ardupilot.org/"]);
  });
});

describe("the old network settings", () => {
  it("are handed to Rust once: offline stays offline, Google / Bing stay on", async () => {
    localStorage.setItem("mcs.map.online", "false");
    localStorage.setItem("mcs.map.commercialTiles", "true");
    const { app, network } = await open();
    await network.migrateNetworkSettings();
    await network.migrateNetworkSettings();
    expect(app.commands().filter((c) => c.cmd === "net_set_state").map((c) => c.args)).toEqual([{ network: "off" }]);
    expect(app.commands().filter((c) => c.cmd === "set_commercial_tiles").map((c) => c.args)).toEqual([{ enabled: true }]);
    expect(localStorage.getItem("mcs.net.migrated.v1")).toBe("true");
  });

  it("are never handed over after the user chose a network setting", async () => {
    localStorage.setItem("mcs.map.online", "false");
    localStorage.setItem("mcs.map.commercialTiles", "true");
    const { app, network } = await open();
    await network.setNetworkState("online");
    await network.migrateNetworkSettings();
    expect(app.commands().filter((c) => c.cmd === "net_set_state").map((c) => c.args)).toEqual([{ network: "online" }]);
    expect(app.commands().some((c) => c.cmd === "set_commercial_tiles")).toBe(false);
  });

  it("are never handed over after the user chose, even when the marker can't be saved", async () => {
    localStorage.setItem("mcs.map.commercialTiles", "true");
    const { app } = await open();
    // Storage full: nothing new can be written (removing still works).
    const setItem = vi.spyOn(Storage.prototype, "setItem").mockImplementation(() => {
      throw new DOMException("full", "QuotaExceededError");
    });
    const tiles = await import("../panels/map/tilePolicy");
    await tiles.setCommercialTiles(false);
    setItem.mockRestore();
    expect(localStorage.getItem("mcs.net.migrated.v1")).toBeNull();
    // The next start: the old "on" is gone, nothing is replayed.
    vi.resetModules();
    const restarted = await import("../core/network");
    await restarted.migrateNetworkSettings();
    expect(app.commands().filter((c) => c.cmd === "set_commercial_tiles").map((c) => c.args)).toEqual([{ enabled: false }]);
  });

  it("stop when the user chooses while they are being handed over; the choice is sent last", async () => {
    localStorage.setItem("mcs.map.online", "false");
    localStorage.setItem("mcs.map.commercialTiles", "true");
    const { app, network } = await open();
    const tiles = await import("../panels/map/tilePolicy");
    const handOver = network.migrateNetworkSettings();
    await Promise.all([handOver, tiles.setCommercialTiles(false)]);
    const sent = app.commands().filter((c) => c.cmd === "net_set_state" || c.cmd === "set_commercial_tiles");
    expect(sent.map((c) => [c.cmd, c.args])).toEqual([
      ["net_set_state", { network: "off" }],
      ["set_commercial_tiles", { enabled: false }],
    ]);
  });

  it("change nothing on a PC that never turned them", async () => {
    const { app, network } = await open();
    await network.migrateNetworkSettings();
    expect(app.commands().some((c) => c.cmd === "net_set_state" || c.cmd === "set_commercial_tiles")).toBe(false);
  });
});
