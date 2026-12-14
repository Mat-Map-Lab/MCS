// Component test: SYSTEM > Online services (RFC #148) shows each group's setting, each service's
// mirror and counts from Rust, and the Google / Bing setting is the same on SYSTEM > Settings.
import { act as reactAct, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import type { GroupRow, ServiceRow } from "../core/types";
import { startApp } from "../test/harness";

const settle = () => reactAct(() => new Promise((r) => setTimeout(r, 0)));

const service = (over: Partial<ServiceRow>): ServiceRow => ({
  service: "openStreetMap", label: "OpenStreetMap tiles", hosts: ["tile.openstreetmap.org"], mirror: null,
  revealsLocation: true, largeDownload: false, commercial: false,
  stats: { requests: 12, failed: 1, refused: 3, lastRequestMs: null }, ...over,
});

async function open(opts: { mirrorLocked?: boolean; refuseMirror?: string } = {}) {
  const groups: GroupRow[] = [
    { group: "openStreetMap", label: "OpenStreetMap", setting: { value: "on", locked: false }, services: [service({})] },
    { group: "google", label: "Google", setting: { value: "off", locked: false }, services: [service({ service: "googleMaps", label: "Google tiles", hosts: ["mt0.google.com"], commercial: true, stats: { requests: 0, failed: 0, refused: 0, lastRequestMs: null } })] },
    { group: "bing", label: "Bing", setting: { value: "off", locked: false }, services: [] },
    { group: "noaa", label: "NOAA", setting: { value: "ask", locked: true }, services: [] },
    { group: "userServers", label: "Your tile servers", setting: { value: "on", locked: false }, services: [] },
    { group: "arduPilotDownloads", label: "ArduPilot downloads", setting: { value: "off", locked: false }, services: [] },
  ];
  if (opts.mirrorLocked) groups[0].services[0].mirror = { value: "https://tiles.example.org", locked: true };
  const app = await startApp({
    reply: (cmd, args) => {
      if (cmd === "net_overview") {
        return {
          status: { state: "online", locked: false, noConnection: false, metered: true, policy: ["registry"] },
          groups: structuredClone(groups), mirrorHosts: ["example.org"], proxy: "http://proxy:8080", proxySource: "system",
        };
      }
      if (cmd === "net_set_group") {
        groups.find((g) => g.group === args.group)!.setting.value = args.setting as "on";
        return null;
      }
      if (cmd === "net_set_mirror") {
        if (opts.refuseMirror) throw opts.refuseMirror;
        return null;
      }
      if (cmd === "param_docs_catalog") return [{ firmware: "ArduPlane", latestDate: null, releases: [{ version: "4.6.3", cached: false }], listed: true }];
      if (cmd === "tile_policy") return { commercialDownloads: groups[1].setting.value !== "off", lockedOff: false };
      return undefined;
    },
  });
  return app;
}

async function page() {
  const { OnlineServices } = await import("./OnlineServices");
  render(<OnlineServices />);
  await settle();
}

describe("SYSTEM > Online services", () => {
  it("shows each group's setting, its services and what was sent", async () => {
    await open();
    await page();
    expect(screen.getByRole("combobox", { name: "OpenStreetMap: downloads" })).toHaveValue("on");
    expect(screen.getByRole("combobox", { name: "NOAA: downloads" })).toBeDisabled();
    expect(screen.getByText("tile.openstreetmap.org")).toBeInTheDocument();
    expect(screen.getByText(/12 sent · 1 failed · 3 held back/)).toBeInTheDocument();
    expect(screen.getByText("http://proxy:8080")).toBeInTheDocument();
    expect(screen.getByText(/Metered connection/)).toBeInTheDocument();
  });

  it("changes a group's setting in Rust", async () => {
    const app = await open();
    await page();
    fireEvent.change(screen.getByRole("combobox", { name: "OpenStreetMap: downloads" }), { target: { value: "ask" } });
    await settle();
    expect(app.commands().find((c) => c.cmd === "net_set_group")?.args).toEqual({ group: "openStreetMap", setting: "ask" });
    expect(screen.getByRole("combobox", { name: "OpenStreetMap: downloads" })).toHaveValue("ask");
  });

  it("saves a mirror, and shows Rust's reason when refused", async () => {
    const app = await open();
    await page();
    expect(screen.queryByRole("textbox", { name: "OpenStreetMap tiles: mirror" })).toBeNull();
    fireEvent.click(screen.getAllByRole("button", { name: "Mirror…" })[0]);
    const box = screen.getByRole("textbox", { name: "OpenStreetMap tiles: mirror" });
    fireEvent.change(box, { target: { value: "https://tiles.example.org" } });
    fireEvent.click(screen.getAllByRole("button", { name: "Save" })[0]);
    await settle();
    expect(app.commands().find((c) => c.cmd === "net_set_mirror")?.args).toEqual({ service: "openStreetMap", base: "https://tiles.example.org" });

    cleanup();
    await open({ refuseMirror: "a mirror must start with https://" });
    await page();
    fireEvent.click(screen.getAllByRole("button", { name: "Mirror…" })[0]);
    fireEvent.change(screen.getByRole("textbox", { name: "OpenStreetMap tiles: mirror" }), { target: { value: "ftp://x" } });
    fireEvent.click(screen.getAllByRole("button", { name: "Save" })[0]);
    await settle();
    expect(screen.getByText(/a mirror must start with https/)).toBeInTheDocument();
  });

  it("shows a mirror the policy sets, not an editor", async () => {
    await open({ mirrorLocked: true });
    await page();
    expect(screen.queryByRole("textbox", { name: "OpenStreetMap tiles: mirror" })).toBeNull();
    expect(screen.getByText("https://tiles.example.org")).toBeInTheDocument();
  });
});

describe("what MCS downloads", () => {
  it("Google asks for its terms first: Cancel changes nothing", async () => {
    const app = await open();
    await page();
    const google = screen.getByRole("combobox", { name: "Google: downloads" });
    expect([...google.querySelectorAll("option")].map((o) => o.textContent)).toEqual(["On", "Ask first", "Off"]);
    fireEvent.change(google, { target: { value: "on" } });
    expect(screen.getByRole("alertdialog")).toHaveTextContent("You are responsible for complying");
    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    await settle();
    expect(app.commands().some((c) => c.cmd === "net_set_group")).toBe(false);
    fireEvent.change(google, { target: { value: "ask" } });
    fireEvent.click(screen.getByRole("button", { name: "I understand, turn on" }));
    await settle();
    expect(app.commands().find((c) => c.cmd === "net_set_group")?.args).toEqual({ group: "google", setting: "ask" });
  });

  it("the user's tile servers are edited in their group", async () => {
    await open();
    await page();
    const card = screen.getByRole("region", { name: "Your tile servers" });
    expect(card).toContainElement(screen.getByRole("button", { name: "Add a tile server…" }));
  });

  it("parameter dictionaries can't be downloaded while ArduPilot downloads are off", async () => {
    await open();
    await page();
    expect(screen.getByText(/Downloads off: ArduPilot downloads is off/)).toBeInTheDocument();
    for (const b of screen.getAllByRole("button", { name: "Download" })) expect(b).toBeDisabled();
    expect(screen.getByRole("button", { name: "Export…" })).toBeEnabled();
  });
});
