// The web planner's stand-in for Rust (backend.ts): files picked in the browser reach the
// mcs-web commands, saved files are written back, and anything needing a vehicle is refused
// with a readable message. The WebAssembly itself is tested in crates/mcs-web.
import { beforeEach, describe, expect, it, vi } from "vitest";

// A plain function, not vi.fn(): a spy also watches the promise it returns, and reports a
// rejected one as unhandled even when the caller handles it.
let calls: unknown[][] = [];
let answer: () => Promise<unknown> = () => Promise.resolve(null);
let loads: () => Promise<unknown> = () => Promise.resolve();
vi.mock("./wasm", () => ({
  load: () => loads(),
  wasmCall: (...a: unknown[]) => {
    calls.push(a);
    return answer();
  },
}));

const { call } = await import("./backend");
const { addPickedFile, addSaveTarget } = await import("./files");

/** A backend of its own (and its file registry), for a test that leaves it refusing autosave. */
async function freshBackend() {
  vi.resetModules();
  await import("./files");
  return (await import("./backend")).call;
}

const EMPTY = { home: null, items: [] };

describe("web planner backend", () => {
  beforeEach(() => {
    calls = [];
    answer = () => Promise.resolve(null);
  });

  it("reads a picked plan file (.mission or .waypoints) with mcs-web", async () => {
    const path = addPickedFile("plan.waypoints", new TextEncoder().encode("QGC WPL 110\n"));
    answer = () => Promise.resolve({ kind: "waypoints", mission: EMPTY });
    expect(await call("plan_load_file", { path })).toEqual({ kind: "waypoints", mission: EMPTY });
    const [command, bytes] = calls[0];
    expect([command, new TextDecoder().decode(bytes as Uint8Array)]).toEqual(["plan_load", "QGC WPL 110\n"]);
  });

  it("saves the plan as a .mission file", async () => {
    const plan = { name: "", notes: "", home: null, mission: [], fence: [], rally: [], surveys: [], overlays: [] };
    answer = () => Promise.resolve("{}\n");
    await call("plan_save_file", { path: "field.mission", plan });
    expect(calls[0]).toEqual(["missionfile_write", JSON.stringify(plan)]);
  });

  it("names the file in a parse error", async () => {
    const path = addPickedFile("bad.waypoints", new TextEncoder().encode("hello"));
    answer = () => Promise.reject("not a .waypoints file");
    await expect(call("plan_load_file", { path })).rejects.toBe("bad.waypoints: not a .waypoints file");
  });

  it("saves through the save picker's file", async () => {
    let written = "";
    const handle = {
      name: "out.waypoints",
      createWritable: async () => ({ write: async (b: Blob) => void (written = await b.text()), close: async () => {} }),
    } as unknown as FileSystemFileHandle;
    const path = addSaveTarget("out.waypoints", handle);
    answer = () => Promise.resolve("QGC WPL 110\r\n");
    await call("mission_save_file", { path, mission: EMPTY });
    expect(calls[0]).toEqual(["wpfile_write", JSON.stringify(EMPTY)]);
    expect(written).toBe("QGC WPL 110\r\n");
  });

  it("doesn't write a file opened under a name over another file saved under it", async () => {
    const { canWriteBack } = await import("./files");
    const handle = { name: "field.mission" } as unknown as FileSystemFileHandle;
    const path = addSaveTarget("field.mission", handle);
    expect(canWriteBack(path)).toBe(true);
    // Another field.mission, opened: Save must not write it over the first.
    addPickedFile("field.mission", new TextEncoder().encode("{}"));
    expect(canWriteBack(path)).toBe(false);
  });

  it("forgets a save target it couldn't write to", async () => {
    const { canWriteBack } = await import("./files");
    const handle = { name: "denied.waypoints", createWritable: () => Promise.reject("not allowed") } as unknown as FileSystemFileHandle;
    const path = addSaveTarget("denied.waypoints", handle);
    answer = () => Promise.resolve("QGC WPL 110\r\n");
    await expect(call("mission_save_file", { path, mission: EMPTY })).rejects.toBe("not allowed");
    expect(canWriteBack(path)).toBe(false);
  });

  it("keeps the plan in the browser's storage and restores it with mcs-web", async () => {
    localStorage.clear();
    expect(await call("plan_restore", {})).toEqual({ plan: null, problem: null });
    const plan = { name: "", notes: "", home: null, mission: [], fence: [], rally: [], surveys: [], overlays: [] };
    answer = () => Promise.resolve("{\"format\":\"mcs-mission\"}");
    await call("plan_autosave", { plan });
    expect(calls[0]).toEqual(["missionfile_write", JSON.stringify(plan)]);
    answer = () => Promise.resolve(plan);
    expect(await call("plan_restore", {})).toEqual({ plan, problem: null });
    expect(calls[1]).toEqual(["missionfile_parse", "{\"format\":\"mcs-mission\"}"]);
  });

  it("moves a kept plan it can't read aside, and says so", async () => {
    localStorage.clear();
    localStorage.setItem("mcs-web.plan.mission", "garbage");
    answer = () => Promise.reject("not a .mission file");
    const r = (await call("plan_restore", {})) as { plan: unknown; problem: string };
    expect(r.plan).toBeNull();
    expect(r.problem).toContain("not a .mission file");
    expect(localStorage.getItem("mcs-web.plan.mission")).toBeNull();
    expect(localStorage.getItem("mcs-web.plan.mission.unreadable")).toBe("garbage");
  });

  it("exports with mcs-web, naming the plan after the file, and passes on what was lost", async () => {
    answer = () => Promise.resolve({ text: "<kml/>", warnings: ["lost"] });
    const plan = { name: "", notes: "", home: null, mission: [], fence: [], rally: [], surveys: [], overlays: [] };
    const vehicle = { family: "plane", px4: false } as const;
    expect(await call("plan_export", { path: "field3.kml", plan, format: "kml", vehicle })).toEqual(["lost"]);
    expect(calls[0]).toEqual(["plan_export", JSON.stringify({ plan, format: "kml", name: "field3", vehicle })]);
  });

  it("leaves flight logs to the desktop app", async () => {
    await expect(call("plan_load_file", { path: "00000012.BIN" })).rejects.toBeTruthy();
    expect(calls).toEqual([]);
  });

  it("refuses what needs a vehicle or the PC, pointing to the desktop app", async () => {
    await expect(call("mission_download", { sysid: 1, kind: "mission" })).rejects.toMatch(/^Mission download needs the MCS desktop app/);
    await expect(call("set_custom_tile_servers", { servers: [{}] })).rejects.toMatch(/desktop app/);
  });

  it("offers no Google / Bing", async () => {
    expect(await call("tile_policy", {})).toEqual({ commercialDownloads: false, lockedOff: true });
  });

  it("fetches no terrain while the maps are offline (#126)", async () => {
    // A network that fails every request: the lookup answers "offline" either way; what differs
    // is whether it asked.
    const urls: string[] = [];
    vi.stubGlobal("fetch", (url: string) => {
      urls.push(url);
      return Promise.reject(new TypeError("no network"));
    });
    vi.stubGlobal("createImageBitmap", () => Promise.reject(new Error("not reached")));
    try {
      await call("set_map_online", { online: false });
      expect(await call("terrain_at", { lat: 47.6, lon: -122.3, fetch: true })).toEqual({ elevation: null, status: "offline", dataset: "terrainTiles" });
      expect(await call("terrain_elevations", { points: [[47.6, -122.3]] })).toEqual([null]);
      expect(urls).toEqual([]);

      await call("set_map_online", { online: true });
      await call("terrain_at", { lat: 47.6, lon: -122.3, fetch: true });
      expect(urls.length).toBeGreaterThan(0);
      expect(urls.every((u) => u.startsWith("https://s3.amazonaws.com/elevation-tiles-prod/"))).toBe(true);
    } finally {
      vi.unstubAllGlobals();
    }
  });

  it("finds the ground range within 30 km for the 3D Flight Map from a few coarse tiles", async () => {
    // Every tile flat at 500 m (Terrarium: 500 + 32768 = 129·256 + 244).
    const px = new Uint8ClampedArray(256 * 256 * 4);
    for (let i = 0; i < px.length; i += 4) [px[i], px[i + 1], px[i + 2], px[i + 3]] = [129, 244, 0, 255];
    const urls: string[] = [];
    vi.stubGlobal("fetch", (url: string) => {
      urls.push(url);
      return Promise.resolve({ ok: true, blob: () => Promise.resolve(new Blob()) });
    });
    vi.stubGlobal("createImageBitmap", () => Promise.resolve({}));
    vi.stubGlobal(
      "OffscreenCanvas",
      class {
        getContext() {
          return { drawImage() {}, getImageData: () => ({ data: px }) };
        }
      },
    );
    try {
      await call("set_map_online", { online: true });
      expect(await call("terrain_range_around", { lat: 36.1, lon: -112.1, level: 12 })).toEqual({ min: 500, max: 500, known: 1, downloading: false, generation: 0 });
      // Level 9: a tile is ~60 km wide, so the 60 km circle needs at most four.
      expect(urls.length).toBeGreaterThan(0);
      expect(urls.length).toBeLessThanOrEqual(4);
      expect(urls.every((u) => u.startsWith("https://s3.amazonaws.com/elevation-tiles-prod/terrarium/9/"))).toBe(true);
    } finally {
      vi.unstubAllGlobals();
    }
  });

  // Each on a backend of its own: it then refuses autosave for the rest of the page's life.
  it("leaves an unreadable plan it can't move aside where it is, and doesn't replace it", async () => {
    const call = await freshBackend();
    localStorage.clear();
    localStorage.setItem("mcs-web.plan.mission", "garbage");
    answer = () => Promise.reject("not a .mission file");
    const setItem = Storage.prototype.setItem;
    // Full: no room for a second copy (a smaller plan could still fit in the first's place).
    const full = vi.spyOn(Storage.prototype, "setItem").mockImplementation(function (this: Storage, k: string, v: string) {
      if (k.endsWith(".unreadable")) throw new DOMException("full", "QuotaExceededError");
      setItem.call(this, k, v);
    });
    try {
      const r = (await call("plan_restore", {})) as { plan: unknown; problem: string };
      expect(r.plan).toBeNull();
      expect(r.problem).toContain("couldn't be moved aside");
      answer = () => Promise.resolve("{}");
      await expect(call("plan_autosave", { plan: {} })).rejects.toContain("isn't replaced");
      expect(localStorage.getItem("mcs-web.plan.mission")).toBe("garbage");
    } finally {
      full.mockRestore();
    }
  });

  it("keeps a kept plan when the module doesn't load, and doesn't replace it", async () => {
    const call = await freshBackend();
    localStorage.clear();
    localStorage.setItem("mcs-web.plan.mission", "{\"format\":\"mcs-mission\"}");
    loads = () => Promise.reject("offline");
    const r = (await call("plan_restore", {})) as { plan: unknown; problem: string };
    expect(r.plan).toBeNull();
    expect(r.problem).toContain("reload the page");
    expect(localStorage.getItem("mcs-web.plan.mission.unreadable")).toBeNull();
    await expect(call("plan_autosave", { plan: {} })).rejects.toContain("isn't replaced");
    expect(localStorage.getItem("mcs-web.plan.mission")).toBe("{\"format\":\"mcs-mission\"}");
  });
});
