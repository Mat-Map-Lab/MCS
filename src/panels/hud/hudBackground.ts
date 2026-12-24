// What a HUD is drawn over: its own horizon, Synthetic Vision (the 3D terrain ahead) or one of the
// user's video streams (video/source.ts). Each HUD tab has its own, set in its tab settings
// (HudTabSettings). Loaded at startup: keep it small.
import { WEB } from "../../core/platform";
import { type VideoStream, streamName } from "../video/source";

export const HUD_BACKGROUND_KEY = "hud.background";
export const HORIZON = "horizon";
export const SYNTHETIC = "synthetic";
/** A video stream's: this and its id. */
const VIDEO = "video:";

export type HudBackground = { kind: "horizon" } | { kind: "synthetic" } | { kind: "video"; stream: VideoStream };

/** A stored background as one there is now (a stream that was deleted, or is on another PC: the horizon). */
export function backgroundOf(value: string, streams: VideoStream[]): HudBackground {
  if (value === SYNTHETIC) return { kind: "synthetic" };
  const stream = !WEB && typeof value === "string" && value.startsWith(VIDEO) && streams.find((s) => s.id === value.slice(VIDEO.length));
  return stream ? { kind: "video", stream } : { kind: "horizon" };
}

export const backgroundValue = (b: HudBackground) => (b.kind === "video" ? VIDEO + b.stream.id : b.kind);

/** The streams a HUD can show, by name (a browser can't receive them). */
export const videoChoices = (streams: VideoStream[]) => (WEB ? [] : streams.map((s) => ({ value: VIDEO + s.id, label: streamName(s) })));
