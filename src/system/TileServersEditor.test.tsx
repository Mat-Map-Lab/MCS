// Component test: the user's own tile servers (SYSTEM > Online services > Your tile servers) are
// saved only when Rust accepts them; the form opens on request and closes once one is added.
import { act as reactAct, fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { startApp } from "../test/harness";

async function open(opts: { refuseServers?: string } = {}) {
  const app = await startApp({
    reply: (cmd) => {
      if (cmd === "set_custom_tile_servers") {
        if (opts.refuseServers) throw opts.refuseServers;
        return null;
      }
      return undefined;
    },
  });
  const { TileServersEditor } = await import("./TileServersEditor");
  render(<TileServersEditor />);
  await reactAct(() => Promise.resolve());
  fireEvent.click(screen.getByRole("button", { name: "Add a tile server…" }));
  return app;
}

const settle = () => reactAct(() => new Promise((r) => setTimeout(r, 0)));
const fill = (label: string, value: string) => fireEvent.change(screen.getByLabelText(label), { target: { value } });

describe("custom tile servers", () => {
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
    expect(screen.queryByLabelText("Name")).toBeNull();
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

  it("Cancel closes the form and keeps nothing", async () => {
    const app = await open();
    fill("Name", "Half done");
    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    expect(screen.queryByLabelText("Name")).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Add a tile server…" }));
    expect(screen.getByLabelText("Name")).toHaveValue("");
    expect(app.commands().some((c) => c.cmd === "set_custom_tile_servers")).toBe(false);
  });
});
