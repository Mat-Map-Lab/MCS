// Component test: the Video panel and the streams it shares with the HUD. A source is filled in and opened in Rust; what Rust says shows
// on the panel, and a loss is tried again while a refused login is not; a hidden panel stops.
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { VideoEnd } from "../../core/types";
import { type App, startApp } from "../../test/harness";

/** One record as Rust packs it (crates/mcs-video/src/session.rs). */
function record(kind: number, payload: unknown): ArrayBuffer {
  const data = new TextEncoder().encode(JSON.stringify(payload));
  const buffer = new ArrayBuffer(16 + data.length);
  const view = new DataView(buffer);
  view.setUint8(0, kind);
  view.setUint32(4, data.length, true);
  new Uint8Array(buffer, 16).set(data);
  return buffer;
}

const pass = (ms: number) => act(() => vi.advanceTimersByTimeAsync(ms));
let shown = true;
let app: App;
/** What each stream opened says; undefined: nothing yet. */
let answers: (VideoEnd | undefined)[];
/** video_take's answers instead, one after another. */
let takes: ArrayBuffer[] | null;

const opened = () => app.commands().filter((c) => c.cmd === "video_open");
const closed = () => app.commands().filter((c) => c.cmd === "video_close");

async function open() {
  const { VideoPanel } = await import("./VideoPanel");
  render(<VideoPanel />);
  await pass(0);
}

async function watchCamera() {
  fireEvent.change(screen.getByRole("textbox", { name: "Address" }), { target: { value: " 192.168.144.25:8554/main " } });
  fireEvent.change(screen.getByRole("textbox", { name: "User name (if needed)" }), { target: { value: "me" } });
  fireEvent.change(screen.getByLabelText("Password"), { target: { value: "pw" } });
  fireEvent.click(screen.getByRole("button", { name: "Watch" }));
  await pass(0);
}

beforeEach(async () => {
  localStorage.clear();
  vi.useFakeTimers();
  shown = true;
  answers = [];
  takes = null;
  vi.spyOn(Element.prototype, "getClientRects").mockImplementation(() => (shown ? [{}] : []) as unknown as DOMRectList);
  vi.spyOn(HTMLMediaElement.prototype, "load").mockImplementation(() => {});
  vi.spyOn(HTMLMediaElement.prototype, "pause").mockImplementation(() => {});
  app = await startApp({
    reply: (cmd, args) => {
      if (cmd === "video_open") return opened().length;
      if (cmd === "video_whep") throw "The server refused the user name or password.";
      if (cmd !== "video_take") return undefined;
      if (takes) return new Promise((done) => setTimeout(() => done(takes?.shift() ?? new ArrayBuffer(0)), 100));
      const end = answers[(args.id as number) - 1];
      return new Promise((done) => setTimeout(() => done(end ? record(4, end) : new ArrayBuffer(0)), end ? 0 : 1000));
    },
  });
});

afterEach(() => {
  cleanup();
  vi.useRealTimers();
  vi.restoreAllMocks();
});

describe("Video panel", () => {
  it("opens the camera typed in, and stops and starts it", async () => {
    await open();
    expect(screen.getByRole("button", { name: "Watch" })).toBeDisabled();
    await watchCamera();
    expect(opened().map((c) => c.args.source)).toEqual([
      { kind: "rtsp", address: { url: "rtsp://192.168.144.25:8554/main", username: "me", password: "pw" }, transport: "tcp" },
    ]);
    expect(screen.getByRole("status")).toHaveTextContent("Connecting…");
    expect(screen.getByRole("combobox", { name: "Video stream" })).toHaveDisplayValue("192.168.144.25:8554/main");

    fireEvent.click(screen.getByRole("button", { name: "Stop" }));
    await pass(0);
    expect(closed()).toHaveLength(1);
    fireEvent.click(screen.getByRole("button", { name: "Watch" }));
    await pass(0);
    expect(opened()).toHaveLength(2);
  });

  it("a loss is tried again by itself, less and less often", async () => {
    answers = [
      { reason: "lost", message: "The camera ended the stream." },
      { reason: "lost", message: "No answer." },
    ];
    await open();
    await watchCamera();
    await pass(10);
    expect(screen.getByRole("status")).toHaveTextContent("The camera ended the stream.");
    await pass(1000);
    expect(opened()).toHaveLength(2);
    await pass(1500);
    expect(opened()).toHaveLength(2);
    await pass(1000);
    expect(opened()).toHaveLength(3);
  });

  it("a refused login waits for the user", async () => {
    answers = [{ reason: "login", message: "The server refused the user name or password." }];
    await open();
    await watchCamera();
    await pass(60_000);
    expect(opened()).toHaveLength(1);
    fireEvent.click(screen.getByRole("button", { name: "Try again now" }));
    await pass(0);
    expect(opened()).toHaveLength(2);
  });

  it.each([
    ["a refused WebRTC login waits for the user, though the request fails before Rust's reason arrives", "login", 1],
    ["a WebRTC request that fails for no known reason is tried again", null, 2],
  ])("%s", async (_, reason, times) => {
    class Peer extends EventTarget {
      iceGatheringState = "complete";
      localDescription = { sdp: "offer" };
      addTransceiver() {}
      close() {}
      createOffer = async () => ({});
      setLocalDescription = async () => {};
    }
    vi.stubGlobal("RTCPeerConnection", Peer);
    try {
      takes = [record(3, "webrtc"), new ArrayBuffer(0)];
      if (reason) takes.push(record(4, { reason, message: "The server refused the user name or password." }));
      await open();
      fireEvent.click(screen.getByRole("button", { name: "Web stream" }));
      fireEvent.change(screen.getByRole("textbox", { name: "Address" }), { target: { value: "http://10.0.0.2/cam/whep" } });
      fireEvent.click(screen.getByRole("button", { name: "Watch" }));
      await pass(1000);
      expect(screen.getByRole("status")).toHaveTextContent("The server refused the user name or password.");
      await pass(700);
      expect(opened()).toHaveLength(times);
    } finally {
      vi.unstubAllGlobals();
    }
  });

  it("what isn't allowed now is opened once MCS is online, not in a loop before", async () => {
    answers = [{ reason: "notAllowed", message: "MCS is offline" }];
    const { networkStore, netAskStore } = await import("../../core/network");
    await open();
    await watchCamera();
    await pass(10);
    // The question itself (a group set to Ask) must not start it again.
    act(() => netAskStore.set([{ group: "video", label: "Video streams", metered: false }]));
    await pass(5000);
    expect(opened()).toHaveLength(1);
    act(() => networkStore.set({ state: "online", locked: false, noConnection: false, metered: false, policy: [] }));
    await pass(500);
    expect(opened()).toHaveLength(2);
  });

  it("the question answered before the refusal gets here: opened again, once", async () => {
    const { netAskStore } = await import("../../core/network");
    const refused = { reason: "notAllowed", message: "Video streams: not now" };
    takes = [new ArrayBuffer(0), record(4, refused), record(4, refused)];
    await open();
    await watchCamera();
    act(() => netAskStore.set([{ group: "video", label: "Video streams", metered: false }]));
    act(() => netAskStore.set([]));
    await pass(5000);
    // Refused again, with no new answer: not in a loop.
    expect(opened()).toHaveLength(2);
  });

  it("is opened again when the Video streams group is turned on, not at every look at the settings", async () => {
    const { netOverviewStore } = await import("../../core/network");
    const set = (value: string) =>
      act(() => netOverviewStore.set({ groups: [{ group: "video", label: "Video streams", setting: { value, locked: false }, services: [] }] } as never));
    answers = [{ reason: "notAllowed", message: "Video streams is off" }];
    set("off");
    await open();
    await watchCamera();
    await pass(10);
    set("off");
    await pass(1000);
    expect(opened()).toHaveLength(1);
    set("on");
    await pass(500);
    expect(opened()).toHaveLength(2);
    set("on");
    await pass(1000);
    expect(opened()).toHaveLength(2);
  });

  it("the first stream's form gives way to another panel's stream, unless the user began to fill it in", async () => {
    const { deleteStream, saveStream, withDefaults } = await import("./source");
    const other = { ...withDefaults({ udp: { port: 5601 }, kind: "udp" }), id: "o", name: "Other" };
    await open();
    act(() => saveStream(other));
    expect(screen.queryByRole("textbox", { name: "Address" })).toBeNull();
    act(() => deleteStream("o"));
    fireEvent.change(screen.getByRole("textbox", { name: "Address" }), { target: { value: "10.0.0.2/ma" } });
    act(() => saveStream(other));
    expect(screen.getByRole("textbox", { name: "Address" })).toHaveValue("10.0.0.2/ma");
    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    expect(screen.queryByRole("textbox", { name: "Address" })).toBeNull();
  });

  it("a saved stream of no known kind is an RTSP one", async () => {
    const { hasSource, withDefaults } = await import("./source");
    for (const kind of ["kind", "toString", 3]) {
      const s = withDefaults({ kind } as never);
      expect(s.kind).toBe("rtsp");
      expect(hasSource(s)).toBe(false);
    }
  });

  it("stops a while after it is hidden, and plays when shown again", async () => {
    await open();
    await watchCamera();
    shown = false;
    await pass(5000);
    expect(closed()).toHaveLength(0);
    await pass(6000);
    expect(closed()).toHaveLength(1);
    shown = true;
    await pass(1000);
    expect(opened()).toHaveLength(2);
  });

  it("a web stream's kind is found out unless chosen; a change is only taken with Watch", async () => {
    await open();
    fireEvent.click(screen.getByRole("button", { name: "Web stream" }));
    fireEvent.change(screen.getByRole("textbox", { name: "Address" }), { target: { value: "https://cams.example/live?key=SECRET" } });
    fireEvent.click(screen.getByRole("button", { name: "Watch" }));
    await pass(0);
    expect(opened()[0].args.source).toMatchObject({ kind: "web", stream: null, address: { url: "https://cams.example/live?key=SECRET" } });
    expect(document.body.textContent).not.toContain("SECRET");

    fireEvent.click(screen.getByRole("button", { name: "Edit" }));
    fireEvent.change(screen.getByRole("combobox", { name: "Kind of stream" }), { target: { value: "hls" } });
    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    await pass(0);
    expect(opened()).toHaveLength(1);
  });

  it("picks from the shared list; a new name doesn't start the stream again, deleting it stops it", async () => {
    const { VIDEO_STREAMS_KEY, saveStream, withDefaults } = await import("./source");
    const { getSetting } = await import("../../core/settings");
    const stream = (id: string, name: string) => ({
      ...withDefaults({ rtsp: { url: `10.0.0.2/${id}`, username: "", password: "", transport: "tcp" } }),
      id,
      name,
    });
    saveStream(stream("a", "Nose"));
    saveStream(stream("b", ""));
    await open();
    const picker = screen.getByRole("combobox", { name: "Video stream" });
    expect([...picker.querySelectorAll("option")].map((o) => o.textContent)).toEqual(["Choose a stream", "Nose", "10.0.0.2/b", "Add a stream…"]);
    fireEvent.change(picker, { target: { value: "a" } });
    await pass(0);
    expect(opened()).toHaveLength(1);
    act(() => saveStream(stream("a", "Tail")));
    await pass(1000);
    expect(picker).toHaveDisplayValue("Tail");
    expect(opened()).toHaveLength(1);

    fireEvent.click(screen.getByRole("button", { name: "Edit" }));
    const del = screen.getByRole("button", { name: "Delete" });
    fireEvent.click(del);
    fireEvent.click(del); // "Delete it?"
    await pass(0);
    expect(getSetting<{ id: string }[]>(VIDEO_STREAMS_KEY, []).map((s) => s.id)).toEqual(["b"]);
    expect(closed()).toHaveLength(1);
    expect(screen.getByRole("status")).toHaveTextContent("Choose a stream above.");
  });

  it("listens on a UDP port for video that is sent to this PC", async () => {
    await open();
    fireEvent.click(screen.getByRole("button", { name: "UDP stream" }));
    const port = screen.getByRole("textbox", { name: "Port" });
    expect(port).toHaveValue("5600");
    for (const bad of ["", "0", "70000"]) {
      fireEvent.change(port, { target: { value: bad } });
      expect(screen.getByRole("button", { name: "Watch" })).toBeDisabled();
    }
    fireEvent.change(port, { target: { value: " 5601x" } });
    fireEvent.click(screen.getByRole("button", { name: "Watch" }));
    await pass(0);
    expect(opened().map((c) => c.args.source)).toEqual([{ kind: "udp", port: 5601 }]);
    expect(screen.getByRole("combobox", { name: "Video stream" })).toHaveDisplayValue("UDP 5601");
  });

  it("lists capture devices, and names one that isn't connected", async () => {
    const devices = [{ kind: "videoinput", deviceId: "a1", label: "HDMI Grabber" }];
    const track = Object.assign(new EventTarget(), { stop: vi.fn() });
    const getUserMedia = vi.fn(async (_: MediaStreamConstraints) => ({ getTracks: () => [track], getVideoTracks: () => [track] }));
    const media = Object.assign(new EventTarget(), { enumerateDevices: async () => devices, getUserMedia });
    vi.stubGlobal("navigator", Object.assign(Object.create(navigator), { mediaDevices: media }));
    vi.spyOn(HTMLMediaElement.prototype, "play").mockResolvedValue();
    try {
      await open();
      fireEvent.click(screen.getByRole("button", { name: "Capture device" }));
      await pass(0);
      fireEvent.change(screen.getByRole("combobox", { name: "Device" }), { target: { value: "a1" } });
      fireEvent.click(screen.getByRole("button", { name: "Watch" }));
      await pass(0);
      expect(getUserMedia.mock.calls[0][0]).toMatchObject({ video: { deviceId: { exact: "a1" } } });
      expect(opened()).toHaveLength(0);

      devices.length = 0;
      act(() => void track.dispatchEvent(new Event("ended")));
      expect(screen.getByRole("status")).toHaveTextContent("The device was disconnected.");
      fireEvent.click(screen.getByRole("button", { name: "Edit" }));
      await pass(0);
      expect(screen.getByRole("combobox", { name: "Device" })).toHaveDisplayValue("HDMI Grabber (not connected)");
    } finally {
      vi.unstubAllGlobals();
    }
  });
});
