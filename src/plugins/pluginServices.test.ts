// Plugin services and pages as the UI sees them: what a page may do (its permissions), what
// plugins draw on the maps and who clears it, where a dragged marker is reported, and the
// mission sent when a service starts.
import { mockIPC } from "@tauri-apps/api/mocks";
import { emit } from "@tauri-apps/api/event";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { PluginInfo, PluginPermission } from "../core/types";

interface Invoked {
  cmd: string;
  args: Record<string, unknown>;
}

function info(granted: PluginPermission[]): PluginInfo {
  return {
    dir: "C:/plugins/los", installed: false, enabled: true, error: null, exe: "C:/plugins/los/los.exe", values: {}, granted, autostart: false, sendWithoutAsking: false, sendWithoutAskingArmed: false,
    manifest: {
      protocol: 1, id: "los", name: "Antenna LOS", version: "1", description: "", exe: "los.exe", args: [], inputs: [],
      terrainMarginM: 0, timeoutS: 60, page: "index.html", params: [], service: { args: [] }, permissions: ["telemetry", "mission", "map"],
    },
  };
}

async function setup(granted: PluginPermission[]) {
  vi.resetModules();
  const calls: Invoked[] = [];
  mockIPC((cmd, args) => {
    calls.push({ cmd, args: (args ?? {}) as Record<string, unknown> });
    if (cmd === "plugin_page_command") {
      const c = (args as { command: { id?: string } }).command;
      return { id: c.id ?? null, what: "change mode to RTL", ok: true, detail: "accepted", mission: null };
    }
    return cmd === "plugin_services" ? [] : null;
  }, { shouldMockEvents: true });
  const services = await import("./pluginServices");
  const bridge = await import("./pageBridge");
  const { pluginsStore } = await import("./pluginStore");
  pluginsStore.set({ loaded: true, list: [info(granted)], folder: "", error: null });

  const frame = document.createElement("iframe");
  document.body.appendChild(frame);
  const posted: Record<string, unknown>[] = [];
  vi.spyOn(frame.contentWindow!, "postMessage").mockImplementation((m: unknown) => void posted.push(m as Record<string, unknown>));
  const disconnect = bridge.connectPage(frame, "los");
  const send = (data: object) => window.dispatchEvent(new MessageEvent("message", { data: { mcs: 1, ...data }, source: frame.contentWindow }));
  return { services, calls, posted, send, disconnect };
}

const last = <T,>(a: T[]): T | undefined => a[a.length - 1];

afterEach(() => vi.restoreAllMocks());

describe("a plugin page", () => {
  it("is refused what it wasn't granted, and draws what it was", async () => {
    const t = await setup(["telemetry"]);
    t.send({ type: "overlay", id: "path", geojson: { type: "FeatureCollection", features: [] } });
    expect(last(t.posted)).toMatchObject({ mcs: 1, type: "refused", what: "overlay" });
    expect(t.services.pluginMapStore.get().los).toBeUndefined();

    const u = await setup(["map"]);
    u.send({ type: "overlay", id: "path", geojson: { type: "FeatureCollection", features: [] } });
    u.send({ type: "marker", id: "gcs", lat: 41.86, lon: -87.61, label: "GCS", draggable: true });
    u.send({ type: "marker", id: "bad", lat: 91, lon: 0 });
    const d = u.services.pluginMapStore.get().los;
    expect(Object.keys(d.overlays)).toEqual(["page:path"]);
    expect(d.markers["page:gcs"]).toEqual({ lat: 41.86, lon: -87.61, label: "GCS", draggable: true });
    expect(d.markers["page:bad"]).toBeUndefined();
    expect(last(u.posted)).toMatchObject({ type: "refused", what: "marker" });
  });

  it("gets the mission only with the permission, at once and when it changes", async () => {
    const t = await setup([]);
    t.send({ type: "subscribe", topics: ["mission"] });
    expect(last(t.posted)).toMatchObject({ type: "refused", what: "mission" });

    const u = await setup(["mission"]);
    u.send({ type: "ready" });
    expect(last(u.posted)).toMatchObject({ type: "init", granted: ["mission"] });
    u.send({ type: "subscribe", topics: ["mission"] });
    expect(last(u.posted)).toEqual({ mcs: 1, type: "mission", mission: null });
  });

  it("takes its drawings away when its last page closes, not its service's", async () => {
    const t = await setup(["map"]);
    t.send({ type: "marker", id: "gcs", lat: 1, lon: 2 });
    t.services.applyMapChange("service", { change: "marker", plugin: "los", id: "gcs", lat: 3, lon: 4, label: "", draggable: false });
    t.disconnect();
    expect(Object.keys(t.services.pluginMapStore.get().los.markers)).toEqual(["service:gcs"]);
  });

  it("takes its drawings away when the map permission is taken back", async () => {
    const t = await setup(["map"]);
    t.services.startPluginServices();
    t.send({ type: "marker", id: "gcs", lat: 1, lon: 2 });
    expect(Object.keys(t.services.pluginMapStore.get().los.markers)).toEqual(["page:gcs"]);
    const { pluginsStore } = await import("./pluginStore");
    pluginsStore.set({ loaded: true, list: [info([])], folder: "", error: null });
    expect(t.services.pluginMapStore.get().los.markers).toEqual({});
    t.send({ type: "marker", id: "gcs", lat: 1, lon: 2 });
    expect(last(t.posted)).toMatchObject({ type: "refused", what: "marker" });
  });
});

describe("a page in a pop-out window", () => {
  it("is sent messages by a function of that window's own, so they come from its parent", async () => {
    const { senderIn } = await import("./pageBridge");
    const made: string[] = [];
    const popout = {
      Function: function (...args: string[]) {
        made.push(args.join(" | "));
        return new Function(...args);
      },
    } as unknown as Window;
    const send = senderIn(popout);
    expect(senderIn(popout)).toBe(send);
    expect(made).toEqual(['target | msg | target.postMessage(msg, "*");']);
    const page = { postMessage: vi.fn() } as unknown as Window;
    send(page, { mcs: 1, type: "init" });
    expect(page.postMessage).toHaveBeenCalledWith({ mcs: 1, type: "init" }, "*");
  });
});

describe("a page's vehicle command", () => {
  it("goes to Rust (which checks and asks) and its result comes back to the page", async () => {
    const t = await setup(["command"]);
    t.send({ type: "command", id: "c7", kind: "setMode", params: { mode: "RTL" } });
    await vi.waitFor(() => expect(last(t.posted)).toMatchObject({ mcs: 1, type: "commandResult", id: "c7", ok: true, detail: "accepted" }));
    const call = t.calls.find((c) => c.cmd === "plugin_page_command");
    expect(call?.args).toEqual({ id: "los", command: { id: "c7", kind: "setMode", params: { mode: "RTL" } } });
  });
});

describe("a dragged marker", () => {
  it("is reported to whoever placed it", async () => {
    const t = await setup(["map"]);
    t.send({ type: "marker", id: "gcs", lat: 1, lon: 2, draggable: true });
    t.services.applyMapChange("service", { change: "marker", plugin: "los", id: "home", lat: 3, lon: 4, label: "Home", draggable: true });

    t.services.markerMoved("los", "page:gcs", 10, 20);
    expect(last(t.posted)).toEqual({ mcs: 1, type: "markerMoved", id: "gcs", lat: 10, lon: 20 });
    t.services.markerMoved("los", "service:home", 30, 40);
    expect(last(t.calls)).toMatchObject({ cmd: "plugin_marker_moved", args: { id: "los", marker: "home", lat: 30, lon: 40 } });
    // Moved where it was dropped, keeping its label.
    expect(t.services.pluginMapStore.get().los.markers["service:home"]).toEqual({ lat: 30, lon: 40, label: "Home", draggable: true });
  });
});

describe("services", () => {
  it("are sent the PLAN mission when one starts, and their messages reach their pages", async () => {
    const t = await setup([]);
    t.services.startPluginServices();
    await emit("plugin-service", { plugin: "los", state: "running", status: "Starting" });
    await vi.waitFor(() => expect(t.calls.some((c) => c.cmd === "plugins_mission")).toBe(true));
    expect(t.services.serviceRunning("los")).toBe(true);

    await emit("plugin-page", { plugin: "los", data: { range: 12 } });
    await vi.waitFor(() => expect(last(t.posted)).toEqual({ mcs: 1, type: "service", data: { range: 12 } }));
  });
});
