// The Video panel's source: an RTSP camera, a web stream or a capture device. What the user typed
// for each kind is kept, so switching kinds loses nothing. Each copy of the panel has its own.
import type { RtspTransport, VideoAddress, VideoSource, WebStreamKind } from "../../core/types";

/** Never in a UI profile (profiles/profile.ts): logins, and this PC's devices. */
export const VIDEO_SOURCE_KEY = "video.source.v1";

export type VideoKind = "rtsp" | "web" | "device";

export interface VideoSettings {
  kind: VideoKind;
  rtsp: VideoAddress & { transport: RtspTransport };
  /** `stream` null: found out from the address. */
  web: VideoAddress & { stream: WebStreamKind | null };
  /** `label`: shown while the device isn't plugged in. */
  device: { id: string; label: string };
  /** Watching: the panel plays the source whenever it is shown. */
  on: boolean;
}

const NO_ADDRESS: VideoAddress = { url: "", username: "", password: "" };

export const VIDEO_DEFAULT: VideoSettings = {
  kind: "rtsp",
  rtsp: { ...NO_ADDRESS, transport: "tcp" },
  web: { ...NO_ADDRESS, stream: null },
  device: { id: "", label: "" },
  on: false,
};

/** Saved settings with every field present. */
export function withDefaults(s: Partial<VideoSettings> | null | undefined): VideoSettings {
  const d = VIDEO_DEFAULT;
  return {
    kind: s?.kind === "web" || s?.kind === "device" ? s.kind : "rtsp",
    rtsp: { ...d.rtsp, ...s?.rtsp },
    web: { ...d.web, ...s?.web },
    device: { ...d.device, ...s?.device },
    on: s?.on ?? d.on,
  };
}

/** An address as typed, with its scheme: `192.168.1.5:8554/main` is one too. */
export function withScheme(url: string, scheme: "rtsp" | "http"): string {
  const u = url.trim();
  return !u || /^[a-z][a-z0-9+.-]*:\/\//i.test(u) ? u : `${scheme}://${u}`;
}

/** The chosen kind's source is filled in. */
export const hasSource = (s: VideoSettings) => (s.kind === "device" ? s.device.id !== "" : s[s.kind].url.trim() !== "");

/** What Rust opens (a capture device is the WebView's: null). */
export function toOpen(s: VideoSettings): VideoSource | null {
  if (s.kind === "device") return null;
  const { url, username, password } = s[s.kind];
  const address = { url: withScheme(url, s.kind === "rtsp" ? "rtsp" : "http"), username: username.trim(), password };
  return s.kind === "rtsp" ? { kind: "rtsp", address, transport: s.rtsp.transport } : { kind: "web", address, stream: s.web.stream };
}

/** The source's name on the panel: never its login, nor what follows the path (it can hold a key). */
export function sourceName(s: VideoSettings): string {
  if (s.kind === "device") return s.device.label;
  try {
    const u = new URL(withScheme(s[s.kind].url, s.kind === "rtsp" ? "rtsp" : "http"));
    return `${u.host}${u.pathname === "/" ? "" : u.pathname}`;
  } catch {
    return "";
  }
}
