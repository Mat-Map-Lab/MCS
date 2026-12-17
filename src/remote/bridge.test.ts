// The bridge a web browser uses to show another PC's MCS (bridge.ts): Tauri's own calls (as
// src/core/api.ts and events.ts make them) become HTTP requests to MCS and its event stream; the
// kept plan stays in the browser; a picked file is sent to MCS and a saved one downloaded.
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { open, save, ask } from "@tauri-apps/plugin-dialog";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { PLAN_KEY, type RemoteSession, SESSION_CHECK_MS, installBridge } from "./bridge";

const SESSION: RemoteSession = { access: "control", dir: "C:\\Temp\\MCS\\remote\\1-0-web\\3", sep: "\\", pc: "GROUND-PC" };

type Call = { url: string; init?: RequestInit };
let calls: Call[];
let answer: (url: string, init?: RequestInit) => Response;

const json = (value: unknown, status = 200) => new Response(JSON.stringify(value), { status, headers: { "Content-Type": "application/json" } });
const fakeFetch = ((url: string, init?: RequestInit) => {
  calls.push({ url, init });
  return Promise.resolve(answer(url, init));
}) as typeof fetch;

class FakeEventSource {
  static last: FakeEventSource;
  readyState = 0;
  onopen: (() => void) | null = null;
  onmessage: ((m: MessageEvent<string>) => void) | null = null;
  onerror: (() => void) | null = null;
  constructor(public url: string) {
    FakeEventSource.last = this;
  }
  close() {
    this.readyState = 2;
  }
  emit(event: string, payload: unknown) {
    this.onmessage?.({ data: JSON.stringify({ event, payload }) } as MessageEvent<string>);
  }
}

const settle = () => new Promise((r) => setTimeout(r, 0));
const invoked = () => calls.filter((c) => c.url === "/mcs/invoke").map((c) => JSON.parse(String(c.init!.body)) as { cmd: string; args: unknown });

describe("web browser bridge", () => {
  beforeEach(() => {
    calls = [];
    answer = (url, init) => {
      if (url === "/mcs/session") return json(SESSION);
      if (url === "/mcs/invoke") {
        const { cmd } = JSON.parse(String(init!.body)) as { cmd: string };
        return cmd === "arm" ? json({ err: "this browser may only watch" }, 403) : json({ ok: { ran: cmd } });
      }
      return json({});
    };
  });

  it("carries commands to MCS, with the page's header, and their errors back", async () => {
    const state = installBridge(fakeFetch, FakeEventSource as unknown as typeof EventSource);
    await settle();
    expect(state.session).toEqual(SESSION);
    expect(await invoke("link_status")).toEqual({ ran: "link_status" });
    await expect(invoke("arm", { sysid: 1, arm: true, force: false })).rejects.toBe("this browser may only watch");
    expect(invoked()).toEqual([
      { cmd: "link_status", args: {} },
      { cmd: "arm", args: { sysid: 1, arm: true, force: false } },
    ]);
    const headers = calls.find((c) => c.url === "/mcs/invoke")!.init!.headers as Record<string, string>;
    expect(headers["X-MCS-Remote"]).toBe("1");
  });

  it("gives each event to the listeners of its name, and shows whether the stream is open", async () => {
    const state = installBridge(fakeFetch, FakeEventSource as unknown as typeof EventSource);
    const es = FakeEventSource.last;
    expect(es.url).toBe("/mcs/events");
    const seen: unknown[] = [];
    const stop = await listen<{ text: string }>("status-text", (e) => seen.push(e.payload));
    expect(state.online).toBe(false);
    es.onopen?.();
    expect(state.online).toBe(true);
    es.emit("status-text", { text: "hello" });
    es.emit("telemetry", { vehicles: [] });
    expect(seen).toEqual([{ text: "hello" }]);
    stop();
    es.emit("status-text", { text: "again" });
    expect(seen).toHaveLength(1);
    // Listening is the browser's own: nothing was sent to MCS for it.
    expect(invoked()).toEqual([]);
  });

  it("shows a change of access made on the PC, and a disconnect, within a few seconds", async () => {
    vi.useFakeTimers();
    const state = installBridge(fakeFetch, FakeEventSource as unknown as typeof EventSource);
    await vi.advanceTimersByTimeAsync(0);
    expect(state.session?.access).toBe("control");
    let changes = 0;
    state.onChange.add(() => changes++);
    answer = () => json({ ...SESSION, access: "monitor" });
    await vi.advanceTimersByTimeAsync(SESSION_CHECK_MS);
    expect(state.session?.access).toBe("monitor");
    expect(changes).toBe(1);
    await vi.advanceTimersByTimeAsync(SESSION_CHECK_MS);
    expect(changes).toBe(1);
    answer = () => json({ err: "not paired" }, 401);
    await vi.advanceTimersByTimeAsync(SESSION_CHECK_MS);
    expect(state.ended).toBe(true);
  });

  it("ends the session when MCS no longer knows the browser", async () => {
    const state = installBridge(fakeFetch, FakeEventSource as unknown as typeof EventSource);
    await settle();
    answer = () => json({ err: "not paired" }, 401);
    await expect(invoke("link_status")).rejects.toMatch(/isn't paired/);
    expect(state.ended).toBe(true);
  });

  it("keeps the plan in the browser: the PC's kept plan is never replaced", async () => {
    installBridge(fakeFetch, FakeEventSource as unknown as typeof EventSource);
    expect(await invoke("plan_restore")).toEqual({ plan: null, problem: null });
    const plan = { name: "field", mission: [] };
    await invoke("plan_autosave", { plan });
    expect(JSON.parse(localStorage.getItem(PLAN_KEY)!)).toEqual(plan);
    expect(await invoke("plan_restore")).toEqual({ plan, problem: null });
    expect(await invoke("plan_startup_file")).toBeNull();
    expect(invoked()).toEqual([]);
  });

  it("sends a picked file to MCS and passes on its path there", async () => {
    installBridge(fakeFetch, FakeEventSource as unknown as typeof EventSource);
    answer = (url) => (url.startsWith("/mcs/upload") ? json({ path: `${SESSION.dir}\\field.mission` }) : json(SESSION));
    const picked = open({ filters: [{ name: "Plan", extensions: ["mission", "waypoints"] }] });
    await settle();
    const input = document.querySelector<HTMLInputElement>("input[type=file]")!;
    expect(input.accept).toBe(".mission,.waypoints");
    Object.defineProperty(input, "files", { value: [new File(["plan"], "field.mission")] });
    input.dispatchEvent(new Event("change"));
    expect(await picked).toBe(`${SESSION.dir}\\field.mission`);
    const up = calls.find((c) => c.url.startsWith("/mcs/upload"))!;
    expect(up.url).toBe("/mcs/upload?name=field.mission");
    expect((up.init!.headers as Record<string, string>)["X-MCS-Remote"]).toBe("1");
    await expect(open({ directory: true })).rejects.toMatch(/folder/);
  });

  it("saves into the browser's folder on the PC, then downloads what each write wrote", async () => {
    installBridge(fakeFetch, FakeEventSource as unknown as typeof EventSource);
    await settle();
    const clicks: string[] = [];
    vi.spyOn(HTMLAnchorElement.prototype, "click").mockImplementation(function (this: HTMLAnchorElement) {
      clicks.push(this.download);
    });
    URL.createObjectURL = vi.fn(() => "blob:x");
    URL.revokeObjectURL = vi.fn();
    const downloads = () => calls.filter((c) => c.url.startsWith("/mcs/download")).map((c) => decodeURIComponent(c.url.split("path=")[1]));
    const path = await save({ defaultPath: "C:\\Users\\x\\field", filters: [{ name: "Plan", extensions: ["mission"] }] });
    expect(path).toBe(`${SESSION.dir}\\field.mission`);
    expect(clicks).toEqual([]);
    await invoke("plan_save_file", { path, plan: {} });
    expect(downloads()).toEqual([path]);
    expect(clicks).toEqual(["field.mission"]);
    // Saved again (no dialog): downloaded again. The files of a Mission Planner set, each.
    await invoke("plan_save_file", { path, plan: {} });
    await invoke("mission_save_file", { path: `${SESSION.dir}\\field.fence`, mission: {} });
    expect(clicks).toEqual(["field.mission", "field.mission", "field.fence"]);
    // A file outside its folder (never written there) isn't asked for.
    await invoke("plan_save_file", { path: "C:\\other\\x.mission", plan: {} });
    expect(downloads()).toHaveLength(3);
    // Written, but not brought here: the save fails (PLAN keeps the plan unsaved).
    const before = answer;
    answer = (url, init) => (url.startsWith("/mcs/download") ? new Response("", { status: 404 }) : before(url, init));
    await expect(invoke("plan_save_file", { path, plan: {} })).rejects.toMatch(/couldn't download/);
  });

  it("a file written before MCS said where its folder is: asked for then, and downloaded (or the save fails)", async () => {
    let down = true;
    const flaky = ((url: string, init?: RequestInit) =>
      down && url === "/mcs/session" ? Promise.reject(new Error("offline")) : fakeFetch(url, init)) as typeof fetch;
    installBridge(flaky, FakeEventSource as unknown as typeof EventSource);
    await settle();
    URL.createObjectURL = vi.fn(() => "blob:x");
    URL.revokeObjectURL = vi.fn();
    const clicks: string[] = [];
    vi.spyOn(HTMLAnchorElement.prototype, "click").mockImplementation(function (this: HTMLAnchorElement) {
      clicks.push(this.download);
    });
    // An uploaded file saved again (no save dialog), the session still unknown and MCS unreachable.
    const uploaded = `${SESSION.dir}\\field.mission`;
    await expect(invoke("plan_save_file", { path: uploaded, plan: {} })).rejects.toMatch(/nothing was saved here/);
    down = false;
    await invoke("plan_save_file", { path: uploaded, plan: {} });
    expect(clicks).toEqual(["field.mission"]);
  });

  it("a save dialog works once MCS answers, after a first try that didn't reach it", async () => {
    let down = true;
    const flaky = ((url: string, init?: RequestInit) =>
      down && url === "/mcs/session" ? Promise.reject(new Error("offline")) : fakeFetch(url, init)) as typeof fetch;
    installBridge(flaky, FakeEventSource as unknown as typeof EventSource);
    await settle();
    down = false;
    expect(await save({ defaultPath: "plan.mission" })).toBe(`${SESSION.dir}\\plan.mission`);
  });

  it("asks with the browser's own boxes", async () => {
    installBridge(fakeFetch, FakeEventSource as unknown as typeof EventSource);
    const confirm = vi.spyOn(window, "confirm").mockReturnValue(true);
    expect(await ask("Arm?", { title: "MCS" })).toBe(true);
    expect(confirm).toHaveBeenCalledWith("MCS\n\nArm?");
    confirm.mockReturnValue(false);
    expect(await ask("Arm?", { okLabel: "Arm", cancelLabel: "Keep" })).toBe(false);
  });
});
