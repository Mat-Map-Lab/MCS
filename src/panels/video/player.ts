// Plays one source of the Video panel once, from start to end (usePlayer.ts starts it again).
// Rust receives RTSP, UDP and MJPEG and hands over the frames (frames.ts, on the canvas); HLS, WebRTC
// and files play in the <video>, their HTTP requests made by Rust; capture devices are the WebView's.
import { t } from "@lingui/core/macro";
import { VIDEO_BASE, api } from "../../core/api";
import type { VideoEnd, WebStreamKind } from "../../core/types";
import { FramePlayer } from "./frames";
import { hlsLoaderFor } from "./hlsLoader";
import { readRecords } from "./records";
import { type VideoSettings, toOpen } from "./source";

/** Where it is drawn: "canvas", "video", or "file" (a video with a beginning and an end). */
export type Surface = "canvas" | "video" | "file";

export interface PlayerView {
  canvas: HTMLCanvasElement;
  video: HTMLVideoElement;
}

export interface PlayerEvents {
  /** The first picture is there. */
  onPlaying(surface: Surface): void;
  /** It ended by itself (once; never after stop). */
  onEnd(end: VideoEnd): void;
}

/** WebRTC: how long to collect this PC's addresses before the offer is sent. */
const GATHER_MS = 1000;
/** WebRTC: no picture this long after the server's answer. */
const FIRST_PICTURE_MS = 10_000;

export function startPlayer(settings: VideoSettings, view: PlayerView, events: PlayerEvents): () => void {
  const { canvas, video } = view;
  const cleanups: (() => void)[] = [];
  let over = false;
  let playing = false;
  /** Why a stream the WebView plays failed, until Rust's own reason had time to arrive. */
  let failure: string | null = null;

  const stop = () => {
    if (over) return;
    over = true;
    for (const f of cleanups.reverse()) f();
    video.pause();
    video.srcObject = null;
    video.removeAttribute("src");
    video.load();
  };
  /** Undone when it stops, at once if it already has. */
  const onStop = (f: () => void) => {
    if (over) f();
    else cleanups.push(f);
  };
  const end = (e: VideoEnd) => {
    if (over) return;
    stop();
    events.onEnd(e);
  };
  const lost = (message: string) => end({ reason: "lost", message });
  const shown = (surface: Surface) => {
    if (over || playing) return;
    playing = true;
    events.onPlaying(surface);
  };
  /** Report the <video>'s first picture, and its failure. */
  const watchVideo = (surface: Surface) => {
    const first = () => shown(surface);
    video.addEventListener("loadeddata", first);
    onStop(() => video.removeEventListener("loadeddata", first));
  };
  const play = () => void video.play().catch(() => {}); // stopped before it began

  async function device() {
    if (!navigator.mediaDevices) return end({ reason: "unsupported", message: t`Capture devices aren't available on this computer.` });
    const stream = await navigator.mediaDevices.getUserMedia({
      audio: false,
      // As sharp as the device goes, up to 1080p: without a size, it is opened at 640 × 480.
      video: { deviceId: { exact: settings.device.id }, width: { ideal: 1920 }, height: { ideal: 1080 }, frameRate: { ideal: 60 } },
    });
    onStop(() => stream.getTracks().forEach((track) => track.stop()));
    if (over) return;
    stream.getVideoTracks()[0]?.addEventListener("ended", () => lost(t`The device was disconnected.`));
    watchVideo("video");
    video.srcObject = stream;
    play();
  }

  async function stream() {
    const source = toOpen(settings);
    if (!source) return;
    const id = await api.videoOpen(source);
    onStop(() => void api.videoClose(id).catch(() => {}));
    const frames = new FramePlayer(canvas, () => shown("canvas"), end);
    onStop(() => frames.close());
    while (!over) {
      const why = failure;
      for (const r of readRecords(await api.videoTake(id))) {
        if (over) return;
        if (r.kind === "config") await frames.configure(r.config);
        else if (r.kind === "frame") await frames.frame(r);
        else if (r.kind === "end") end(r.end);
        else void page(r.stream, id).catch((e) => (failure ??= e instanceof Error ? e.message : String(e)));
      }
      // Asked once more since it failed, and Rust has no better reason (a refused login).
      if (why !== null) lost(why);
    }
  }

  /** The streams the WebView plays itself. */
  async function page(kind: WebStreamKind, id: number) {
    if (kind === "hls") await hls(id);
    else if (kind === "webrtc") await webrtc(id);
    else file(id);
  }

  async function hls(id: number) {
    const { default: Hls } = await import("hls.js/light");
    if (over) return;
    if (!Hls.isSupported()) return end({ reason: "unsupported", message: t`HLS streams can't be played on this computer.` });
    const player = new Hls({ loader: hlsLoaderFor(id), liveSyncDurationCount: 2, maxLiveSyncPlaybackRate: 1.5, backBufferLength: 10 });
    onStop(() => player.destroy());
    let recovered = false;
    player.on(Hls.Events.ERROR, (_, data) => {
      if (!data.fatal) return;
      if (data.type === Hls.ErrorTypes.MEDIA_ERROR && !recovered) {
        recovered = true;
        player.recoverMediaError();
        return;
      }
      const why = data.response?.text || data.details;
      failure ??= t`The stream stopped: ${why}`;
    });
    watchVideo("video");
    // The login stays in Rust, which adds it to the requests.
    const url = new URL(settings.web.url.includes("://") ? settings.web.url.trim() : `http://${settings.web.url.trim()}`);
    url.username = url.password = "";
    player.loadSource(url.href);
    player.attachMedia(video);
    play();
  }

  async function webrtc(id: number) {
    // No STUN server: nothing but the user's own server is asked.
    const pc = new RTCPeerConnection();
    onStop(() => pc.close());
    pc.addTransceiver("video", { direction: "recvonly" });
    pc.addEventListener("track", (e) => {
      if ("jitterBufferTarget" in e.receiver) e.receiver.jitterBufferTarget = 0;
      video.srcObject = e.streams[0] ?? new MediaStream([e.track]);
      play();
    });
    pc.addEventListener("connectionstatechange", () => {
      if (pc.connectionState === "failed") lost(t`The connection to the server was lost.`);
    });
    watchVideo("video");
    await pc.setLocalDescription(await pc.createOffer());
    await new Promise<void>((done) => {
      if (pc.iceGatheringState === "complete") return done();
      const timer = window.setTimeout(done, GATHER_MS);
      pc.addEventListener("icegatheringstatechange", () => {
        if (pc.iceGatheringState !== "complete") return;
        window.clearTimeout(timer);
        done();
      });
    });
    if (over) return;
    const sdp = await api.videoWhep(id, pc.localDescription?.sdp ?? "");
    if (over) return;
    await pc.setRemoteDescription({ type: "answer", sdp });
    const timer = window.setTimeout(() => {
      if (!playing) lost(t`The server answered, but no video arrived.`);
    }, FIRST_PICTURE_MS);
    onStop(() => window.clearTimeout(timer));
  }

  function file(id: number) {
    const bad = () => {
      if (video.error?.code === MediaError.MEDIA_ERR_NETWORK) lost(t`The video stopped arriving.`);
      else end({ reason: "unsupported", message: t`This video file can't be played.` });
    };
    video.addEventListener("error", bad);
    onStop(() => video.removeEventListener("error", bad));
    watchVideo("file");
    video.src = `${VIDEO_BASE}/${id}`;
    play();
  }

  const failed = (e: unknown) => {
    if (over) return;
    const name = e instanceof DOMException ? e.name : "";
    if (name === "NotAllowedError") {
      end({ reason: "notAllowed", message: t`MCS may not use the camera. Allow it in this computer's privacy settings, then try again.` });
    } else if (name === "NotFoundError" || name === "OverconstrainedError") lost(t`The device isn't connected.`);
    else if (name === "NotReadableError" || name === "AbortError") lost(t`The device can't be opened: another program may be using it.`);
    else lost(e instanceof Error ? e.message : String(e));
  };

  void (settings.kind === "device" ? device() : stream()).catch(failed);
  return stop;
}
