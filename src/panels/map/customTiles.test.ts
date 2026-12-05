// The user's tile servers: what Rust is told (a loop server's frames), and saved servers made
// safe when they are read back (an "Overlay (loop)" server always has a usable loop).
import { mockIPC } from "@tauri-apps/api/mocks";
import { describe, expect, it, vi } from "vitest";
import type { CustomServer } from "./customTiles";

const server = (over: Partial<CustomServer> = {}): CustomServer => ({
  id: "org",
  name: "Org",
  kind: "satellite",
  url: " https://tiles.example.org/{z}/{x}/{y}.png ",
  maxZoom: 18,
  attribution: "",
  overlay: false,
  ...over,
});

describe("custom tile servers", () => {
  it("tells Rust a loop server's frames, and only a loop server's", async () => {
    const sent: unknown[] = [];
    mockIPC((cmd, args) => {
      if (cmd === "set_custom_tile_servers") sent.push((args as { servers: unknown }).servers);
      return null;
    });
    const { saveCustomServers, customServersStore } = await import("./customTiles");
    const loop = { timeFormat: "unixSeconds" as const, stepMinutes: 10, frames: 6, delayMinutes: 0 };
    const list = [server(), server({ id: "chart", kind: "overlay" }), server({ id: "wx", kind: "overlayLoop", url: "https://wx.example.org/{time}/{z}/{x}/{y}.png", loop })];
    await saveCustomServers(list);
    expect(sent).toEqual([
      [
        { id: "org", url: "https://tiles.example.org/{z}/{x}/{y}.png", maxZoom: 18 },
        { id: "chart", url: "https://tiles.example.org/{z}/{x}/{y}.png", maxZoom: 18 },
        { id: "wx", url: "https://wx.example.org/{time}/{z}/{x}/{y}.png", maxZoom: 18, frameLoop: loop },
      ],
    ]);
    expect(customServersStore.get()).toEqual(list);
  });

  it("reads saved servers back safely: an unknown kind is Custom, a loop server's loop is filled in", async () => {
    localStorage.setItem(
      "mcs.map.customServers.v1",
      JSON.stringify([
        { id: "a", url: "u", kind: "weird", overlay: "yes", loop: { frames: 3 } },
        { id: "b", url: "u", kind: "overlayLoop", name: "B", maxZoom: 9, loop: { timeFormat: "compact", stepMinutes: 15, frames: -1, delayMinutes: "x" } },
        { id: "c", url: "u", kind: "overlay" },
        { url: "no id" },
      ]),
    );
    vi.resetModules();
    const { customServersStore, DEFAULT_LOOP } = await import("./customTiles");
    const [a, b, c, ...rest] = customServersStore.get();
    expect(a).toEqual({ id: "a", name: "a", kind: "custom", url: "u", maxZoom: 18, attribution: "", overlay: false });
    expect(b.loop).toEqual({ timeFormat: "compact", stepMinutes: 15, frames: DEFAULT_LOOP.frames, delayMinutes: DEFAULT_LOOP.delayMinutes });
    expect(c).toMatchObject({ kind: "overlay", overlay: false });
    expect(c.loop).toBeUndefined();
    expect(rest).toEqual([]);
  });
});
