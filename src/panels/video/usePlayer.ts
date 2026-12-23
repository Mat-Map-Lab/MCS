// Keeps the Video panel's source playing while the panel is shown: starts it again after a loss
// (soon, then less often), and stops it a while after the panel is hidden, so that an unseen
// camera doesn't use up the radio link.
import { type RefObject, useCallback, useEffect, useRef, useState } from "react";
import { netAskStore, networkStore } from "../../core/network";
import type { VideoEnd } from "../../core/types";
import { type Surface, startPlayer } from "./player";
import { type VideoSettings, withDefaults } from "./source";

export type PlayState =
  | { phase: "off" }
  | { phase: "connecting" }
  | { phase: "playing"; surface: Surface }
  /** `again`: MCS tries again by itself. */
  | { phase: "ended"; end: VideoEnd; again: boolean };

const RETRY_MS = [1000, 2000, 5000, 10_000];
/** Played this long: the next loss is tried again soon, like the first. */
const STEADY_MS = 10_000;
/** Hidden this long, it stops (a quick look at another tab doesn't interrupt it). */
export const HIDDEN_MS = 10_000;
const LOOK_MS = 500;
const ANSWERED_MS = 300;

const asksAboutVideo = () => netAskStore.get().some((a) => a.group === "video");

/** The panel is on screen, or was a moment ago. Asked, not observed: an observer of the main
 *  window doesn't see a pop-out's panels. */
function useShown(ref: RefObject<HTMLElement | null>): boolean {
  const [shown, setShown] = useState(true);
  useEffect(() => {
    let last = Date.now();
    const timer = window.setInterval(() => {
      if (ref.current?.isConnected && ref.current.getClientRects().length > 0) last = Date.now();
      setShown(Date.now() - last < HIDDEN_MS);
    }, LOOK_MS);
    return () => window.clearInterval(timer);
  }, [ref]);
  return shown;
}

/** `source` null: nothing to play. */
export function usePlayer(
  source: VideoSettings | null,
  root: RefObject<HTMLElement | null>,
  canvas: RefObject<HTMLCanvasElement | null>,
  video: RefObject<HTMLVideoElement | null>,
): { state: PlayState; retry: () => void } {
  const [state, setState] = useState<PlayState>({ phase: "off" });
  const [attempt, setAttempt] = useState(0);
  const shown = useShown(root);
  const losses = useRef(0);
  // Its source only: a new name doesn't start it again.
  const key = source && JSON.stringify(withDefaults(source));
  const again = useCallback(() => setAttempt((n) => n + 1), []);

  useEffect(() => {
    losses.current = 0;
  }, [key]);

  useEffect(() => {
    if (!key || !shown || !canvas.current || !video.current) {
      setState({ phase: "off" });
      return;
    }
    let timer = 0;
    let playingSince = 0;
    const unsubs: (() => void)[] = [];
    setState({ phase: "connecting" });
    const stop = startPlayer(
      JSON.parse(key) as VideoSettings,
      { canvas: canvas.current, video: video.current },
      {
        onPlaying: (surface) => {
          playingSince = Date.now();
          setState({ phase: "playing", surface });
        },
        onEnd: (end) => {
          if (playingSince && Date.now() - playingSince > STEADY_MS) losses.current = 0;
          if (end.reason === "lost") {
            timer = window.setTimeout(again, RETRY_MS[Math.min(losses.current++, RETRY_MS.length - 1)]);
          } else if (end.reason === "notAllowed") {
            // Online again, or the question about video answered (core/network.ts); a moment later,
            // when Rust has the answer too.
            const soon = () => {
              window.clearTimeout(timer);
              timer = window.setTimeout(again, ANSWERED_MS);
            };
            let asked = asksAboutVideo();
            unsubs.push(
              networkStore.subscribe(soon),
              netAskStore.subscribe(() => {
                const now = asksAboutVideo();
                if (asked && !now) soon();
                asked = now;
              }),
            );
          }
          setState({ phase: "ended", end, again: end.reason === "lost" });
        },
      },
    );
    return () => {
      window.clearTimeout(timer);
      unsubs.forEach((f) => f());
      stop();
    };
  }, [key, shown, attempt, again, canvas, video]);

  const retry = useCallback(() => {
    losses.current = 0;
    again();
  }, [again]);
  return { state, retry };
}
