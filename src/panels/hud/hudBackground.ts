// What a HUD is drawn over: its own horizon, Synthetic Vision (the 3D terrain ahead) or one of the
// user's video streams (video/source.ts). Each HUD tab has its own, set in its tab settings
// (HudTabSettings). Loaded at startup: keep it small.
import { WEB } from "../../core/platform";
import { getSetting, isSettingSaved, removeSettings, savedKeys, savedValue, setSetting } from "../../core/settings";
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

const isLayout = (key: string) => /^layout\..+\.v\d+$/.test(key);

/** Synthetic Vision was a panel of its own: its tabs in these settings' layouts become HUD tabs with
 *  that background, and keep their settings. The first copy's plain keys stay as they are. */
export function foldSynthVision(settings: Record<string, unknown>): Record<string, unknown> {
  const out: Record<string, unknown> = {};
  for (const [key, value] of Object.entries(settings)) {
    const text = isLayout(key) ? JSON.stringify(value) : "";
    if (text.includes('"synthVision')) {
      const renamed = text.replaceAll('"contentComponent":"synthVision"', '"contentComponent":"hud"').replace(/"synthVision(~[^"]*)?"/g, (_, copy?: string) => {
        // The first copy, one on each screen, becomes a copy of that screen's own.
        const id = `hud${copy ?? `~synthVision-${key.split(".")[1]}`}`;
        out[`${HUD_BACKGROUND_KEY}@${id}`] = SYNTHETIC;
        return `"${id}"`;
      });
      out[key] = JSON.parse(renamed);
    } else out[key.replace("@synthVision~", "@hud~")] = value;
  }
  return out;
}

/** The same for what is saved on this PC. At startup, before a layout is read. */
export function migrateSynthVision() {
  const old = savedKeys().filter((k) => k.includes("@synthVision~") || (isLayout(k) && JSON.stringify(savedValue(k)).includes('"synthVision')));
  if (!old.length) return;
  const folded = foldSynthVision(Object.fromEntries(old.map((k) => [k, getSetting<unknown>(k, null)])));
  for (const [k, v] of Object.entries(folded)) if (isLayout(k) || !isSettingSaved(k)) setSetting(k, v);
  removeSettings((k) => k.includes("@synthVision~"));
}
migrateSynthVision();
