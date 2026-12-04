// Component test: Google / Bing downloads need the notice to be accepted and stay off when the
// PC's policy locks them; tile servers are saved only when Rust accepts them.
import { act as reactAct, fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { startApp } from "../test/harness";

type Policy = { commercialDownloads: boolean; lockedOff: boolean };

async function open(opts: { locked?: boolean; refuseServers?: string } = {}) {
  const policy: Policy = { commercialDownloads: false, lockedOff: !!opts.locked };
  const app = await startApp({
    reply: (cmd, args) => {
      if (cmd === "set_commercial_tiles") {
        policy.commercialDownloads = !!args.enabled && !policy.lockedOff;
        return { ...policy };
      }
      if (cmd === "tile_policy") return { ...policy };
      if (cmd === "set_custom_tile_servers") {
        if (opts.refuseServers) throw opts.refuseServers;
        return null;
      }
      return undefined;
    },
  });
  const { MapSourceSettings } = await import("./MapSourceSettings");
  render(<MapSourceSettings />);
  await reactAct(() => Promise.resolve());
  return app;
}

const box = () => screen.getByRole("checkbox", { name: /Download Google and Bing tiles/ });
const settle = () => reactAct(() => new Promise((r) => setTimeout(r, 0)));

describe("Google and Bing maps", () => {
  it("are off by default and turn on only after the notice is accepted", async () => {
    const app = await open();
    expect(box()).not.toBeChecked();
    fireEvent.click(box());
    expect(screen.getByRole("alertdialog")).toHaveTextContent("You are responsible for complying");
    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    await settle();
    expect(box()).not.toBeChecked();
    expect(app.commands().filter((c) => c.cmd === "set_commercial_tiles").map((c) => c.args.enabled)).toEqual([false]);

    fireEvent.click(box());
    fireEvent.click(screen.getByRole("button", { name: "I understand, turn on" }));
    await settle();
    expect(box()).toBeChecked();
    expect(localStorage.getItem("mcs.map.commercialTiles")).toBe("true");
  });

  it("can't be turned on when the PC's policy locks them off", async () => {
    await open({ locked: true });
    expect(box()).toBeDisabled();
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
