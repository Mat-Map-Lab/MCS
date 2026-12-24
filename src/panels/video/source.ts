// The user's video streams: RTSP cameras, web streams, UDP video and capture devices, each with a name, one list
// for MCS (SETTINGS > Video streams). The Video panels and the HUD's background pick one from it.
// What the user typed for each kind is kept, so switching kinds loses nothing. Loaded at startup
// with the HUD's tab settings: keep it small.
import { useMemo } from "react";
import { newCopyId } from "../instances";
import { getSetting, setSetting, useSetting } from "../../core/settings";
import type { RtspTransport, VideoAddress, VideoSource, WebStreamKind } from "../../core/types";

/** Never in a UI profile (profiles/profile.ts): logins, and this PC's devices. */
export const VIDEO_STREAMS_KEY = "video.streams.v1";
/** One Video panel's stream (per copy). */
export const VIDEO_PANEL_KEY = "video.panel.v1";

const KINDS = ["rtsp", "web", "udp", "device"] as const;
export type VideoKind = (typeof KINDS)[number];

/** Filled in at first: the port most guides for companion computers send video to. */
const UDP_PORT = 5600;

export interface VideoSettings {
  kind: VideoKind;
  rtsp: VideoAddress & { transport: RtspTransport };
  /** `stream` null: found out from the address. */
  web: VideoAddress & { stream: WebStreamKind | null };
  /** Video sent to this port of this PC. 0: none typed. */
  udp: { port: number };
  /** `label`: shown while the device isn't plugged in. */
  device: { id: string; label: string };
}

export interface VideoStream extends VideoSettings {
  id: string;
  /** Empty: named after its source (streamName). */
  name: string;
}

export interface VideoPanelSettings {
  /** The stream's id; "" or one not in the list: none chosen. */
  stream: string;
  /** Watching: the panel plays it whenever it is shown. */
  on: boolean;
}
export const VIDEO_PANEL_DEFAULT: VideoPanelSettings = { stream: "", on: false };

const NO_ADDRESS: VideoAddress = { url: "", username: "", password: "" };

export const VIDEO_DEFAULT: VideoSettings = {
  kind: "rtsp",
  rtsp: { ...NO_ADDRESS, transport: "tcp" },
  web: { ...NO_ADDRESS, stream: null },
  udp: { port: UDP_PORT },
  device: { id: "", label: "" },
};

/** Saved settings with every field present. */
export function withDefaults(s: Partial<VideoSettings> | null | undefined): VideoSettings {
  const d = VIDEO_DEFAULT;
  return {
    kind: KINDS.find((k) => k === s?.kind) ?? "rtsp",
    rtsp: { ...d.rtsp, ...s?.rtsp },
    web: { ...d.web, ...s?.web },
    udp: { ...d.udp, ...s?.udp },
    device: { ...d.device, ...s?.device },
  };
}

const cleanStreams = (raw: unknown): VideoStream[] =>
  (Array.isArray(raw) ? (raw as Partial<VideoStream>[]) : [])
    .filter((s) => typeof s?.id === "string")
    .map((s) => ({ ...withDefaults(s), id: s.id!, name: typeof s.name === "string" ? s.name : "" }));

export const videoStreams = () => cleanStreams(getSetting<unknown>(VIDEO_STREAMS_KEY, []));

export function useVideoStreams(): VideoStream[] {
  const [raw] = useSetting<unknown>(VIDEO_STREAMS_KEY, NONE);
  return useMemo(() => cleanStreams(raw), [raw]);
}
const NONE: VideoStream[] = [];

export const newStream = (): VideoStream => ({ ...VIDEO_DEFAULT, id: newCopyId("stream"), name: "" });

/** Adds the stream, or puts it in the place of the one with its id. */
export function saveStream(s: VideoStream) {
  const all = videoStreams();
  setSetting(VIDEO_STREAMS_KEY, all.some((o) => o.id === s.id) ? all.map((o) => (o.id === s.id ? s : o)) : [...all, s]);
}

export function deleteStream(id: string) {
  setSetting(
    VIDEO_STREAMS_KEY,
    videoStreams().filter((s) => s.id !== id),
  );
}

/** An address as typed, with its scheme: `192.168.1.5:8554/main` is one too. */
export function withScheme(url: string, scheme: "rtsp" | "http"): string {
  const u = url.trim();
  return !u || /^[a-z][a-z0-9+.-]*:\/\//i.test(u) ? u : `${scheme}://${u}`;
}

/** The chosen kind's source is filled in. */
export function hasSource(s: VideoSettings): boolean {
  if (s.kind === "device") return s.device.id !== "";
  if (s.kind === "udp") return Number.isInteger(s.udp.port) && s.udp.port >= 1 && s.udp.port <= 65535;
  return s[s.kind].url.trim() !== "";
}

/** What Rust opens (a capture device is the WebView's: null). */
export function toOpen(s: VideoSettings): VideoSource | null {
  if (s.kind === "device") return null;
  if (s.kind === "udp") return { kind: "udp", port: s.udp.port };
  const { url, username, password } = s[s.kind];
  const address = { url: withScheme(url, s.kind === "rtsp" ? "rtsp" : "http"), username: username.trim(), password };
  return s.kind === "rtsp" ? { kind: "rtsp", address, transport: s.rtsp.transport } : { kind: "web", address, stream: s.web.stream };
}

export const streamName = (s: VideoStream) => s.name.trim() || sourceName(s);

/** The source's address, or its device's name: never its login, nor what follows the path (it can hold a key). */
export function sourceName(s: VideoSettings): string {
  if (s.kind === "device") return s.device.label;
  if (s.kind === "udp") return `UDP ${s.udp.port || ""}`.trim();
  try {
    const u = new URL(withScheme(s[s.kind].url, s.kind === "rtsp" ? "rtsp" : "http"));
    return `${u.host}${u.pathname === "/" ? "" : u.pathname}`;
  } catch {
    return "";
  }
}
