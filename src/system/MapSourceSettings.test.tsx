// Component test: Google / Bing downloads need the notice to be accepted and stay off when the
// PC's policy locks them; tile servers are saved only when Rust accepts them.
import { act as reactAct, fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { startApp } from "../test/harness";

type Setting = "on" | "ask" | "off";

async function open(opts: { locked?: boolean; refuseServers?: string } = {}) {
  const groups: Record<string, Setting> = { google: "off", bing: "off" };
  const row = (group: string, label: string) => ({ group, label, setting: { value: groups[group], locked: !!opts.locked }, services: [] });
  const app = await startApp({
    reply: (cmd, args) => {
      if (cmd === "net_overview") {
        return {
          status: { state: "online", locked: false, noConnection: false, metered: false, policy: [] },
          groups: [row("google", "Google"), row("bing", "Bing")],
          mirrorHosts: [],
          proxy: null,
          proxySource: "none",
        };
      }
      if (cmd === "net_set_group") {
        if (opts.locked) throw "set by your organization's policy";
        groups[args.group as string] = args.setting as Setting;
        return null;
      }
      if (cmd === "tile_policy") {
        const on = groups.google !== "off" || groups.bing !== "off";
        return { commercialDownloads: on, lockedOff: !!opts.locked };
      }
      if (cmd === "set_custom_tile_servers") {
        if (opts.refuseServers) throw opts.refuseServers;
        return null;
      }
      return undefined;
    },
  });
  const { MapSourceSettings } = await import("./MapSourceSettings");
  render(<MapSourceSettings />);
  await reactAct(() => new Promise((r) => setTimeout(r, 0)));
  return app;
}

const google = () => screen.getByRole("combobox", { name: "Google: downloads" });
const bing = () => screen.getByRole("combobox", { name: "Bing: downloads" });
const settle = () => reactAct(() => new Promise((r) => setTimeout(r, 0)));

describe("Google and Bing maps", () => {
  it("are off by default and turn on only after the notice is accepted", async () => {
    const app = await open();
    expect(google()).toHaveValue("off");
    expect(bing()).toHaveValue("off");
    fireEvent.change(google(), { target: { value: "on" } });
    expect(screen.getByRole("alertdialog")).toHaveTextContent("You are responsible for complying");
    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    await settle();
    expect(google()).toHaveValue("off");
    expect(app.commands().some((c) => c.cmd === "net_set_group")).toBe(false);

    fireEvent.change(google(), { target: { value: "on" } });
    fireEvent.click(screen.getByRole("button", { name: "I understand, turn on" }));
    await settle();
    expect(app.commands().find((c) => c.cmd === "net_set_group")?.args).toEqual({ group: "google", setting: "on" });
    expect(google()).toHaveValue("on");
    expect(bing()).toHaveValue("off");
  });

  it("can't be turned on when the PC's policy locks them off", async () => {
    await open({ locked: true });
    expect(google()).toBeDisabled();
    expect(bing()).toBeDisabled();
    expect(screen.getByText(/Turned off for this PC by your administrator/)).toBeInTheDocument();
  });
});

describe("custom tile servers", () => {
  const fill = (label: string, value: string) => fireEvent.change(screen.getByLabelText(label), { target: { value } });

  it("are added when Rust accepts them", async () => {
    const app = await open();
    fill("Name", "Org Imagery");
    fill("Address", "https://tiles.example.org/{z}/{x}/{y}.png");
    fill("Attribution", "© Org");
    fireEvent.click(screen.getByRole("button", { name: "Add server" }));
    await settle();
    expect(app.commands().find((c) => c.cmd === "set_custom_tile_servers")?.args).toEqual({
      servers: [{ id: "org-imagery", url: "https://tiles.example.org/{z}/{x}/{y}.png", maxZoom: 18 }],
    });
    expect(screen.getByText("Org Imagery")).toBeInTheDocument();
    expect(JSON.parse(localStorage.getItem("mcs.map.customServers.v1") ?? "[]")).toHaveLength(1);
  });

  it("show Rust's reason and save nothing when refused", async () => {
    await open({ refuseServers: "the tile server address must start with https:// (or http://)" });
    fill("Name", "Bad");
    fill("Address", "ftp://x/{z}/{x}/{y}");
    fireEvent.click(screen.getByRole("button", { name: "Add server" }));
    await settle();
    expect(screen.getByText(/must start with https:\/\//)).toBeInTheDocument();
    expect(localStorage.getItem("mcs.map.customServers.v1")).toBeNull();
  });
});
